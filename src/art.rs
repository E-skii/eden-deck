//! Downloads cover art for games that have none.
//!
//! The community `titledb` list gives each game's ID, name and official eShop icon. It is
//! downloaded once and matched here, so game names are never sent anywhere.

use crate::config::{cache_dir, Game};
use serde::Deserialize;
use std::{collections::HashMap, fs, path::{Path, PathBuf}, process::Command, sync::mpsc, thread, time::Duration};

const TITLE_LIST: &str = "https://raw.githubusercontent.com/blawar/titledb/master/US.en.json";
/// How old the saved list must be before a game missing from it is worth another download.
const STALE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// A game that got art, and where the image is; or why art could not be downloaded.
pub type Update = Result<(PathBuf, PathBuf), String>;

#[derive(Deserialize)]
struct Entry {
    id: Option<String>,
    name: Option<String>,
    #[serde(rename = "iconUrl")]
    icon: Option<String>,
}

#[derive(Default)]
struct Titles {
    by_id: HashMap<String, String>,
    by_name: HashMap<String, String>,
}

impl Titles {
    /// Reads the saved `id <tab> name <tab> url` lines.
    fn parse(saved: &str) -> Self {
        let mut titles = Self::default();
        for line in saved.lines() {
            let mut fields = line.split('\t');
            let (Some(id), Some(name), Some(url)) = (fields.next(), fields.next(), fields.next()) else { continue };
            titles.by_id.insert(id.to_string(), url.to_string());
            titles.by_name.entry(simplify(name)).or_insert_with(|| url.to_string());
        }
        titles
    }

    /// The ID is exact. A name must match completely, as wrong art is worse than none.
    fn icon(&self, id: Option<&str>, name: &str) -> Option<&str> {
        id.and_then(|id| self.by_id.get(id))
            .or_else(|| self.by_name.get(&simplify(name)).filter(|_| !simplify(name).is_empty()))
            .map(String::as_str)
    }
}

/// Reduces a name to its letters and numbers, without `(region)` notes or version numbers.
fn simplify(name: &str) -> String {
    let mut depth = 0u32;
    let outside: String = name
        .chars()
        .filter(|&c| match c {
            '(' => { depth += 1; false }
            ')' => { depth = depth.saturating_sub(1); false }
            _ => depth == 0,
        })
        .collect::<String>()
        .to_lowercase();
    outside
        .split([' ', '_', '-'])
        .filter(|word| !word.strip_prefix('v').is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit())))
        .flat_map(str::chars)
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c {
            'é' | 'è' | 'ê' => 'e',
            'ō' | 'ô' | 'ö' => 'o',
            'ū' | 'ü' => 'u',
            _ => c,
        })
        .collect()
}

/// The list of games, one saved line each, from the downloaded JSON.
fn compact(json: &str) -> Option<String> {
    let entries: HashMap<String, Entry> = serde_json::from_str(json).ok()?;
    let lines: String = entries
        .values()
        .filter_map(|e| {
            let (id, name, icon) = (e.id.as_ref()?, e.name.as_ref()?, e.icon.as_ref()?);
            let game = id.ends_with("000") && icon.starts_with("https://");
            game.then(|| format!("{id}\t{}\t{icon}\n", name.replace(['\t', '\n'], " ")))
        })
        .collect();
    (!lines.is_empty()).then_some(lines)
}

/// Where a downloaded image for this game is kept.
pub fn saved_path(game: &Path) -> Option<PathBuf> {
    let mut name = game.file_stem()?.to_os_string();
    name.push(".jpg");
    Some(cache_dir().join("eden-deck/art").join(name))
}

/// Saves `url` to `to`, leaving nothing half-written behind.
fn download(url: &str, to: &Path) -> Option<()> {
    fs::create_dir_all(to.parent()?).ok()?;
    let part = to.with_extension(format!("part{}", std::process::id()));
    // Steam's library path can break the system's curl.
    let ok = Command::new("curl")
        .env_remove("LD_LIBRARY_PATH")
        .args(["-fsSL", "--compressed", "--proto", "=https", "--connect-timeout", "10", "--max-time", "180", "-o"])
        .arg(&part)
        .args(["--", url])
        .status()
        .is_ok_and(|status| status.success());
    if ok {
        fs::rename(&part, to).ok()
    } else {
        let _ = fs::remove_file(part);
        None
    }
}

fn refresh(list: &Path) -> Option<String> {
    let json = list.with_extension("json");
    download(TITLE_LIST, &json)?;
    let lines = fs::read_to_string(&json).ok().and_then(|text| compact(&text));
    let _ = fs::remove_file(json);
    let lines = lines?;
    fs::write(list, &lines).ok()?;
    Some(lines)
}

/// Looks for art for every game without any, in the background.
pub fn fetch(games: &[Game]) -> mpsc::Receiver<Update> {
    let (sender, receiver) = mpsc::channel();
    let wanted: Vec<(PathBuf, Option<String>, String)> =
        games.iter().filter(|g| g.art.is_none()).map(|g| (g.path.clone(), g.id.clone(), g.title.clone())).collect();
    if !wanted.is_empty() {
        thread::spawn(move || run(&wanted, &sender));
    }
    receiver
}

fn run(wanted: &[(PathBuf, Option<String>, String)], sender: &mpsc::Sender<Update>) {
    let list = cache_dir().join("eden-deck/titles.tsv");
    let mut titles = fs::read_to_string(&list).ok().map(|saved| Titles::parse(&saved));
    let old = fs::metadata(&list).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > STALE);
    let missing = |t: &Titles| wanted.iter().any(|(_, id, name)| t.icon(id.as_deref(), name).is_none());
    if titles.as_ref().is_none_or(|t| old && missing(t)) {
        if let Some(lines) = refresh(&list) {
            titles = Some(Titles::parse(&lines));
        }
    }
    let failed = "Could not download game art. Check your internet, then Rescan.";
    let Some(titles) = titles else {
        let _ = sender.send(Err(failed.into()));
        return;
    };
    for (game, id, name) in wanted {
        let (Some(url), Some(to)) = (titles.icon(id.as_deref(), name), saved_path(game)) else { continue };
        let update = download(url, &to).map(|()| (game.clone(), to)).ok_or_else(|| failed.into());
        let stop = update.is_err();
        // Nobody listening means a newer search has taken over.
        if sender.send(update).is_err() || stop {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_by_id_then_by_whole_name() {
        let json = r#"{
            "1": {"id": "0100AAA000010000", "name": "Pokémon: Cool™ Game", "iconUrl": "https://a", "size": 1},
            "2": {"id": "0100AAA000010800", "name": "Update", "iconUrl": "https://b"},
            "3": {"id": null, "name": null}
        }"#;
        let titles = Titles::parse(&compact(json).unwrap());
        assert_eq!(titles.icon(Some("0100AAA000010000"), "anything"), Some("https://a"));
        assert_eq!(titles.icon(None, "Pokemon_Cool_Game (USA) v1.0.2"), Some("https://a"));
        assert_eq!(titles.icon(None, "Pokemon Cool"), None);
        assert_eq!(titles.icon(None, "Update"), None);
    }
}
