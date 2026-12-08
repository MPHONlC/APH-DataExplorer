use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::engine::{self, ExeProblem, WineBuild};

#[derive(Clone)]
pub struct Tool {
    pub dir: PathBuf,
    pub build: Option<WineBuild>,
    procs: Arc<Mutex<HashSet<u32>>>,
}

pub enum Arg {
    Path(PathBuf),
    Text(String),
}

impl From<&str> for Arg {
    fn from(s: &str) -> Self {
        Arg::Text(s.to_string())
    }
}

impl From<String> for Arg {
    fn from(s: String) -> Self {
        Arg::Text(s)
    }
}

impl From<&Path> for Arg {
    fn from(p: &Path) -> Self {
        Arg::Path(p.to_path_buf())
    }
}

impl From<PathBuf> for Arg {
    fn from(p: PathBuf) -> Self {
        Arg::Path(p)
    }
}

pub fn win_path(path: &Path) -> String {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map(|d| d.join(path)).unwrap_or_else(|_| path.to_path_buf())
    };
    let mut w = format!("Z:{}", abs.to_string_lossy().replace('/', "\\"));
    if abs.is_dir() && !w.ends_with('\\') {
        w.push('\\');
    }
    w
}

impl Tool {
    pub fn new(dir: PathBuf, build: Option<WineBuild>) -> Self {
        Tool { dir, build, procs: Arc::new(Mutex::new(HashSet::new())) }
    }

    pub fn problem(&self) -> Option<String> {
        if self.build.is_none() {
            return Some("Wine or Proton was not found".into());
        }
        match engine::exe_problem(&self.dir) {
            Some(ExeProblem::MissingFolder) => Some("The EsoExtractData folder is not set".into()),
            Some(ExeProblem::MissingExe) => Some(format!("EsoExtractData.exe is not in {}", self.dir.display())),
            Some(ExeProblem::MissingOodle) => Some(format!(
                "oo2core_8_win64.dll is not in {}; unpack the whole EsoExtractData download there",
                self.dir.display()
            )),
            None => None,
        }
    }

    pub fn run(&self, args: Vec<Arg>, on_line: &mut dyn FnMut(&str), cancel: Option<&AtomicBool>) -> i32 {
        if let Some(problem) = self.problem() {
            on_line(&problem);
            return 3;
        }
        let build = self.build.clone().expect("checked by problem()");
        let _ = fs::create_dir_all(build.prefix());
        let words: Vec<String> = args
            .into_iter()
            .map(|a| match a {
                Arg::Path(p) => win_path(&p),
                Arg::Text(t) => t,
            })
            .collect();
        let Ok((mut reader, writer)) = std::io::pipe() else { return 1 };
        let Ok(writer2) = writer.try_clone() else { return 1 };
        let spawned = Command::new(&build.wine)
            .arg("EsoExtractData.exe")
            .args(&words)
            .current_dir(&self.dir)
            .env("WINEPREFIX", build.prefix())
            .env("WINEDEBUG", "-all")
            .stdin(Stdio::null())
            .stdout(writer)
            .stderr(writer2)
            .process_group(0)
            .spawn();
        let mut child = match spawned {
            Ok(c) => c,
            Err(err) => {
                on_line(&format!("Could not start {}: {err}", build.wine.display()));
                return 4;
            }
        };
        let pid = child.id();
        if let Ok(mut set) = self.procs.lock() {
            set.insert(pid);
        }
        let mut pending = Vec::new();
        let mut buf = [0u8; 8192];
        let mut gone: Option<Instant> = None;
        loop {
            if cancel.map(|c| c.load(Ordering::SeqCst)).unwrap_or(false) {
                stop_group(pid);
                break;
            }
            if !readable(&reader, 200) {
                match gone {
                    Some(t) if t.elapsed() >= Duration::from_millis(400) => break,
                    Some(_) => {}
                    None => {
                        if matches!(child.try_wait(), Ok(Some(_))) {
                            gone = Some(Instant::now());
                        }
                    }
                }
                continue;
            }
            let n = match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            for &b in &buf[..n] {
                if b == b'\n' || b == b'\r' {
                    if !pending.is_empty() {
                        on_line(&String::from_utf8_lossy(&pending));
                        pending.clear();
                    }
                } else {
                    pending.push(b);
                }
            }
        }
        if !pending.is_empty() {
            on_line(&String::from_utf8_lossy(&pending));
        }
        drop(reader);
        let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
        if let Ok(mut set) = self.procs.lock() {
            set.remove(&pid);
        }
        code
    }

    pub fn kill(&self, hard: bool) {
        let pids: Vec<u32> = self.procs.lock().map(|s| s.iter().copied().collect()).unwrap_or_default();
        for pid in &pids {
            stop_group(*pid);
        }
        if hard && !pids.is_empty() {
            if let Some(build) = &self.build {
                let _ = Command::new(build.wineserver())
                    .arg("-k")
                    .env("WINEPREFIX", build.prefix())
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }
    }
}

fn stop_group(pid: u32) {
    unsafe {
        libc::killpg(pid as libc::pid_t, libc::SIGTERM);
    }
}

fn readable(reader: &std::io::PipeReader, ms: i32) -> bool {
    use std::os::fd::AsRawFd;
    let mut fd = libc::pollfd { fd: reader.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    unsafe { libc::poll(&mut fd, 1, ms) > 0 }
}
