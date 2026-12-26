//! Runs Eden in its own process group so it can be paused, resumed and closed.

use crate::{controls, framegen};
use std::{
    io,
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, Command, ExitStatus},
    time::{Duration, Instant},
};

const CLOSE_GRACE: Duration = Duration::from_secs(8);

/// Processes in `group` that are the `eden` program.
fn find_eden_processes(group: libc::pid_t) -> Vec<libc::pid_t> {
    let named_eden = |pid: libc::pid_t| {
        let line = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        // The program may be started through a loader, so look at the first few words.
        line.split(|&b| b == 0).take(4).any(|word| word.rsplit(|&b| b == b'/').next() == Some(b"eden"))
    };
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        // SAFETY: plain syscall; returns -1 for a process that has gone.
        .filter(|&pid| unsafe { libc::getpgid(pid) } == group && named_eden(pid))
        .collect()
}

pub struct Eden {
    child: Child,
    kill_at: Option<Instant>,
    closing: bool,
    /// lsfg-vk is in this Eden, so frame generation can be switched now.
    pub frame_gen: bool,
}

impl Eden {
    pub fn launch(eden: &Path, game: Option<&Path>, deck_gyro: bool) -> io::Result<Self> {
        let mut command = Command::new(eden);
        command.arg("-f");
        if let Some(game) = game {
            command.arg("-g").arg(game);
        }
        // Eden looks for a portable `user` folder where it is started, so start it at home
        // beside itself, wherever Steam started us.
        if let Some(folder) = eden.parent().filter(|f| f.is_dir()) {
            command.current_dir(folder);
        }
        // These describe our own AppImage and would mislead Eden's.
        for name in ["APPDIR", "APPIMAGE", "ARGV0", "OWD"] {
            command.env_remove(name);
        }
        if deck_gyro {
            controls::reveal_motion(&mut command);
        }
        let frame_gen = framegen::configure(&mut command);
        let child = command.process_group(0).spawn()?;
        Ok(Self { child, kill_at: None, closing: false, frame_gen })
    }

    fn signal_group(&self, signal: libc::c_int) {
        // SAFETY: plain syscall; the group id is the pid of a child we spawned as group leader.
        unsafe { libc::killpg(self.child.id() as libc::pid_t, signal) };
    }

    pub fn pause(&self) {
        self.signal_group(libc::SIGSTOP);
    }

    pub fn resume(&self) {
        self.signal_group(libc::SIGCONT);
    }

    /// Ask Eden to close. Only Eden itself is signalled at first, because an AppImage keeps
    /// helpers in the same group that Eden needs while it shuts down.
    pub fn close(&mut self) {
        self.resume();
        // Some AppImages run Eden as a child that never hears a signal sent to their launcher.
        // Never signal both: a second SIGTERM makes Eden quit without saving.
        let group = self.child.id() as libc::pid_t;
        let mut targets = find_eden_processes(group);
        if targets.is_empty() {
            targets.push(group);
        }
        for pid in targets {
            // SAFETY: plain syscall on a process in the group we started.
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
        self.kill_at = Some(Instant::now() + CLOSE_GRACE);
        self.closing = true;
    }

    /// Returns the exit status once Eden has gone, force-killing it if it ignored `close`.
    pub fn poll(&mut self) -> Option<ExitStatus> {
        if self.kill_at.is_some_and(|at| Instant::now() >= at) {
            self.signal_group(libc::SIGKILL);
            self.kill_at = None;
        }
        let status = self.child.try_wait().ok().flatten()?;
        // Sweep up anything left behind, e.g. when `eden` points at a launch script.
        self.signal_group(libc::SIGTERM);
        Some(status)
    }

    pub fn closing(&self) -> bool {
        self.closing
    }

    /// Close and wait; used when the launcher itself is exiting.
    pub fn shutdown(mut self) {
        self.close();
        while self.poll().is_none() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn closing_reaches_an_eden_behind_a_launcher() {
        let dir = std::env::temp_dir().join(format!("eden-deck-process-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        // A shell that waits, like an AppImage runtime, on a child called `eden`.
        let _ = symlink("/bin/sh", dir.join("sh-link"));
        let _ = fs::remove_file(dir.join("eden"));
        symlink(std::process::Command::new("sh").args(["-c", "command -v sleep"]).output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap(), dir.join("eden")).unwrap();
        let script = format!("\"{}\" 30 & wait", dir.join("eden").display());
        let child = Command::new(dir.join("sh-link")).args(["-c", &script]).process_group(0).spawn().unwrap();
        let group = child.id() as libc::pid_t;
        let start = Instant::now();
        let found = loop {
            let found = find_eden_processes(group);
            if !found.is_empty() || start.elapsed() > Duration::from_secs(5) {
                break found;
            }
            std::thread::yield_now();
        };
        assert_eq!(found.len(), 1);
        assert_ne!(found[0], group);
        let mut eden = Eden { child, kill_at: None, closing: false, frame_gen: false };
        eden.close();
        while eden.poll().is_none() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(start.elapsed() < Duration::from_secs(5), "closed without being force-killed");
        fs::remove_dir_all(dir).unwrap();
    }
}
