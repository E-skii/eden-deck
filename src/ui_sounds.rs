//! Synthesized interface sounds with configurable output-device selection.

use crate::{input::Action, preferences::Preferences};
use sdl2::{audio::{AudioQueue, AudioSpecDesired}, AudioSubsystem};
use std::f32::consts::PI;

const RATE: f32 = 44_100.0;

pub struct Player {
    audio: Option<AudioSubsystem>,
    queue: Option<AudioQueue<f32>>,
    device_names: Vec<String>,
}

impl Player {
    pub fn new(audio: Option<AudioSubsystem>, preferred: Option<&str>) -> (Self, Option<String>) {
        let mut player = Self { audio, queue: None, device_names: Vec::new() };
        player.refresh_devices();
        let Some(audio) = player.audio.as_ref() else {
            return (player, Some("Audio setup is unavailable on this system.".into()));
        };

        match open_queue(audio, preferred) {
            Ok(queue) => {
                queue.resume();
                player.queue = Some(queue);
                (player, None)
            }
            Err(error) if preferred.is_some() => match open_queue(audio, None) {
                Ok(queue) => {
                    queue.resume();
                    player.queue = Some(queue);
                    (player, Some(format!("Could not open the saved audio output; using the system default. {error}")))
                }
                Err(default_error) => (player, Some(format!("Could not open audio output: {default_error}"))),
            },
            Err(error) => (player, Some(format!("Could not open audio output: {error}"))),
        }
    }

    pub fn outputs(&self) -> Vec<Option<String>> {
        std::iter::once(None).chain(self.device_names.iter().cloned().map(Some)).collect()
    }

    pub fn refresh_devices(&mut self) {
        let count = self.audio.as_ref().and_then(|audio| audio.num_audio_playback_devices()).unwrap_or(0);
        self.device_names = (0..count)
            .filter_map(|index| self.audio.as_ref()?.audio_playback_device_name(index).ok())
            .collect();
        self.device_names.sort();
        self.device_names.dedup();
    }

    pub fn set_device(&mut self, device: Option<&str>) -> Result<(), String> {
        let Some(audio) = &self.audio else {
            return Err("Audio subsystem is unavailable.".into());
        };
        let queue = open_queue(audio, device)?;
        queue.resume();
        self.queue = Some(queue);
        Ok(())
    }

    pub fn play(&self, action: Action, prefs: &Preferences) {
        if !prefs.ui_sounds || prefs.sound_volume == 0 {
            return;
        }
        let (frequency, milliseconds) = match action {
            Action::Up | Action::Down | Action::Left | Action::Right | Action::PageUp | Action::PageDown => (520.0, 24.0),
            Action::Accept | Action::Manage => (760.0, 42.0),
            Action::Cancel => (360.0, 32.0),
            Action::Menu | Action::Settings => (620.0, 48.0),
        };
        let gain = f32::from(prefs.sound_volume.min(100)) / 100.0 * 0.14;
        self.enqueue(frequency, milliseconds, gain);
    }

    pub fn test(&self) -> Result<(), String> {
        if self.queue.is_none() {
            return Err("No audio output is available. Select a connected output device first.".into());
        }
        self.enqueue(740.0, 110.0, 0.12);
        Ok(())
    }

    fn enqueue(&self, frequency: f32, milliseconds: f32, gain: f32) {
        if let Some(queue) = &self.queue {
            let samples = tone_samples(frequency, milliseconds, gain);
            let _ = queue.queue_audio(&samples);
        }
    }
}

fn open_queue(audio: &AudioSubsystem, device: Option<&str>) -> Result<AudioQueue<f32>, String> {
    let spec = AudioSpecDesired { freq: Some(RATE as i32), channels: Some(1), samples: Some(512) };
    audio.open_queue(device, &spec)
}

fn tone_samples(frequency: f32, milliseconds: f32, gain: f32) -> Vec<f32> {
    let count = (RATE * milliseconds / 1000.0) as usize;
    (0..count)
        .map(|i| {
            let phase = i as f32 / count as f32;
            (2.0 * PI * frequency * i as f32 / RATE).sin() * (PI * phase).sin().powi(2) * gain
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tone_is_bounded_and_ends_smoothly() {
        let samples = tone_samples(740.0, 110.0, 0.12);
        assert!(samples.len() > 4000);
        assert!(samples.first().unwrap().abs() < 0.001);
        assert!(samples.last().unwrap().abs() < 0.001);
        assert!(samples.iter().all(|sample| sample.abs() <= 0.121));
    }
}
