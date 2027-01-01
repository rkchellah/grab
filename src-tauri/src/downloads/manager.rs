//! The one owner of download state. Everything else sends it messages, and
//! anything slow on the network happens outside it.

use std::collections::VecDeque;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::Client;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{sleep, timeout};

use super::aria2::{Aria2, Status};
use super::link::{self, Facts};
use super::model::{AtRisk, Download, DownloadState, LinkCheck, PauseReason, Progress, Update};
use super::{GrabError, finish, name, pieces, random_hex};

/// How often aria2 is asked for progress.
const TICK: Duration = Duration::from_millis(500);
/// Checks kept for `add_download`. Only the newest ones matter.
const CHECKS: usize = 32;

pub type Sink = Box<dyn Fn(Update) + Send>;
type Reply<T> = oneshot::Sender<Result<T, GrabError>>;

pub enum Message {
    Watch(Sink, Reply<()>),
    Folder(Reply<PathBuf>),
    SetFolder(PathBuf, Reply<()>),
    Checked(String, Box<Facts>, Reply<LinkCheck>),
    Add(String, Reply<()>),
    Pause(String, Reply<()>),
    Resume(String, Reply<()>),
    ResumeChecked(String, Result<Box<Facts>, GrabError>),
    Refused(String, GrabError),
    Remove(String, Reply<()>),
    FileToShow(String, Reply<PathBuf>),
    CloseBlocked(Reply<bool>),
    Shutdown(Reply<()>),
    #[cfg(test)]
    ProcessId(Reply<Option<u32>>),
}

struct Check {
    id: String,
    link: String,
    facts: Facts,
    folder: PathBuf,
}

struct Job {
    id: String,
    link: String,
    facts: Facts,
    folder: PathBuf,
    /// The final name. `facts.name` is the one the server asked for.
    name: String,
    /// The name in the folder until the download finishes. It is short, so
    /// that it does not push a long folder over aria2's limit.
    temporary: String,
    received: u64,
    pieces: Option<Vec<bool>>,
    state: DownloadState,
    /// aria2's id, while aria2 knows this download.
    engine_id: Option<String>,
    /// The part on disk cannot be continued.
    start_over: bool,
    /// All of the file arrived, but it could not be given its name.
    downloaded: bool,
}

impl Job {
    fn part(&self) -> PathBuf {
        self.folder.join(&self.temporary)
    }

    fn control_file(&self) -> PathBuf {
        self.folder.join(format!("{}.aria2", self.temporary))
    }

    /// Where aria2 writes the control file before it replaces the old one. An
    /// interrupted save leaves it behind.
    fn half_saved_control_file(&self) -> PathBuf {
        self.folder.join(format!("{}.aria2__temp", self.temporary))
    }

    fn remove_control_files(&self) {
        let _ = fs::remove_file(self.control_file());
        let _ = fs::remove_file(self.half_saved_control_file());
    }

    fn is_unfinished(&self) -> bool {
        !matches!(self.state, DownloadState::Finished { .. })
    }

    fn snapshot(&self) -> Download {
        Download {
            id: self.id.clone(),
            name: self.name.clone(),
            host: self.facts.host.clone(),
            total_bytes: self.facts.total,
            received_bytes: self.received,
            can_resume: self.facts.can_resume,
            pieces: self.pieces.clone(),
            state: self.state.clone(),
        }
    }
}

pub struct Manager {
    inbox: mpsc::Receiver<Message>,
    /// Weak, so that the manager ends when nothing else can reach it.
    outbox: mpsc::WeakSender<Message>,
    client: Client,
    program: PathBuf,
    folder: PathBuf,
    engine: Option<Aria2>,
    sink: Option<Sink>,
    jobs: Vec<Job>,
    checks: VecDeque<Check>,
}

impl Manager {
    pub fn new(
        inbox: mpsc::Receiver<Message>,
        outbox: mpsc::WeakSender<Message>,
        client: Client,
        program: PathBuf,
        folder: PathBuf,
    ) -> Manager {
        Manager {
            inbox,
            outbox,
            client,
            program,
            folder,
            engine: None,
            sink: None,
            jobs: Vec::new(),
            checks: VecDeque::new(),
        }
    }

