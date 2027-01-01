//! Runs aria2 and talks to it over HTTP on this PC.
//! Manual: https://aria2.github.io/manual/en/html/aria2c.html
//!
//! The secret must never reach a log or an error. Errors here carry nothing.

use std::net::TcpListener;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use reqwest::Client;
use serde_json::{Value, json};
use tokio::process::{Child, Command};
use tokio::time::{sleep, timeout};

use super::link::AGENT;
use super::{GrabError, random_hex};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PROXY_VARIABLES: [&str; 5] = [
    "http_proxy",
    "https_proxy",
    "ftp_proxy",
    "all_proxy",
    "no_proxy",
];

pub struct Aria2 {
    child: Child,
    client: Client,
    address: String,
    secret: String,
}

/// aria2's answer about one download.
#[derive(Debug, Default)]
pub struct Status {
    pub status: String,
    pub error_code: u32,
    pub total: u64,
    pub completed: u64,
    pub speed: u64,
    pub piece_length: u64,
    pub bitfield: String,
}

const KEYS: [&str; 7] = [
    "status",
    "errorCode",
    "totalLength",
    "completedLength",
    "downloadSpeed",
    "pieceLength",
    "bitfield",
];

impl Status {
    fn read(value: &Value) -> Option<Status> {
        let text = |key: &str| value.get(key).and_then(Value::as_str);
        // aria2 sends every number as text.
        let number = |key: &str| text(key).and_then(|n| n.parse().ok()).unwrap_or(0);
        Some(Status {
            status: text("status")?.to_string(),
            error_code: text("errorCode").and_then(|n| n.parse().ok()).unwrap_or(0),
            total: number("totalLength"),
            completed: number("completedLength"),
            speed: number("downloadSpeed"),
            piece_length: number("pieceLength"),
            bitfield: text("bitfield").unwrap_or_default().to_string(),
        })
    }
}

impl Aria2 {
    pub async fn start(program: &Path) -> Result<Aria2, GrabError> {
        // Another program can take the port between choosing and using it.
        for _ in 0..3 {
            if let Some(engine) = Self::try_start(program).await? {
                return Ok(engine);
            }
        }
        Err(GrabError::Engine)
    }

    async fn try_start(program: &Path) -> Result<Option<Aria2>, GrabError> {
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .map_err(|_| GrabError::Engine)?
            .port();
        let secret = random_hex(32)?;

        let mut command = Command::new(program);
        command
            .arg("--enable-rpc=true")
            .arg("--rpc-listen-all=false")
            .arg(format!("--rpc-listen-port={port}"))
            .arg(format!("--rpc-secret={secret}"))
            .arg(format!("--stop-with-process={}", std::process::id()))
            // Nothing of the user's: no config file, no saved passwords.
            .arg("--no-conf=true")
            .arg("--no-netrc=true")
            .arg("--follow-torrent=false")
            .arg("--follow-metalink=false")
            .arg("--check-certificate=true")
            .arg(format!("--user-agent={AGENT}"))
            // There is no queue yet, and aria2's own would stop at 5.
            .arg("--max-concurrent-downloads=1000")
            .arg("--min-split-size=1M")
            .arg("--file-allocation=none")
            // Names are ours, and a taken one must be an error.
            .arg("--auto-file-renaming=false")
            // Resume needs an up to date control file, even after a crash.
            .arg("--auto-save-interval=1")
            .arg("--retry-wait=2")
            .arg("--connect-timeout=15")
            .arg("--timeout=30")
            .arg("--quiet=true")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .kill_on_drop(true);
        for variable in PROXY_VARIABLES {
            // Windows ignores the case of variable names.
            command.env_remove(variable);
        }

        let child = command.spawn().map_err(|_| GrabError::Engine)?;
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|_| GrabError::Engine)?;
        let mut engine = Aria2 {
            child,
            client,
            address: format!("http://127.0.0.1:{port}/jsonrpc"),
            secret,
        };

