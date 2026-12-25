//! Reads and edits the handful of Eden settings shown on the dashboard.
//! Eden stores each one as `key\default=false` plus `key=value` inside a `[Section]`.

use std::{fs, io, path::{Path, PathBuf}};

pub struct Setting {
    pub label: &'static str,
    section: &'static str,
    key: &'static str,
    default: &'static str,
    /// (stored value, shown value)
    pub choices: &'static [(&'static str, &'static str)],
}

macro_rules! setting {
    ($label:expr, $section:expr, $key:expr, $default:expr, [$($choice:expr),+]) => {
        Setting { label: $label, section: $section, key: $key, default: $default, choices: &[$($choice),+] }
    };
}

/// Settings before this index are on the Settings tab; the rest are on the Controller tab.
pub const CONTROLLER_FROM: usize = 9;

/// Not one of Eden's keys: whether A/B and X/Y follow their positions on the pad.
const FACE_BUTTONS: &str = "face_buttons";

// Values follow the enums in Eden's `common/settings`.
pub const SETTINGS: &[Setting] = &[
    setting!("Resolution", "Renderer", "resolution_setup", "3",
        [("1", "0.5x"), ("2", "0.75x"), ("3", "1x"), ("5", "1.5x"), ("6", "2x"), ("7", "3x")]),
    setting!("Console mode", "System", "use_docked_mode", "1", [("0", "Handheld"), ("1", "Docked")]),
    setting!("Scaling filter", "Renderer", "scaling_filter", "0",
        [("0", "Nearest"), ("1", "Bilinear"), ("2", "Bicubic"), ("6", "FSR")]),
    setting!("Anti-aliasing", "Renderer", "anti_aliasing", "0", [("0", "Off"), ("1", "FXAA"), ("2", "SMAA")]),
    setting!("V-Sync", "Renderer", "use_vsync", "2", [("0", "Off"), ("1", "Mailbox"), ("2", "On")]),
    setting!("GPU accuracy", "Renderer", "gpu_accuracy", "1", [("0", "Fast"), ("1", "Accurate")]),
    setting!("Async shaders", "Renderer", "use_asynchronous_shaders", "false", [("false", "Off"), ("true", "On")]),
    setting!("Speed limit", "Core", "speed_limit", "100",
        [("50", "50%"), ("75", "75%"), ("100", "100%"), ("150", "150%"), ("200", "200%")]),
    setting!("Volume", "Audio", "volume", "100",
        [("0", "0%"), ("25", "25%"), ("50", "50%"), ("75", "75%"), ("100", "100%"), ("125", "125%"), ("150", "150%")]),
    // Controller tab, for player 1.
    setting!("Controller type", "Controls", "player_0_type", "0",
        [("0", "Pro Controller"), ("1", "Joy-Con pair"), ("2", "Left Joy-Con"), ("3", "Right Joy-Con"), ("4", "Handheld")]),
    setting!("Face buttons", "Controls", FACE_BUTTONS, "unset", [("position", "By position"), ("swapped", "Swapped")]),
    setting!("Vibration", "Controls", "player_0_vibration_enabled", "true", [("false", "Off"), ("true", "On")]),
    setting!("Vibration strength", "Controls", "player_0_vibration_strength", "100",
        [("25", "25%"), ("50", "50%"), ("75", "75%"), ("100", "100%"), ("125", "125%"), ("150", "150%")]),
    setting!("Motion controls", "Controls", "motion_enabled", "true", [("false", "Off"), ("true", "On")]),
];

