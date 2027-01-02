//! The one owner of download state. Everything else sends it messages, and
//! anything slow on the network happens outside it.

use std::collections::VecDeque;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::Client;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{sleep, timeout};

use super::activity::{Activity, Hear, Seen};
use super::aria2::{Aria2, Status};
use super::link::{self, Facts};
use super::model::{
    AtRisk, Chosen, Cleared, Download, DownloadState, LinkCheck, PauseReason, Progress, Update,
};
use super::store::{Record, Store};
use super::{
    Choice, Found, GrabError, Request, Shared, SignIn, VideoHelper, control, finish, name, pieces,
};
use crate::shared::random_hex;

/// How often aria2 is asked for progress.
const TICK: Duration = Duration::from_millis(500);
/// Checks kept for `add_download`. Only the newest ones matter.
const CHECKS: usize = 32;
/// Downloads that may run at once. The rest wait.
const SLOTS: usize = 3;
/// How long a cleared queue can be brought back.
const UNDO: Duration = Duration::from_secs(8);
/// How often the bytes received so far are saved, for a restart after a crash.
const SAVE: Duration = Duration::from_secs(5);

pub type Sink = Box<dyn Fn(Update) + Send>;
type Reply<T> = oneshot::Sender<Result<T, GrabError>>;

pub enum Message {
    Watch(Sink, Reply<()>),
    Report(Hear, Reply<()>),
    Folder(Reply<PathBuf>),
    SetFolder(PathBuf, Reply<()>),
    Checked(
        String,
        Box<Facts>,
        Option<Found>,
        Option<SignIn>,
        Reply<LinkCheck>,
    ),
    /// Replies with the sign-in the new download took with it.
    Add(String, Option<Choice>, Reply<Option<SignIn>>),
    Pause(String, Reply<()>),
    Resume(String, Reply<()>),
    ResumeChecked(String, Result<Box<Facts>, GrabError>),
    Refused(String, GrabError),
    Remove(String, Reply<()>),
    ClearQueue(Reply<Cleared>),
    UndoClear(Reply<()>),
    ClearFinished(Reply<()>),
    Copied(String, Reply<()>),
    FromChrome(String, bool, Reply<()>),
    Catch(String, Box<Facts>, Reply<()>),
    FileToShow(String, Reply<PathBuf>),
    FileToOpen(String, Reply<PathBuf>),
    Rename(String, String, Reply<()>),
    CloseBlocked(Reply<bool>),
    Shutdown(Reply<()>),
    #[cfg(test)]
    ProcessId(Reply<Option<u32>>),
    /// Stops the manager as a crash would, with nothing tidied or saved.
    #[cfg(test)]
    Crash(Reply<()>),
}

struct Check {
    id: String,
    link: String,
    facts: Facts,
    folder: PathBuf,
    video: Option<Found>,
    sign_in: Option<SignIn>,
}

/// A video being fetched. Dropping it stops the helper's programs.
struct Task {
    handle: tauri::async_runtime::JoinHandle<()>,
    progress: Shared,
}

