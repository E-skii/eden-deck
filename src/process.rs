//! Runs Eden in its own process group so it can be paused, resumed and closed.

use std::{
    io,
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, Command, ExitStatus},
    time::{Duration, Instant},
};

const CLOSE_GRACE: Duration = Duration::from_secs(8);

pub struct Eden {
    child: Child,
    kill_at: Option<Instant>,
    closing: bool,
}

impl Eden {
    pub fn launch(eden: &Path, game: Option<&Path>) -> io::Result<Self> {
        let mut command = Command::new(eden);
        command.arg("-f");
        if let Some(game) = game {
            command.arg("-g").arg(game);
        }
        let child = command.process_group(0).spawn()?;
        Ok(Self { child, kill_at: None, closing: false })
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

    /// Ask Eden to close. Only the main process is signalled at first, because an AppImage
    /// keeps a helper in the same group that Eden needs while it shuts down.
    pub fn close(&mut self) {
        self.resume();
        // SAFETY: the child has not been reaped yet, so its pid cannot have been reused.
        unsafe { libc::kill(self.child.id() as libc::pid_t, libc::SIGTERM) };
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
