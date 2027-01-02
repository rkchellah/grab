//! What the list needs from whatever fetches videos. `media` provides it:
//! `downloads` may not import `media` (docs/VERTICAL.md).

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use super::{GrabError, SignIn};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Choice {
    Best,
    Small,
    Sound,
}

impl Choice {
    /// The finished file, inside the download's own folder while it is fetched.
    pub fn file_name(self) -> &'static str {
        match self {
            Choice::Best | Choice::Small => "video.mp4",
            Choice::Sound => "sound.m4a",
        }
    }

    pub fn ending(self) -> &'static str {
        match self {
            Choice::Best | Choice::Small => "mp4",
            Choice::Sound => "m4a",
        }
    }
}

/// One thing that can be fetched from a video page.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub choice: Choice,
    /// The shorter side of the picture.
    pub height: Option<u32>,
    /// Picture and sound together.
    pub total_bytes: Option<u64>,
}

/// A video page that has been looked up.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    /// As the website gave it. Untrusted.
    pub title: String,
    pub seconds: Option<u64>,
    pub in_playlist: bool,
    /// Best first, never empty.
    pub choices: Vec<Offer>,
}

/// What a running video download has done so far.
#[derive(Debug, Default)]
pub struct Progress {
    pub received: u64,
    pub total: Option<u64>,
    pub speed: u64,
    /// Both parts have arrived and are being put together.
    pub joining: bool,
    /// What had arrived could not be carried on from, and was deleted.
    pub started_over: bool,
    /// Set once, when the helper has stopped.
    pub ended: Option<Result<(), GrabError>>,
}

#[derive(Debug, Clone, Default)]
pub struct Shared(Arc<Mutex<Progress>>);

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, Progress> {
        // A panic elsewhere leaves plain numbers, which are still usable.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Request {
    pub link: String,
    pub choice: Choice,
    /// The download's own folder, which exists.
    pub folder: PathBuf,
    pub sign_in: Option<SignIn>,
}

pub type Boxed<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Dropping a future from either method stops every program it started.
pub trait VideoHelper: Send + Sync {
    /// A lookup made a few minutes ago, so that the site is not asked again.
    /// With a sign-in and without are two different lookups.
    fn remembered(&self, link: &str, sign_in: Option<&SignIn>) -> Option<Found>;

    fn look_up(
        self: Arc<Self>,
        link: String,
        sign_in: Option<SignIn>,
    ) -> Boxed<Result<Found, GrabError>>;

    /// Writes `request.choice.file_name()` into `request.folder`, carrying on
    /// from what is already there.
    fn download(
        self: Arc<Self>,
        request: Request,
        progress: Shared,
    ) -> Boxed<Result<(), GrabError>>;
}