impl Task {
    /// Returns once the programs are gone and no longer writing.
    async fn stop(mut self) {
        self.handle.abort();
        let _ = (&mut self.handle).await;
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

struct Job {
    id: String,
    /// Place in the list.
    position: i64,
    /// Empty once finished: a link can hold a password.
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
    /// The server is being asked about it. It takes a slot.
    checking: bool,
    /// Ask the server again before starting, because time has passed.
    recheck: bool,
    /// Removed by "Clear queue" and waiting for Undo to run out.
    cleared: bool,
    /// Set for a video. `temporary` is then a folder.
    video: Option<Chosen>,
    /// For a video, in memory only: after a restart there is none.
    sign_in: Option<SignIn>,
    task: Option<Task>,
    /// What the database holds.
    saved: Option<Record>,
}

impl Job {
    fn record(&self) -> Record {
        Record {
            id: self.id.clone(),
            position: self.position,
            link: self.link.clone(),
            folder: self.folder.to_string_lossy().into_owned(),
            name: self.name.clone(),
            temporary: self.temporary.clone(),
            facts: self.facts.clone(),
            received: self.received,
            // The speed is not saved. Left in, it would make every tick look
            // like a change worth writing (BUG-0003).
            state: match self.state {
                DownloadState::Running { .. } | DownloadState::Joining => DownloadState::Running {
                    bytes_per_second: 0,
                },
                ref state => state.clone(),
            },
            start_over: self.start_over,
            downloaded: self.downloaded,
            video: self.video,
        }
    }

    /// A download from the last run. Nothing of it is running any more.
    fn restore(record: Record) -> Job {
        let mut restored = Job {
            saved: Some(record.clone()),
            id: record.id,
            position: record.position,
            link: record.link,
            folder: PathBuf::from(record.folder),
            name: record.name,
            temporary: record.temporary,
            facts: record.facts,
            received: record.received,
            pieces: None,
            state: record.state,
            engine_id: None,
            start_over: record.start_over,
            downloaded: record.downloaded,
            checking: false,
            recheck: true,
            cleared: false,
            video: record.video,
            sign_in: None,
            task: None,
        };
        match restored.state {
            DownloadState::Finished { .. } => {
                restored.pieces = Some(pieces::all(true));
                // Left only if Grab died while naming the file. The part is
                // then a second name for the finished file.
                if restored.video.is_some() {
                    let _ = fs::remove_dir_all(restored.part());
                } else {
                    let _ = fs::remove_file(restored.part());
                    restored.remove_control_files();
                }
                return restored;
            }
            DownloadState::Failed { .. } => {}
            _ => {
                restored.state = DownloadState::Paused {
                    reason: PauseReason::AppClosed,
                };
            }
        }
        if !restored.facts.can_resume && !restored.downloaded {
            let _ = fs::remove_file(restored.part());
            restored.remove_control_files();
            restored.received = 0;
        } else if !restored.has_part() {
            restored.received = 0;
        } else if restored.downloaded {
            restored.pieces = Some(pieces::all(true));
        } else if restored.video.is_some() {
            restored.pieces = restored.filled();
        } else {
            let total = restored.facts.total;
            restored.pieces =
                total.and_then(|total| control::parts(&restored.control_file(), total));
        }
        restored
    }

    fn part(&self) -> PathBuf {
        self.folder.join(&self.temporary)
    }

    fn has_part(&self) -> bool {
        match self.video {
            Some(_) => self.part().is_dir(),
            None => self.part().is_file(),
        }
    }

    /// The file that gets the name: the part, or the video inside its folder.
    fn content(&self) -> PathBuf {
        match self.video {
            Some(video) => self.part().join(video.choice.file_name()),
            None => self.part(),
        }
    }

    fn filled(&self) -> Option<Vec<bool>> {
        self.facts
            .total
            .map(|total| pieces::filled(self.received, total))
    }

    fn control_file(&self) -> PathBuf {
        self.folder.join(format!("{}.aria2", self.temporary))
    }

    /// Where aria2 writes the control file before it replaces the old one. An
    /// interrupted save leaves it behind (BUG-0002).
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
            video: self.video,
            can_open: !self.is_unfinished() && name::can_open(&self.name),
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
    helper: Arc<dyn VideoHelper>,
    sink: Option<Sink>,
    /// Who is told what is worth showing outside the window.
    report: Option<(Hear, Activity)>,
    /// The last copied link given to the screens. Held in memory only.
    last_copied: Option<String>,
    /// A link from Chrome that no screen has been told of yet.
    from_chrome: Option<(String, bool)>,
    jobs: Vec<Job>,
    checks: VecDeque<Check>,
    store: Store,
    /// When the cleared queue is gone for good.
    undo_until: Option<Instant>,
}

impl Manager {
    pub fn new(
        inbox: mpsc::Receiver<Message>,
        outbox: mpsc::WeakSender<Message>,
        client: Client,
        program: PathBuf,
        folder: PathBuf,
        store: Store,
        helper: Arc<dyn VideoHelper>,
    ) -> rusqlite::Result<Manager> {
        let folder = store.save_folder()?.map_or(folder, PathBuf::from);
        let jobs = store.load()?.into_iter().map(Job::restore).collect();
        let mut manager = Manager {
            inbox,
            outbox,
            client,
            program,
            folder,
            engine: None,
            helper,
            sink: None,
            report: None,
            last_copied: None,
            from_chrome: None,
            jobs,
            checks: VecDeque::new(),
            store,
            undo_until: None,
        };
        manager.persist(true);
        manager.finish_renaming()?;
        Ok(manager)
    }

    /// Saves every download that has changed. While one is running, its bytes
    /// are only saved when `bytes_too` is set.
    fn persist(&mut self, bytes_too: bool) {
        for job in &mut self.jobs {
            let mut record = job.record();
            let moving = matches!(
                job.state,
                DownloadState::Running { .. } | DownloadState::Joining
            );
            if let (false, true, Some(saved)) = (bytes_too, moving, &job.saved) {
                record.received = saved.received;
                // A video's size is an estimate that changes on each tick,
                // which would write the row every time (BUG-0009).
                record.facts.total = saved.facts.total;
            }
            if job.saved.as_ref() == Some(&record) {
                continue;
            }
            match self.store.save(&record) {
                Ok(()) => job.saved = Some(record),
                // Nothing here holds the link.
                Err(error) => eprintln!("could not save the download list: {error}"),
            }
        }
    }

    /// Takes a download off the list and out of the database. Its files must
    /// be gone already, or a crash would leave files nobody knows about.
    fn drop_job(&mut self, index: usize) {
        let job = self.jobs.remove(index);
        if let Err(error) = self.store.delete(&job.id) {
            eprintln!("could not remove a download from the list: {error}");
        }
    }

    pub async fn run(mut self) {
        let mut next_tick = Instant::now() + TICK;
        let mut next_save = Instant::now() + SAVE;
        loop {
            let wait = next_tick.saturating_duration_since(Instant::now());
            match timeout(wait, self.inbox.recv()).await {
                Ok(Some(Message::Shutdown(reply))) => {
                    self.shutdown().await;
                    let _ = reply.send(Ok(()));
                    return;
                }
                #[cfg(test)]
                Ok(Some(Message::Crash(reply))) => {
                    drop(self);
                    let _ = reply.send(Ok(()));
                    return;
                }
                Ok(Some(message)) => self.handle(message).await,
                Ok(None) => return,
                Err(_) => {}
            }
            if Instant::now() >= next_tick {
                self.poll().await;
                if self.undo_until.is_some_and(|until| Instant::now() >= until) {
                    self.finish_clearing().await;
                }
                next_tick = Instant::now() + TICK;
            }
            self.start_waiting().await;
            let bytes_too = Instant::now() >= next_save;
            if bytes_too {
                next_save = Instant::now() + SAVE;
            }
            self.persist(bytes_too);
            self.tell();
        }
    }

    /// Says what has changed since the last turn of the loop.
    fn tell(&mut self) {
        if let Some((hear, activity)) = &mut self.report {
            activity.look(seen(&self.jobs)).into_iter().for_each(hear);
        }
    }

    async fn handle(&mut self, message: Message) {
        match message {
            Message::Report(hear, reply) => {
                let activity = Activity::new(seen(&self.jobs));
                self.report = Some((hear, activity));
                let _ = reply.send(Ok(()));
            }
            Message::Watch(sink, reply) => {
                self.sink = Some(sink);
                self.send_list();
                if let Some((link, signed_in)) = self.from_chrome.take() {
                    self.emit(Update::FromChrome { link, signed_in });
                }
                let _ = reply.send(Ok(()));
            }
            Message::Folder(reply) => {
                let _ = reply.send(Ok(self.folder.clone()));
            }
            Message::SetFolder(folder, reply) => {
                let saved = folder
                    .to_str()
                    .is_some_and(|text| self.store.set_save_folder(text).is_ok());
                let _ = reply.send(if saved {
                    self.folder = folder;
                    Ok(())
                } else {
                    Err(GrabError::CannotWrite)
                });
            }
            Message::Checked(link, facts, video, sign_in, reply) => {
                let _ = reply.send(self.store_check(link, *facts, video, sign_in));
            }
            Message::Add(check, choice, reply) => {
                let _ = reply.send(self.add(&check, choice).await);
            }
            Message::Pause(id, reply) => {
                let _ = reply.send(self.pause(&id).await);
            }
            Message::Resume(id, reply) => {
                let _ = reply.send(self.resume(&id));
            }
            Message::ResumeChecked(id, facts) => self.resume_checked(&id, facts).await,
            Message::Refused(id, error) => {
                if let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) {
                    job.checking = false;
                    job.state = DownloadState::Failed { error };
                    self.send_list();
                }
            }
            Message::Remove(id, reply) => {
                let _ = reply.send(self.remove(&id).await);
            }
            Message::ClearQueue(reply) => {
                let _ = reply.send(Ok(self.clear_queue().await));
            }
            Message::UndoClear(reply) => {
                let _ = reply.send(self.undo_clear());
            }
            Message::ClearFinished(reply) => {
                self.clear_finished();
                let _ = reply.send(Ok(()));
            }
            Message::FileToShow(id, reply) => {
                let _ = reply.send(self.file_to_show(&id));
            }
            Message::Copied(text, reply) => {
                self.copied(&text);
                let _ = reply.send(Ok(()));
            }
            Message::FromChrome(link, signed_in, reply) => {
                // Kept while Grab is still starting and no screen listens.
                match self.sink {
                    Some(_) => self.emit(Update::FromChrome { link, signed_in }),
                    None => self.from_chrome = Some((link, signed_in)),
                }
                let _ = reply.send(Ok(()));
            }
            Message::Catch(link, facts, reply) => {
                let _ = reply.send(self.catch(link, *facts).await);
            }
            Message::FileToOpen(id, reply) => {
                let _ = reply.send(self.file_to_open(&id));
            }
            Message::Rename(id, name, reply) => {
                let _ = reply.send(self.rename(&id, &name));
            }
            Message::CloseBlocked(reply) => {
                let _ = reply.send(Ok(self.close_blocked()));
            }
            // Handled by `run`, which has to stop.
            Message::Shutdown(_) => {}
            #[cfg(test)]
            Message::Crash(_) => {}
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
        let listed = self.jobs.iter().filter(|job| !job.cleared);
        let downloads = listed.map(Job::snapshot).collect();
        self.emit(Update::List { downloads });
    }

    fn index(&self, id: &str) -> Result<usize, GrabError> {
        self.jobs
            .iter()
            .position(|job| job.id == id && !job.cleared)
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

    fn store_check(
        &mut self,
        link: String,
        facts: Facts,
        video: Option<Found>,
        sign_in: Option<SignIn>,
    ) -> Result<LinkCheck, GrabError> {
        let folder = self.folder.clone();
        let name = self.free_name(&folder, &facts.name)?;
        let check = LinkCheck {
            check_id: new_name(16)?,
            taken_name: (name != facts.name).then(|| facts.name.clone()),
            name,
            host: facts.host.clone(),
            total_bytes: facts.total,
            can_resume: facts.can_resume,
            video: video.clone(),
        };
        if self.checks.len() == CHECKS {
            self.checks.pop_front();
        }
        self.checks.push_back(Check {
            id: check.check_id.clone(),
            link,
            facts,
            folder,
            video,
            sign_in,
        });
        Ok(check)
    }

    /// Adds a file Chrome was about to download, to start at once.
    async fn catch(&mut self, link: String, facts: Facts) -> Result<(), GrabError> {
        let check = self.store_check(link, facts, None, None)?;
        self.add(&check.check_id, None).await.map(drop)
    }

    async fn add(
        &mut self,
        check_id: &str,
        choice: Option<Choice>,
    ) -> Result<Option<SignIn>, GrabError> {
        let check = self
            .checks
            .iter()
            .find(|check| check.id == check_id)
            .ok_or(GrabError::OutOfDate)?;
        let sign_in = check.sign_in.clone();
        let (link, mut facts, folder) = (
            check.link.clone(),
            check.facts.clone(),
            check.folder.clone(),
        );
        // A video needs one of the choices it offered, and a file takes none.
        let video = match (&check.video, choice) {
            (None, None) => None,
            (Some(found), Some(choice)) => {
                let offer = found.choices.iter().find(|offer| offer.choice == choice);
                let offer = offer.ok_or(GrabError::OutOfDate)?;
                facts.name = name::from_title(&found.title, choice.ending());
                facts.total = offer.total_bytes;
                Some(Chosen {
                    choice,
                    height: offer.height,
                })
            }
            _ => return Err(GrabError::OutOfDate),
        };
        if !folder.is_dir() {
            return Err(GrabError::CannotWrite);
        }

        let last = self.jobs.iter().map(|job| job.position).max();
        let taken = sign_in.clone();
        let job = Job {
            id: new_name(16)?,
            position: last.unwrap_or(0) + 1,
            name: self.free_name(&folder, &facts.name)?,
            temporary: format!(".grab-{}.part", new_name(8)?),
            pieces: facts.total.map(|_| pieces::all(false)),
            link,
            facts,
            folder,
            received: 0,
            state: DownloadState::Queued,
            engine_id: None,
            start_over: false,
            downloaded: false,
            checking: false,
            recheck: false,
            cleared: false,
            video,
            sign_in,
            task: None,
            saved: None,
        };
        // Saved before aria2 makes a file, so that a crash cannot leave one
        // that Grab does not know.
        self.store
            .save(&job.record())
            .map_err(|_| GrabError::CannotWrite)?;
        let index = self.jobs.len();
        self.jobs.push(job);
        if self.active() < SLOTS
            && let Err(error) = self.start(index).await
        {
            self.drop_job(index);
            // Starting again may have failed the downloads aria2 had.
            self.send_list();
            return Err(error);
        }
        self.checks.retain(|check| check.id != check_id);
        self.send_list();
        Ok(taken)
    }

    /// Hands a job to aria2 and marks it as running.
    async fn start(&mut self, index: usize) -> Result<(), GrabError> {
        if let Some(video) = self.jobs[index].video {
            return self.start_video(index, video.choice);
        }
        let engine_id = self.begin_at(index).await?;
        let job = &mut self.jobs[index];
        job.engine_id = Some(engine_id);
        job.state = DownloadState::Running {
            bytes_per_second: 0,
        };
        Ok(())
    }

    /// Starts the helper in the download's own folder, which it may already
    /// have filled in part.
    fn start_video(&mut self, index: usize, choice: Choice) -> Result<(), GrabError> {
        let job = &mut self.jobs[index];
        let folder = job.part();
        // Never makes the save folder, which may be on an unplugged drive.
        if !folder.is_dir() && fs::create_dir(&folder).is_err() {
            return Err(GrabError::CannotWrite);
        }
        let progress = Shared::default();
        let request = Request {
            link: job.link.clone(),
            choice,
            folder,
            sign_in: job.sign_in.clone(),
        };
        let work = self.helper.clone().download(request, progress.clone());
        let ended = progress.clone();
        let handle = tauri::async_runtime::spawn(async move {
            let result = work.await;
            ended.lock().ended = Some(result);
        });
        job.task = Some(Task { handle, progress });
        job.state = DownloadState::Running {
            bytes_per_second: 0,
        };
        Ok(())
    }

    async fn stop_video(&mut self, index: usize) {
        if let Some(task) = self.jobs[index].task.take() {
            task.stop().await;
        }
    }

    /// Downloads that have a slot.
    fn active(&self) -> usize {
        self.jobs
            .iter()
            .filter(|job| {
                let busy = matches!(
                    job.state,
                    DownloadState::Running { .. } | DownloadState::Joining
                );
                !job.cleared && (job.checking || busy)
            })
            .count()
    }

    /// Fills free slots with waiting downloads, in list order.
    async fn start_waiting(&mut self) {
        let mut changed = false;
        while self.active() < SLOTS {
            let next = self.jobs.iter().position(|job| {
                !job.cleared && !job.checking && job.state == DownloadState::Queued
            });
            let Some(index) = next else { break };
            changed = true;
            let job = &mut self.jobs[index];
            // A video is looked up again by its helper.
            if job.recheck && job.video.is_none() {
                job.checking = true;
                let (id, link) = (job.id.clone(), job.link.clone());
                self.ask_server(link, move |facts| {
                    Message::ResumeChecked(id, facts.map(Box::new))
                });
            } else if let Err(error) = self.start(index).await {
                self.jobs[index].state = DownloadState::Failed { error };
            }
        }
        if changed {
            self.send_list();
        }
    }

    async fn clear_queue(&mut self) -> Cleared {
        self.finish_clearing().await;
        let mut removed = 0;
        for job in &mut self.jobs {
            if job.state == DownloadState::Queued {
                job.cleared = true;
                removed += 1;
            }
        }
        if removed > 0 {
            self.undo_until = Some(Instant::now() + UNDO);
            self.send_list();
        }
        Cleared {
            removed,
            undo_ms: UNDO.as_millis() as u64,
        }
    }

    fn undo_clear(&mut self) -> Result<(), GrabError> {
        let in_time = self.undo_until.is_some_and(|until| Instant::now() < until);
        if !in_time {
            return Err(GrabError::OutOfDate);
        }
        self.undo_until = None;
        for job in &mut self.jobs {
            job.cleared = false;
        }
        self.send_list();
        Ok(())
    }

    /// Deletes what "Clear queue" removed. There is no way back after this.
    async fn finish_clearing(&mut self) {
        self.undo_until = None;
        while let Some(index) = self.jobs.iter().position(|job| job.cleared) {
            if let (Some(engine), Some(engine_id)) =
                (&self.engine, self.jobs[index].engine_id.take())
            {
                engine.forget(&engine_id).await;
            }
            if let Err(error) = discard(&self.jobs[index]).await {
                // Back on the list, where the user can see it and try again.
                let job = &mut self.jobs[index];
                job.cleared = false;
                job.checking = false;
                job.state = DownloadState::Failed { error };
                self.send_list();
                continue;
            }
            self.drop_job(index);
        }
    }

    fn clear_finished(&mut self) {
        while let Some(index) = self.jobs.iter().position(|job| !job.is_unfinished()) {
            self.drop_job(index);
        }
        self.send_list();
    }

    /// Hands a job to aria2, starting aria2 first if it is not running.
    async fn begin(&mut self, job: &Job) -> Result<String, GrabError> {
        // aria2 would make a missing folder, such as one on an unplugged drive.
        if !job.folder.is_dir() {
            return Err(GrabError::CannotWrite);
        }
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
        if job.video.is_some() {
            self.stop_video(index).await;
            self.jobs[index].state = DownloadState::Paused {
                reason: PauseReason::User,
            };
            self.send_list();
            return Ok(());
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

    /// Queues the job. The link is checked again when its turn comes.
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
        if job.downloaded && job.content().is_file() {
            self.name_file(index);
            self.send_list();
            return Ok(());
        }
        job.state = DownloadState::Queued;
        job.recheck = true;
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
        // Cleared downloads too: Undo may bring this one back.
        let Some(index) = self.jobs.iter().position(|job| job.id == id) else {
            return;
        };
        if self.jobs[index].state != DownloadState::Queued {
            return;
        }
        // Also for a cleared one, or Undo would bring back a download that
        // waits for ever (BUG-0005).
        self.jobs[index].checking = false;
        // A cleared download starts nothing. Nor does one that Undo brought
        // back after its slot had gone to another: it waits (BUG-0004). Either
        // way the server is asked again when its turn comes.
        if self.jobs[index].cleared || self.active() >= SLOTS {
            self.send_list();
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
        // Before anything is deleted: the drive may only be unplugged.
        if !job.folder.is_dir() {
            return Err(GrabError::CannotWrite);
        }
        // aria2 needs its control file to know which pieces it has. Without it,
        // it would take the part as complete from the start up to its length.
        let continuable = !job.start_over
            && job.facts.can_resume
            && job.part().is_file()
            && job.control_file().is_file();
        // A server that stopped taking ranges may be a sign-in page answering
        // for it. Keep the part until the user asks again (BUG-0001).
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
        job.recheck = false;
        // Saved before aria2 writes a byte of the file these facts describe.
        self.persist(true);
        let job = &mut self.jobs[index];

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
        self.stop_video(index).await;
        if let Err(error) = discard(&self.jobs[index]).await {
            self.jobs[index].state = DownloadState::Failed {
                error: error.clone(),
            };
            self.send_list();
            return Err(error);
        }
        self.drop_job(index);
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

    /// Passes a copied link to the screens, each link once. Anything else that
    /// was copied is dropped here, and nothing is logged or saved.
    fn copied(&mut self, text: &str) {
        let (Some(sink), Some(link)) = (&self.sink, link::copied(text)) else {
            return;
        };
        if self.last_copied.as_deref() != Some(link) {
            self.last_copied = Some(link.to_string());
            sink(Update::CopiedLink {
                link: link.to_string(),
            });
        }
    }

    fn file_to_open(&self, id: &str) -> Result<PathBuf, GrabError> {
        let file = self.file_to_show(id)?;
        // Asked of the name on disk, whatever the screens were told.
        if !name::can_open(&self.jobs[self.index(id)?].name) {
            return Err(GrabError::OutOfDate);
        }
        Ok(file)
    }

    /// Renames a finished file, keeping its ending. The database is told what
    /// is about to happen before the file moves (`finish_renaming`).
    fn rename(&mut self, id: &str, stem: &str) -> Result<(), GrabError> {
        self.file_to_show(id)?;
        let index = self.index(id)?;
        let old = self.jobs[index].name.clone();
        let new = name::renamed(&old, stem).ok_or(GrabError::NameNotAllowed)?;
        if new == old {
            return Ok(());
        }
        self.store
            .set_renaming(Some((id, &new)))
            .map_err(|_| GrabError::CannotWrite)?;
        let moved = finish::rename(&self.jobs[index].folder, &old, &new);
        if moved.is_ok() {
            self.jobs[index].name = new;
            self.persist(false);
        }
        // Left in place if the list could not be saved, for the next start.
        let job = &self.jobs[index];
        if job
            .saved
            .as_ref()
            .is_some_and(|saved| saved.name == job.name)
            && let Err(error) = self.store.set_renaming(None)
        {
            eprintln!("could not tidy up after a rename: {error}");
        }
        moved.map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists => GrabError::NameTaken,
            _ => GrabError::CannotWrite,
        })?;
        self.send_list();
        Ok(())
    }

    /// If Grab died between moving a file and saving its new name, takes the
    /// new name now.
    fn finish_renaming(&mut self) -> rusqlite::Result<()> {
        let Some((id, new)) = self.store.renaming()? else {
            return Ok(());
        };
        let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) else {
            return self.store.set_renaming(None);
        };
        // An unplugged drive answers nothing. Ask again next time.
        if !job.folder.is_dir() {
            return Ok(());
        }
        if !job.folder.join(&job.name).exists() && job.folder.join(&new).is_file() {
            job.name = new;
            self.persist(true);
        }
        self.store.set_renaming(None)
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
        self.finish_clearing().await;
        // Saved as running, so offered again as paused.
        for index in 0..self.jobs.len() {
            self.stop_video(index).await;
        }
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
            let paused = engine.pause(&engine_id).await;
            let statuses = engine.statuses(&[engine_id]).await;
            let Ok([Some(status)]) = statuses.as_deref() else {
                continue;
            };
            record(&mut self.jobs[index], status);
            if matches!(paused, Ok(false)) && status.status == "complete" {
                self.complete(index).await;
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
                job.received = 0;
            }
        }
        self.persist(true);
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

    /// One progress update for everything that is running.
    async fn poll(&mut self) {
        let mut items = Vec::new();
        self.poll_aria2(&mut items).await;
        self.poll_videos(&mut items);
        if !items.is_empty() {
            self.emit(Update::Progress { items });
        }
    }

    async fn poll_aria2(&mut self, items: &mut Vec<Progress>) {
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
    }

    fn poll_videos(&mut self, items: &mut Vec<Progress>) {
        let mut changed = false;
        for index in 0..self.jobs.len() {
            let job = &mut self.jobs[index];
            let Some(task) = &job.task else { continue };
            let (speed, joining, ended) = {
                let mut progress = task.progress.lock();
                if std::mem::take(&mut progress.started_over) {
                    job.received = 0;
                }
                job.received = job.received.max(progress.received);
                job.facts.total = progress.total.or(job.facts.total);
                (progress.speed, progress.joining, progress.ended.clone())
            };
            job.pieces = job.filled();
            match ended {
                Some(result) => {
                    job.task = None;
                    changed = true;
                    match result {
                        Ok(()) => self.name_file(index),
                        Err(error) => self.video_failed(index, error),
                    }
                }
                None if joining => {
                    changed |= job.state != DownloadState::Joining;
                    job.state = DownloadState::Joining;
                }
                None => {
                    job.state = DownloadState::Running {
                        bytes_per_second: speed,
                    };
                    items.push(Progress {
                        id: job.id.clone(),
                        received_bytes: job.received,
                        total_bytes: job.facts.total,
                        bytes_per_second: speed,
                        pieces: job.pieces.clone(),
                    });
                }
            }
        }
        if changed {
            self.send_list();
        }
    }

    fn video_failed(&mut self, index: usize, mut error: GrabError) {
        let job = &mut self.jobs[index];
        if let GrabError::DiskFull { drive: letter, .. } = &mut error {
            *letter = drive(&job.folder);
        }
        // The host only: links and titles are private.
        eprintln!("video download from {} failed: {error:?}", job.facts.host);
        job.state = DownloadState::Failed { error };
    }

    async fn complete(&mut self, index: usize) {
        if let (Some(engine), Some(engine_id)) = (&self.engine, self.jobs[index].engine_id.take()) {
            engine.forget(&engine_id).await;
        }
        self.name_file(index);
    }

    /// Gives a downloaded file its name.
    fn name_file(&mut self, index: usize) {
        // Saved first: a crash while naming must not download it all again.
        self.jobs[index].downloaded = true;
        self.persist(true);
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
                job.link.clear();
                // Nothing is asked for again, so the cookies are let go.
                job.sign_in = None;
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
                let job = &mut self.jobs[index];
                job.state = DownloadState::Queued;
                job.checking = true;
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

/// The downloads the list shows, as `Activity` wants them.
fn seen(jobs: &[Job]) -> impl Iterator<Item = Seen<'_>> {
    jobs.iter().filter(|job| !job.cleared).map(|job| Seen {
        id: &job.id,
        name: &job.name,
        state: &job.state,
        received: job.received,
        total: job.facts.total,
    })
}

fn publish(job: &Job) -> Result<(String, u64), GrabError> {
    let part = job.content();
    let length = fs::metadata(&part)
        .map_err(|_| GrabError::CannotWrite)?
        .len();
    // A video's total is the site's estimate of its parts, not of this file.
    if job.video.is_none() && job.facts.total.is_some_and(|total| total != length) {
        return Err(GrabError::Server);
    }
    let name = finish::publish(&part, &job.folder, &job.name, &job.facts.name)
        .map_err(|_| GrabError::CannotWrite)?;
    if job.video.is_some() {
        let _ = fs::remove_dir_all(job.part());
    } else {
        job.remove_control_files();
    }
    Ok((name, length))
}

/// Deletes the partial file and its control file, or a video's folder. Never
/// the finished file.
async fn discard(job: &Job) -> Result<(), GrabError> {
    if job.video.is_some() {
        // Only ever a `.grab-*.part` folder of Grab's own making.
        return delete(&job.part(), |folder| fs::remove_dir_all(folder)).await;
    }
    for path in [
        job.part(),
        job.control_file(),
        job.half_saved_control_file(),
    ] {
        delete(&path, |file| fs::remove_file(file)).await?;
    }
    Ok(())
}

async fn delete(path: &Path, remove: fn(&Path) -> io::Result<()>) -> Result<(), GrabError> {
    // Windows can hold a file for a moment after its program lets go.
    for attempt in 0.. {
        match remove(path) {
            Ok(()) => break,
            Err(error) if error.kind() == ErrorKind::NotFound => break,
            // A folder too long for Windows never had the file.
            Err(_) if !path.exists() => break,
            Err(_) if attempt < 20 => sleep(Duration::from_millis(50)).await,
            Err(_) => return Err(GrabError::CannotWrite),
        }
    }
    Ok(())
}

/// A random name for an id or a partial file.
fn new_name(bytes: usize) -> Result<String, GrabError> {
    random_hex(bytes).ok_or(GrabError::Unknown)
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
