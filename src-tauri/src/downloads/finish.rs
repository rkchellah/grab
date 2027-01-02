//! Gives a finished file its real name without ever replacing another file.

use std::fs;
use std::io::{self, ErrorKind};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

use super::name;

/// Windows' mark of a file from the internet: zone 3 of the URL security zones.
/// Stream name and format:
/// https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-fscc/6e3f7352-d11c-4d76-8c39-2516a9df36e8
/// The link is left out, because links can hold passwords.
const FROM_THE_INTERNET: &str = "[ZoneTransfer]\r\nZoneId=3\r\n";
const DELETE: u32 = 0x0001_0000;
/// Read, write and delete.
const SHARE_ALL: u32 = 0x7;

/// Moves `temporary` to the first free name in `folder` starting from `wanted`,
/// and returns the name used. The file is marked first, so that it never
/// appears under its name without the mark.
pub fn publish(temporary: &Path, folder: &Path, wanted: &str, base: &str) -> io::Result<String> {
    publish_with(temporary, folder, wanted, base, |from, to| {
        fs::hard_link(from, to)
    })
}

fn publish_with(
    temporary: &Path,
    folder: &Path,
    wanted: &str,
    base: &str,
    link: impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<String> {
    // A drive without streams, such as FAT, cannot hold the mark. Whatever the
    // reason, the file is worth more than the mark. No path in the log.
    if let Err(error) = mark(temporary) {
        eprintln!("could not mark a download as from the internet: {error}");
    }
    // `fs::rename` replaces an existing file, so it cannot be used alone.
    for candidate in std::iter::once(wanted.to_string()).chain(name::candidates(base)) {
        match claim(temporary, &folder.join(&candidate), &link) {
            Ok(Claimed::Linked) => {
                // The file now has both names. Losing the old one is tidying.
                let _ = fs::remove_file(temporary);
                return Ok(candidate);
            }
            Ok(Claimed::Moved) => return Ok(candidate),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::from(ErrorKind::AlreadyExists))
}

enum Claimed {
    /// The file has both names.
    Linked,
    /// The file has the new name only.
    Moved,
}

/// Gives the file `from` the name `to`, only if nothing else has it.
fn claim(
    from: &Path,
    to: &Path,
    link: impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<Claimed> {
    match link(from, to) {
        Ok(()) => Ok(Claimed::Linked),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Err(error),
        // FAT and exFAT drives have no hard links: take the name first, then
        // rename onto our own empty file.
        Err(_) => {
            fs::File::create_new(to)?;
            fs::rename(from, to)
                .map(|()| Claimed::Moved)
                .inspect_err(|_| {
                    let _ = fs::remove_file(to);
                })
        }
    }
}

/// Renames the file `old` in `folder` to `new`, never replacing another file,
/// also one that appears while this runs. The internet mark goes with it.
pub fn rename(folder: &Path, old: &str, new: &str) -> io::Result<()> {
    rename_with(folder, old, new, |from, to| fs::hard_link(from, to))
}

fn rename_with(
    folder: &Path,
    old: &str,
    new: &str,
    link: impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let (from, to) = (folder.join(old), folder.join(new));
    // Fails while a program holds the file without letting it be renamed. Found
    // out first, because a second name could then not be taken away again.
    // DELETE access: https://learn.microsoft.com/en-us/windows/win32/fileio/file-security-and-access-rights
    fs::OpenOptions::new()
        .access_mode(DELETE)
        .share_mode(SHARE_ALL)
        .open(&from)?;
    // Only the capitals change. To Windows both are the same name, so a plain
    // rename can replace nothing but the file itself.
    if old.eq_ignore_ascii_case(new) {
        for entry in fs::read_dir(folder)? {
            if entry?.file_name() == new {
                return Err(io::Error::from(ErrorKind::AlreadyExists));
            }
        }
        return fs::rename(from, to);
    }
    match claim(&from, &to, link)? {
        Claimed::Moved => Ok(()),
        Claimed::Linked => fs::remove_file(&from).inspect_err(|_| {
            let _ = fs::remove_file(&to);
        }),
    }
}

/// A hard link or a rename takes this stream along with the file.
fn mark(file: &Path) -> io::Result<()> {
    let mut stream = file.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    fs::write(stream, FROM_THE_INTERNET)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::Path;

    use super::{publish, publish_with, rename, rename_with};
    use crate::shared::testing::Folder;

    fn no_hard_links(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    fn mark_of(file: &Path) -> io::Result<String> {
        fs::read_to_string(format!("{}:Zone.Identifier", file.display()))
    }

    #[test]
    fn both_ways_of_naming_keep_the_internet_mark() {
        for links in [true, false] {
            let folder = Folder::new();
            let part = folder.path.join(".part");
            fs::write(&part, "new").unwrap();

            let used = if links {
                publish(&part, &folder.path, "a.exe", "a.exe")
            } else {
                publish_with(&part, &folder.path, "a.exe", "a.exe", no_hard_links)
            };

            let file = folder.path.join(used.unwrap());
            assert_eq!(mark_of(&file).unwrap(), "[ZoneTransfer]\r\nZoneId=3\r\n");
            assert_eq!(fs::read_to_string(file).unwrap(), "new");
        }
    }

    #[test]
    fn a_mark_that_cannot_be_written_does_not_lose_the_file() {
        let folder = Folder::new();
        let part = folder.path.join(".part");
        fs::write(&part, "new").unwrap();
        // Held open with no sharing, so that writing the mark fails.
        let held = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .share_mode(0)
            .open(format!("{}:Zone.Identifier", part.display()))
            .unwrap();

        let used = publish(&part, &folder.path, "a.exe", "a.exe").unwrap();

        drop(held);
        assert_eq!(fs::read_to_string(folder.path.join(used)).unwrap(), "new");
    }

    #[test]
    fn an_existing_file_is_never_replaced() {
        for links in [true, false] {
            let folder = Folder::new();
            let part = folder.path.join(".part");
            fs::write(&part, "new").unwrap();
            fs::write(folder.path.join("a.txt"), "old").unwrap();
            fs::write(folder.path.join("a (1).txt"), "older").unwrap();

            let used = if links {
                publish(&part, &folder.path, "a.txt", "a.txt")
            } else {
                publish_with(&part, &folder.path, "a.txt", "a.txt", no_hard_links)
            };

            assert_eq!(used.unwrap(), "a (2).txt");
            let read = |name: &str| fs::read_to_string(folder.path.join(name)).unwrap();
            assert_eq!(read("a.txt"), "old");
            assert_eq!(read("a (1).txt"), "older");
            assert_eq!(read("a (2).txt"), "new");
            assert!(!part.exists());
        }
    }

    #[test]
    fn renaming_never_replaces_a_file_and_keeps_the_mark() {
        for links in [true, false] {
            let folder = Folder::new();
            let part = folder.path.join(".part");
            fs::write(&part, "new").unwrap();
            publish(&part, &folder.path, "a.txt", "a.txt").unwrap();
            fs::write(folder.path.join("b.txt"), "old").unwrap();
            let go = |old: &str, new: &str| {
                if links {
                    rename(&folder.path, old, new)
                } else {
                    rename_with(&folder.path, old, new, no_hard_links)
                }
            };

            let taken = go("a.txt", "B.TXT").unwrap_err();
            assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
            go("a.txt", "c.txt").unwrap();
            go("c.txt", "C.txt").unwrap();

            assert_eq!(folder.names(), ["C.txt", "b.txt"]);
            let file = folder.path.join("C.txt");
            assert_eq!(fs::read_to_string(&file).unwrap(), "new");
            assert_eq!(mark_of(&file).unwrap(), "[ZoneTransfer]\r\nZoneId=3\r\n");
            let old = fs::read_to_string(folder.path.join("b.txt")).unwrap();
            assert_eq!(old, "old");
        }
    }

    #[test]
    fn a_file_in_use_keeps_its_one_name() {
        let folder = Folder::new();
        fs::write(folder.path.join("a.txt"), "new").unwrap();
        // As a player holds it: others may read and write, not rename.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0x3)
            .open(folder.path.join("a.txt"))
            .unwrap();

        for new in ["b.txt", "A.txt"] {
            assert!(rename(&folder.path, "a.txt", new).is_err());
        }

        drop(held);
        assert_eq!(folder.names(), ["a.txt"]);
    }
}
