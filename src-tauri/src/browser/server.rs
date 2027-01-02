//! Grab's end of the pipe: answers what the host passes on.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::time::timeout;

use super::protocol::{self, Refusal, Request};
use super::register::{Registration, Status};
use super::{pipe_name, windows};
use crate::downloads::{Core, GrabError};

/// The host waits no longer than this.
const DEADLINE: Duration = Duration::from_secs(20);

pub struct Server {
    pub core: Core,
    pub registration: Registration,
    /// Brings Grab's window to the front.
    pub show: Box<dyn Fn() + Send + Sync>,
}

/// Listens until Grab closes. Fails if the pipe cannot be Grab's alone.
pub async fn serve(server: Server, identifier: &str) -> io::Result<()> {
    let name = pipe_name(identifier)?;
    let allowed = windows::OwnSignIn::new(&windows::sign_in()?)?;
    let server = Arc::new(server);
    let mut listening = allowed.pipe(&name, true)?;
    loop {
        listening.connect().await?;
        // The next one is made first, so that the name never goes away.
        let connected = std::mem::replace(&mut listening, allowed.pipe(&name, false)?);
        let server = server.clone();
        tauri::async_runtime::spawn(async move {
            let _ = timeout(DEADLINE, server.talk(connected)).await;
        });
    }
}

impl Server {
    async fn talk(&self, mut pipe: NamedPipeServer) -> io::Result<()> {
        let mut length = [0; 4];
        pipe.read_exact(&mut length).await?;
        let outcome = match protocol::length_of(length) {
            Ok(length) => {
                let mut body = vec![0; length];
                pipe.read_exact(&mut body).await?;
                match protocol::parse(&body) {
                    Ok(request) => self.act(request).await,
                    Err(refusal) => Err(refusal),
                }
            }
            Err(refusal) => Err(refusal),
        };
        pipe.write_all(&protocol::frame(&protocol::reply(outcome)))
            .await?;
        pipe.flush().await?;
        // Closing now could lose the answer, so wait for the other end to.
        let _ = pipe.read(&mut length).await;
        Ok(())
    }

    async fn act(&self, request: Request) -> Result<(), Refusal> {
        // Disconnect means it, also for a copy of Chrome still running.
        if self.registration.status() == Status::Off {
            return Err(Refusal::Refused);
        }
        self.registration.heard();
        let refusal = |error| match error {
            GrabError::InvalidLink => Refusal::InvalidLink,
            _ => Refusal::Refused,
        };
        match request {
            Request::Ping {} => Ok(()),
            Request::Send { url } => {
                self.core.offer_from_chrome(url).await.map_err(refusal)?;
                (self.show)();
                Ok(())
            }
            Request::Catch {
                url,
                file_name,
                size,
            } => self.core.catch(url, file_name, size).await.map_err(refusal),
        }
    }
}
