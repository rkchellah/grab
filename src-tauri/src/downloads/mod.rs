//! The download list, and ordinary files downloaded through aria2. Videos are
//! fetched by a [`VideoHelper`], which `media` provides.

mod activity;
mod aria2;
pub mod commands;
mod control;
mod error;
mod finish;
mod link;
mod manager;
mod model;
mod name;
mod pieces;
mod signin;
mod store;
#[cfg(test)]
mod tests;
mod video;

use std::future::{Future, poll_fn};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Poll;

pub use activity::{News, Overall};
use reqwest::Client;
use tokio::sync::{mpsc, oneshot};

pub use error::GrabError;
use link::{Facts, Target};
use manager::{Manager, Message, Sink};
use model::{Cleared, LinkCheck};
#[cfg(test)]
pub use model::{Download, DownloadState, Update};
pub use signin::{Cookie, SignIn};
use store::Store;
pub use video::{
    Boxed, Choice, Found, Offer, Progress as VideoProgress, Request, Shared, VideoHelper,
};

/// The way in to the downloads. Cheap to clone.
#[derive(Clone)]
pub struct Core {
    outbox: mpsc::Sender<Message>,
    client: Client,
    video: Arc<dyn VideoHelper>,
    /// Dropped by the next check, which is how it stops the one before.
    checking: Arc<Mutex<Option<oneshot::Sender<()>>>>,
    /// The sign-in of the link Chrome sent last, and that link.
    sent: Arc<Mutex<Option<(String, SignIn)>>>,
}

impl Core {
    /// `program` is aria2c.exe, `folder` is where files are saved until the
    /// user chooses, and `database` is the download list. aria2 itself starts
    /// with the first download.
    ///
    /// If the database cannot be opened it is left alone, and every request
    /// fails, so that the screens say the list cannot be loaded.
    pub fn new(
        program: PathBuf,
        folder: PathBuf,
        database: &Path,
        video: Arc<dyn VideoHelper>,
    ) -> Result<Core, GrabError> {
        let client = link::client()?;
        let (outbox, inbox) = mpsc::channel(64);
        let weak = outbox.downgrade();
        let manager = Store::open(database).and_then(|store| {
            let helper = video.clone();
            Manager::new(inbox, weak, client.clone(), program, folder, store, helper)
        });
        match manager {
            Ok(manager) => {
                tauri::async_runtime::spawn(manager.run());
            }
            // The inbox is dropped here, which is what makes requests fail.
            Err(error) => eprintln!("could not open the download list: {error}"),
        }
        Ok(Core {
            outbox,
            client,
            video,
            checking: Arc::default(),
            sent: Arc::default(),
        })
    }

    /// For other verticals' tests: a list with no video helper.
    #[cfg(test)]
    pub(crate) fn without_helpers(folder: &Path, database: &Path) -> Core {
        struct NoVideos;
        impl VideoHelper for NoVideos {
            fn remembered(&self, _: &str, _: Option<&SignIn>) -> Option<Found> {
                None
            }
            fn look_up(
                self: Arc<Self>,
                _: String,
                _: Option<SignIn>,
            ) -> Boxed<Result<Found, GrabError>> {
                Box::pin(async { Err(GrabError::VideoHelper) })
            }
            fn download(self: Arc<Self>, _: Request, _: Shared) -> Boxed<Result<(), GrabError>> {
                Box::pin(async { Err(GrabError::VideoHelper) })
            }
        }
        let none = folder.join("none.exe");
        match Core::new(none, folder.to_path_buf(), database, Arc::new(NoVideos)) {
            Ok(core) => core,
            Err(error) => panic!("{error:?}"),
        }
    }

    async fn ask<T>(
        &self,
        message: impl FnOnce(oneshot::Sender<Result<T, GrabError>>) -> Message,
    ) -> Result<T, GrabError> {
        let (reply, answer) = oneshot::channel();
        let gone = |_| GrabError::Unknown;
        self.outbox
            .send(message(reply))
            .await
            .map_err(|_| GrabError::Unknown)?;
        answer.await.map_err(gone)?
    }

    /// Tells `hear` from now on how the downloads are getting on, and when one
    /// ends. It has no say in them.
    pub(crate) async fn report_to(&self, hear: activity::Hear) -> Result<(), GrabError> {
        self.ask(|reply| Message::Report(hear, reply)).await
    }

    pub(crate) async fn watch(&self, sink: Sink) -> Result<(), GrabError> {
        self.ask(|reply| Message::Watch(sink, reply)).await
    }

    async fn save_folder(&self) -> Result<PathBuf, GrabError> {
        self.ask(Message::Folder).await
    }

    async fn set_save_folder(&self, folder: PathBuf) -> Result<(), GrabError> {
        self.ask(|reply| Message::SetFolder(folder, reply)).await
    }

    /// A new check stops the one before it, whose screen no longer wants it.
    /// `from_chrome` says that this is the link Chrome sent, so its sign-in
    /// goes with it. A link typed or pasted never has one.
    pub(crate) async fn check_link(
        &self,
        link: String,
        from_chrome: bool,
    ) -> Result<LinkCheck, GrabError> {
        let (newest, mut replaced) = oneshot::channel();
        *self.checking.lock().unwrap_or_else(PoisonError::into_inner) = Some(newest);

        let link = link.trim().to_string();
        let sign_in = match &*self.sent.lock().unwrap_or_else(PoisonError::into_inner) {
            Some((sent, sign_in)) if from_chrome && *sent == link => Some(sign_in.clone()),
            _ => None,
        };
        let mut look = Box::pin(self.look(&link, sign_in.clone()));
        let (facts, video) = poll_fn(|context| {
            if Pin::new(&mut replaced).poll(context).is_ready() {
                return Poll::Ready(Err(GrabError::OutOfDate));
            }
            look.as_mut().poll(context)
        })
        .await?;
        drop(look);
        self.ask(|reply| Message::Checked(link, Box::new(facts), video, sign_in, reply))
            .await
    }

