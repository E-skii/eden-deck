//! Settings, Eden discovery and game scanning.

use serde::Deserialize;
use std::{env, fs, path::{Path, PathBuf}};

const GAME_EXTENSIONS: [&str; 4] = ["nsp", "xci", "nca", "nro"];
const MAX_DEPTH: usize = 3;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Full path to the Eden AppImage or binary.
    pub eden: Option<PathBuf>,
    /// Eden's qt-config.ini, if it is not in the usual place.
    pub eden_config: Option<PathBuf>,
    /// Extra folders to search for games.
    pub game_dirs: Vec<PathBuf>,
}

#[derive(Clone)]
pub struct Game {
    pub title: String,
    pub path: PathBuf,
    /// Cover image, if one can be found.
    pub art: Option<PathBuf>,
}

fn home() -> PathBuf {
    env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

pub fn config_path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
        .join("eden-deck/config.toml")
}

fn expand(path: &Path) -> PathBuf {
    path.strip_prefix("~").map(|rest| home().join(rest)).unwrap_or_else(|_| path.to_path_buf())
}

impl Config {
    /// A missing file means defaults; a broken one is reported to the user.
    pub fn load() -> Result<Self, String> {
        match fs::read_to_string(config_path()) {
            Ok(text) => toml::from_str(&text).map_err(|e| format!("config.toml is invalid: {}", e.message())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("Cannot read config.toml: {e}")),
        }
    }

    pub fn eden_config_path(&self) -> PathBuf {
        self.eden_config.as_deref().map(expand).unwrap_or_else(|| {
            env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home().join(".config"))
                .join("eden/qt-config.ini")
        })
    }

    pub fn find_eden(&self) -> Option<PathBuf> {
        if let Some(path) = &self.eden {
            return Some(expand(path)).filter(|p| p.is_file());
        }
        let appimage = ["Applications", "Downloads", "Emulation/tools"]
            .iter()
            .filter_map(|dir| fs::read_dir(home().join(dir)).ok())
            .flat_map(|entries| entries.flatten().map(|e| e.path()))
            .filter(|p| p.is_file() && is_eden_appimage(p))
            .max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok());
        appimage.or_else(|| {
            env::split_paths(&env::var_os("PATH")?).map(|d| d.join("eden")).find(|p| p.is_file())
        })
    }

    pub fn scan_games(&self) -> Vec<Game> {
        let mut dirs: Vec<PathBuf> = self.game_dirs.iter().map(|d| expand(d)).collect();
        dirs.push(home().join("Emulation/roms/switch"));
        dirs.push(home().join("Games/switch"));
        // SD cards mount at /run/media/<label> or /run/media/<user>/<label>.
        for first in subdirs(Path::new("/run/media")) {
            for card in subdirs(&first).into_iter().chain([first.clone()]) {
                dirs.push(card.join("Emulation/roms/switch"));
            }
        }
        let mut games = Vec::new();
        for dir in dirs {
            scan_dir(&dir, 0, &mut games);
        }
        games.sort_by(|a, b| (a.title.to_lowercase(), &a.path).cmp(&(b.title.to_lowercase(), &b.path)));
        games.dedup_by(|a, b| a.path == b.path);
        games
    }
}

fn recent_path() -> PathBuf {
    home().join(".local/state/eden-deck/recent")
}

/// Most recently played first.
pub fn load_recent() -> Vec<PathBuf> {
    fs::read_to_string(recent_path()).map(|t| t.lines().map(PathBuf::from).collect()).unwrap_or_default()
}

/// Losing this list is harmless, so write errors are ignored.
pub fn remember(recent: &mut Vec<PathBuf>, game: &Path) {
    recent.retain(|p| p != game);
    recent.insert(0, game.to_path_buf());
    recent.truncate(4);
    let path = recent_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let text: Vec<_> = recent.iter().map(|p| p.to_string_lossy()).collect();
    let _ = fs::write(path, text.join("\n"));
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
}

fn scan_dir(dir: &Path, depth: usize, games: &mut Vec<Game>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() {
            if depth < MAX_DEPTH {
                scan_dir(&path, depth + 1, games);
            }
        } else if let Some(title) = game_title(&path) {
            let art = find_art(&path);
            games.push(Game { title, path, art });
        }
    }
}

/// An image next to the game, one in `covers/`, or the icon Eden cached for its title ID.
pub fn find_art(game: &Path) -> Option<PathBuf> {
    let stem = game.file_stem()?.to_string_lossy();
    let covers = config_path().with_file_name("covers");
    let mut candidates = Vec::new();
    for extension in ["png", "jpg", "jpeg"] {
        candidates.push(game.with_file_name(format!("{stem}.{extension}")));
        candidates.push(covers.join(format!("{stem}.{extension}")));
    }
    if let Some(id) = title_id(&stem) {
        let cache = env::var_os("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".cache"));
        candidates.push(cache.join(format!("eden/game_list/{id}.jpeg")));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// The 16-digit ID in names such as `Game [0100000000010000][v0]`.
fn title_id(stem: &str) -> Option<String> {
    stem.split('[')
        .filter_map(|part| part.split_once(']').map(|(tag, _)| tag))
        .find(|tag| tag.len() == 16 && tag.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_uppercase)
}

fn is_eden_appimage(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    name.starts_with("eden") && name.ends_with(".appimage") && !name.starts_with("eden-deck")
}

/// Display title for a launchable game file, or `None` for anything else (including updates and DLC).
fn game_title(path: &Path) -> Option<String> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if !GAME_EXTENSIONS.contains(&extension.as_str()) {
        return None;
    }
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let lower = stem.to_ascii_lowercase();
    if ["[upd]", "[update]", "[dlc]"].iter().any(|tag| lower.contains(tag)) {
        return None;
    }
    let mut depth = 0u32;
    let title: String = stem
        .chars()
        .filter(|&c| match c {
            '[' => { depth += 1; false }
            ']' => { depth = depth.saturating_sub(1); false }
            _ => depth == 0,
        })
        .collect();
    let title = title.trim();
    Some(if title.is_empty() { stem.clone() } else { title.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_drop_tags_and_skip_non_games() {
        assert_eq!(game_title(Path::new("Cool Game [0100ABC][v0].nsp")).as_deref(), Some("Cool Game"));
        assert_eq!(game_title(Path::new("Cool Game [UPD][v1].nsp")), None);
        assert_eq!(game_title(Path::new("notes.txt")), None);
    }

    #[test]
    fn title_id_comes_from_the_file_name() {
        assert_eq!(title_id("Game [0100abcd00010000][v0]").as_deref(), Some("0100ABCD00010000"));
        assert_eq!(title_id("Game [v0]"), None);
    }

    #[test]
    fn never_mistakes_itself_for_eden() {
        assert!(is_eden_appimage(Path::new("Eden-Linux-v1.AppImage")));
        assert!(!is_eden_appimage(Path::new("eden-deck-x86_64.AppImage")));
    }
}
