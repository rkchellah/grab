//! Tells Chrome where the host is, and remembers whether it has called.
//! https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging#native-messaging-host

use std::env;
use std::fs;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde::Serialize;
use serde_json::{Value, json};

use super::ORIGIN;
use crate::shared::process::CREATE_NO_WINDOW;

/// This user's native messaging hosts, for Chrome.
pub const CHROME_HOSTS: &str = r"HKCU\Software\Google\Chrome\NativeMessagingHosts";

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Off,
    /// Registered, and the extension has not called yet.
    Waiting,
    Connected,
}

pub struct Registration {
    /// Where Chrome looks for hosts. Tests use a key of their own.
    pub hosts: String,
    pub host: String,
    /// Grab's data folder.
    pub folder: PathBuf,
    /// The program Chrome is to start.
    pub program: PathBuf,
}

impl Registration {
    fn manifest(&self) -> PathBuf {
        self.folder.join("chrome-host.json")
    }

    fn seen(&self) -> PathBuf {
        self.folder.join("chrome-seen")
    }

    fn key(&self) -> String {
        format!("{}\\{}", self.hosts, self.host)
    }

    pub fn status(&self) -> Status {
        match (self.manifest().is_file(), self.seen().is_file()) {
            (false, _) => Status::Off,
            (true, false) => Status::Waiting,
            (true, true) => Status::Connected,
        }
    }

    /// Only when the user presses Connect Chrome.
    pub fn connect(&self) -> io::Result<()> {
        self.write_manifest()?;
        let path = self.manifest();
        let set = reg(&["add", &self.key(), "/ve", "/t", "REG_SZ", "/f", "/d"])?
            .arg(path)
            .status()?;
        if !set.success() {
            let _ = fs::remove_file(self.manifest());
            return Err(io::Error::other("the registry key was not written"));
        }
        Ok(())
    }

    fn write_manifest(&self) -> io::Result<()> {
        let manifest = json!({
            "name": self.host,
            "description": "Grab",
            "path": self.program,
            "type": "stdio",
            "allowed_origins": [ORIGIN],
        });
        fs::write(self.manifest(), manifest.to_string())
    }

    /// If Chrome was connected to a Grab somewhere else, such as an older copy,
    /// points it at this one. The registry names the manifest, not the program,
    /// so it stays as it is.
    pub fn follow_program(&self) -> io::Result<()> {
        if self.status() == Status::Off {
            return Ok(());
        }
        let named = fs::read(self.manifest())?;
        let named: Option<Value> = serde_json::from_slice(&named).ok();
        if named.is_none_or(|manifest| manifest["path"] != json!(self.program)) {
            self.write_manifest()?;
        }
        Ok(())
    }

    pub fn disconnect(&self) -> io::Result<()> {
        // Fails if the key is not there, which is what is wanted anyway.
        reg(&["delete", &self.key(), "/f"])?.status()?;
        if reg(&["query", &self.key()])?.status()?.success() {
            return Err(io::Error::other("the registry key is still there"));
        }
        for file in [self.manifest(), self.seen()] {
            match fs::remove_file(file) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    /// The extension has called.
    pub fn heard(&self) {
        if self.status() == Status::Waiting
            && let Err(error) = fs::write(self.seen(), "")
        {
            eprintln!("could not remember that Chrome is connected: {error}");
        }
    }
}

/// Windows' own registry program, by its full path, silent and with no window.
/// https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/reg
fn reg(arguments: &[&str]) -> io::Result<Command> {
    let windows = env::var_os("SystemRoot").ok_or_else(|| io::Error::other("no SystemRoot"))?;
    let mut command = Command::new(PathBuf::from(windows).join(r"System32\reg.exe"));
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    Ok(command)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::{Value, json};

    use super::{Registration, Status, reg};
    use crate::shared::random_hex;
    use crate::shared::testing::Folder;

    #[test]
    fn connect_writes_the_key_and_the_manifest_and_disconnect_removes_them() {
        let folder = Folder::new();
        // Never Chrome's real key or Grab's real host name.
        let test = format!(r"HKCU\Software\GrabTest-{}", random_hex(8).unwrap());
        let registration = Registration {
            hosts: format!(r"{test}\NativeMessagingHosts"),
            host: "test.grab.host".to_string(),
            folder: folder.path.clone(),
            program: folder.path.join("grab test.exe"),
        };
        assert_eq!(registration.status(), Status::Off);
        registration.disconnect().unwrap();

        registration.connect().unwrap();
        assert_eq!(registration.status(), Status::Waiting);
        let read = reg(&["query", &registration.key(), "/ve"])
            .unwrap()
            .stdout(std::process::Stdio::piped())
            .output()
            .unwrap();
        let read = String::from_utf8_lossy(&read.stdout);
        assert!(read.contains("chrome-host.json"), "{read}");
        let manifest = fs::read_to_string(registration.manifest()).unwrap();
        let manifest: Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(manifest["name"], "test.grab.host");
        assert_eq!(manifest["type"], "stdio");
        assert_eq!(
            manifest["allowed_origins"][0],
            "chrome-extension://cjfboocnbabdlajkigkldhomghmmngmn/"
        );
        registration.heard();
        assert_eq!(registration.status(), Status::Connected);

        registration.disconnect().unwrap();
        assert_eq!(registration.status(), Status::Off);
        assert!(folder.names().is_empty());
        assert!(
            reg(&["delete", &test, "/f"])
                .unwrap()
                .status()
                .unwrap()
                .success()
        );
    }

    #[test]
    fn a_registered_grab_that_has_moved_is_followed() {
        let folder = Folder::new();
        let at = |program: &str| Registration {
            hosts: r"HKCU\Software\GrabTest-unused".to_string(),
            host: "test.grab.host".to_string(),
            folder: folder.path.clone(),
            program: folder.path.join(program),
        };
        let named = || {
            let manifest = fs::read(at("").manifest()).unwrap();
            serde_json::from_slice::<Value>(&manifest).unwrap()["path"].clone()
        };

        at("new.exe").follow_program().unwrap();
        assert!(folder.names().is_empty(), "registered by itself");

        at("old.exe").write_manifest().unwrap();
        at("new.exe").follow_program().unwrap();
        assert_eq!(named(), json!(at("new.exe").program));
    }
}
