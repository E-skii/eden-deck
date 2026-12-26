//! Reads and edits the handful of Eden settings shown on the dashboard.
//! Eden stores each one as `key\default=false` plus `key=value` inside a `[Section]`.

use crate::hotkeys::Hotkey;
use crate::framegen;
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

/// The table holds the Settings tab, then Performance, then Controller.
pub const PERFORMANCE_FROM: usize = 1;
pub const CONTROLLER_FROM: usize = 22;

const SPEED_LIMIT: &str = "speed_limit";
/// Not a stored number: Eden's speed limiter switched off.
const UNLIMITED: &str = "unlimited";
/// Eden ignores the speed limit while this is off.
const USE_SPEED_LIMIT: Setting = setting!("", "Core", "use_speed_limit", "true", [("false", "Off"), ("true", "On")]);

/// Not one of Eden's keys: whether A/B and X/Y follow their positions on the pad.
const FACE_BUTTONS: &str = "face_buttons";

/// Not one of Eden's keys: a shortcut that sets the resolution and scaling filter together.
pub const FSR_MODE: &str = "fsr_mode";

/// (FSR mode, stored resolution) while the FSR filter is on. 3 is 1x, 2 is 0.75x, 1 is 0.5x.
const FSR_RESOLUTIONS: [(&str, &str); 3] = [("native", "3"), ("quality", "2"), ("performance", "1")];

/// The FSR mode that a resolution and scaling filter add up to.
pub fn fsr_mode(resolution: &str, filter: &str) -> &'static str {
    if filter != "6" {
        return "off";
    }
    FSR_RESOLUTIONS.iter().find(|m| m.1 == resolution).map_or("custom", |m| m.0)
}

/// The resolution and scaling filter to use for an FSR mode, given the current resolution.
pub fn fsr_values(mode: &str, resolution: &'static str) -> (&'static str, &'static str) {
    match FSR_RESOLUTIONS.iter().find(|m| m.0 == mode) {
        Some(found) => (found.1, "6"),
        // Turning FSR off undoes a lowered resolution, which would otherwise just look soft.
        None if matches!(resolution, "1" | "2") => ("3", "1"),
        None => (resolution, "1"),
    }
}

