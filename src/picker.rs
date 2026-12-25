//! A controller-driven file browser, used to point the launcher at the Eden AppImage.

use crate::{config, input::Action};
use std::{fs, path::{Path, PathBuf}};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Parent,
    Folder,
    AppImage,
}

pub struct Entry {
    pub kind: Kind,
    pub name: String,
    pub path: PathBuf,
}

#[derive(PartialEq, Debug)]
pub enum Picked {
    File(PathBuf),
    Closed,
}

pub struct Picker {
    pub dir: PathBuf,
    pub entries: Vec<Entry>,
    pub selected: usize,
    pub unreadable: bool,
}

impl Picker {
    pub fn open(dir: PathBuf) -> Self {
        let mut picker = Self { dir: PathBuf::new(), entries: Vec::new(), selected: 0, unreadable: false };
        picker.enter(dir);
        picker
    }

    /// Lists folders first, then AppImages. Hidden items and our own AppImage are left out.
    fn enter(&mut self, dir: PathBuf) {
        let read = fs::read_dir(&dir);
        self.unreadable = read.is_err();
        let mut entries: Vec<Entry> = read
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|item| {
                let path = item.path();
                let name = item.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    return None;
                }
                let kind = if path.is_dir() {
                    Kind::Folder
                } else if config::is_appimage(&path) {
                    Kind::AppImage
                } else {
                    return None;
                };
                Some(Entry { kind, name, path })
            })
            .collect();
        entries.sort_by_key(|e| (e.kind != Kind::Folder, e.name.to_lowercase()));
        // SD cards are hard to reach by walking up from home, so list them there.
        if dir == config::home() {
            for card in config::sd_cards() {
                let name = format!("SD card: {}", card.file_name().unwrap_or_default().to_string_lossy());
                entries.push(Entry { kind: Kind::Folder, name, path: card });
            }
        }
        if let Some(parent) = dir.parent() {
            entries.insert(0, Entry { kind: Kind::Parent, name: "Up one folder".into(), path: parent.into() });
        }
        // Coming back up, keep the folder we left selected.
        self.selected = entries.iter().position(|e| e.path == self.dir).unwrap_or(0);
        self.entries = entries;
        self.dir = dir;
    }

    pub fn handle(&mut self, action: Action) -> Option<Picked> {
        let last = self.entries.len().saturating_sub(1);
        match action {
            Action::Up => self.selected = self.selected.saturating_sub(1),
            Action::Down => self.selected = (self.selected + 1).min(last),
            Action::PageUp => self.selected = self.selected.saturating_sub(8),
            Action::PageDown => self.selected = (self.selected + 8).min(last),
            Action::Cancel => match self.dir.parent().map(Path::to_path_buf) {
                // B walks up, and leaves the browser from the home folder.
                Some(parent) if self.dir != config::home() => self.enter(parent),
                _ => return Some(Picked::Closed),
            },
            Action::Accept => {
                let entry = self.entries.get(self.selected)?;
                if entry.kind == Kind::AppImage {
                    return Some(Picked::File(entry.path.clone()));
                }
                let path = entry.path.clone();
                self.enter(path);
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browses_into_folders_and_picks_an_appimage() {
        let root = std::env::temp_dir().join(format!("eden-deck-picker-{}", std::process::id()));
        fs::create_dir_all(root.join("apps")).unwrap();
        for name in ["apps/Eden.AppImage", "apps/eden-deck-x86_64.AppImage", "apps/notes.txt"] {
            fs::write(root.join(name), "").unwrap();
        }
        let mut picker = Picker::open(root.clone());
        picker.handle(Action::Down);
        assert_eq!(picker.handle(Action::Accept), None);
        assert_eq!(picker.entries.len(), 2, "parent and Eden only");
        picker.handle(Action::Down);
        assert_eq!(picker.handle(Action::Accept), Some(Picked::File(root.join("apps/Eden.AppImage"))));
        picker.handle(Action::Cancel);
        assert_eq!(picker.dir, root);
        assert_eq!(picker.entries[picker.selected].name, "apps");
        fs::remove_dir_all(root).unwrap();
    }
}
