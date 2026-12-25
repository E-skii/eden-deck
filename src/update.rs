//! Runs `build.sh` in the background to update Eden Deck.

use crate::{config::home, signin::SignIn};
use std::{fs, io, os::unix::process::CommandExt, path::{Path, PathBuf}, process::{Child, Command, Stdio}};

/// `build.sh` exits with this when it cannot download the latest code.
const NO_DOWNLOAD: i32 = 3;

pub fn log_path() -> PathBuf {
    home().join(".local/state/eden-deck/update.log")
}

pub struct Update {
    child: Child,
}

impl Update {
    pub fn start(source: &Path, log: &Path, sign_in: &SignIn) -> io::Result<Self> {
        let script = source.join("build.sh");
        if !script.is_file() {
            return Err(io::Error::new(io::ErrorKind::NotFound, format!("no build.sh in {}", source.display())));
        }
        if let Some(dir) = log.parent() {
            fs::create_dir_all(dir)?;
        }
        let output = fs::File::create(log)?;
        let mut command = Command::new("bash");
        command
            .arg(script)
            // Fail instead of waiting for a password nobody can type.
            .env("EDEN_DECK_BUTTON", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .stdout(output.try_clone()?)
            .stderr(output)
            .process_group(0);
        // Settings from Steam and from our own AppImage would upset the build.
        for name in ["LD_LIBRARY_PATH", "LD_PRELOAD", "APPDIR", "APPIMAGE", "ARGV0", "OWD", "GIT_ASKPASS", "SSH_ASKPASS"] {
            command.env_remove(name);
        }
        // Hand git the sign-in through the environment, keeping the token out of command lines.
        if !sign_in.token.is_empty() {
            let helper = r#"!f() { test "$1" = get && printf 'username=%s\npassword=%s\n' "$EDEN_DECK_USER" "$EDEN_DECK_TOKEN"; }; f"#;
            command
                .env("EDEN_DECK_USER", &sign_in.user)
                .env("EDEN_DECK_TOKEN", &sign_in.token)
                .env("GIT_CONFIG_COUNT", "2")
                // An empty value drops other helpers, so an old saved token cannot win.
                .env("GIT_CONFIG_KEY_0", "credential.helper")
                .env("GIT_CONFIG_VALUE_0", "")
                .env("GIT_CONFIG_KEY_1", "credential.https://github.com.helper")
                .env("GIT_CONFIG_VALUE_1", helper);
        }
        Ok(Self { child: command.spawn()? })
    }

    /// What to tell the user, once the script has finished.
    pub fn poll(&mut self) -> Option<&'static str> {
        let status = self.child.try_wait().ok().flatten()?;
        Some(match status.code() {
            Some(0) => "Updated. Exit and open Eden Deck again.",
            Some(NO_DOWNLOAD) => "Could not download the update. Check internet, username and token.",
            _ => "Update failed. Details: .local/state/eden-deck/update.log",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_the_script_and_reports_the_result() {
        let dir = std::env::temp_dir().join(format!("eden-deck-update-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for (code, start) in [(0, "Updated"), (3, "Could not download"), (1, "Update failed")] {
            let script = format!("printf 'protocol=https\\nhost=github.com\\n\\n' | git credential fill | grep word; exit {code}");
            fs::write(dir.join("build.sh"), script).unwrap();
            let sign_in = SignIn { user: "someone".into(), token: "t0ken".into(), ..SignIn::default() };
            let mut update = Update::start(&dir, &dir.join("log"), &sign_in).unwrap();
            let message = loop {
                if let Some(message) = update.poll() {
                    break message;
                }
                std::thread::yield_now();
            };
            assert!(message.starts_with(start));
            assert_eq!(fs::read_to_string(dir.join("log")).unwrap(), "password=t0ken\n");
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