// Values follow the enums in Eden's `common/settings`.
pub const SETTINGS: &[Setting] = &[
    setting!("Volume", "Audio", "volume", "100",
        [("0", "0%"), ("25", "25%"), ("50", "50%"), ("75", "75%"), ("100", "100%"), ("125", "125%"), ("150", "150%")]),
    // Performance tab.
    setting!("Speed limit", "Core", SPEED_LIMIT, "100",
        [("50", "50%"), ("75", "75%"), ("100", "100%"), ("125", "125%"), ("150", "150%"), ("200", "200%"), (UNLIMITED, "Unlimited")]),
    setting!("FSR super resolution", "", FSR_MODE, "off",
        [("off", "Off"), ("native", "Native"), ("quality", "Quality"), ("performance", "Performance")]),
    setting!("Resolution", "Renderer", "resolution_setup", "3",
        [("1", "0.5x"), ("2", "0.75x"), ("3", "1x"), ("5", "1.5x"), ("6", "2x"), ("7", "3x")]),
    setting!("Scaling filter", "Renderer", "scaling_filter", "0",
        [("0", "Nearest"), ("1", "Bilinear"), ("2", "Bicubic"), ("6", "FSR")]),
    setting!("FSR sharpness", "Renderer", "fsr_sharpening_slider", "25",
        [("0", "0%"), ("25", "25%"), ("50", "50%"), ("75", "75%"), ("100", "100%"), ("150", "150%"), ("200", "200%")]),
    setting!("Anti-aliasing", "Renderer", "anti_aliasing", "0", [("0", "Off"), ("1", "FXAA"), ("2", "SMAA")]),
    setting!("Console mode", "System", "use_docked_mode", "1", [("0", "Handheld"), ("1", "Docked")]),
    setting!("V-Sync", "Renderer", "use_vsync", "2", [("0", "Off"), ("1", "Mailbox"), ("2", "On")]),
    setting!("GPU accuracy", "Renderer", "gpu_accuracy", "1", [("0", "Fast"), ("1", "Accurate")]),
    setting!("Async shaders", "Renderer", "use_asynchronous_shaders", "false", [("false", "Off"), ("true", "On")]),
    setting!("VRAM usage", "Renderer", "vram_usage_mode", "0", [("0", "Conservative"), ("1", "Aggressive")]),
    setting!("CPU clock", "System", "fast_cpu_time", "0", [("0", "Normal"), ("1", "Boost"), ("2", "Overclock")]),
    setting!("CPU accuracy", "Cpu", "cpu_accuracy", "0", [("0", "Auto"), ("1", "Accurate"), ("2", "Unsafe")]),
    setting!("Multicore CPU", "Core", "use_multi_core", "true", [("false", "Off"), ("true", "On")]),
    setting!("Disk shader cache", "Renderer", "use_disk_shader_cache", "true", [("false", "Off"), ("true", "On")]),
    setting!("Anisotropic filtering", "Renderer", "max_anisotropy", "0",
        [("0", "Auto"), ("1", "Default"), ("2", "2x"), ("3", "4x"), ("4", "8x"), ("5", "16x")]),
    setting!("ASTC decoding", "Renderer", "accelerate_astc", "1", [("0", "CPU"), ("1", "GPU"), ("2", "CPU async")]),
    setting!("ASTC recompression", "Renderer", "astc_recompression", "0", [("0", "Off"), ("1", "BC1"), ("2", "BC3")]),
    setting!("Reactive flushing", "Renderer", "use_reactive_flushing", "true", [("false", "Off"), ("true", "On")]),
    setting!("Frame generation", framegen::SECTION, "multiplier", "1", [("1", "Off"), ("2", "2x"), ("3", "3x"), ("4", "4x")]),
    setting!("Frame gen detail", framegen::SECTION, "flow_scale", "0.75", [("0.5", "50%"), ("0.75", "75%"), ("1.0", "100%")]),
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
    pub fn key(&self) -> &'static str {
        self.key
    }

    pub fn help(&self) -> &'static str {
        match self.key {
            SPEED_LIMIT => "100% is normal speed. Unlimited removes the cap. This does not add frames if the Deck is already struggling.",
            "fast_cpu_time" => "Raise the emulated CPU clock. Can help some games; others may glitch.",
            "cpu_accuracy" => "Auto suits most games. Unsafe can be faster but may crash or glitch.",
            "use_multi_core" => "Run the emulated CPU cores in parallel. Leave on for performance.",
            "use_disk_shader_cache" => "Keep compiled shaders between sessions to reduce repeat stutter. Leave on.",
            "max_anisotropy" => "Sharpen textures seen at an angle. Higher values use more GPU.",
            "accelerate_astc" => "Where ASTC textures are decoded. GPU is usual; CPU async may reduce stutter.",
            "astc_recompression" => "Compress textures to save video memory, at some loss of quality.",
            "use_reactive_flushing" => "Keeps CPU and GPU memory in step. Off can be faster but may break graphics.",
            "volume" => "Change Eden's game audio volume. This is separate from Eden Deck's interface sounds.",
            FSR_MODE => "Choose FSR scaling. Native uses 1x; Quality and Performance render at lower resolutions.",
            "resolution_setup" => "Set the game's render resolution. Lower values may improve performance but look softer.",
            "scaling_filter" => "Choose how Eden scales the image. FSR is a sharper upscaling filter.",
            "fsr_sharpening_slider" => "Adjust FSR edge sharpness. Strong sharpening can create halos or artifacts.",
            "anti_aliasing" => "Reduce jagged edges. Enabling a filter may reduce performance.",
            "use_docked_mode" => "Choose Eden's Handheld or Docked profile. Docked may use more system resources.",
            "use_vsync" => "Synchronize frames to the display to reduce tearing; disabling it may lower latency.",
            "gpu_accuracy" => "Accurate favors compatibility. Fast can improve performance but may cause rendering issues.",
            "use_asynchronous_shaders" => "Compile shaders in the background to reduce pauses; some games may show temporary glitches.",
            "vram_usage_mode" => "Aggressive uses more GPU memory and may improve performance, but leaves less VRAM available.",
            "multiplier" => "Choose frame-generation multiplier. LSFG setup and Lossless Scaling are required; latency may increase.",
            "flow_scale" => "Adjust frame-generation flow detail. Higher values use more GPU resources.",
            "player_0_type" => "Choose how Eden maps this controller to a virtual controller type.",
            FACE_BUTTONS => "Choose whether button labels follow physical pad positions or the Nintendo layout.",
            "player_0_vibration_enabled" => "Turn controller vibration on or off for player one.",
            "player_0_vibration_strength" => "Set vibration intensity for player one. Higher values use stronger rumble.",
            "motion_enabled" => "Enable or disable motion controls for player one.",
            _ => "Use left/right or the arrows to change this setting. Eden saves the choice automatically.",
        }
    }

    pub fn section(&self) -> &'static str {
        self.section
    }

    /// The stored value in `ini`, falling back to Eden's default.
    pub fn read<'a>(&self, ini: &'a str) -> &'a str {
        if self.key == FACE_BUTTONS {
            return face_buttons(ini);
        }
        if self.key == SPEED_LIMIT && USE_SPEED_LIMIT.read(ini) == "false" {
            return UNLIMITED;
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
        if self.key == SPEED_LIMIT {
            if value == UNLIMITED {
                return USE_SPEED_LIMIT.write(ini, "false");
            }
            return self.write_value(&USE_SPEED_LIMIT.write(ini, "true"), value);
        }
        self.write_value(ini, value)
    }

    fn write_value(&self, ini: &str, value: &str) -> String {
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

/// Eden's name for a stored scaling filter, in the order its shortcut steps through them.
pub fn filter_name(value: &str) -> &'static str {
    value.parse().ok().and_then(|i: usize| FILTERS.get(i)).copied().unwrap_or("Unknown")
}

