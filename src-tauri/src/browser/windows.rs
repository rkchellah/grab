//! What the bridge asks of Windows that neither Rust's library nor Tokio can:
//! a pipe only this sign-in may open, who is at the other end of it, and which
//! handles a started program is given. The names, values and layouts are those
//! of Microsoft's bindings, windows-sys 0.61.
//! https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights
#![allow(unsafe_code)]

use std::ffi::{OsString, c_void};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, RawHandle};
use std::path::PathBuf;
use std::ptr::null_mut;

use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

const TOKEN_QUERY: u32 = 8;
const TOKEN_GROUPS: i32 = 2;
const LOGON_ID: u32 = 0xC000_0000;
const SDDL_REVISION: u32 = 1;
const QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const HANDLE_FLAG_INHERIT: u32 = 1;
/// Standard input, output and error.
const STANDARD_HANDLES: [u32; 3] = [-10i32 as u32, -11i32 as u32, -12i32 as u32];

#[repr(C)]
struct SidAndAttributes {
    sid: *mut c_void,
    attributes: u32,
}

#[repr(C)]
struct TokenGroups {
    count: u32,
    first: [SidAndAttributes; 1],
}

#[repr(C)]
struct SecurityAttributes {
    length: u32,
    descriptor: *mut c_void,
    inherit: i32,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: isize, access: u32, token: *mut isize) -> i32;
    fn GetTokenInformation(
        token: isize,
        class: i32,
        information: *mut c_void,
        length: u32,
        needed: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: *mut c_void, text: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        text: *const u16,
        revision: u32,
        descriptor: *mut *mut c_void,
        size: *mut u32,
    ) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn AllowSetForegroundWindow(process: u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> isize;
    fn GetNamedPipeServerProcessId(pipe: RawHandle, process: *mut u32) -> i32;
    fn QueryFullProcessImageNameW(
        process: isize,
        flags: u32,
        name: *mut u16,
        size: *mut u32,
    ) -> i32;
    fn GetStdHandle(which: u32) -> isize;
    fn SetHandleInformation(handle: isize, mask: u32, flags: u32) -> i32;
    fn CloseHandle(handle: isize) -> i32;
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
}

fn succeeded(result: i32) -> io::Result<()> {
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A handle that closes itself.
struct Handle(isize);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is open, ours, and closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

/// The identifier Windows gives this sign-in, as text such as `S-1-5-5-0-123`.
pub fn sign_in() -> io::Result<String> {
    let mut token = 0;
    // SAFETY: `token` is writable, and the process handle is always valid.
    succeeded(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) })?;
    let token = Handle(token);
    let mut needed = 0;
    // SAFETY: with no buffer, Windows only says how much it needs.
    unsafe { GetTokenInformation(token.0, TOKEN_GROUPS, null_mut(), 0, &mut needed) };
    // Of u64, so that the pointers inside are aligned.
    let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
    // SAFETY: the buffer is at least `needed` bytes.
    succeeded(unsafe {
        GetTokenInformation(
            token.0,
            TOKEN_GROUPS,
            buffer.as_mut_ptr().cast(),
            needed,
            &mut needed,
        )
    })?;
    let groups = buffer.as_ptr().cast::<TokenGroups>();
    // SAFETY: Windows filled the buffer with a count and that many entries,
    // which stay valid while `buffer` lives.
    let entries = unsafe {
        std::slice::from_raw_parts(
            (&raw const (*groups).first).cast::<SidAndAttributes>(),
            (*groups).count as usize,
        )
    };
    let logon = entries
        .iter()
        .find(|entry| entry.attributes & LOGON_ID == LOGON_ID)
        .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
    let mut text = null_mut();
    // SAFETY: the SID is inside `buffer`, and `text` receives a new string.
    succeeded(unsafe { ConvertSidToStringSidW(logon.sid, &mut text) })?;
    // SAFETY: the string ends with a zero, and is freed once, after copying.
    unsafe {
        let length = (0..).take_while(|at| *text.add(*at) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Ok(sid)
    }
}

/// Who may open a pipe: this sign-in and no one else, so not other users and
/// not this user's other sessions. Without it, everyone may read.
pub struct OwnSignIn(*mut c_void);

// SAFETY: the descriptor is only read after it is made.
unsafe impl Send for OwnSignIn {}
// SAFETY: as above; nothing writes through the pointer.
unsafe impl Sync for OwnSignIn {}

impl OwnSignIn {
    pub fn new(sid: &str) -> io::Result<OwnSignIn> {
        // A protected list with one entry: all access for the sign-in.
        let text: Vec<u16> = format!("D:P(A;;GA;;;{sid})\0").encode_utf16().collect();
        let mut descriptor = null_mut();
        // SAFETY: `text` ends with a zero, and `descriptor` receives new memory.
        succeeded(unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION,
                &mut descriptor,
                null_mut(),
            )
        })?;
        Ok(OwnSignIn(descriptor))
    }

    /// The next instance of the pipe. `first` fails if any program already has
    /// a pipe of this name, so that none can sit in Grab's place unnoticed.
    pub fn pipe(&self, name: &str, first: bool) -> io::Result<NamedPipeServer> {
        let mut attributes = SecurityAttributes {
            length: size_of::<SecurityAttributes>() as u32,
            descriptor: self.0,
            inherit: 0,
        };
        // SAFETY: `attributes` is a SECURITY_ATTRIBUTES, and it and the
        // descriptor outlive the call.
        unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(name, (&raw mut attributes).cast())
        }
    }
}

impl Drop for OwnSignIn {
    fn drop(&mut self) {
        // SAFETY: allocated by Windows for us, and freed only here.
        unsafe { LocalFree(self.0) };
    }
}

/// The process that made the pipe this client is connected to.
fn server_id(pipe: &impl AsRawHandle) -> io::Result<u32> {
    let mut id = 0;
    // SAFETY: the handle is open while `pipe` is borrowed.
    succeeded(unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut id) })?;
    Ok(id)
}

/// Lets the program at the other end bring its window to the front. Windows
/// allows this to a process started by the one in front, as this one is when
/// Chrome starts it, and otherwise refuses, which changes nothing: the window
/// then stays behind.
/// https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-allowsetforegroundwindow
pub fn let_server_take_front(pipe: &impl AsRawHandle) {
    if let Ok(id) = server_id(pipe) {
        // SAFETY: takes no pointers.
        unsafe { AllowSetForegroundWindow(id) };
    }
}

/// The program that made the pipe this client is connected to.
pub fn server_program(pipe: &impl AsRawHandle) -> io::Result<PathBuf> {
    let id = server_id(pipe)?;
    // SAFETY: takes no pointers.
    let process = unsafe { OpenProcess(QUERY_LIMITED_INFORMATION, 0, id) };
    if process == 0 {
        return Err(io::Error::last_os_error());
    }
    let process = Handle(process);
    let mut name = vec![0u16; 32 * 1024];
    let mut size = name.len() as u32;
    // SAFETY: `size` is the room in `name`.
    succeeded(unsafe { QueryFullProcessImageNameW(process.0, 0, name.as_mut_ptr(), &mut size) })?;
    name.truncate(size as usize);
    Ok(OsString::from_wide(&name).into())
}

/// Stops a program started from here being given the pipes Chrome gave this one.
/// Rust passes on every handle marked to be inherited, and Chrome would wait on
/// them for as long as that program ran.
pub fn keep_standard_handles() {
    for which in STANDARD_HANDLES {
        // SAFETY: takes no pointers. A handle that is not there is refused.
        unsafe {
            let handle = GetStdHandle(which);
            if handle != 0 && handle != -1 {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}
