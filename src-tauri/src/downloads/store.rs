//! The download list on disk, in SQLite. Only the manager writes to it.

use std::path::{Component, Path};

use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row as SqlRow, params};

use super::model::{Chosen, DownloadState, PauseReason};
use super::{Choice, GrabError, link::Facts};

/// The number of the newest migration, kept in `user_version`.
const VERSION: i64 = 2;

/// The first migration.
pub(super) const TABLES: &str = "
CREATE TABLE downloads (
    id TEXT PRIMARY KEY NOT NULL,
    position INTEGER NOT NULL,
    link TEXT,
    host TEXT NOT NULL,
    folder TEXT NOT NULL,
    name TEXT NOT NULL,
    server_name TEXT NOT NULL,
    temporary TEXT NOT NULL,
    total_bytes INTEGER,
    received_bytes INTEGER NOT NULL,
    can_resume INTEGER NOT NULL CHECK (can_resume IN (0, 1)),
    etag TEXT,
    modified TEXT,
    status TEXT NOT NULL
        CHECK (status IN ('queued', 'running', 'paused', 'failed', 'finished')),
    error TEXT,
    start_over INTEGER NOT NULL CHECK (start_over IN (0, 1)),
    downloaded INTEGER NOT NULL CHECK (downloaded IN (0, 1)),
    finished_at INTEGER
);
CREATE TABLE settings (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);
PRAGMA user_version = 1;
";

/// The second migration: videos. `choice` is null for a file.
const VIDEOS: &str = "
ALTER TABLE downloads ADD COLUMN choice TEXT;
ALTER TABLE downloads ADD COLUMN height INTEGER;
PRAGMA user_version = 2;
";

/// One download as it is saved.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub id: String,
    pub position: i64,
    /// Empty once the download has finished.
    pub link: String,
    pub folder: String,
    pub name: String,
    pub temporary: String,
    /// `facts.name` is the column `server_name`.
    pub facts: Facts,
    pub received: u64,
    pub state: DownloadState,
    pub start_over: bool,
    pub downloaded: bool,
    pub video: Option<Chosen>,
}

pub struct Store {
    connection: Connection,
}

impl Store {
    /// Opens or creates the file. A file that cannot be read, or was written by
    /// a newer Grab, is an error and is left as it is.
    pub fn open(path: &Path) -> rusqlite::Result<Store> {
        let connection = Connection::open(path)?;
        // Overwrites deleted text, such as an erased link, inside the database
        // file. https://www.sqlite.org/pragma.html#pragma_secure_delete
        connection.pragma_update(None, "secure_delete", true)?;
        let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let missing = match version {
            0 => format!("{TABLES}{VIDEOS}"),
            1 => VIDEOS.to_string(),
            VERSION => String::new(),
            _ => return Err(rusqlite::Error::InvalidQuery),
        };
        // All or nothing, so that no file is left half changed.
        if !missing.is_empty() {
            connection.execute_batch(&format!("BEGIN;{missing}COMMIT;"))?;
        }
        Ok(Store { connection })
    }

    /// Every download, in list order.
    pub fn load(&self) -> rusqlite::Result<Vec<Record>> {
        let mut query = self.connection.prepare(
            "SELECT id, position, link, host, folder, name, server_name, temporary,
                    total_bytes, received_bytes, can_resume, etag, modified,
                    status, error, start_over, downloaded, finished_at, choice, height
             FROM downloads ORDER BY position",
        )?;
        query.query_map([], record)?.collect()
    }

