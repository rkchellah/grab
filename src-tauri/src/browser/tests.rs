//! The server over a real pipe, with this test program at both ends.

use std::fs::OpenOptions;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use super::register::{Registration, Status};
use super::server::{Server, serve};
use super::{pipe_name, protocol, windows};
use crate::downloads::Core;
use crate::shared::random_hex;
use crate::shared::testing::Folder;

#[test]
fn a_message_through_the_pipe_is_answered_and_the_other_end_is_known() {
    let folder = Folder::new();
    // Not Grab's name, so that a Grab that is open is left alone.
    let identifier = format!("test.grab.{}", random_hex(8).unwrap());
    let shows = Arc::new(AtomicUsize::new(0));
    let registration = Registration {
        hosts: r"HKCU\Software\GrabTest-unused".to_string(),
        host: identifier.clone(),
        folder: folder.path.clone(),
        program: folder.path.clone(),
    };
    // Connected as far as the server can tell, without touching the registry.
    std::fs::write(folder.path.join("chrome-host.json"), "{}").unwrap();
    let core = Core::without_helpers(&folder.path, &folder.database());
    let shown = shows.clone();
    let server = Server {
        core,
        registration,
        show: Box::new(move || {
            shown.fetch_add(1, Ordering::SeqCst);
        }),
    };
    let listening = identifier.clone();
    let served = tauri::async_runtime::spawn(async move { serve(server, &listening).await });

    let open = || {
        let name = pipe_name(&identifier).unwrap();
        let began = Instant::now();
        loop {
            match OpenOptions::new().read(true).write(true).open(&name) {
                Ok(pipe) => return pipe,
                Err(error) => assert!(began.elapsed() < Duration::from_secs(10), "{error}"),
            }
            sleep(Duration::from_millis(20));
        }
    };
    let ask = |message: &str| {
        let mut pipe = open();
        let server = windows::server_program(&pipe).unwrap();
        assert_eq!(
            server.canonicalize().unwrap(),
            std::env::current_exe().unwrap().canonicalize().unwrap()
        );
        protocol::write_frame(&mut pipe, message.as_bytes()).unwrap();
        String::from_utf8(protocol::read_frame(&mut pipe).unwrap()).unwrap()
    };
    let ok = r#"{"type":"ok","v":1}"#;

    // Callers that hang up at once do not stop the listening.
    for _ in 0..20 {
        drop(open());
    }
    assert_eq!(ask(r#"{"v":1,"type":"ping"}"#), ok);
    let heard = Registration {
        hosts: String::new(),
        host: String::new(),
        folder: folder.path.clone(),
        program: folder.path.clone(),
    };
    assert_eq!(heard.status(), Status::Connected);
    assert_eq!(ask(r#"{"v":1,"type":"send","url":"https://a.test/x"}"#), ok);
    assert_eq!(shows.load(Ordering::SeqCst), 1);
    assert!(ask(r#"{"v":1,"type":"send","url":"file:///c:/x"}"#).contains("invalidLink"));
    assert!(ask("nonsense").contains("badMessage"));
    let cookies = r#"[{"name":"a","value":"b","domain":".youtube.com","path":"/","secure":true,"expires":9}]"#;
    let signed =
        |url: &str| format!(r#"{{"v":1,"type":"send","url":"{url}","cookies":{cookies}}}"#);
    assert_eq!(ask(&signed("https://youtu.be/a")), ok);
    assert!(ask(&signed("https://a.test/x")).contains("badMessage"));

    std::fs::remove_file(folder.path.join("chrome-host.json")).unwrap();
    assert!(ask(r#"{"v":1,"type":"ping"}"#).contains("refused"));

    // A second server under the same name is turned away.
    let second = windows::OwnSignIn::new(&windows::sign_in().unwrap()).unwrap();
    let name = pipe_name(&identifier).unwrap();
    let taken = tauri::async_runtime::block_on(async { second.pipe(&name, true).map(drop) });
    assert!(taken.is_err());
    served.abort();
}
