//! The download list, and ordinary files downloaded through aria2.

mod aria2;
pub mod commands;
mod error;
mod finish;
mod link;
mod manager;
mod model;
mod name;
mod pieces;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use reqwest::Client;
use tokio::sync::{mpsc, oneshot};

pub use error::GrabError;
use manager::{Manager, Message, Sink};
use model::LinkCheck;

/// The way in to the downloads. Cheap to clone.
#[derive(Clone)]
pub struct Core {
    outbox: mpsc::Sender<Message>,
    client: Client,
}

impl Core {
    /// `program` is aria2c.exe and `folder` is where files are saved at first.
    /// aria2 itself starts with the first download.
    pub fn new(program: PathBuf, folder: PathBuf) -> Result<Core, GrabError> {
        let client = link::client()?;
        let (outbox, inbox) = mpsc::channel(64);
        let manager = Manager::new(inbox, outbox.downgrade(), client.clone(), program, folder);
        tauri::async_runtime::spawn(manager.run());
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
        let facts = link::check(&self.client, &link).await?;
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

    async fn file_to_show(&self, id: String) -> Result<PathBuf, GrabError> {
        self.ask(|reply| Message::FileToShow(id, reply)).await
    }

    /// True if Grab should stay open. The screens have then been told why.
    pub async fn close_blocked(&self) -> bool {
        self.ask(Message::CloseBlocked).await.unwrap_or(false)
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
