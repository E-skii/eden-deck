//! Adds a per-game launcher through Steam's own URL handler.

use crate::config::{home, Game};
use std::{
    env, fs,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddResult {
    Added,
    AlreadyAdded,
}

pub fn launcher() -> Result<PathBuf, String> {
    env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| env::current_exe().ok())
        .ok_or_else(|| "Could not find the Eden Deck app to add.".into())
}

fn parse_game_args(args: &[std::ffi::OsString]) -> Result<Option<PathBuf>, String> {
    match args {
        [] => Ok(None),
        [flag, game] if flag == "--launch-game" => Ok(Some(PathBuf::from(game))),
        [flag] if flag == "--launch-game" => Err("Steam shortcut is missing its game path.".into()),
        _ => Err("Unrecognized Eden Deck launch arguments.".into()),
    }
}

pub fn launch_game_arg() -> Result<Option<PathBuf>, String> {
    parse_game_args(&env::args_os().skip(1).collect::<Vec<_>>())
}

fn app_data_dir() -> PathBuf {
    env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share"))
}

fn slug(value: &str) -> String {
    let mut result = String::new();
    let mut separator = false;
    for c in value.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
            result.push(c.to_ascii_lowercase());
            separator = false;
        } else if !separator {
            result.push('-');
            separator = true;
        }
    }
    let trimmed = result.trim_matches(['-', '.', '_']);
    let shortened: String = trimmed.chars().take(40).collect();
    if shortened.is_empty() { "game".into() } else { shortened }
}

fn path_hash(path: &Path) -> u64 {
    path.to_string_lossy().bytes().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

fn launcher_file(game: &Game) -> PathBuf {
    app_data_dir()
        .join("applications/eden-deck")
        .join(format!("{}-{:016x}.desktop", slug(&game.title), path_hash(&game.path)))
}

fn desktop_value(value: &str) -> String {
    value.replace('\\', "\\\\").replace(['\n', '\r', '\t'], " ")
}

fn exec_argument(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('`', "\\`")
        .replace('$', "\\$")
        .replace('%', "%%");
    format!("\"{escaped}\"")
}

fn render_launcher(game: &Game, app: &Path, use_artwork: bool) -> String {
    let mut output = format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec={} --launch-game {}\n",
        desktop_value(&game.title),
        exec_argument(&app.to_string_lossy()),
        exec_argument(&game.path.to_string_lossy()),
    );
    if use_artwork {
        if let Some(art) = game.art.as_ref() {
            output.push_str(&format!("Icon={}\n", desktop_value(&art.to_string_lossy())));
        }
    }
    output.push_str("Terminal=false\nStartupNotify=false\n");
    output
}

fn write_launcher(file: &Path, contents: &str) -> std::io::Result<()> {
    let Some(parent) = file.parent() else {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid launcher path"));
    };
    fs::create_dir_all(parent)?;
    let temporary = file.with_extension(format!("desktop.{}.tmp", std::process::id()));
    fs::write(&temporary, contents)?;
    fs::set_permissions(&temporary, fs::Permissions::from_mode(0o644))?;
    fs::rename(temporary, file)
}

fn shortcut_files() -> Vec<PathBuf> {
    let user_home = home();
    [
        user_home.join(".local/share/Steam/userdata"),
        user_home.join(".steam/steam/userdata"),
        user_home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam/userdata"),
    ]
    .iter()
    .filter_map(|root| fs::read_dir(root).ok())
    .flatten()
    .flatten()
    .map(|user| user.path().join("config/shortcuts.vdf"))
    .collect()
}

fn already_added(target: &Path) -> bool {
    let expected = target.as_os_str().as_encoded_bytes();
    shortcut_files().into_iter().any(|file| {
        fs::read(file).is_ok_and(|bytes| {
            bytes.windows(expected.len() + 1).any(|entry| &entry[..expected.len()] == expected && entry[expected.len()] == 0)
        })
    })
}

fn add_url(target: &Path) -> String {
    let mut encoded = String::new();
    for byte in target.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(*byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("steam://addnonsteamgame/{encoded}")
}

pub fn add(game: &Game, app: &Path, use_artwork: bool) -> Result<AddResult, String> {
    let launcher = launcher_file(game);
    if already_added(&launcher) {
        return Ok(AddResult::AlreadyAdded);
    }
    write_launcher(&launcher, &render_launcher(game, app, use_artwork))
        .map_err(|error| format!("Could not create the Steam shortcut: {error}"))?;
    let sentinel = env::temp_dir().join("addnonsteamgamefile");
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(sentinel)
        .map_err(|error| format!("Could not prepare Steam to add the shortcut: {error}"))?;
    let status = Command::new("steam")
        .arg(add_url(&launcher))
        .status()
        .map_err(|error| format!("Could not contact Steam. Make sure Steam is running: {error}"))?;
    if !status.success() {
        return Err("Steam did not accept the shortcut. Make sure Steam is running.".into());
    }
    Ok(AddResult::Added)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(title: &str, path: &str) -> Game {
        Game { title: title.into(), path: PathBuf::from(path), id: None, art: None }
    }

    #[test]
    fn launch_argument_is_optional_but_checked() {
        assert_eq!(parse_game_args(&[]).unwrap(), None);
        assert_eq!(
            parse_game_args(&["--launch-game".into(), "/games/a.xci".into()]).unwrap(),
            Some(PathBuf::from("/games/a.xci"))
        );
        assert!(parse_game_args(&["--launch-game".into()]).is_err());
        assert!(parse_game_args(&["--other".into()]).is_err());
    }

    #[test]
    fn launcher_encodes_game_paths_and_can_omit_artwork() {
        let mut first = game("A Game: 100%", "/home/deck/Games/a one.xci");
        first.art = Some(PathBuf::from("/covers/a.png"));
        let second = game("A Game: 100%", "/run/media/card/a one.xci");
        let contents = render_launcher(&first, Path::new("/home/deck/Eden Deck.AppImage"), true);
        assert!(contents.contains("Exec=\"/home/deck/Eden Deck.AppImage\" --launch-game \"/home/deck/Games/a one.xci\""));
        assert!(contents.contains("Icon=/covers/a.png"));
        assert!(!render_launcher(&first, Path::new("/home/deck/Eden Deck.AppImage"), false).contains("Icon="));
        assert_ne!(launcher_file(&first), launcher_file(&second));
        assert!(add_url(Path::new("/home/deck/Games/a one.xci")).ends_with("%2Fhome%2Fdeck%2FGames%2Fa%20one.xci"));
    }
}