    pub async fn run(mut self) {
        let mut next_tick = Instant::now() + TICK;
        loop {
            let wait = next_tick.saturating_duration_since(Instant::now());
            match timeout(wait, self.inbox.recv()).await {
                Ok(Some(Message::Shutdown(reply))) => {
                    self.shutdown().await;
                    let _ = reply.send(Ok(()));
                    return;
                }
                Ok(Some(message)) => self.handle(message).await,
                Ok(None) => return,
                Err(_) => {}
            }
            if Instant::now() >= next_tick {
                self.poll().await;
                next_tick = Instant::now() + TICK;
            }
        }
    }

    async fn handle(&mut self, message: Message) {
        match message {
            Message::Watch(sink, reply) => {
                self.sink = Some(sink);
                self.send_list();
                let _ = reply.send(Ok(()));
            }
            Message::Folder(reply) => {
                let _ = reply.send(Ok(self.folder.clone()));
            }
            Message::SetFolder(folder, reply) => {
                self.folder = folder;
                let _ = reply.send(Ok(()));
            }
            Message::Checked(link, facts, reply) => {
                let _ = reply.send(self.store_check(link, *facts));
            }
            Message::Add(check, reply) => {
                let _ = reply.send(self.add(&check).await);
            }
            Message::Pause(id, reply) => {
                let _ = reply.send(self.pause(&id).await);
            }
            Message::Resume(id, reply) => {
                let _ = reply.send(self.resume(&id));
            }
            Message::ResumeChecked(id, facts) => self.resume_checked(&id, facts).await,
            Message::Refused(id, error) => self.set_failed(&id, error),
            Message::Remove(id, reply) => {
                let _ = reply.send(self.remove(&id).await);
            }
            Message::FileToShow(id, reply) => {
                let _ = reply.send(self.file_to_show(&id));
            }
            Message::CloseBlocked(reply) => {
                let _ = reply.send(Ok(self.close_blocked()));
            }
            // Handled by `run`, which has to stop.
            Message::Shutdown(_) => {}
            #[cfg(test)]
            Message::ProcessId(reply) => {
                let id = self.engine.as_ref().and_then(Aria2::process_id);
                let _ = reply.send(Ok(id));
            }
        }
    }

    fn emit(&self, update: Update) {
        if let Some(sink) = &self.sink {
            sink(update);
        }
    }

    fn send_list(&self) {
        let downloads = self.jobs.iter().map(Job::snapshot).collect();
        self.emit(Update::List { downloads });
    }

    fn index(&self, id: &str) -> Result<usize, GrabError> {
        self.jobs
            .iter()
            .position(|job| job.id == id)
            .ok_or(GrabError::OutOfDate)
    }

    /// The first name not taken by a file, or by a download still to finish.
    fn free_name(&self, folder: &Path, wanted: &str) -> Result<String, GrabError> {
        name::candidates(wanted)
            .find(|candidate| {
                let lower = candidate.to_lowercase();
                let reserved = self.jobs.iter().any(|job| {
                    job.is_unfinished() && job.folder == folder && job.name.to_lowercase() == lower
                });
                // Not `exists`: a broken link still holds its name.
                !reserved && folder.join(candidate).symlink_metadata().is_err()
            })
            .ok_or(GrabError::CannotWrite)
    }

    fn store_check(&mut self, link: String, facts: Facts) -> Result<LinkCheck, GrabError> {
        let folder = self.folder.clone();
        let name = self.free_name(&folder, &facts.name)?;
        let check = LinkCheck {
            check_id: random_hex(16)?,
            taken_name: (name != facts.name).then(|| facts.name.clone()),
            name,
            host: facts.host.clone(),
            total_bytes: facts.total,
            can_resume: facts.can_resume,
        };
        if self.checks.len() == CHECKS {
            self.checks.pop_front();
        }
        self.checks.push_back(Check {
            id: check.check_id.clone(),
            link,
            facts,
            folder,
        });
        Ok(check)
    }

