//! The GitHub username and token the Update button signs in with.

use crate::{config::config_path, input::Action};
use std::{fs, io::{self, Write}, os::unix::fs::{OpenOptionsExt, PermissionsExt}, path::{Path, PathBuf}};

pub const BUTTONS: [&str; 4] = ["Update now", "Paste username", "Paste token", "Cancel"];

fn path() -> PathBuf {
    config_path().with_file_name("github")
}

#[derive(Default)]
pub struct SignIn {
    pub user: String,
    pub token: String,
    pub selected: usize,
    /// Typed into the highlighted field, so Enter means "done" rather than "paste".
    pub typed: bool,
}

pub enum Choice {
    Update,
    Cancel,
}

impl SignIn {
    pub fn load() -> Self {
        Self::load_from(&path())
    }

    fn load_from(file: &Path) -> Self {
        let saved = fs::read_to_string(file).unwrap_or_default();
        let mut lines = saved.lines().map(String::from);
        Self { user: lines.next().unwrap_or_default(), token: lines.next().unwrap_or_default(), ..Self::default() }
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&path())
    }

    /// Readable only by this user. The token is not encrypted.
    fn save_to(&self, file: &Path) -> io::Result<()> {
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut out = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(file)?;
        out.set_permissions(fs::Permissions::from_mode(0o600))?;
        writeln!(out, "{}\n{}", self.user, self.token)
    }

    fn field(&mut self) -> Option<&mut String> {
        match self.selected {
            1 => Some(&mut self.user),
            2 => Some(&mut self.token),
            _ => None,
        }
    }

    pub fn type_text(&mut self, text: &str) {
        if let Some(field) = self.field() {
            field.extend(text.chars().filter(|c| c.is_ascii_graphic()));
            self.typed = true;
        }
    }

    pub fn backspace(&mut self) {
        if let Some(field) = self.field() {
            field.pop();
            self.typed = true;
        }
    }

    /// Replaces the highlighted field. Returns false if there was nothing usable to paste.
    pub fn paste(&mut self, clipboard: &str) -> bool {
        let text = clipboard.trim();
        let usable = !text.is_empty() && text.chars().all(|c| c.is_ascii_graphic());
        match self.field() {
            Some(field) if usable => {
                *field = text.into();
                true
            }
            _ => false,
        }
    }

    /// `clipboard` is only read when a paste button is pressed. The error is shown to the user.
    pub fn handle(&mut self, action: Action, clipboard: impl FnOnce() -> String) -> Result<Option<Choice>, &'static str> {
        match action {
            Action::Left | Action::Up => self.select(self.selected.saturating_sub(1)),
            Action::Right | Action::Down => self.select((self.selected + 1).min(BUTTONS.len() - 1)),
            Action::Cancel => return Ok(Some(Choice::Cancel)),
            Action::Accept => match self.selected {
                0 if self.user.is_empty() != self.token.is_empty() => return Err("Enter both your username and token."),
                0 => return Ok(Some(Choice::Update)),
                1 | 2 if self.typed => self.select(if self.selected == 1 { 2 } else { 0 }),
                1 | 2 => {
                    if !self.paste(&clipboard()) {
                        return Err("Nothing to paste. Copy it first, or type it.");
                    }
                }
                _ => return Ok(Some(Choice::Cancel)),
            },
            _ => {}
        }
        Ok(None)
    }

    fn select(&mut self, button: usize) {
        self.selected = button;
        self.typed = false;
    }

    /// The text of the dialog. The token is never shown.
    pub fn lines(&self) -> Vec<String> {
        let user = if self.user.is_empty() { "not set" } else { &self.user };
        let token = match self.token.len() {
            0 => "not set".into(),
            length => format!("{} ({length} characters)", "•".repeat(8)),
        };
        vec![
            format!("Username: {user}"),
            format!("Token: {token}"),
            "Paste, or highlight a button and type. Steam + X opens the keyboard.".into(),
            "The token is saved on this Deck without encryption.".into(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pastes_types_and_saves_privately() {
        let mut sign_in = SignIn::default();
        sign_in.handle(Action::Right, String::new).unwrap();
        sign_in.handle(Action::Accept, || " someone\n".into()).unwrap();
        sign_in.handle(Action::Right, String::new).unwrap();
        sign_in.type_text("abc d");
        sign_in.backspace();
        sign_in.handle(Action::Accept, || "not pasted".into()).unwrap();
        assert_eq!((sign_in.user.as_str(), sign_in.token.as_str(), sign_in.selected), ("someone", "abc", 0));
        assert!(sign_in.lines().iter().all(|line| !line.contains("abc")));

        let file = std::env::temp_dir().join(format!("eden-deck-signin-{}", std::process::id()));
        sign_in.save_to(&file).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(SignIn::load_from(&file).token, "abc");
        fs::remove_file(file).unwrap();
    }
}
