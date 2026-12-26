//! Installs SteamDeckGyroDSU (github.com/kmicki/SteamDeckGyroDSU), which serves the Deck's gyro
//! to emulators over the local network protocol Eden already speaks.
//!
//! It needs no password: it lives in the home folder and runs as a user service.

use crate::{config, framegen::run};
use std::{ffi::OsStr, fs, path::Path, process::{Command, Stdio}, sync::mpsc, thread};

/// One release, with its checksum so nothing else is ever installed.
const DOWNLOAD: &str = "https://github.com/kmicki/SteamDeckGyroDSU/releases/download/v2.1.1/SteamDeckGyroDSUSetup.zip";
const CHECKSUM: &str = "7f86426a7131bdafde82ea54e38ba28594732cede24bce4a328d1cc912a08398";

pub fn installed() -> bool {
    let home = config::home();
    home.join("sdgyrodsu/sdgyrodsu").is_file() && home.join(".config/systemd/user/sdgyrodsu.service").is_file()
}

fn download_and_install(home: &Path, cache: &Path) -> Result<(), &'static str> {
    let download_failed = "Download failed. Check your internet.";
    let folder = cache.join("sdgyrodsu");
    fs::create_dir_all(&folder).map_err(|_| download_failed)?;
    let archive = folder.join("setup.zip");
    let args: Vec<&OsStr> = ["-fsSL", "--proto", "=https", "--max-time", "180", "-o"]
        .map(OsStr::new)
        .into_iter()
        .chain([archive.as_os_str(), OsStr::new(DOWNLOAD)])
        .collect();
    if !run("curl", &args) {
        return Err(download_failed);
    }
    let sum = Command::new("sha256sum").env_remove("LD_LIBRARY_PATH").arg(&archive).output().map_err(|_| download_failed)?;
    if !sum.stdout.starts_with(CHECKSUM.as_bytes()) {
        return Err("The download was not the expected file.");
    }
    if !run("unzip", &["-oq".as_ref(), archive.as_os_str(), "-d".as_ref(), folder.as_os_str()]) {
        return Err("Could not unpack the motion server.");
    }
    let failed = "The motion server's installer failed. Try it from Desktop Mode.";
    // Its script expects this folder to exist.
    fs::create_dir_all(home.join(".config/systemd/user")).map_err(|_| failed)?;
    let ran = Command::new("sh")
        .arg(folder.join("SteamDeckGyroDSUSetup/install.sh"))
        .env_remove("LD_LIBRARY_PATH")
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if ran { Ok(()) } else { Err(failed) }
}

/// Installs in the background.
pub fn install() -> mpsc::Receiver<Result<(), &'static str>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || sender.send(download_and_install(&config::home(), &config::cache_dir().join("eden-deck"))));
    receiver
}