    async fn add(&mut self, check_id: &str) -> Result<(), GrabError> {
        let check = self
            .checks
            .iter()
            .find(|check| check.id == check_id)
            .ok_or(GrabError::OutOfDate)?;
        let (link, facts, folder) = (
            check.link.clone(),
            check.facts.clone(),
            check.folder.clone(),
        );
        if !folder.is_dir() {
            return Err(GrabError::CannotWrite);
        }

        let mut job = Job {
            id: random_hex(16)?,
            name: self.free_name(&folder, &facts.name)?,
            temporary: format!(".grab-{}.part", random_hex(8)?),
            pieces: facts.total.map(|_| pieces::all(false)),
            link,
            facts,
            folder,
            received: 0,
            state: DownloadState::Running {
                bytes_per_second: 0,
            },
            engine_id: None,
            start_over: false,
            downloaded: false,
        };
        match self.begin(&job).await {
            Ok(engine_id) => job.engine_id = Some(engine_id),
            Err(error) => {
                // Starting again may have failed the downloads aria2 had.
                self.send_list();
                return Err(error);
            }
        }
        self.checks.retain(|check| check.id != check_id);
        self.jobs.push(job);
        self.send_list();
        Ok(())
    }

    /// Hands a job to aria2, starting aria2 first if it is not running.
    async fn begin(&mut self, job: &Job) -> Result<String, GrabError> {
        if !self.engine.as_mut().is_some_and(Aria2::is_running) {
            self.lose_engine();
            self.engine = Some(Aria2::start(&self.program).await?);
        }
        let engine = self.engine.as_ref().ok_or(GrabError::Engine)?;
        engine
            .add(&job.link, &job.folder, &job.temporary, job.facts.can_resume)
            .await
    }

    async fn pause(&mut self, id: &str) -> Result<(), GrabError> {
        let index = self.index(id)?;
        let job = &self.jobs[index];
        let running = matches!(job.state, DownloadState::Running { .. });
        if !running || !job.facts.can_resume {
            return Err(GrabError::OutOfDate);
        }
        let engine_id = job.engine_id.clone().ok_or(GrabError::OutOfDate)?;
        let engine = self.engine.as_ref().ok_or(GrabError::Engine)?;
        if !engine.pause(&engine_id).await? {
            // It ended first. The next poll says how.
            return Err(GrabError::OutOfDate);
        }
        let status = engine.statuses(&[engine_id]).await?;
        let job = &mut self.jobs[index];
        if let Some(Some(status)) = status.first() {
            record(job, status);
        }
        job.state = DownloadState::Paused {
            reason: PauseReason::User,
        };
        self.send_list();
        Ok(())
    }

    /// Marks the job queued and checks the link again before going on.
    fn resume(&mut self, id: &str) -> Result<(), GrabError> {
        let index = self.index(id)?;
        let job = &mut self.jobs[index];
        if !matches!(
            job.state,
            DownloadState::Paused { .. } | DownloadState::Failed { .. }
        ) {
            return Err(GrabError::OutOfDate);
        }
        // Nothing is left to download, so do not ask the server or start over.
        if job.downloaded && job.part().is_file() {
            self.name_file(index);
            self.send_list();
            return Ok(());
        }
        job.state = DownloadState::Queued;
        let (id, link) = (job.id.clone(), job.link.clone());
        self.ask_server(link, move |facts| {
            Message::ResumeChecked(id, facts.map(Box::new))
        });
        self.send_list();
        Ok(())
    }

    /// Checks a link away from the manager, and brings the answer back to it.
    fn ask_server(
        &self,
        link: String,
        answer: impl FnOnce(Result<Facts, GrabError>) -> Message + Send + 'static,
    ) {
        let client = self.client.clone();
        let outbox = self.outbox.clone();
        tauri::async_runtime::spawn(async move {
            let facts = link::check(&client, &link).await;
            if let Some(outbox) = outbox.upgrade() {
                let _ = outbox.send(answer(facts)).await;
            }
        });
    }