    /// The facts of a link: a file's own, or a video page's.
    async fn look(
        &self,
        link: &str,
        sign_in: Option<SignIn>,
    ) -> Result<(Facts, Option<Found>), GrabError> {
        let host = link::parse(link)?
            .host_str()
            .unwrap_or_default()
            .to_string();
        // A page looked up a few minutes ago is not asked for again.
        let found = match self.video.remembered(link, sign_in.as_ref()) {
            Some(found) => found,
            None => match link::check_new(&self.client, link).await? {
                Target::File(facts) => return Ok((*facts, None)),
                Target::Page { refused } => {
                    match self.video.clone().look_up(link.to_string(), sign_in).await {
                        // The site's own refusal says more than "no video".
                        Err(GrabError::NoVideo) => {
                            return Err(refused.unwrap_or(GrabError::NoVideo));
                        }
                        found => found?,
                    }
                }
            },
        };
        let best = found.choices.first().ok_or(GrabError::NoVideo)?;
        let facts = Facts {
            name: name::from_title(&found.title, best.choice.ending()),
            host,
            total: best.total_bytes,
            can_resume: true,
            etag: None,
            modified: None,
        };
        Ok((facts, Some(found)))
    }

    pub(crate) async fn add(&self, check: String, choice: Option<Choice>) -> Result<(), GrabError> {
        let taken = self.ask(|reply| Message::Add(check, choice, reply)).await?;
        // The download has the cookies now, so the link Chrome sent need not.
        let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        if sent.as_ref().map(|(_, sign_in)| sign_in) == taken.as_ref() {
            *sent = None;
        }
        Ok(())
    }

    pub(crate) async fn pause(&self, id: String) -> Result<(), GrabError> {
        self.ask(|reply| Message::Pause(id, reply)).await
    }

    pub(crate) async fn resume(&self, id: String) -> Result<(), GrabError> {
        self.ask(|reply| Message::Resume(id, reply)).await
    }

    pub(crate) async fn remove(&self, id: String) -> Result<(), GrabError> {
        self.ask(|reply| Message::Remove(id, reply)).await
    }

    async fn clear_queue(&self) -> Result<Cleared, GrabError> {
        self.ask(Message::ClearQueue).await
    }

    async fn undo_clear_queue(&self) -> Result<(), GrabError> {
        self.ask(Message::UndoClear).await
    }

    async fn clear_finished(&self) -> Result<(), GrabError> {
        self.ask(Message::ClearFinished).await
    }

    async fn file_to_show(&self, id: String) -> Result<PathBuf, GrabError> {
        self.ask(|reply| Message::FileToShow(id, reply)).await
    }

    async fn copied(&self, text: String) {
        let _ = self.ask(|reply| Message::Copied(text, reply)).await;
    }

    /// Gives the screens a link to offer in the add dialog, also if they are
    /// not listening yet.
    pub(crate) async fn offer_from_chrome(
        &self,
        link: String,
        sign_in: Option<SignIn>,
    ) -> Result<(), GrabError> {
        link::parse(&link)?;
        let link = link.trim().to_string();
        let signed_in = sign_in.is_some();
        *self.sent.lock().unwrap_or_else(PoisonError::into_inner) =
            sign_in.map(|sign_in| (link.clone(), sign_in));
        self.ask(|reply| Message::FromChrome(link, signed_in, reply))
            .await
    }

    /// Takes over a download from Chrome, if Grab would get the same file: one
    /// of the `size` Chrome saw, when it saw one, and never a web page. Returns
    /// once it is on the list and saved.
    pub(crate) async fn catch(
        &self,
        link: String,
        name: Option<String>,
        size: Option<u64>,
    ) -> Result<(), GrabError> {
        let mut facts = match link::check_new(&self.client, &link).await? {
            Target::File(facts) => *facts,
            Target::Page { refused } => return Err(refused.unwrap_or(GrabError::FileChanged)),
        };
        if size.is_some() && facts.total != size {
            return Err(GrabError::FileChanged);
        }
        if let Some(name) = name {
            facts.name = name::clean(&name);
        }
        self.ask(|reply| Message::Catch(link, Box::new(facts), reply))
            .await
    }

    async fn file_to_open(&self, id: String) -> Result<PathBuf, GrabError> {
        self.ask(|reply| Message::FileToOpen(id, reply)).await
    }

    async fn rename(&self, id: String, name: String) -> Result<(), GrabError> {
        self.ask(|reply| Message::Rename(id, name, reply)).await
    }

    /// True if Grab should stay open. The screens have then been told why.
    pub async fn close_blocked(&self) -> bool {
        self.ask(Message::CloseBlocked).await.unwrap_or(false)
    }

    #[cfg(test)]
    async fn crash(&self) {
        let _ = self.ask(Message::Crash).await;
    }

    /// Stops aria2 and drops what could not be resumed anyway.
    pub async fn shutdown(&self) {
        let _ = self.ask(Message::Shutdown).await;
    }
}
