//! The GitHub username and token the Update button signs in with.

use crate::{config::config_path, input::Action};
use std::{fs, io::{self, Write}, os::unix::fs::{OpenOptionsExt, PermissionsExt}, path::{Path, PathBuf}};

/// Items on the sign-in screen, two to a row.
pub const USER: usize = 0;
pub const PASTE_USER: usize = 1;
pub const TOKEN: usize = 2;
pub const PASTE_TOKEN: usize = 3;
pub const UPDATE: usize = 4;
pub const CANCEL: usize = 5;

fn path() -> PathBuf {
    config_path().with_file_name("github")
}

#[derive(Default)]
pub struct SignIn {
    pub user: String,
    pub token: String,
    /// The highlighted box or button. A highlighted box takes typing.
    pub selected: usize,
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
            USER | PASTE_USER => Some(&mut self.user),
            TOKEN | PASTE_TOKEN => Some(&mut self.token),
            _ => None,
        }
    }

    pub fn type_text(&mut self, text: &str) {
        if let Some(field) = self.field() {
            field.extend(text.chars().filter(|c| c.is_ascii_graphic()));
        }
    }

    pub fn backspace(&mut self) {
        if let Some(field) = self.field() {
            field.pop();
        }
    }

    pub fn clear(&mut self) {
        if let Some(field) = self.field() {
            field.clear();
        }
    }

    /// Replaces the highlighted row's text. Returns false if there was nothing usable to paste.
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

    /// Tab moves to the next box or button, going round.
    pub fn next(&mut self) {
        self.selected = (self.selected + 1) % (CANCEL + 1);
    }

    /// `clipboard` is only read when a paste button is pressed. The error is shown to the user.
    pub fn handle(&mut self, action: Action, clipboard: impl FnOnce() -> String) -> Result<Option<Choice>, &'static str> {
        match action {
            Action::Up if self.selected >= 2 => self.selected -= 2,
            Action::Down if self.selected <= CANCEL - 2 => self.selected += 2,
            Action::Left if self.selected % 2 == 1 => self.selected -= 1,
            Action::Right if self.selected % 2 == 0 => self.selected += 1,
            Action::Cancel => return Ok(Some(Choice::Cancel)),
            Action::Accept => match self.selected {
                // Enter in a box moves on to the next one.
                USER => self.selected = TOKEN,
                TOKEN => self.selected = UPDATE,
                PASTE_USER | PASTE_TOKEN => {
                    if !self.paste(&clipboard()) {
                        return Err("Nothing to paste. Copy it first, or type it.");
                    }
                }
                UPDATE if self.user.is_empty() != self.token.is_empty() => return Err("Enter both your username and token."),
                UPDATE => return Ok(Some(Choice::Update)),
                _ => return Ok(Some(Choice::Cancel)),
            },
            _ => {}
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pastes_types_and_saves_privately() {
        let mut sign_in = SignIn::default();
        sign_in.type_text("some");
        sign_in.handle(Action::Right, String::new).unwrap();
        sign_in.handle(Action::Accept, || " someone\n".into()).unwrap();
        sign_in.next();
        sign_in.type_text("abc d");
        sign_in.backspace();
        sign_in.handle(Action::Accept, || "not pasted".into()).unwrap();
        assert_eq!((sign_in.user.as_str(), sign_in.token.as_str(), sign_in.selected), ("someone", "abc", UPDATE));
        assert!(matches!(sign_in.handle(Action::Accept, String::new), Ok(Some(Choice::Update))));

        let file = std::env::temp_dir().join(format!("eden-deck-signin-{}", std::process::id()));
        sign_in.save_to(&file).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(SignIn::load_from(&file).token, "abc");
        fs::remove_file(file).unwrap();
    }
}
