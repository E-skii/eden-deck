//! Reads a gyro for the on-screen test, without disturbing Steam Input or Eden.
//!
//! The Deck's own controller is hidden from SDL in Gaming Mode, so its raw HID reports are read
//! directly. Reading them does not take the device away from anyone else.

use sdl2::sys::{self, SDL_SensorType::SDL_SENSOR_GYRO};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    os::unix::fs::OpenOptionsExt,
};

/// Turning faster than this counts as deliberate movement, in degrees per second.
const MOVEMENT: f32 = 30.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    NoSensor,
    NoData,
    /// Reports arrive, but the motion sensor in them is switched off.
    Off,
    Ready,
    Working,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::NoSensor => "No gyro found",
            Status::NoData => "Waiting for data",
            Status::Off => "Sensor is off",
            Status::Ready => "Move the Deck",
            Status::Working => "Working",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Status::NoSensor => "No Deck sensor or gyro controller could be opened. Run this on the Deck or connect a gyro pad.",
            Status::NoData => "The controller was found but sent nothing yet. Move it, or reopen this page.",
            Status::Off => "Steam has the sensor off. In the Steam controller layout, give Gyro a behaviour, then check again.",
            Status::Ready => "Tilt and turn the controller. The numbers below should change.",
            Status::Working => "Eden Deck can read the gyro. Turn on both switches below, then restart the game.",
        }
    }
}

enum Source {
    Pad(*mut sys::SDL_GameController),
    Deck(Vec<File>),
    None,
}

pub struct Gyro {
    source: Source,
    pub instance: Option<u32>,
    /// Pitch, yaw and roll in degrees per second.
    pub rate: [f32; 3],
    received: bool,
    live: bool,
    moved: bool,
}

/// Pitch, yaw and roll from a Deck input report, and whether its motion sensor is on.
fn deck_report(report: &[u8]) -> Option<([f32; 3], bool)> {
    if report.len() < 36 || report[..3] != [1, 0, 9] {
        return None;
    }
    let value = |at: usize| i16::from_le_bytes([report[at], report[at + 1]]);
    // Bytes 24..30 are the accelerometer, which reads gravity whenever the sensor is on.
    let live = (24..36).step_by(2).any(|at| value(at) != 0);
    let degrees = |at: usize| f32::from(value(at)) * 2000.0 / 32767.0;
    Some(([degrees(30), degrees(34), -degrees(32)], live))
}

/// Acceleration in g and rotation in degrees per second, in the motion-server protocol's axes
/// (the same mapping as SteamDeckGyroDSU).
#[derive(Debug, PartialEq)]
pub struct Motion {
    pub accel: [f32; 3],
    pub gyro: [f32; 3],
}

pub fn deck_motion(report: &[u8]) -> Option<Motion> {
    if report.len() < 36 || report[..3] != [1, 0, 9] {
        return None;
    }
    let value = |at: usize| f32::from(i16::from_le_bytes([report[at], report[at + 1]]));
    let g = |at: usize| value(at) / 16384.0;
    let turn = |at: usize| value(at) / 16.0;
    Some(Motion { accel: [-g(24), -g(28), g(26)], gyro: [turn(30), -turn(34), turn(32)] })
}

/// Every raw HID interface of the built-in controller; only one of them reports motion.
pub fn deck_devices() -> Vec<File> {
    fs::read_dir("/sys/class/hidraw")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            fs::read_to_string(entry.path().join("device/uevent"))
                .is_ok_and(|text| text.to_ascii_uppercase().contains(":000028DE:00001205"))
        })
        .filter_map(|entry| {
            let path = std::path::Path::new("/dev").join(entry.file_name());
            OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()
        })
        .collect()
}

impl Gyro {
    /// Uses the controller in hand if SDL can see its gyro, or else the Deck's own.
    pub fn open(instance: Option<u32>) -> Self {
        // SAFETY: SDL returns null for a controller that is not open.
        let pad = instance.map(|id| unsafe { sys::SDL_GameControllerFromInstanceID(id as i32) });
        let pad = pad.filter(|&raw| {
            !raw.is_null()
                // SAFETY: `raw` was just checked and SDL is still on this thread.
                && unsafe {
                    sys::SDL_GameControllerHasSensor(raw, SDL_SENSOR_GYRO) == sys::SDL_bool::SDL_TRUE
                        && sys::SDL_GameControllerSetSensorEnabled(raw, SDL_SENSOR_GYRO, sys::SDL_bool::SDL_TRUE) == 0
                }
        });
        let source = match pad {
            Some(raw) => Source::Pad(raw),
            None => match deck_devices() {
                devices if devices.is_empty() => Source::None,
                devices => Source::Deck(devices),
            },
        };
        Self { source, instance, rate: [0.0; 3], received: false, live: false, moved: false }
    }

    pub fn poll(&mut self) {
        match &mut self.source {
            Source::Pad(raw) => {
                let mut data = [0.0f32; 3];
                // SAFETY: the owner drops this reader when the controller changes, and SDL keeps
                // the handle until the controller is closed.
                if unsafe { sys::SDL_GameControllerGetSensorData(*raw, SDL_SENSOR_GYRO, data.as_mut_ptr(), 3) } == 0 {
                    self.rate = data.map(f32::to_degrees);
                    self.received = true;
                    self.live = true;
                }
            }
            Source::Deck(devices) => {
                let mut report = [0u8; 64];
                for device in devices {
                    // Bounded, so a fast sender cannot hold up the screen.
                    for _ in 0..256 {
                        let Ok(length) = device.read(&mut report) else { break };
                        if length == 0 {
                            break;
                        }
                        if let Some((rate, live)) = deck_report(&report[..length]) {
                            (self.rate, self.live, self.received) = (rate, live, true);
                        }
                    }
                }
            }
            Source::None => {}
        }
        self.moved |= self.live && self.rate.iter().any(|r| r.abs() > MOVEMENT);
    }

    pub fn status(&self) -> Status {
        match self.source {
            Source::None => Status::NoSensor,
            _ if !self.received => Status::NoData,
            _ if !self.live => Status::Off,
            _ if self.moved => Status::Working,
            _ => Status::Ready,
        }
    }

    pub fn reset(&mut self) {
        self.moved = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_axes_for_the_motion_server() {
        let mut report = [0u8; 64];
        report[..3].copy_from_slice(&[1, 0, 9]);
        report[26..28].copy_from_slice(&16384i16.to_le_bytes());
        report[34..36].copy_from_slice(&160i16.to_le_bytes());
        let motion = deck_motion(&report).unwrap();
        assert_eq!((motion.accel[2], motion.gyro[1]), (1.0, -10.0));
    }

    #[test]
    fn reads_deck_reports() {
        let mut report = [0u8; 64];
        report[..3].copy_from_slice(&[1, 0, 9]);
        assert_eq!(deck_report(&report), Some(([0.0, 0.0, -0.0], false)));
        report[30..32].copy_from_slice(&16384i16.to_le_bytes());
        let (rate, live) = deck_report(&report).unwrap();
        assert!(live && (rate[0] - 1000.0).abs() < 1.0);
        report[2] = 1;
        assert_eq!(deck_report(&report), None);
        assert_eq!(deck_report(&report[..10]), None);
    }
}
