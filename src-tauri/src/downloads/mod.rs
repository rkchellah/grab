//! The download list, and ordinary files downloaded through aria2.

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
mod store;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use reqwest::Client;
use tokio::sync::{mpsc, oneshot};

pub use error::GrabError;
use manager::{Manager, Message, Sink};
use model::{Cleared, LinkCheck};
use store::Store;

/// The way in to the downloads. Cheap to clone.
#[derive(Clone)]
pub struct Core {
    outbox: mpsc::Sender<Message>,
    client: Client,
}

impl Core {
    /// `program` is aria2c.exe, `folder` is where files are saved until the
    /// user chooses, and `database` is the download list. aria2 itself starts
    /// with the first download.
    ///
    /// If the database cannot be opened it is left alone, and every request
    /// fails, so that the screens say the list cannot be loaded.
    pub fn new(program: PathBuf, folder: PathBuf, database: &Path) -> Result<Core, GrabError> {
        let client = link::client()?;
        let (outbox, inbox) = mpsc::channel(64);
        let weak = outbox.downgrade();
        let manager = Store::open(database)
            .and_then(|store| Manager::new(inbox, weak, client.clone(), program, folder, store));
        match manager {
            Ok(manager) => {
                tauri::async_runtime::spawn(manager.run());
            }
            // The inbox is dropped here, which is what makes requests fail.
            Err(error) => eprintln!("could not open the download list: {error}"),
        }
        Ok(Core { outbox, client })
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

    async fn watch(&self, sink: Sink) -> Result<(), GrabError> {
        self.ask(|reply| Message::Watch(sink, reply)).await
    }

    async fn save_folder(&self) -> Result<PathBuf, GrabError> {
        self.ask(Message::Folder).await
    }

    async fn set_save_folder(&self, folder: PathBuf) -> Result<(), GrabError> {
        self.ask(|reply| Message::SetFolder(folder, reply)).await
    }

    async fn check_link(&self, link: String) -> Result<LinkCheck, GrabError> {
        let facts = link::check_new(&self.client, &link).await?;
        let link = link.trim().to_string();
        self.ask(|reply| Message::Checked(link, Box::new(facts), reply))
            .await
    }

    async fn add(&self, check: String) -> Result<(), GrabError> {
        self.ask(|reply| Message::Add(check, reply)).await
    }

    async fn pause(&self, id: String) -> Result<(), GrabError> {
        self.ask(|reply| Message::Pause(id, reply)).await
    }

    async fn resume(&self, id: String) -> Result<(), GrabError> {
        self.ask(|reply| Message::Resume(id, reply)).await
    }

    async fn remove(&self, id: String) -> Result<(), GrabError> {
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

fn random_hex(bytes: usize) -> Result<String, GrabError> {
    let mut random = vec![0; bytes];
    getrandom::fill(&mut random).map_err(|_| GrabError::Unknown)?;
    Ok(random.iter().map(|byte| format!("{byte:02x}")).collect())
}
