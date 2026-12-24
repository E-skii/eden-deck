//! Reads and edits the handful of Eden settings shown on the dashboard.
//! Eden stores each one as `key\default=false` plus `key=value` inside a `[Section]`.

use std::{fs, io, path::Path};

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
];

impl Setting {
    /// The stored value in `ini`, falling back to Eden's default.
    pub fn read<'a>(&self, ini: &'a str) -> &'a str {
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
        self.choices.iter().find(|c| c.0 == value).map_or_else(|| format!("Custom ({value})"), |c| c.1.into())
    }

    /// Where `value` sits among the choices we offer, if it is one of them.
    pub fn position(&self, value: &str) -> Option<(usize, usize)> {
        self.choices.iter().position(|c| c.0 == value).map(|i| (i, self.choices.len()))
    }

    /// The choice one step left or right of `current`, stopping at the ends.
    pub fn step(&self, current: &str, forward: bool) -> &'static str {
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

/// Applies `changes` (setting index, value) to the file, keeping a one-time backup of the original.
pub fn save(path: &Path, changes: &[(usize, &str)]) -> io::Result<()> {
    let path = fs::canonicalize(path)?; // edit the target if the file is a symlink
    let mut ini = fs::read_to_string(&path)?;
    let backup = path.with_extension("ini.eden-deck.bak");
    if !backup.exists() {
        fs::copy(&path, backup)?;
    }
    for &(index, value) in changes {
        ini = SETTINGS[index].write(&ini, value);
    }
    let temporary = path.with_extension("ini.eden-deck.tmp");
    fs::write(&temporary, ini)?;
    fs::rename(temporary, path)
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
    fn stepping_stops_at_the_ends() {
        let resolution = find("resolution_setup");
        assert_eq!(resolution.step("7", true), "7");
        assert_eq!(resolution.step("3", false), "2");
    }
}
