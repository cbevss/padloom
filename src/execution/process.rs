//! Runs a script with an interpreter installed on this PC (Python, Node.js, PowerShell, Lua and
//! whatever a language manifest names), as a real child process. Its output is the console, Stop
//! ends the whole process tree, and a Windows job object enforces the memory limit.

use super::{Console, Job, Outcome};
use crate::emulation::{Level, LogLine, State};
use std::io::{BufRead, BufReader, Read};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_JOB_MEMORY,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct Proc {
    console: Console,
    /// The job object's handle, 0 once closed.
    job: AtomicIsize,
    stop: AtomicBool,
}

/// What a script run is allowed to use.
#[derive(Clone, Copy, Default)]
pub struct ProcLimits {
    /// Megabytes for the whole process tree; 0 for no limit.
    pub memory_mb: u32,
    /// Seconds before the run is ended; 0 for no limit.
    pub time_s: u32,
}

fn pump(src: impl Read + Send + 'static, level: Level, proc: Arc<Proc>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(src);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let line = String::from_utf8_lossy(&buf);
                    let line = line.trim_end_matches(['\r', '\n']);
                    let mut text: String = line.chars().take(4000).collect();
                    if text.len() < line.len() {
                        text.push_str(" …");
                    }
                    proc.console.push(level, text);
                }
            }
        }
    })
}

/// Starts `exe args...` in `dir`. The error is what Windows said when it could not start.
pub fn spawn(exe: &Path, args: &[String], dir: &Path, env: &[(String, String)], limits: ProcLimits) -> Result<Arc<Proc>, String> {
    let mut cmd = Command::new(exe);
    cmd.args(args).current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().map_err(|e| format!("Could not start {}: {e}", exe.display()))?;

    // The job object ends every process the script starts when it is closed or terminated, and
    // carries the memory limit for all of them together.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if !job.is_null() {
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if limits.memory_mb > 0 {
            info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_JOB_MEMORY;
            info.JobMemoryLimit = limits.memory_mb as usize * 1024 * 1024;
        }
        unsafe {
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const _, std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32);
            AssignProcessToJobObject(job, child.as_raw_handle() as _);
        }
    }

    let proc = Arc::new(Proc { console: Console::new(), job: AtomicIsize::new(job as isize), stop: AtomicBool::new(false) });
    let out = child.stdout.take().map(|s| pump(s, Level::Info, proc.clone()));
    let err = child.stderr.take().map(|s| pump(s, Level::Error, proc.clone()));
    let p = proc.clone();
    std::thread::Builder::new()
        .name("padloom-process".into())
        .spawn(move || {
            let began = Instant::now();
            let mut timed_out = false;
            let status = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break Some(status),
                    Ok(None) => {}
                    Err(_) => break None,
                }
                if limits.time_s > 0 && !timed_out && began.elapsed() > Duration::from_secs(limits.time_s as u64) {
                    timed_out = true;
                    p.kill();
                }
                std::thread::sleep(Duration::from_millis(15));
            };
            for t in [out, err].into_iter().flatten() {
                t.join().ok();
            }
            let job = p.job.swap(0, Ordering::SeqCst);
            if job != 0 {
                unsafe { CloseHandle(job as _) };
            }
            let code = status.and_then(|s| s.code());
            let (outcome, detail) = if timed_out {
                p.console.push(Level::Error, format!("Stopped: it ran longer than the {} second limit", limits.time_s));
                (Outcome::TimedOut, format!("over {} s", limits.time_s))
            } else if p.stop.load(Ordering::Relaxed) {
                (Outcome::Stopped, String::new())
            } else if code == Some(0) {
                (Outcome::Finished, "exit code 0".into())
            } else {
                let text = code.map_or("ended without an exit code".to_string(), |c| format!("exit code {c}"));
                p.console.push(Level::Warn, format!("The program ended with {text}"));
                (Outcome::Failed, text)
            };
            p.console.finish(outcome, detail);
        })
        .map_err(|e| e.to_string())?;
    Ok(proc)
}

impl Proc {
    fn kill(&self) {
        let job = self.job.load(Ordering::SeqCst);
        if job != 0 {
            unsafe { TerminateJobObject(job as _, 1) };
        }
    }
}

impl Job for Proc {
    fn state(&self) -> State {
        if self.console.ended().is_some() { State::Idle } else { State::Running }
    }
    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.kill();
    }
    fn log(&self, from: usize) -> (Vec<LogLine>, usize) {
        self.console.log(from)
    }
    fn clear_log(&self) {
        self.console.clear();
    }
    fn ended(&self) -> Option<(u64, Outcome, String)> {
        self.console.ended()
    }
}