    async fn resume_checked(&mut self, id: &str, facts: Result<Box<Facts>, GrabError>) {
        let Ok(index) = self.index(id) else { return };
        if self.jobs[index].state != DownloadState::Queued {
            return;
        }
        match facts {
            Ok(facts) => {
                if let Err(error) = self.carry_on(index, *facts).await {
                    self.jobs[index].state = DownloadState::Failed { error };
                }
            }
            Err(error) => self.jobs[index].state = DownloadState::Failed { error },
        }
        self.send_list();
    }

    async fn carry_on(&mut self, index: usize, facts: Facts) -> Result<(), GrabError> {
        let alive = self.engine.as_mut().is_some_and(Aria2::is_running);
        if !alive {
            self.lose_engine();
        }

        let job = &mut self.jobs[index];
        // aria2 needs its control file to know which pieces it has. Without it,
        // it would take the part as complete from the start up to its length.
        let continuable = !job.start_over
            && job.facts.can_resume
            && job.part().is_file()
            && job.control_file().is_file();
        // A server that stopped taking ranges may be a sign-in page answering
        // for it. Keep the part until the user asks again.
        if continuable && (!facts.can_resume || facts.differs_from(&job.facts)) {
            job.start_over = true;
            return Err(GrabError::FileChanged);
        }
        let paused = job.engine_id.is_some() && matches!(job.received, 1..) && continuable;
        job.facts = facts;

        if !continuable {
            if let (Some(engine), Some(engine_id)) = (&self.engine, job.engine_id.take()) {
                engine.forget(&engine_id).await;
            }
            discard(job).await?;
            job.start_over = false;
            job.downloaded = false;
            job.received = 0;
            job.pieces = job.facts.total.map(|_| pieces::all(false));
        }

        if paused && let (Some(engine), Some(engine_id)) = (&self.engine, &job.engine_id) {
            // A failed download cannot be unpaused, so it is added again.
            if engine.unpause(engine_id).await.is_ok() {
                job.state = DownloadState::Running {
                    bytes_per_second: 0,
                };
                return Ok(());
            }
        }
        if let (Some(engine), Some(engine_id)) = (&self.engine, job.engine_id.take()) {
            engine.forget(&engine_id).await;
        }

        let engine_id = self.begin_at(index).await?;
        let job = &mut self.jobs[index];
        job.engine_id = Some(engine_id);
        job.state = DownloadState::Running {
            bytes_per_second: 0,
        };
        Ok(())
    }

    async fn begin_at(&mut self, index: usize) -> Result<String, GrabError> {
        let job = self.jobs.remove(index);
        let started = self.begin(&job).await;
        self.jobs.insert(index, job);
        started
    }

    async fn remove(&mut self, id: &str) -> Result<(), GrabError> {
        let index = self.index(id)?;
        if !self.jobs[index].is_unfinished() {
            return Err(GrabError::OutOfDate);
        }
        if let (Some(engine), Some(engine_id)) = (&self.engine, self.jobs[index].engine_id.take()) {
            engine.forget(&engine_id).await;
        }
        if let Err(error) = discard(&self.jobs[index]).await {
            self.jobs[index].state = DownloadState::Failed {
                error: error.clone(),
            };
            self.send_list();
            return Err(error);
        }
        self.jobs.remove(index);
        self.send_list();
        Ok(())
    }

    fn file_to_show(&self, id: &str) -> Result<PathBuf, GrabError> {
        let job = &self.jobs[self.index(id)?];
        if job.is_unfinished() {
            return Err(GrabError::OutOfDate);
        }
        let path = job.folder.join(&job.name);
        if !path.is_file() {
            return Err(GrabError::FileMissing);
        }
        Ok(path)
    }

    /// Warns the screens and says to stay open, if closing would lose a download.
    fn close_blocked(&self) -> bool {
        let at_risk: Vec<AtRisk> = self
            .jobs
            .iter()
            .filter(|job| {
                matches!(job.state, DownloadState::Running { .. }) && !job.facts.can_resume
            })
            .map(|job| AtRisk {
                id: job.id.clone(),
                name: job.name.clone(),
                received_bytes: job.received,
            })
            .collect();
        // With no screen listening there is nobody to ask.
        if at_risk.is_empty() || self.sink.is_none() {
            return false;
        }
        self.emit(Update::CloseBlocked { downloads: at_risk });
        true
    }