impl Setting {
    /// The stored value in `ini`, falling back to Eden's default.
    pub fn read<'a>(&self, ini: &'a str) -> &'a str {
        if self.key == FACE_BUTTONS {
            return face_buttons(ini);
        }
        let value = self.stored(ini);
        // Eden writes some switches as numbers.
        match (self.default, value) {
            ("true" | "false", "1") => "true",
            ("true" | "false", "0") => "false",
            _ => value,
        }
    }

    fn stored<'a>(&self, ini: &'a str) -> &'a str {
        let mut in_section = false;
        let mut value = None;
        for line in ini.lines().map(str::trim) {
            if line.starts_with('[') {
                in_section = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) == Some(self.section);
            } else if in_section {
                if let Some((key, found)) = line.split_once('=') {
                    if key == self.key {
                        value = Some(found);
                    } else if key.strip_suffix("\\default") == Some(self.key) && found == "true" {
                        return self.default;
                    }
                }
            }
        }
        value.unwrap_or(self.default)
    }

    /// Shown text for a stored value, including values set in Eden that we do not offer.
    pub fn shown(&self, value: &str) -> String {
        if value == "unset" {
            return "Set up in Eden".into();
        }
        self.choices.iter().find(|c| c.0 == value).map_or_else(|| format!("Custom ({value})"), |c| c.1.into())
    }

    /// Where `value` sits among the choices we offer, if it is one of them.
    pub fn position(&self, value: &str) -> Option<(usize, usize)> {
        self.choices.iter().position(|c| c.0 == value).map(|i| (i, self.choices.len()))
    }

    /// The choice one step left or right of `current`, stopping at the ends.
    pub fn step(&self, current: &str, forward: bool) -> &'static str {
        // There are no buttons to swap until a controller is set up.
        if current == "unset" {
            return "unset";
        }
        let last = self.choices.len() - 1;
        let index = match self.choices.iter().position(|c| c.0 == current) {
            Some(i) if forward => (i + 1).min(last),
            Some(i) => i.saturating_sub(1),
            None => 0,
        };
        self.choices[index].0
    }

    /// Returns `ini` with this setting changed and every other line untouched.
    pub fn write(&self, ini: &str, value: &str) -> String {
        if self.key == FACE_BUTTONS {
            let current = face_buttons(ini);
            return if current == value || current == "unset" { ini.to_string() } else { swap_face_buttons(ini) };
        }
        let default_key = format!("{}\\default", self.key);
        let header = format!("[{}]", self.section);
        let added = [format!("{default_key}=false"), format!("{}={value}", self.key)];
        let mut lines = Vec::new();
        let (mut in_section, mut done) = (false, false);
        for line in ini.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                in_section = trimmed == header;
                lines.push(line.to_string());
                if in_section && !done {
                    lines.extend(added.clone());
                    done = true;
                }
                continue;
            }
            let key = trimmed.split_once('=').map(|(k, _)| k);
            if !(in_section && (key == Some(self.key) || key == Some(default_key.as_str()))) {
                lines.push(line.to_string());
            }
        }
        if !done {
            lines.push(header);
            lines.extend(added);
        }
        lines.join("\n") + "\n"
    }
}

/// Player 1's A binding says which way round the buttons are: the right-hand button of an
/// SDL pad (1) matches the Switch's position, the bottom one (0) means swapped.
pub fn face_buttons(ini: &str) -> &'static str {
    let mut in_section = false;
    for line in ini.lines().map(str::trim) {
        if line.starts_with('[') {
            in_section = line == "[Controls]";
        } else if let (true, Some(binding)) = (in_section, line.strip_prefix("player_0_button_a=")) {
            let mut parts = binding.trim_matches('"').split(',');
            if !parts.clone().any(|p| p == "engine:sdl") {
                break;
            }
            return match parts.find_map(|p| p.strip_prefix("button:")) {
                Some("1") => "position",
                Some("0") => "swapped",
                _ => break,
            };
        }
    }
    "unset"
}

/// Trades player 1's A with B and X with Y, by renaming their lines.
pub fn swap_face_buttons(ini: &str) -> String {
    let mut in_section = false;
    let lines: Vec<String> = ini
        .lines()
        .map(|line| {
            if line.trim().starts_with('[') {
                in_section = line.trim() == "[Controls]";
            }
            for (one, other) in [("a", "b"), ("x", "y")] {
                for (from, to) in [(one, other), (other, one)] {
                    let Some(rest) = line.strip_prefix(&format!("player_0_button_{from}")) else { continue };
                    if in_section && (rest.starts_with('=') || rest.starts_with('\\')) {
                        return format!("player_0_button_{to}{rest}");
                    }
                }
            }
            line.to_string()
        })
        .collect();
    lines.join("\n") + "\n"
}

/// The value of `key` in `[section]`, without quotes.
pub fn raw<'a>(ini: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let header = format!("[{section}]");
    let mut in_section = false;
    ini.lines().map(str::trim).find_map(|line| {
        if line.starts_with('[') {
            in_section = line == header;
        }
        let value = line.strip_prefix(key)?.strip_prefix('=')?;
        in_section.then(|| value.trim_matches('"'))
    })
}

