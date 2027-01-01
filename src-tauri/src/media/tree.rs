//! A program together with everything it starts, held in a Windows job object.
//! Dropping it ends them all, and so does Grab dying, however it dies.
//! https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects
//!
//! Rust's library has no job objects and no way to resume a program started
//! suspended, so this one file calls Windows itself. The names, values and
//! layouts are those of Microsoft's bindings, windows-sys 0.61.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::thread::sleep;
use std::time::Duration;

use tokio::process::{Child, Command};

use crate::shared::process::CREATE_NO_WINDOW;

const CREATE_SUSPENDED: u32 = 0x4;
const KILL_ON_JOB_CLOSE: u32 = 0x2000;
const BASIC_ACCOUNTING: i32 = 1;
const EXTENDED_LIMITS: i32 = 9;
const SNAPSHOT_THREADS: u32 = 0x4;
const SUSPEND_RESUME: u32 = 0x2;
const INVALID_HANDLE: isize = -1;

#[repr(C)]
struct BasicLimits {
    process_user_time: i64,
    job_user_time: i64,
    flags: u32,
    minimum_working_set: usize,
    maximum_working_set: usize,
    active_processes: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
}

#[repr(C)]
struct ExtendedLimits {
    basic: BasicLimits,
    io: [u64; 6],
    process_memory: usize,
    job_memory: usize,
    peak_process_memory: usize,
    peak_job_memory: usize,
}

#[repr(C)]
struct Accounting {
    times: [i64; 4],
    page_faults: u32,
    processes: u32,
    active: u32,
    terminated: u32,
}

#[repr(C)]
struct ThreadEntry {
    size: u32,
    usage: u32,
    thread: u32,
    process: u32,
    base_priority: i32,
    delta_priority: i32,
    flags: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> isize;
    fn SetInformationJobObject(job: isize, class: i32, info: *const c_void, size: u32) -> i32;
    fn QueryInformationJobObject(
        job: isize,
        class: i32,
        info: *mut c_void,
        size: u32,
        written: *mut u32,
    ) -> i32;
    fn AssignProcessToJobObject(job: isize, process: *mut c_void) -> i32;
    fn TerminateJobObject(job: isize, code: u32) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, process: u32) -> isize;
    fn Thread32First(snapshot: isize, entry: *mut ThreadEntry) -> i32;
    fn Thread32Next(snapshot: isize, entry: *mut ThreadEntry) -> i32;
    fn OpenThread(access: u32, inherit: i32, thread: u32) -> isize;
    fn ResumeThread(thread: isize) -> u32;
    fn CloseHandle(handle: isize) -> i32;
}

/// A handle that closes itself.
struct Handle(isize);

impl Handle {
    fn new(raw: isize) -> io::Result<Handle> {
        if raw == 0 || raw == INVALID_HANDLE {
            return Err(io::Error::last_os_error());
        }
        Ok(Handle(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // Sound: the handle is open, ours, and closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

fn succeeded(result: i32) -> io::Result<()> {
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub struct Tree {
    job: Handle,
    pub child: Child,
}

impl Tree {
    /// Starts the program suspended and lets it run only once it is in the job,
    /// so that nothing it starts can be outside.
    pub fn spawn(mut command: Command) -> io::Result<Tree> {
        // Sound: no attributes and no name, which Windows allows.
        let job = Handle::new(unsafe { CreateJobObjectW(null(), null()) })?;
        // Sound: every field is an integer, for which zero means "no limit".
        let mut limits: ExtendedLimits = unsafe { zeroed() };
        limits.basic.flags = KILL_ON_JOB_CLOSE;
        // Sound: the pointer and size describe `limits`, which outlives the call.
        succeeded(unsafe {
            SetInformationJobObject(
                job.0,
                EXTENDED_LIMITS,
                (&raw const limits).cast(),
                size_of::<ExtendedLimits>() as u32,
            )
        })?;

        // A child that fails from here on is killed by `kill_on_drop`.
        let child = command
            .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
            .spawn()?;
        let gone = || io::Error::from(io::ErrorKind::NotFound);
        let process = child.raw_handle().ok_or_else(gone)?;
        // Sound: both handles are open while `job` and `child` live.
        succeeded(unsafe { AssignProcessToJobObject(job.0, process) })?;
        resume(child.id().ok_or_else(gone)?)?;
        Ok(Tree { job, child })
    }

    /// Programs of this tree still running.
    fn running(&self) -> u32 {
        // Sound: every field is an integer, and Windows fills them.
        let mut counts: Accounting = unsafe { zeroed() };
        // Sound: the pointer and size describe `counts`.
        let asked = succeeded(unsafe {
            QueryInformationJobObject(
                self.job.0,
                BASIC_ACCOUNTING,
                (&raw mut counts).cast(),
                size_of::<Accounting>() as u32,
                null_mut(),
            )
        });
        if asked.is_ok() { counts.active } else { 0 }
    }
}

impl Drop for Tree {
    /// Returns once the programs are gone, so that their files can be deleted
    /// and no second run can write beside them.
    fn drop(&mut self) {
        // Sound: the job handle is open until `self.job` is dropped, after this.
        unsafe { TerminateJobObject(self.job.0, 1) };
        for _ in 0..300 {
            if self.running() == 0 {
                return;
            }
            sleep(Duration::from_millis(10));
        }
    }
}

/// Resumes the only thread of a program that was started suspended.
fn resume(process: u32) -> io::Result<()> {
    // Sound: takes no pointers.
    let snapshot = Handle::new(unsafe { CreateToolhelp32Snapshot(SNAPSHOT_THREADS, 0) })?;
    // Sound: every field is an integer. Windows wants the size set first.
    let mut entry: ThreadEntry = unsafe { zeroed() };
    entry.size = size_of::<ThreadEntry>() as u32;
    // Sound: `entry` is a valid, writable entry of the size it states.
    let mut more = unsafe { Thread32First(snapshot.0, &mut entry) };
    while more != 0 {
        if entry.process == process {
            // Sound: takes no pointers.
            let thread = Handle::new(unsafe { OpenThread(SUSPEND_RESUME, 0, entry.thread) })?;
            // Sound: the thread handle is open.
            if unsafe { ResumeThread(thread.0) } == u32::MAX {
                return Err(io::Error::last_os_error());
            }
            return Ok(());
        }
        // Sound: as for `Thread32First`.
        more = unsafe { Thread32Next(snapshot.0, &mut entry) };
    }
    Err(io::Error::from(io::ErrorKind::NotFound))
}