    async fn shutdown(&mut self) {
        // aria2 takes seconds to leave and keeps downloading until it does, so
        // stop each download first. One that has just ended gets its name.
        for index in 0..self.jobs.len() {
            let job = &self.jobs[index];
            if !job.facts.can_resume || !matches!(job.state, DownloadState::Running { .. }) {
                continue;
            }
            let (Some(engine), Some(engine_id)) = (&self.engine, job.engine_id.clone()) else {
                continue;
            };
            if matches!(engine.pause(&engine_id).await, Ok(false)) {
                let ended = engine.statuses(&[engine_id]).await;
                if matches!(ended.as_deref(), Ok([Some(s)]) if s.status == "complete") {
                    self.complete(index).await;
                }
            }
        }
        for job in &mut self.jobs {
            // A part that cannot be resumed is no use to anyone later, unless
            // all of the file is in it and only its name is missing.
            if job.is_unfinished() && !job.facts.can_resume && !job.downloaded {
                if let (Some(engine), Some(engine_id)) = (&self.engine, job.engine_id.take()) {
                    engine.forget(&engine_id).await;
                }
                let _ = discard(job).await;
            }
        }
        if let Some(engine) = self.engine.take() {
            engine.shutdown().await;
        }
    }

    /// aria2 is gone, with everything it was doing.
    fn lose_engine(&mut self) {
        if self.engine.take().is_none() {
            return;
        }
        for job in &mut self.jobs {
            let had_engine = job.engine_id.take().is_some();
            if had_engine && matches!(job.state, DownloadState::Running { .. }) {
                job.state = DownloadState::Failed {
                    error: GrabError::Engine,
                };
            }
        }
    }

    async fn poll(&mut self) {
        let running: Vec<(String, String)> = self
            .jobs
            .iter()
            .filter(|job| matches!(job.state, DownloadState::Running { .. }))
            .filter_map(|job| Some((job.id.clone(), job.engine_id.clone()?)))
            .collect();
        if running.is_empty() {
            return;
        }
        let Some(engine) = &self.engine else { return };
        let ids: Vec<String> = running.iter().map(|(_, engine)| engine.clone()).collect();
        let Ok(statuses) = engine.statuses(&ids).await else {
            if !self.engine.as_mut().is_some_and(Aria2::is_running) {
                self.lose_engine();
                self.send_list();
            }
            return;
        };

        let mut changed = false;
        let mut items = Vec::new();
        for ((id, _), status) in running.iter().zip(statuses) {
            let Ok(index) = self.index(id) else { continue };
            let Some(status) = status else {
                self.jobs[index].engine_id = None;
                self.set_failed(id, GrabError::Engine);
                continue;
            };
            let job = &mut self.jobs[index];
            record(job, &status);
            match status.status.as_str() {
                "complete" => {
                    self.complete(index).await;
                    changed = true;
                }
                "error" => self.failed(index, status.error_code),
                _ => {
                    job.state = DownloadState::Running {
                        bytes_per_second: status.speed,
                    };
                    items.push(Progress {
                        id: job.id.clone(),
                        received_bytes: job.received,
                        total_bytes: job.facts.total,
                        bytes_per_second: status.speed,
                        pieces: job.pieces.clone(),
                    });
                }
            }
        }
        if changed {
            self.send_list();
        }
        if !items.is_empty() {
            self.emit(Update::Progress { items });
        }
    }

    async fn complete(&mut self, index: usize) {
        if let (Some(engine), Some(engine_id)) = (&self.engine, self.jobs[index].engine_id.take()) {
            engine.forget(&engine_id).await;
        }
        self.name_file(index);
    }

