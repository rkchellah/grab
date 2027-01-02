//! What tests in more than one vertical use.

use std::fs;
use std::path::PathBuf;

use super::random_hex;

/// A temporary folder, removed afterwards.
pub struct Folder {
    pub path: PathBuf,
}

impl Folder {
    /// Where this test keeps its download list: beside the folder, so that the
    /// folder holds only downloads.
    pub fn database(&self) -> PathBuf {
        self.path.with_extension("db")
    }

    pub fn new() -> Folder {
        let path = std::env::temp_dir().join(format!("grab-test-{}", random_hex(8).unwrap()));
        fs::create_dir(&path).unwrap();
        Folder { path }
    }

    /// What the folder holds, sorted.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
        let _ = fs::remove_file(self.database());
    }
}
