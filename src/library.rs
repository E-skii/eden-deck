//! Searches the Deck for games, updates and DLC.

use crate::{config::{self, Game}, nsp::{self, Content}};
use std::{collections::{BTreeSet, HashSet}, fs, path::{Path, PathBuf}};

const MAX_DEPTH: usize = 6;
/// Stops a huge drive from stalling start-up.
const SEARCH_LIMIT: usize = 100_000;
/// Large folders that never hold Switch games.
const SKIP: [&str; 4] = ["steamapps", "SteamLibrary", "node_modules", "compatdata"];

#[derive(Default)]
pub struct Library {
    pub games: Vec<Game>,
    pub updates: usize,
    pub dlc: usize,
    /// Folders Eden should list.
    pub game_folders: Vec<PathBuf>,
    /// Folders Eden should load updates and DLC from. It searches these recursively.
    pub content_folders: Vec<PathBuf>,
}

struct Search {
    found: Library,
    seen: HashSet<PathBuf>,
    game_folders: BTreeSet<PathBuf>,
    content_folders: BTreeSet<PathBuf>,
    budget: usize,
}

/// `preferred` folders are searched first and fully; `broad` ones (home, SD cards) only for
/// NSP and XCI files, leaving out hidden folders and links.
pub fn search(preferred: &[PathBuf], broad: &[PathBuf]) -> Library {
    let mut search = Search {
        found: Library::default(),
        seen: HashSet::new(),
        game_folders: BTreeSet::new(),
        content_folders: BTreeSet::new(),
        budget: SEARCH_LIMIT,
    };
    for dir in preferred {
        search.walk(dir, 0, false);
    }
    for dir in broad {
        search.walk(dir, 0, true);
    }

    let mut found = search.found;
    found.games.sort_by(|a, b| (a.title.to_lowercase(), &a.path).cmp(&(b.title.to_lowercase(), &b.path)));
    found.game_folders = search.game_folders.into_iter().collect();
    // Listed in order, so a parent comes before anything inside it. Loose files directly in
    // home or on a card's root are left out: Eden would search everything underneath.
    for folder in search.content_folders {
        if !broad.contains(&folder) && !found.content_folders.iter().any(|parent| folder.starts_with(parent)) {
            found.content_folders.push(folder);
        }
    }
    found
}

impl Search {
    fn walk(&mut self, dir: &Path, depth: usize, broad: bool) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            if broad {
                if self.budget == 0 {
                    return;
                }
                self.budget -= 1;
            }
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let link = entry.file_type().is_ok_and(|t| t.is_symlink());
            if name.starts_with('.') || (broad && link) {
                continue;
            }
            if path.is_dir() {
                if depth < MAX_DEPTH && !(broad && SKIP.contains(&name.as_ref())) {
                    self.walk(&path, depth + 1, broad);
                }
            } else {
                self.add(dir, path, broad);
            }
        }
    }

    fn add(&mut self, dir: &Path, path: PathBuf, broad: bool) {
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
        let wanted: &[&str] = if broad { &["nsp", "xci"] } else { &["nsp", "xci", "nca", "nro"] };
        if !wanted.contains(&extension.as_str()) {
            return;
        }
        // The same file can be reached twice, through a link or an overlapping folder.
        if !self.seen.insert(fs::canonicalize(&path).unwrap_or_else(|_| path.clone())) {
            return;
        }
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        // A title ID in the name is trusted first, then the ticket inside, then labels.
        let named = config::title_id(&stem);
        let tickets = if named.is_none() && extension == "nsp" { nsp::ticket_ids(&path) } else { Vec::new() };
        let content = named
            .as_deref()
            .map(nsp::from_title_id)
            .or_else(|| nsp::kind(&tickets))
            .unwrap_or_else(|| from_label(&stem));
        let container = matches!(extension.as_str(), "nsp" | "xci");
        match content {
            Content::Game => {
                if container {
                    self.game_folders.insert(dir.to_path_buf());
                }
                let id = named.or_else(|| tickets.into_iter().find(|id| nsp::from_title_id(id) == Content::Game));
                let art = config::find_art(&path, id.as_deref());
                self.found.games.push(Game { title: config::game_title(&stem), path, id, art });
            }
            Content::Update | Content::Dlc => {
                if content == Content::Update {
                    self.found.updates += 1;
                } else {
                    self.found.dlc += 1;
                }
                self.content_folders.insert(dir.to_path_buf());
            }
        }
    }
}

fn from_label(stem: &str) -> Content {
    let lower = stem.to_ascii_lowercase();
    let has = |tags: &[&str]| tags.iter().any(|tag| lower.contains(tag));
    if has(&["[upd]", "[update]", "(upd)", "(update)"]) {
        Content::Update
    } else if has(&["[dlc]", "(dlc)"]) {
        Content::Dlc
    } else {
        Content::Game
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_loose_and_foldered_files_and_sorts_out_extras() {
        let home = std::env::temp_dir().join(format!("eden-deck-search-{}", std::process::id()));
        let ticket = |id: &str| nsp::sample(&[&format!("{id}0000000000000009.tik")]);
        for dir in ["Downloads/Cool Game/update", "steamapps", ".hidden"] {
            fs::create_dir_all(home.join(dir)).unwrap();
        }
        fs::write(home.join("Loose.nsp"), ticket("0100AAA000010000")).unwrap();
        fs::write(home.join("Downloads/Cool Game/Cool.nsp"), ticket("0100BBB000010000")).unwrap();
        fs::write(home.join("Downloads/Cool Game/update/patch.nsp"), ticket("0100BBB000010800")).unwrap();
        fs::write(home.join("Downloads/Cool Game/extra [DLC].nsp"), "").unwrap();
        fs::write(home.join("steamapps/no.nsp"), "").unwrap();
        fs::write(home.join(".hidden/no.nsp"), "").unwrap();

        let found = search(&[], std::slice::from_ref(&home));
        let titles: Vec<_> = found.games.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(titles, ["Cool", "Loose"]);
        assert_eq!(found.games[0].id.as_deref(), Some("0100BBB000010000"));
        assert_eq!((found.updates, found.dlc), (1, 1));
        assert_eq!(found.content_folders, [home.join("Downloads/Cool Game")]);
        assert_eq!(found.game_folders, [home.clone(), home.join("Downloads/Cool Game")]);
        fs::remove_dir_all(home).unwrap();
    }
}
