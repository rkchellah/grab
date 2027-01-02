//! `grab.exe` started by Chrome: it passes one message to the Grab that is open
//! and writes back the answer. No window, and nothing logged.

use std::env;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use super::protocol::{self, Refusal, Request};
use super::{ORIGIN, pipe_name, windows};

/// Starting Grab and getting its answer.
const DEADLINE: Duration = Duration::from_secs(20);
/// Lets a pipe's server learn who we are, and not act as us.
const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
/// Grab must not end with whatever job Chrome is in.
const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
const ERROR_PIPE_BUSY: i32 = 231;

/// `origin` is the first argument, by which Chrome says who is calling.
pub fn run(origin: &str, identifier: &str) {
    let answer = if origin == ORIGIN {
        answer(identifier.to_string())
    } else {
        protocol::reply(Err(Refusal::Refused))
    };
    // Chrome has gone if this fails, and there is no one to tell.
    let _ = protocol::write_frame(&mut io::stdout().lock(), &answer);
}

fn answer(identifier: String) -> Vec<u8> {
    let body = match protocol::read_frame(&mut io::stdin().lock()) {
        Ok(body) => body,
        Err(refusal) => return protocol::reply(Err(refusal)),
    };
    let (send, receive) = mpsc::channel();
    // A pipe opened as a file cannot be given a time limit, so this thread is.
    thread::spawn(move || {
        let _ = send.send(pass_on(&identifier, &body));
    });
    let answer = receive.recv_timeout(DEADLINE);
    answer
        .unwrap_or(Err(Refusal::GrabClosed))
        .unwrap_or_else(|refusal| protocol::reply(Err(refusal)))
}

fn pass_on(identifier: &str, body: &[u8]) -> Result<Vec<u8>, Refusal> {
    // Only what the button sends opens Grab. A ping only asks, and a download
    // Chrome was making is left to Chrome.
    let from_button = matches!(protocol::parse(body)?, Request::Send { .. });
    let mut pipe = connect(identifier, from_button).map_err(|_| Refusal::GrabClosed)?;
    // Another program could have made a pipe of the same name to pose as Grab.
    let server = windows::server_program(&pipe).and_then(|path| path.canonicalize());
    let own = env::current_exe().and_then(|path| path.canonicalize());
    if !matches!((server, own), (Ok(server), Ok(own)) if server == own) {
        return Err(Refusal::Refused);
    }
    // Only for what the user asked to see, and only once it is known to be Grab.
    if from_button {
        windows::let_server_take_front(&pipe);
    }
    protocol::write_frame(&mut pipe, body).map_err(|_| Refusal::GrabClosed)?;
    protocol::read_frame(&mut pipe).map_err(|_| Refusal::GrabClosed)
}

fn connect(identifier: &str, may_start: bool) -> io::Result<File> {
    let name = pipe_name(identifier)?;
    let began = Instant::now();
    let mut started = false;
    loop {
        let opened = OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(&name);
        let error = match opened {
            Ok(pipe) => return Ok(pipe),
            Err(error) => error,
        };
        let busy = error.raw_os_error() == Some(ERROR_PIPE_BUSY);
        let absent = error.kind() == io::ErrorKind::NotFound;
        if !(busy || absent && may_start) || began.elapsed() > DEADLINE {
            return Err(error);
        }
        if absent && !started {
            start_grab()?;
            started = true;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn start_grab() -> io::Result<()> {
    windows::keep_standard_handles();
    let program = env::current_exe()?;
    let start = |flags| {
        Command::new(&program)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn()
    };
    // A job that does not allow leaving it refuses the first way.
    start(CREATE_BREAKAWAY_FROM_JOB).or_else(|_| start(0))?;
    Ok(())
}