    pub fn save(&self, record: &Record) -> rusqlite::Result<()> {
        let (status, error, finished_at) = match &record.state {
            DownloadState::Queued => ("queued", None, None),
            DownloadState::Running { .. } | DownloadState::Joining => ("running", None, None),
            DownloadState::Paused { .. } => ("paused", None, None),
            DownloadState::Failed { error } => ("failed", serde_json::to_string(error).ok(), None),
            DownloadState::Finished { finished_at } => ("finished", None, Some(*finished_at)),
        };
        let link = Some(&record.link).filter(|link| !link.is_empty());
        self.connection.execute(
            "INSERT OR REPLACE INTO downloads (id, position, link, host, folder, name,
                 server_name, temporary, total_bytes, received_bytes, can_resume, etag,
                 modified, status, error, start_over, downloaded, finished_at, choice, height)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                 ?15, ?16, ?17, ?18, ?19, ?20)",
            params![
                record.id,
                record.position,
                link,
                record.facts.host,
                record.folder,
                record.name,
                record.facts.name,
                record.temporary,
                record.facts.total.map(signed),
                signed(record.received),
                record.facts.can_resume,
                record.facts.etag,
                record.facts.modified,
                status,
                error,
                record.start_over,
                record.downloaded,
                finished_at.map(signed),
                record.video.and_then(|video| choice_text(video.choice)),
                record.video.and_then(|video| video.height),
            ],
        )?;
        Ok(())
    }

    pub fn delete(&self, id: &str) -> rusqlite::Result<()> {
        self.connection
            .execute("DELETE FROM downloads WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn save_folder(&self) -> rusqlite::Result<Option<String>> {
        self.connection
            .query_row(
                "SELECT value FROM settings WHERE key = 'save_folder'",
                [],
                |row| row.get(0),
            )
            .optional()
    }

    /// A rename under way: the download and the name it is being given. Kept
    /// until the list holds the new name, so that a crash in between can be
    /// put right.
    pub fn set_renaming(&self, renaming: Option<(&str, &str)>) -> rusqlite::Result<()> {
        match renaming {
            Some((id, name)) => self.connection.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES ('renaming', ?1)",
                [format!("{id}\n{name}")],
            )?,
            None => self
                .connection
                .execute("DELETE FROM settings WHERE key = 'renaming'", [])?,
        };
        Ok(())
    }

    pub fn renaming(&self) -> rusqlite::Result<Option<(String, String)>> {
        let value: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM settings WHERE key = 'renaming'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value.and_then(|value| {
            let (id, name) = value.split_once('\n')?;
            is_file_name(name).then(|| (id.to_string(), name.to_string()))
        }))
    }

    pub fn set_save_folder(&self, folder: &str) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('save_folder', ?1)",
            [folder],
        )?;
        Ok(())
    }
}

/// SQLite's integers are signed. No file is near the limit.
fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn invalid(column: usize) -> rusqlite::Error {
    rusqlite::Error::InvalidColumnType(column, "value".to_string(), Type::Text)
}

/// The word the screens use, which serde already knows.
fn choice_text(choice: Choice) -> Option<String> {
    let value = serde_json::to_value(choice).ok()?;
    value.as_str().map(str::to_string)
}

/// The form Grab gives its partial files and folders, `.grab-<hex>.part`.
/// Whatever has this name is deleted, so nothing else is accepted: a damaged
/// database must not point at a folder of the user's.
fn is_part_name(name: &str) -> bool {
    name.strip_prefix(".grab-")
        .and_then(|rest| rest.strip_suffix(".part"))
        .is_some_and(|hex| !hex.is_empty() && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// A name that stays inside its folder.
fn is_file_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(part)) if part == name) && parts.next().is_none()
}

fn record(row: &SqlRow) -> rusqlite::Result<Record> {
    let name: String = row.get(5)?;
    let temporary: String = row.get(7)?;
    // Recovery deletes files by these names, so they are checked like any other
    // input from outside.
    if !is_file_name(&name) {
        return Err(invalid(5));
    }
    if !is_part_name(&temporary) {
        return Err(invalid(7));
    }
    let state = match row.get::<_, String>(13)?.as_str() {
        "queued" => DownloadState::Queued,
        "running" => DownloadState::Running {
            bytes_per_second: 0,
        },
        "paused" => DownloadState::Paused {
            reason: PauseReason::User,
        },
        "failed" => {
            let error: Option<String> = row.get(14)?;
            DownloadState::Failed {
                // A kind this version does not know is still a failure.
                error: error
                    .and_then(|json| serde_json::from_str(&json).ok())
                    .unwrap_or(GrabError::Unknown),
            }
        }
        "finished" => DownloadState::Finished {
            finished_at: unsigned(row.get::<_, Option<i64>>(17)?.unwrap_or(0)),
        },
        _ => return Err(invalid(13)),
    };
    let video = match row.get::<_, Option<String>>(18)? {
        Some(text) => Some(Chosen {
            choice: serde_json::from_value(text.into()).map_err(|_| invalid(18))?,
            height: row.get(19)?,
        }),
        None => None,
    };
    Ok(Record {
        id: row.get(0)?,
        position: row.get(1)?,
        link: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
        folder: row.get(4)?,
        name,
        temporary,
        facts: Facts {
            name: row.get(6)?,
            host: row.get(3)?,
            total: row.get::<_, Option<i64>>(8)?.map(unsigned),
            can_resume: row.get(10)?,
            etag: row.get(11)?,
            modified: row.get(12)?,
        },
        received: unsigned(row.get(9)?),
        state,
        start_over: row.get(15)?,
        downloaded: row.get(16)?,
        video,
    })
}
