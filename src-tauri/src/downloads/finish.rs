//! Gives a finished file its real name without ever replacing another file.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use super::name;

/// Moves `temporary` to the first free name in `folder` starting from `wanted`,
/// and returns the name used.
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
    // `fs::rename` replaces an existing file, so it cannot be used alone.
    for candidate in std::iter::once(wanted.to_string()).chain(name::candidates(base)) {
        let target = folder.join(&candidate);
        match link(temporary, &target) {
            Ok(()) => {
                // The file now has both names. Losing the old one is tidying.
                let _ = fs::remove_file(temporary);
                return Ok(candidate);
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            // FAT and exFAT drives have no hard links: take the name first,
            // then rename onto our own empty file.
            Err(_) => match fs::File::create_new(&target) {
                Ok(_) => {
                    return match fs::rename(temporary, &target) {
                        Ok(()) => Ok(candidate),
                        Err(error) => {
                            let _ = fs::remove_file(&target);
                            Err(error)
                        }
                    };
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            },
        }
    }
    Err(io::Error::from(ErrorKind::AlreadyExists))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;
    use std::path::Path;

    use super::{publish, publish_with};
    use crate::downloads::tests::Folder;

    fn no_hard_links(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    #[test]
    fn an_existing_file_is_never_replaced() {
        for links in [true, false] {
            let folder = Folder::new();
            let part = folder.path.join(".part");
            fs::write(&part, "new").unwrap();
            fs::write(folder.path.join("a.txt"), "old").unwrap();
            fs::write(folder.path.join("a.1.txt"), "older").unwrap();

            let used = if links {
                publish(&part, &folder.path, "a.txt", "a.txt")
            } else {
                publish_with(&part, &folder.path, "a.txt", "a.txt", no_hard_links)
            };

            assert_eq!(used.unwrap(), "a.2.txt");
            let read = |name: &str| fs::read_to_string(folder.path.join(name)).unwrap();
            assert_eq!(read("a.txt"), "old");
            assert_eq!(read("a.1.txt"), "older");
            assert_eq!(read("a.2.txt"), "new");
            assert!(!part.exists());
        }
    }
}