/// Sets several `key=value` lines in `[section]`, replacing any with the same keys.
pub fn set_lines(ini: &str, section: &str, entries: &[(String, String)]) -> String {
    let header = format!("[{section}]");
    let added = entries.iter().map(|(key, value)| format!("{key}={value}"));
    let mut lines = Vec::new();
    let (mut in_section, mut done) = (false, false);
    for line in ini.lines() {
        if line.trim().starts_with('[') {
            in_section = line.trim() == header;
            lines.push(line.to_string());
            if in_section && !done {
                lines.extend(added.clone());
                done = true;
            }
        } else if !(in_section && line.split_once('=').is_some_and(|(k, _)| entries.iter().any(|e| e.0 == k))) {
            lines.push(line.to_string());
        }
    }
    if !done {
        lines.push(header);
        lines.extend(added);
    }
    lines.join("\n") + "\n"
}

/// Applies `changes` (setting index, value) to the file.
pub fn save(path: &Path, changes: &[(usize, &str)]) -> io::Result<()> {
    edit(path, |ini| changes.iter().fold(ini.to_string(), |ini, &(i, value)| SETTINGS[i].write(&ini, value)))
}

/// Eden's "Are you sure you want to close?" would sit unseen behind Eden Deck, which asks
/// for itself. Eden would then be force-killed, so its own question is turned off.
pub fn skip_close_question(path: &Path) -> io::Result<()> {
    const NEVER_ASK: Setting = setting!("", "UI", "confirmStop", "0", [("2", "Never")]);
    edit(path, |ini| if NEVER_ASK.read(ini) == "2" { ini.to_string() } else { NEVER_ASK.write(ini, "2") })
}

/// Tells Eden about folders of games, and folders to load updates and DLC from.
pub fn register_folders(path: &Path, games: &[PathBuf], content: &[PathBuf]) -> io::Result<()> {
    edit(path, |ini| {
        let ini = add_folders(ini, "gamedirs", games);
        add_folders(&ini, "external_content_dirs", content)
    })
}

/// Rewrites Eden's file if `change` alters it, keeping a one-time backup of the original.
pub fn edit(path: &Path, change: impl FnOnce(&str) -> String) -> io::Result<()> {
    let path = fs::canonicalize(path)?; // edit the target if the file is a symlink
    let ini = fs::read_to_string(&path)?;
    let changed = change(&ini);
    if changed == ini {
        return Ok(());
    }
    let backup = path.with_extension("ini.eden-deck.bak");
    if !backup.exists() {
        fs::copy(&path, backup)?;
    }
    let temporary = path.with_extension("ini.eden-deck.tmp");
    fs::write(&temporary, changed)?;
    fs::rename(temporary, path)
}