    /// Gives a downloaded file its name.
    fn name_file(&mut self, index: usize) {
        let job = &mut self.jobs[index];
        let published = publish(job);
        job.downloaded = published == Err(GrabError::CannotWrite);
        match published {
            Ok((name, length)) => {
                job.name = name;
                job.received = length;
                job.facts.total = Some(length);
                job.pieces = Some(pieces::all(true));
                job.state = DownloadState::Finished { finished_at: now() };
            }
            Err(error) => job.state = DownloadState::Failed { error },
        }
    }

    /// Turns aria2's error code into what the screens are told.
    fn failed(&mut self, index: usize, code: u32) {
        let job = &mut self.jobs[index];
        // The host only: a link's path and query can hold passwords.
        eprintln!("aria2 error {code} downloading from {}", job.facts.host);
        let error = match code {
            3 | 4 => GrabError::NotFound,
            // 1 is what a reset or a cut-off reply gives.
            1 | 2 | 6 | 19 => GrabError::Network,
            9 => GrabError::DiskFull {
                drive: drive(&job.folder),
                needed_bytes: job
                    .facts
                    .total
                    .map(|total| total.saturating_sub(job.received)),
            },
            // A server without ranges can only be "resumed" after a drop.
            8 | 10 if !job.facts.can_resume => GrabError::Network,
            8 | 10 => {
                job.start_over = true;
                GrabError::FileChanged
            }
            13..=18 => GrabError::CannotWrite,
            24 => GrabError::AccessDenied,
            // 403 arrives as 22, with most other failures. Ask to find out.
            22 => {
                let (id, link) = (job.id.clone(), job.link.clone());
                self.ask_server(link, move |facts| {
                    Message::Refused(id, facts.err().unwrap_or(GrabError::Server))
                });
                // Queued, so that it is not polled while we wait.
                self.jobs[index].state = DownloadState::Queued;
                self.send_list();
                return;
            }
            23 | 29 => GrabError::Server,
            _ => GrabError::Unknown,
        };
        let id = job.id.clone();
        self.set_failed(&id, error);
    }

    fn set_failed(&mut self, id: &str, error: GrabError) {
        if let Ok(index) = self.index(id) {
            self.jobs[index].state = DownloadState::Failed { error };
            self.send_list();
        }
    }
}

/// Takes in what aria2 knows about a download.
fn record(job: &mut Job, status: &Status) {
    if status.total > 0 {
        job.facts.total.get_or_insert(status.total);
    }
    // A failed download can report nothing received, which is not so.
    if status.status != "error" {
        job.received = status.completed;
        if !status.bitfield.is_empty() {
            job.pieces = job
                .facts
                .total
                .map(|total| pieces::parts(&status.bitfield, total, status.piece_length));
        }
    }
}

fn publish(job: &Job) -> Result<(String, u64), GrabError> {
    let part = job.part();
    let length = fs::metadata(&part)
        .map_err(|_| GrabError::CannotWrite)?
        .len();
    if job.facts.total.is_some_and(|total| total != length) {
        return Err(GrabError::Server);
    }
    let name = finish::publish(&part, &job.folder, &job.name, &job.facts.name)
        .map_err(|_| GrabError::CannotWrite)?;
    job.remove_control_files();
    Ok((name, length))
}

/// Deletes the partial file and its control file. Never the finished file.
async fn discard(job: &Job) -> Result<(), GrabError> {
    for path in [
        job.part(),
        job.control_file(),
        job.half_saved_control_file(),
    ] {
        // Windows can hold a file for a moment after its program lets go.
        for attempt in 0.. {
            match fs::remove_file(&path) {
                Ok(()) => break,
                Err(error) if error.kind() == ErrorKind::NotFound => break,
                // A folder too long for Windows never had the file.
                Err(_) if !path.exists() => break,
                Err(_) if attempt < 20 => sleep(Duration::from_millis(50)).await,
                Err(_) => return Err(GrabError::CannotWrite),
            }
        }
    }
    Ok(())
}

/// `"C:"`, from the folder's path.
fn drive(folder: &Path) -> String {
    folder
        .components()
        .next()
        .map(|first| first.as_os_str().to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn now() -> u64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}