const FILTERS: [&str; 15] = [
    "Nearest", "Bilinear", "Bicubic", "Gaussian", "Lanczos", "ScaleForce", "FSR", "Area",
    "ZeroTangent", "B-Spline", "Mitchell", "Spline-1", "MMPX", "SGSR", "SGSR Edge",
];

/// What `ini` would say after Eden handles `key`. Eden only saves these when it closes, so
/// this is how the menu follows a running game.
pub fn after_shortcut(ini: &str, key: Hotkey) -> String {
    let (section, name, value) = match key {
        Hotkey::Docked => ("System", "use_docked_mode", flip(ini, "use_docked_mode", "1", "0")),
        Hotkey::GpuMode => ("Renderer", "gpu_accuracy", flip(ini, "gpu_accuracy", "1", "0")),
        Hotkey::SpeedLimit => ("Core", "use_speed_limit", if USE_SPEED_LIMIT.read(ini) == "false" { "true" } else { "false" }.to_string()),
        Hotkey::Filter => {
            let current: usize = by_key("scaling_filter").read(ini).parse().unwrap_or(0);
            ("Renderer", "scaling_filter", ((current + 1) % FILTERS.len()).to_string())
        }
        Hotkey::Screenshot | Hotkey::Mute | Hotkey::VolumeDown | Hotkey::VolumeUp => return ini.to_string(),
    };
    set_lines(ini, section, &[(format!("{name}\\default"), "false".into()), (name.into(), value)])
}

pub fn by_key(key: &str) -> &'static Setting {
    SETTINGS.iter().find(|setting| setting.key == key).expect("a listed setting")
}

fn flip(ini: &str, key: &str, one: &str, other: &str) -> String {
    if by_key(key).read(ini) == one { other } else { one }.to_string()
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

/// Applies `changes` (setting index, value) to Eden's file.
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
    fn follows_edens_shortcuts() {
        let ini = "[Renderer]\nscaling_filter=14\ngpu_accuracy=1\n[System]\nuse_docked_mode=1\n";
        assert_eq!(by_key("scaling_filter").read(&after_shortcut(ini, Hotkey::Filter)), "0");
        assert_eq!(by_key("gpu_accuracy").read(&after_shortcut(ini, Hotkey::GpuMode)), "0");
        assert_eq!(by_key("use_docked_mode").read(&after_shortcut(ini, Hotkey::Docked)), "0");
        let unlimited = after_shortcut(ini, Hotkey::SpeedLimit);
        assert_eq!(USE_SPEED_LIMIT.read(&unlimited), "false");
        assert_eq!(USE_SPEED_LIMIT.read(&after_shortcut(&unlimited, Hotkey::SpeedLimit)), "true");
        assert_eq!((filter_name("6"), filter_name("99")), ("FSR", "Unknown"));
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
    fn fsr_modes_set_resolution_and_filter() {
        for mode in ["native", "quality", "performance"] {
            let (resolution, filter) = fsr_values(mode, "6");
            assert_eq!(fsr_mode(resolution, filter), mode);
        }
        assert_eq!(fsr_values("off", "2"), ("3", "1"));
        assert_eq!(fsr_values("off", "6"), ("6", "1"));
        assert_eq!(fsr_mode("6", "6"), "custom");
    }

    #[test]
    fn choosing_a_speed_turns_the_limiter_back_on() {
        let speed = find(SPEED_LIMIT);
        let off = "[Core]\nuse_speed_limit\\default=false\nuse_speed_limit=false\n";
        assert_eq!(speed.read(off), UNLIMITED);
        let half = speed.write(off, "50");
        assert_eq!(speed.read(&half), "50");
        assert!(half.contains("use_speed_limit=true\n") && !half.contains("use_speed_limit=false"));
        assert_eq!(speed.read(&speed.write(&half, UNLIMITED)), UNLIMITED);
    }

    #[test]
    fn stepping_stops_at_the_ends() {
        let resolution = find("resolution_setup");
        assert_eq!(resolution.step("7", true), "7");
        assert_eq!(resolution.step("3", false), "2");
    }
}