        for _ in 0..100 {
            if !engine.is_running() {
                return Ok(None);
            }
            if engine.call("aria2.getVersion", vec![]).await.is_ok() {
                return Ok(Some(engine));
            }
            sleep(Duration::from_millis(50)).await;
        }
        Ok(None)
    }

    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn token(&self) -> Value {
        json!(format!("token:{}", self.secret))
    }

    async fn send(&self, method: &str, params: Vec<Value>) -> Result<Value, GrabError> {
        let body = json!({ "jsonrpc": "2.0", "id": "grab", "method": method, "params": params });
        let reply = self
            .client
            .post(&self.address)
            .body(body.to_string())
            .send()
            .await
            .map_err(|_| GrabError::Engine)?;
        let bytes = reply.bytes().await.map_err(|_| GrabError::Engine)?;
        let mut answer: Value = serde_json::from_slice(&bytes).map_err(|_| GrabError::Engine)?;
        match answer.get_mut("result") {
            Some(result) => Ok(result.take()),
            None => Err(GrabError::Engine),
        }
    }

    async fn call(&self, method: &str, mut params: Vec<Value>) -> Result<Value, GrabError> {
        params.insert(0, self.token());
        self.send(method, params).await
    }

    /// Returns aria2's id for the download.
    pub async fn add(
        &self,
        link: &str,
        folder: &Path,
        file: &str,
        can_resume: bool,
    ) -> Result<String, GrabError> {
        let folder = folder.to_str().ok_or(GrabError::CannotWrite)?;
        let connections = if can_resume { "8" } else { "1" };
        let options = json!({
            "dir": folder,
            "out": file,
            "split": connections,
            "max-connection-per-server": connections,
            "continue": can_resume.to_string(),
            // Without ranges the file starts again from nothing.
            "allow-overwrite": (!can_resume).to_string(),
        });
        let id = self
            .call("aria2.addUri", vec![json!([link]), options])
            .await?;
        id.as_str().map(str::to_string).ok_or(GrabError::Engine)
    }

    /// The status of each id, in one request. `None` for an id aria2 forgot.
    pub async fn statuses(&self, ids: &[String]) -> Result<Vec<Option<Status>>, GrabError> {
        let calls: Vec<Value> = ids
            .iter()
            .map(|id| {
                json!({ "methodName": "aria2.tellStatus", "params": [self.token(), id, KEYS] })
            })
            .collect();
        let answers = self.send("system.multicall", vec![json!(calls)]).await?;
        let answers = answers.as_array().ok_or(GrabError::Engine)?;
        // A success is wrapped in a list; a failure is an object.
        Ok(answers
            .iter()
            .map(|answer| answer.get(0).and_then(Status::read))
            .collect())
    }

    async fn status(&self, id: &str) -> Result<Option<Status>, GrabError> {
        let answers = self.statuses(&[id.to_string()]).await?;
        Ok(answers.into_iter().next().flatten())
    }

    /// aria2 stops a download after answering, so wait until it really has.
    async fn wait_until_stopped(&self, id: &str) -> Result<String, GrabError> {
        for _ in 0..200 {
            let status = self.status(id).await?.map(|s| s.status);
            match status.as_deref() {
                Some("active" | "waiting") => sleep(Duration::from_millis(25)).await,
                other => return Ok(other.unwrap_or("removed").to_string()),
            }
        }
        Err(GrabError::Engine)
    }

    /// True if it is now paused, false if it had already ended.
    pub async fn pause(&self, id: &str) -> Result<bool, GrabError> {
        // Fails when the download has just ended, which the wait reports.
        let _ = self.call("aria2.forcePause", vec![json!(id)]).await;
        Ok(self.wait_until_stopped(id).await? == "paused")
    }

    pub async fn unpause(&self, id: &str) -> Result<(), GrabError> {
        self.call("aria2.unpause", vec![json!(id)])
            .await
            .map(|_| ())
    }

    /// Stops a download if it is going, and drops aria2's memory of it.
    pub async fn forget(&self, id: &str) {
        if self
            .call("aria2.forceRemove", vec![json!(id)])
            .await
            .is_ok()
        {
            let _ = self.wait_until_stopped(id).await;
        }
        let _ = self
            .call("aria2.removeDownloadResult", vec![json!(id)])
            .await;
    }

    /// Call with every download paused, which is when its files are saved.
    /// aria2 waits three seconds before leaving, so it is not waited for.
    pub async fn shutdown(mut self) {
        let _ = self.call("aria2.forceShutdown", vec![]).await;
        if timeout(Duration::from_secs(1), self.child.wait())
            .await
            .is_err()
        {
            let _ = self.child.kill().await;
        }
    }

    #[cfg(test)]
    pub fn process_id(&self) -> Option<u32> {
        self.child.id()
    }
}
