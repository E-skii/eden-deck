//! Frame generation through lsfg-vk, a Vulkan layer that uses the Lossless Scaling app.
//! Eden's own frame generation exists only on Android.
//!
//! Eden is pointed at a settings file of our own. lsfg-vk reloads it as soon as it changes, so
//! frame generation can be switched while a game runs.

use crate::{config::{config_path, home}, settings::{self, SETTINGS}};
use std::{fs, path::{Path, PathBuf}, process::Command, sync::mpsc, thread};

/// The pretend ini section of the frame generation settings.
pub const SECTION: &str = "FrameGen";
const PROFILE: &str = "Eden Deck";
const LAYER: &str = "vulkan/implicit_layer.d/VkLayer_LSFGVK_frame_generation.json";

pub fn file() -> PathBuf {
    config_path().with_file_name("framegen.ini")
}

/// Whether lsfg-vk (version 2 or later) is installed, for instance by the Decky plugin.
pub fn installed() -> bool {
    [home().join(".local/share"), "/usr/share".into(), "/usr/local/share".into(), "/etc".into()]
        .iter()
        .any(|dir: &PathBuf| dir.join(LAYER).is_file())
}

fn value(saved: &str, key: &str) -> String {
    SETTINGS.iter().find(|s| s.key() == key).map_or_else(String::new, |s| s.read(saved).to_string())
}

/// The settings lsfg-vk reads. A multiplier of 1 is its own "off".
fn lsfg_config(saved: &str, dll: &Path) -> String {
    format!(
        // The lighter model suits the Deck's GPU.
        "version = 2\n\n[global]\ndll = {}\n\n[[profile]]\nname = \"{PROFILE}\"\nmultiplier = {}\nflow_scale = {}\nperformance_mode = true\n",
        toml::Value::String(dll.to_string_lossy().into_owned()),
        value(saved, "multiplier"),
        value(saved, "flow_scale"),
    )
}

/// Rewrites lsfg-vk's file from the saved choice. Written in place, as lsfg-vk watches it.
fn write_lsfg_config(saved: &Path, dll: &Path) -> std::io::Result<PathBuf> {
    let config = saved.with_file_name("lsfg-vk.toml");
    fs::write(&config, lsfg_config(&read(saved), dll))?;
    Ok(config)
}

pub fn read(file: &Path) -> String {
    fs::read_to_string(file).unwrap_or_default()
}

/// The official lsfg-vk build, and its checksum so nothing else is ever installed.
const DOWNLOAD: &str = "https://builds.lsfg-vk.dev/lsfg-vk-2.0.0.tar.xz";
const CHECKSUM: &str = "08bdbdf373a111022df87dac7aa87e3b564bb841f961552e3ca85fea12b5aa74";

/// What is still missing before frame generation can work.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Status {
    #[default]
    NotInstalled,
    NoLosslessScaling,
    /// Lossless Scaling is there, but not the branch lsfg-vk needs.
    WrongBranch,
    Ready,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::NotInstalled => "Install",
            Status::NoLosslessScaling => "Get Lossless Scaling",
            Status::WrongBranch => "Switch beta branch",
            Status::Ready => "Ready",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Status::NotInstalled => "Press A to download and install lsfg-vk.",
            Status::NoLosslessScaling => "Buy and install Lossless Scaling on Steam.",
            Status::WrongBranch => "Lossless Scaling > Properties > Betas > lsfg-vk",
            Status::Ready => "Ready. Choose 2x on the Performance tab.",
        }
    }
}

/// Every Steam library: the main one, plus those Steam lists (such as SD cards).
fn libraries(home: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for root in [".local/share/Steam", ".steam/steam"].map(|dir| home.join(dir)) {
        let listed = read(&root.join("steamapps/libraryfolders.vdf"));
        found.extend(listed.lines().filter_map(|line| {
            let path = line.trim().strip_prefix("\"path\"")?.trim().trim_matches('"');
            Some(PathBuf::from(path))
        }));
        found.push(root);
    }
    found
}

/// The folder of Lossless Scaling, and its `lsfg-vk.dll` if the right branch is installed.
fn lossless_scaling(home: &Path) -> (bool, Option<PathBuf>) {
    let folders: Vec<PathBuf> = libraries(home)
        .iter()
        .map(|library| library.join("steamapps/common/Lossless Scaling"))
        .filter(|folder| folder.is_dir())
        .collect();
    let dll = folders.iter().map(|f| f.join("lsfg-vk.dll")).find(|dll| dll.is_file());
    (!folders.is_empty(), dll)
}

pub fn status() -> Status {
    match (installed(), lossless_scaling(&home())) {
        (false, _) => Status::NotInstalled,
        (true, (false, _)) => Status::NoLosslessScaling,
        (true, (true, None)) => Status::WrongBranch,
        (true, (true, Some(_))) => Status::Ready,
    }
}

