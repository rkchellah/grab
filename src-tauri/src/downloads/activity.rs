//! What is worth showing of the downloads while nobody looks at Grab's window.
//! This only says what happened; `app/` shows it.

use std::collections::HashSet;

use super::model::DownloadState;

/// How far the running downloads are, taken together.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Overall {
    #[default]
    Idle,
    /// Something is running whose size is not known, so there is no figure.
    Unknown,
    Percent(u8),
}

#[derive(Debug, Clone, PartialEq)]
pub enum News {
    Overall(Overall),
    /// A download has just finished, or failed.
    Ended {
        name: String,
        failed: bool,
    },
}

pub type Hear = Box<dyn Fn(News) + Send>;

/// One download, as far as this needs to know it.
pub struct Seen<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub state: &'a DownloadState,
    pub received: u64,
    pub total: Option<u64>,
}

/// Remembers what was last said, so that only what changes is said again.
#[derive(Default)]
pub struct Activity {
    overall: Overall,
    ended: HashSet<String>,
}

impl Activity {
    /// Downloads that had ended before anyone was listening are not news.
    pub fn new<'a>(jobs: impl Iterator<Item = Seen<'a>>) -> Activity {
        Activity {
            overall: Overall::Idle,
            ended: jobs
                .filter(|job| has_ended(job.state))
                .map(|job| job.id.to_string())
                .collect(),
        }
    }

    pub fn look<'a>(&mut self, jobs: impl Iterator<Item = Seen<'a>>) -> Vec<News> {
        let mut ended = HashSet::new();
        let (mut received, mut total, mut running, mut unknown) = (0u64, 0u64, false, false);
        let mut news = Vec::new();
        for job in jobs {
            if has_ended(job.state) {
                // One that starts again is forgotten here, and is news again
                // the next time it ends.
                if !self.ended.contains(job.id) {
                    news.push(News::Ended {
                        name: job.name.to_string(),
                        failed: matches!(job.state, DownloadState::Failed { .. }),
                    });
                }
                ended.insert(job.id.to_string());
            } else if matches!(
                job.state,
                DownloadState::Running { .. } | DownloadState::Joining
            ) {
                running = true;
                match job.total {
                    // A video's total is the site's estimate, and can be short.
                    Some(size) if size > 0 => {
                        received = received.saturating_add(job.received.min(size));
                        total = total.saturating_add(size);
                    }
                    _ => unknown = true,
                }
            }
        }
        self.ended = ended;

        let overall = match (running, unknown) {
            (false, _) => Overall::Idle,
            (true, true) => Overall::Unknown,
            // Never over 100, since each part was capped at its size.
            (true, false) => {
                Overall::Percent((u128::from(received) * 100 / u128::from(total)) as u8)
            }
        };
        if overall != self.overall {
            self.overall = overall;
            news.push(News::Overall(overall));
        }
        news
    }
}

fn has_ended(state: &DownloadState) -> bool {
    matches!(
        state,
        DownloadState::Finished { .. } | DownloadState::Failed { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::{Activity, News, Overall, Seen};
    use crate::downloads::GrabError;
    use crate::downloads::model::{DownloadState, PauseReason};

    const RUNNING: DownloadState = DownloadState::Running {
        bytes_per_second: 0,
    };
    const FINISHED: DownloadState = DownloadState::Finished { finished_at: 1 };
    const FAILED: DownloadState = DownloadState::Failed {
        error: GrabError::Network,
    };
    const PAUSED: DownloadState = DownloadState::Paused {
        reason: PauseReason::User,
    };

    type Job = (&'static str, DownloadState, u64, Option<u64>);

    fn seen(jobs: &[Job]) -> impl Iterator<Item = Seen<'_>> {
        jobs.iter().map(|(id, state, received, total)| Seen {
            id,
            name: id,
            state,
            received: *received,
            total: *total,
        })
    }

    #[test]
    fn one_figure_for_all_that_run_and_none_made_up() {
        let mut activity = Activity::default();
        let mut look = |jobs: &[Job]| activity.look(seen(jobs));
        let percent = |p| vec![News::Overall(Overall::Percent(p))];

        let two = [
            ("a", RUNNING, 10, Some(100)),
            ("b", RUNNING, 200, Some(300)),
            ("c", PAUSED, 90, Some(100)),
            ("d", DownloadState::Queued, 0, Some(100)),
        ];
        assert_eq!(look(&two), percent(52));
        // The same again says nothing.
        assert_eq!(look(&two), []);
        // More than the estimate is not more than all of it.
        assert_eq!(look(&[("a", RUNNING, 900, Some(100))]), percent(100));
        let unknown = [News::Overall(Overall::Unknown)];
        assert_eq!(
            look(&[
                ("a", RUNNING, 10, Some(100)),
                ("b", RUNNING, 5, None::<u64>)
            ]),
            unknown
        );
        assert_eq!(
            look(&[("a", PAUSED, 10, Some(100))]),
            [News::Overall(Overall::Idle)]
        );
    }

    fn ended(name: &str, failed: bool) -> News {
        News::Ended {
            name: name.into(),
            failed,
        }
    }

    #[test]
    fn only_a_new_end_is_news() {
        let mut activity = Activity::new(seen(&[("old", FINISHED, 1, Some(1))]));
        let mut look = |jobs: &[Job]| activity.look(seen(jobs));
        let old = ("old", FINISHED, 1, Some(1));

        assert_eq!(look(&[old.clone(), ("a", PAUSED, 0, None)]), []);
        assert_eq!(
            look(&[old.clone(), ("a", FAILED, 0, None)]),
            [ended("a", true)]
        );
        assert_eq!(look(&[old.clone(), ("a", FAILED, 0, None)]), []);
        // Tried again, it is news again.
        assert_eq!(
            look(&[old.clone(), ("a", DownloadState::Queued, 0, None)]),
            []
        );
        assert_eq!(
            look(&[old.clone(), ("a", FINISHED, 0, None)]),
            [ended("a", false)]
        );
        // Removed by hand.
        assert_eq!(look(&[old]), []);
    }
}