/// Appends any missing folders to one of the lists Eden keeps in its `[UI]` section,
/// stored as `Paths\\<list>\\size` plus numbered entries.
fn add_folders(ini: &str, list: &str, folders: &[PathBuf]) -> String {
    let prefix = format!("Paths\\{list}\\");
    let size_key = format!("{prefix}size=");
    let mut in_section = false;
    let (mut size, mut known) = (0usize, Vec::new());
    for line in ini.lines().map(str::trim) {
        if line.starts_with('[') {
            in_section = line == "[UI]";
        } else if let (true, Some(entry)) = (in_section, line.strip_prefix(&prefix)) {
            if let Some(value) = entry.strip_prefix("size=") {
                size = value.parse().unwrap_or(0);
            } else if let Some((number, value)) = entry.split_once("\\path=") {
                if number.parse::<usize>().is_ok() {
                    known.push(PathBuf::from(value.trim_matches('"')));
                }
            }
        }
    }
    let mut new: Vec<String> = folders
        .iter()
        .filter(|f| !known.iter().any(|k| k == *f))
        .filter_map(|f| f.to_str())
        .map(String::from)
        .collect();
    if new.is_empty() {
        return ini.to_string();
    }
    // Eden only adds its built-in entries to an empty list, so keep them.
    if list == "gamedirs" && size == 0 {
        new.splice(0..0, ["SDMC", "UserNAND", "SysNAND"].map(String::from));
    }
    let mut added = vec![format!("{size_key}{}", size + new.len())];
    for (i, folder) in new.iter().enumerate() {
        added.push(format!("{prefix}{}\\path={folder}", size + i + 1));
    }

    let mut lines = Vec::new();
    let (mut in_section, mut done) = (false, false);
    for line in ini.lines() {
        if line.trim().starts_with('[') {
            in_section = line.trim() == "[UI]";
            lines.push(line.to_string());
            if in_section && !done {
                lines.append(&mut added);
                done = true;
            }
        } else if !(in_section && line.trim().starts_with(&size_key)) {
            lines.push(line.to_string());
        }
    }
    if !done {
        lines.push("[UI]".into());
        lines.append(&mut added);
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    const INI: &str = "[Audio]\nvolume\\default=true\nvolume=40\n[Renderer]\nresolution_setup\\default=false\nresolution_setup=6\nother=1\n";

    fn find(key: &str) -> &'static Setting {
        SETTINGS.iter().find(|s| s.key == key).unwrap()
    }

    #[test]
    fn reads_values_and_honours_default_flag() {
        assert_eq!(find("resolution_setup").read(INI), "6");
        assert_eq!(find("volume").read(INI), "100");
        assert_eq!(find("use_docked_mode").read(INI), "1");
    }

    #[test]
    fn writes_only_the_target_setting() {
        let changed = find("resolution_setup").write(INI, "2");
        assert_eq!(find("resolution_setup").read(&changed), "2");
        assert!(changed.contains("other=1\n") && changed.contains("volume=40\n"));
        assert_eq!(changed.matches("resolution_setup=").count(), 1);
        let added = find("use_docked_mode").write(INI, "0");
        assert_eq!(find("use_docked_mode").read(&added), "0");
    }

    #[test]
    fn adds_folders_once_and_keeps_eden_entries() {
        let ini = "[UI]\nPaths\\gamedirs\\size=1\nPaths\\gamedirs\\1\\path=/a/\ntheme=dark\n";
        let changed = add_folders(ini, "gamedirs", &["/a".into(), "/b".into()]);
        assert!(changed.contains("size=2\n") && changed.contains("\\2\\path=/b\n") && changed.contains("theme=dark"));
        assert_eq!(changed.matches("size=").count(), 1);
        assert_eq!(add_folders(&changed, "gamedirs", &["/b".into()]), changed);
        let fresh = add_folders("", "gamedirs", &["/b".into()]);
        assert!(fresh.contains("\\1\\path=SDMC") && fresh.contains("\\4\\path=/b") && fresh.contains("size=4"));
    }

    #[test]
    fn swaps_face_buttons_and_reads_numeric_switches() {
        let pad = |n| format!("\"engine:sdl,port:0,guid:03,button:{n}\"");
        let ini = format!(
            "[Controls]\nplayer_0_button_a\\default=false\nplayer_0_button_a={}\nplayer_0_button_b={}\nplayer_0_vibration_enabled=1\n",
            pad(1), pad(0),
        );
        let layout = find(FACE_BUTTONS);
        assert_eq!(layout.read(&ini), "position");
        let swapped = layout.write(&ini, "swapped");
        assert_eq!(layout.read(&swapped), "swapped");
        assert!(swapped.contains("player_0_button_b\\default=false\n"));
        assert_eq!(layout.write(&swapped, "swapped"), swapped);
        assert_eq!(layout.write(&swapped, "position"), ini);
        assert_eq!(layout.read(""), "unset");
        assert_eq!(layout.step("unset", true), "unset");
        assert_eq!(find("player_0_vibration_enabled").read(&ini), "true");
        assert_eq!(SETTINGS[CONTROLLER_FROM].key, "player_0_type");
    }

    #[test]
    fn turns_off_the_close_question_once() {
        let file = std::env::temp_dir().join(format!("eden-deck-ask-{}.ini", std::process::id()));
        fs::write(&file, "[UI]\nconfirmStop\\default=true\nconfirmStop=0\ntheme=dark\n").unwrap();
        skip_close_question(&file).unwrap();
        let changed = fs::read_to_string(&file).unwrap();
        assert_eq!(changed, "[UI]\nconfirmStop\\default=false\nconfirmStop=2\ntheme=dark\n");
        skip_close_question(&file).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), changed);
        fs::remove_file(file.with_extension("ini.eden-deck.bak")).unwrap();
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn stepping_stops_at_the_ends() {
        let resolution = find("resolution_setup");
        assert_eq!(resolution.step("7", true), "7");
        assert_eq!(resolution.step("3", false), "2");
    }
}