pub fn run(program: &str, args: &[&std::ffi::OsStr]) -> bool {
    // Steam's library path can break the system's tools.
    Command::new(program).env_remove("LD_LIBRARY_PATH").args(args).status().is_ok_and(|s| s.success())
}

/// Downloads lsfg-vk into `~/.local`, where Vulkan programs look for layers.
fn download_and_unpack(home: &Path, cache: &Path) -> Result<(), &'static str> {
    let failed = "Download failed. Check your internet.";
    fs::create_dir_all(cache).map_err(|_| failed)?;
    let archive = cache.join("lsfg-vk.tar.xz");
    let fetched = run("curl", &["-fsSL", "--proto", "=https", "--max-time", "180", "-o"].map(AsRef::as_ref).into_iter()
        .chain([archive.as_os_str(), DOWNLOAD.as_ref()])
        .collect::<Vec<_>>());
    if !fetched {
        return Err(failed);
    }
    let sum = Command::new("sha256sum").env_remove("LD_LIBRARY_PATH").arg(&archive).output().map_err(|_| failed)?;
    let genuine = sum.stdout.starts_with(CHECKSUM.as_bytes());
    let target = home.join(".local");
    let unpacked = genuine
        && fs::create_dir_all(&target).is_ok()
        && run("tar", &["-xf".as_ref(), archive.as_os_str(), "-C".as_ref(), target.as_os_str()]);
    let _ = fs::remove_file(&archive);
    match (genuine, unpacked) {
        (false, _) => Err("The download was not the expected file."),
        (true, false) => Err("Could not unpack lsfg-vk."),
        (true, true) => Ok(()),
    }
}

/// Installs in the background.
pub fn install() -> mpsc::Receiver<Result<(), &'static str>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || sender.send(download_and_unpack(&home(), &crate::config::cache_dir().join("eden-deck"))));
    receiver
}

/// Lets lsfg-vk into the Eden about to start, once frame generation has been used and can
/// work. Returns whether it did, which is what allows switching while the game runs.
pub fn configure(command: &mut Command) -> bool {
    let saved = file();
    let Some(dll) = lossless_scaling(&home()).1.filter(|_| installed() && saved.is_file()) else { return false };
    let Ok(config) = write_lsfg_config(&saved, &dll) else { return false };
    command.env_remove("LSFGVK_ENV").env("LSFGVK_CONFIG", config).env("LSFGVK_PROFILE", PROFILE);
    true
}

/// Saves a frame generation setting (index into the table). A running game picks it up.
pub fn save(file: &Path, setting: usize, value: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(file, SETTINGS[setting].write(&read(file), value))?;
    if let Some(dll) = lossless_scaling(&home()).1 {
        write_lsfg_config(file, &dll)?;
    }
    Ok(())
}

pub fn is_frame_gen(setting: &settings::Setting) -> bool {
    setting.section() == SECTION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_lossless_scaling_in_another_library() {
        let home = std::env::temp_dir().join(format!("eden-deck-steam-{}", std::process::id()));
        let main = home.join(".local/share/Steam/steamapps");
        let card = home.join("card");
        let folder = card.join("steamapps/common/Lossless Scaling");
        fs::create_dir_all(&main).unwrap();
        fs::write(main.join("libraryfolders.vdf"), format!("\t\t\"path\"\t\t\"{}\"\n", card.display())).unwrap();
        assert_eq!(lossless_scaling(&home), (false, None));
        fs::create_dir_all(&folder).unwrap();
        assert_eq!(lossless_scaling(&home), (true, None));
        fs::write(folder.join("lsfg-vk.dll"), "x").unwrap();
        assert_eq!(lossless_scaling(&home).1, Some(folder.join("lsfg-vk.dll")));
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn saved_choice_becomes_lsfg_settings() {
        let dir = std::env::temp_dir().join(format!("eden-deck-framegen-{}", std::process::id()));
        let file = dir.join("framegen.ini");
        let dll = Path::new("/games/Lossless \"Scaling\"/lsfg-vk.dll");
        assert!(lsfg_config("", dll).contains("multiplier = 1\n"));
        let multiplier = SETTINGS.iter().position(|s| s.key() == "multiplier").unwrap();
        save(&file, multiplier, "3").unwrap();
        let written = fs::read_to_string(write_lsfg_config(&file, dll).unwrap()).unwrap();
        let parsed: toml::Table = toml::from_str(&written).unwrap();
        assert_eq!(parsed["global"]["dll"].as_str(), dll.to_str());
        assert_eq!(parsed["profile"][0]["multiplier"].as_integer(), Some(3));
        assert_eq!(parsed["profile"][0]["flow_scale"].as_float(), Some(0.75));
        fs::remove_dir_all(dir).unwrap();
    }
}
