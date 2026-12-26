//! Eden Deck's preferences, kept separate from Eden's emulator configuration.

use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    UiSounds,
    SoundVolume,
    LaunchLastGame,
    PauseOnQuickAccess,
    ShortcutArtwork,
}

pub const SETTINGS: [Setting; 5] = [
    Setting::UiSounds,
    Setting::SoundVolume,
    Setting::LaunchLastGame,
    Setting::PauseOnQuickAccess,
    Setting::ShortcutArtwork,
];

impl Setting {
    pub fn label(self) -> &'static str {
        match self {
            Setting::UiSounds => "UI sounds",
            Setting::SoundVolume => "Sound volume",
            Setting::LaunchLastGame => "Open last game on launch",
            Setting::PauseOnQuickAccess => "Pause in Quick Access",
            Setting::ShortcutArtwork => "Steam shortcut artwork",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Setting::UiSounds => "Turn Eden Deck's button sounds on or off. Use Sound volume to adjust how loud they are.",
            Setting::SoundVolume => "Set the volume of Eden Deck's interface sounds. Set it to 0% to silence them.",
            Setting::LaunchLastGame => "When enabled, Eden Deck opens your most recently played game instead of the home screen.",
            Setting::PauseOnQuickAccess => "Pause the game while Quick Access is open. Turn this off to keep the game running behind it.",
            Setting::ShortcutArtwork => "Use a game's cover as its Steam shortcut icon when available. This affects new shortcuts.",
        }
    }

    fn choices(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Setting::UiSounds | Setting::LaunchLastGame | Setting::PauseOnQuickAccess | Setting::ShortcutArtwork => {
                &[("false", "Off"), ("true", "On")]
            }
            Setting::SoundVolume => &[("0", "0%"), ("25", "25%"), ("50", "50%"), ("75", "75%"), ("100", "100%")],
        }
    }

    pub fn get(self, prefs: &Preferences) -> &'static str {
        match self {
            Setting::UiSounds => bool_value(prefs.ui_sounds),
            Setting::SoundVolume => match prefs.sound_volume {
                0 => "0",
                25 => "25",
                50 => "50",
                75 => "75",
                _ => "100",
            },
            Setting::LaunchLastGame => bool_value(prefs.launch_last_game),
            Setting::PauseOnQuickAccess => bool_value(prefs.pause_on_quick_access),
            Setting::ShortcutArtwork => bool_value(prefs.shortcut_artwork),
        }
    }

    pub fn shown(self, prefs: &Preferences) -> String {
        self.choices()
            .iter()
            .find(|choice| choice.0 == self.get(prefs))
            .map_or_else(|| "-".into(), |choice| choice.1.into())
    }

    pub fn position(self, prefs: &Preferences) -> Option<(usize, usize)> {
        let value = self.get(prefs);
        self.choices().iter().position(|choice| choice.0 == value).map(|i| (i, self.choices().len()))
    }

    pub fn step(self, prefs: &Preferences, forward: bool) -> &'static str {
        let choices = self.choices();
        let last = choices.len() - 1;
        let at = choices.iter().position(|choice| choice.0 == self.get(prefs)).unwrap_or(0);
        choices[if forward { (at + 1).min(last) } else { at.saturating_sub(1) }].0
    }
}

fn bool_value(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Preferences {
    pub ui_sounds: bool,
    pub sound_volume: u8,
    pub audio_device: Option<String>,
    pub launch_last_game: bool,
    pub pause_on_quick_access: bool,
    pub shortcut_artwork: bool,
    /// Let Eden open the Deck's own controller in Gaming Mode, for its gyro.
    pub deck_gyro: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            ui_sounds: true,
            sound_volume: 50,
            audio_device: None,
            launch_last_game: false,
            pause_on_quick_access: true,
            shortcut_artwork: true,
            deck_gyro: false,
        }
    }
}

impl Preferences {
    pub fn path() -> PathBuf {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".config"))
            .join("eden-deck/preferences.toml")
    }

    pub fn load() -> Result<Self, String> {
        Self::load_from(&Self::path())
    }

    fn load_from(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(content) => toml::from_str(&content).map_err(|error| format!("Eden Deck settings are invalid: {error}")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("Could not read Eden Deck settings: {error}")),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&Self::path())
    }

    fn save_to(&self, path: &Path) -> Result<(), String> {
        let failed = |error: io::Error| format!("Could not save Eden Deck settings: {error}");
        let parent = path.parent().ok_or_else(|| "Invalid Eden Deck settings path.".to_string())?;
        fs::create_dir_all(parent).map_err(failed)?;
        let temporary = path.with_extension(format!("toml.{}.tmp", std::process::id()));
        let content = toml::to_string_pretty(self).map_err(|error| format!("Could not encode Eden Deck settings: {error}"))?;
        fs::write(&temporary, content).map_err(failed)?;
        fs::rename(temporary, path).map_err(failed)
    }

    pub fn set(&mut self, setting: Setting, value: &str) {
        let enabled = value == "true";
        match setting {
            Setting::UiSounds => self.ui_sounds = enabled,
            Setting::SoundVolume => self.sound_volume = value.parse().unwrap_or(50),
            Setting::LaunchLastGame => self.launch_last_game = enabled,
            Setting::PauseOnQuickAccess => self.pause_on_quick_access = enabled,
            Setting::ShortcutArtwork => self.shortcut_artwork = enabled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_and_audio_device_persist_separately_from_eden() {
        let dir = env::temp_dir().join(format!("eden-deck-preferences-{}", std::process::id()));
        let path = dir.join("preferences.toml");
        let mut prefs = Preferences::default();
        assert_eq!(Setting::UiSounds.position(&prefs), Some((1, 2)));
        assert_eq!(Setting::SoundVolume.step(&prefs, true), "75");
        prefs.set(Setting::LaunchLastGame, "true");
        prefs.audio_device = Some("Deck Speakers".into());
        prefs.sound_volume = 75;
        prefs.save_to(&path).unwrap();
        assert_eq!(Preferences::load_from(&path).unwrap(), prefs);
        fs::remove_dir_all(dir).unwrap();
    }
}
