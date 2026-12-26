//! Points Eden's player 1 at the controller actually in your hands.
//!
//! Eden ties every binding to one controller ID. Steam Input presents a different controller
//! from the one Desktop Mode sees, so a setup made in one place does nothing in the other.

use crate::{config::config_path, settings};
use std::{env, fs, io, path::{Path, PathBuf}, process::Command};

/// A connected controller, with the Eden bindings that suit it.
#[derive(Clone, PartialEq, Debug)]
pub struct Pad {
    pub name: String,
    /// SDL's number for the open controller.
    pub instance: u32,
    /// The controller ID as Eden writes it.
    pub guid: String,
    pub port: usize,
    /// (Eden key without the player prefix, SDL input such as `button:1`)
    pub inputs: Vec<(&'static str, String)>,
    /// Where motion comes from, as (port, controller ID). Not always the pad giving the buttons.
    pub motion: Option<(usize, String)>,
}

/// What to do with player 1 before a game starts.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Setup {
    /// Keep Eden's setup if it is for this controller, otherwise set this controller up.
    #[default]
    Automatic,
    LeaveAlone,
    /// One of the input profiles saved in Eden.
    Profile(String),
}

impl Setup {
    pub fn label(&self) -> &str {
        match self {
            Setup::Automatic => "Automatic",
            Setup::LeaveAlone => "Leave as is",
            Setup::Profile(name) => name,
        }
    }

    pub fn choices(eden_ini: &Path) -> Vec<Setup> {
        let mut profiles: Vec<String> = fs::read_dir(eden_ini.with_file_name("input"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "ini"))
            .filter_map(|p| Some(p.file_stem()?.to_str()?.to_string()))
            .collect();
        profiles.sort();
        [Setup::Automatic, Setup::LeaveAlone].into_iter().chain(profiles.into_iter().map(Setup::Profile)).collect()
    }

    fn file() -> PathBuf {
        config_path().with_file_name("controls")
    }

    pub fn load() -> Self {
        match fs::read_to_string(Self::file()).unwrap_or_default().trim() {
            "" | "auto" => Setup::Automatic,
            "keep" => Setup::LeaveAlone,
            other => Setup::Profile(other.strip_prefix("profile:").unwrap_or(other).to_string()),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let text = match self {
            Setup::Automatic => "auto".to_string(),
            Setup::LeaveAlone => "keep".to_string(),
            Setup::Profile(name) => format!("profile:{name}"),
        };
        let file = Self::file();
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(file, text)
    }
}

/// Eden's name for the motion server on this machine (127.0.0.1:26760).
const SERVER_MOTION: &str = "engine:cemuhookudp,guid:0000000000000000000000007f000001,port:26760,pad:0,motion:0";

/// Eden's spelling of an SDL controller ID: hex, with the checksum of the name cleared.
pub fn eden_guid(mut guid: [u8; 16]) -> String {
    guid[2] = 0;
    guid[3] = 0;
    guid.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Returns `ini` with player 1 set up as `setup` asks.
fn apply(ini: &str, setup: &Setup, profile: &str, pad: Option<&Pad>, server: bool) -> String {
    let lines: Vec<(String, String)> = match (setup, pad) {
        (Setup::Profile(_), _) => profile
            .lines()
            .filter_map(|line| line.trim().split_once('='))
            .filter(|(key, _)| ["button_", "lstick", "rstick", "motion", "type", "vibration_"].iter().any(|k| key.starts_with(k)))
            .map(|(key, value)| (format!("player_0_{key}"), value.to_string()))
            .collect(),
        (Setup::Automatic, Some(pad)) => {
            let current = settings::raw(ini, "Controls", "player_0_button_a").unwrap_or_default();
            // Already bound to this controller: keep any changes made to it in Eden.
            let mut lines: Vec<(String, String)> = Vec::new();
            if !current.contains(&format!("guid:{}", pad.guid)) {
                let device = format!("engine:sdl,port:{},guid:{}", pad.port, pad.guid);
                for (key, input) in &pad.inputs {
                    lines.extend(binding(key, &format!("{device},{input}")));
                }
                lines.push(("player_0_connected\\default".into(), "false".into()));
                lines.push(("player_0_connected".into(), "true".into()));
            }
            lines.extend(motion_lines(ini, pad, server));
            lines
        }
        _ => return ini.to_string(),
    };
    if lines.is_empty() {
        return ini.to_string();
    }
    let changed = settings::set_lines(ini, "Controls", &lines);
    // A new controller keeps the chosen A/B and X/Y arrangement.
    if *setup == Setup::Automatic && settings::face_buttons(ini) == "swapped" {
        settings::swap_face_buttons(&changed)
    } else {
        changed
    }
}

fn binding(key: &str, value: &str) -> [(String, String); 2] {
    let key = format!("player_0_{key}");
    [(format!("{key}\\default"), "false".into()), (key, format!("\"{value}\""))]
}

/// Motion bindings that need changing. A motion server (cemuhook) chosen in Eden is kept.
fn motion_lines(ini: &str, pad: &Pad, server: bool) -> Vec<(String, String)> {
    let wanted = match &pad.motion {
        // A gyro in the controller being held comes first.
        Some((port, guid)) if !server || *guid == pad.guid => format!("engine:sdl,motion:0,port:{port},guid:{guid}"),
        _ if server => SERVER_MOTION.to_string(),
        _ => return Vec::new(),
    };
    ["motionleft", "motionright"]
        .into_iter()
        .filter(|key| {
            let current = settings::raw(ini, "Controls", &format!("player_0_{key}")).unwrap_or_default();
            !current.contains("engine:cemuhookudp") && current.trim_matches('"') != wanted
        })
        .flat_map(|key| binding(key, &wanted))
        .collect()
}

/// The ID Eden gives the Deck's own controller, built from its USB revision.
fn deck_guid(revision: u16) -> String {
    let [low, high] = revision.to_le_bytes();
    eden_guid([3, 0, 0, 0, 0xde, 0x28, 0, 0, 0x05, 0x12, 0, 0, low, high, b'h', 0])
}

/// The Deck's built-in controller, which Steam Input hides from programs.
fn built_in_deck() -> Option<String> {
    fs::read_dir("/sys/bus/usb/devices").ok()?.flatten().find_map(|device| {
        let read = |name: &str| fs::read_to_string(device.path().join(name)).ok();
        if read("idVendor")?.trim() != "28de" || read("idProduct")?.trim() != "1205" {
            return None;
        }
        u16::from_str_radix(read("bcdDevice")?.trim(), 16).ok().map(deck_guid)
    })
}

/// Steam Input's virtual gamepad (Valve 28de:11ff), which has no motion sensors.
fn is_steam_pad(guid: &str) -> bool {
    guid.get(8..12) == Some("de28") && guid.get(16..20) == Some("ff11")
}

/// Steam's list of controllers to ignore, without the Deck's own.
fn without_deck(list: &str) -> String {
    list.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty() && !entry.eq_ignore_ascii_case("0x28de/0x1205"))
        .collect::<Vec<_>>()
        .join(",")
}

/// Whether Eden opened any controller with a gyro the last time it ran, from its log.
pub fn eden_saw_gyro(log: &str) -> Option<bool> {
    let mut seen = log.lines().filter(|line| line.contains("Controller motion capabilities:")).peekable();
    seen.peek()?;
    Some(seen.any(|line| line.contains("gyro=true")))
}

/// Where Eden writes its log, which depends on where its settings file is.
pub fn eden_log(ini: &Path) -> PathBuf {
    let portable = ini.parent().and_then(Path::parent).filter(|dir| dir.file_name().is_some_and(|n| n == "user"));
    portable
        .map(Path::to_path_buf)
        .unwrap_or_else(|| {
            env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| crate::config::home().join(".local/share"))
                .join("eden")
        })
        .join("log/eden_log.txt")
}

/// What player 1's motion is bound to in Eden's file.
pub fn motion_source(ini: &str) -> &'static str {
    let binding = settings::raw(ini, "Controls", "player_0_motionleft").unwrap_or_default();
    if binding.contains("engine:cemuhookudp") {
        "Motion server"
    } else if !binding.contains("engine:sdl") {
        "Not set"
    } else if binding.contains("de28000005120000") {
        "Deck sensor"
    } else {
        "Controller"
    }
}

/// Lets Eden open the Deck's controller for its gyro, next to Steam's virtual gamepad.
pub fn reveal_motion(command: &mut Command) {
    // Needed even if Steam hides nothing, in case its environment switched the driver off.
    command.env("SDL_JOYSTICK_HIDAPI_STEAMDECK", "1");
    let Ok(mut list) = env::var("SDL_GAMECONTROLLER_IGNORE_DEVICES") else { return };
    if let Some(file) = list.strip_prefix('@') {
        list = fs::read_to_string(file).unwrap_or_default().replace('\n', ",");
    }
    let kept = without_deck(&list);
    if kept.split(',').count() < list.split(',').filter(|e| !e.trim().is_empty()).count() {
        command.env("SDL_GAMECONTROLLER_IGNORE_DEVICES", kept);
    }
}

/// Prepares Eden's file before a game. Only call this while Eden is closed.
pub fn prepare(eden_ini: &Path, setup: &Setup, pad: Option<&Pad>, server: bool) -> io::Result<()> {
    let profile = match setup {
        Setup::Profile(name) => fs::read_to_string(eden_ini.with_file_name("input").join(format!("{name}.ini")))?,
        _ => String::new(),
    };
    settings::edit(eden_ini, |ini| apply(ini, setup, &profile, pad, server))
}

/// Reads what Eden needs to know about an opened SDL controller.
pub fn describe(controller: &sdl2::controller::GameController, port: usize) -> Option<Pad> {
    use sdl2::sys::{self, SDL_GameControllerAxis as Axis, SDL_GameControllerBindType as Kind, SDL_GameControllerButton as Button};
    let name = controller.name();
    // SAFETY: looks up the handle of a controller that `controller` keeps open.
    let raw = unsafe { sys::SDL_GameControllerFromInstanceID(controller.instance_id() as i32) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: `raw` is a live controller, and its joystick lives as long as it does.
    let guid = unsafe { sys::SDL_JoystickGetGUID(sys::SDL_GameControllerGetJoystick(raw)) };
    let text = |bind: sys::SDL_GameControllerButtonBind| {
        // SAFETY: the union field read is the one `bindType` names.
        unsafe {
            match bind.bindType {
                Kind::SDL_CONTROLLER_BINDTYPE_BUTTON => Some(format!("button:{}", bind.value.button)),
                Kind::SDL_CONTROLLER_BINDTYPE_AXIS => Some(format!("axis:{},threshold:0.500000,invert:+", bind.value.axis)),
                Kind::SDL_CONTROLLER_BINDTYPE_HAT => {
                    let direction = match bind.value.hat.hat_mask {
                        1 => "up",
                        2 => "right",
                        4 => "down",
                        _ => "left",
                    };
                    Some(format!("hat:{},direction:{direction}", bind.value.hat.hat))
                }
                Kind::SDL_CONTROLLER_BINDTYPE_NONE => None,
            }
        }
    };
    // SAFETY: `raw` is live for both of these lookups.
    let button = |b: Button| text(unsafe { sys::SDL_GameControllerGetBindForButton(raw, b) });
    let axis_bind = |a: Axis| unsafe { sys::SDL_GameControllerGetBindForAxis(raw, a) };

    use Button::*;
    // The Switch's A is on the right and X on top, where SDL says B and Y.
    let buttons = [
        ("button_a", SDL_CONTROLLER_BUTTON_B),
        ("button_b", SDL_CONTROLLER_BUTTON_A),
        ("button_x", SDL_CONTROLLER_BUTTON_Y),
        ("button_y", SDL_CONTROLLER_BUTTON_X),
        ("button_lstick", SDL_CONTROLLER_BUTTON_LEFTSTICK),
        ("button_rstick", SDL_CONTROLLER_BUTTON_RIGHTSTICK),
        ("button_l", SDL_CONTROLLER_BUTTON_LEFTSHOULDER),
        ("button_r", SDL_CONTROLLER_BUTTON_RIGHTSHOULDER),
        ("button_plus", SDL_CONTROLLER_BUTTON_START),
        ("button_minus", SDL_CONTROLLER_BUTTON_BACK),
        ("button_dleft", SDL_CONTROLLER_BUTTON_DPAD_LEFT),
        ("button_dup", SDL_CONTROLLER_BUTTON_DPAD_UP),
        ("button_dright", SDL_CONTROLLER_BUTTON_DPAD_RIGHT),
        ("button_ddown", SDL_CONTROLLER_BUTTON_DPAD_DOWN),
        ("button_slleft", SDL_CONTROLLER_BUTTON_LEFTSHOULDER),
        ("button_srleft", SDL_CONTROLLER_BUTTON_RIGHTSHOULDER),
        ("button_slright", SDL_CONTROLLER_BUTTON_LEFTSHOULDER),
        ("button_srright", SDL_CONTROLLER_BUTTON_RIGHTSHOULDER),
        ("button_home", SDL_CONTROLLER_BUTTON_GUIDE),
    ];
    let mut inputs: Vec<(&str, String)> = buttons.into_iter().filter_map(|(key, b)| Some((key, button(b)?))).collect();
    for (key, trigger) in [("button_zl", Axis::SDL_CONTROLLER_AXIS_TRIGGERLEFT), ("button_zr", Axis::SDL_CONTROLLER_AXIS_TRIGGERRIGHT)] {
        inputs.extend(text(axis_bind(trigger)).map(|input| (key, input)));
    }
    use Axis::*;
    for (key, x, y) in [
        ("lstick", SDL_CONTROLLER_AXIS_LEFTX, SDL_CONTROLLER_AXIS_LEFTY),
        ("rstick", SDL_CONTROLLER_AXIS_RIGHTX, SDL_CONTROLLER_AXIS_RIGHTY),
    ] {
        let (x, y) = (axis_bind(x), axis_bind(y));
        if x.bindType == Kind::SDL_CONTROLLER_BINDTYPE_AXIS && y.bindType == Kind::SDL_CONTROLLER_BINDTYPE_AXIS {
            // SAFETY: both were just checked to be axes.
            let (x, y) = unsafe { (x.value.axis, y.value.axis) };
            inputs.push((key, format!("axis_x:{x},axis_y:{y},offset_x:0.000000,offset_y:0.000000,invert_x:+,invert_y:+,deadzone:0.150000")));
        }
    }
    let guid = eden_guid(guid.data);
    // SAFETY: `raw` is live for both of these lookups.
    let has_motion = unsafe {
        sys::SDL_GameControllerHasSensor(raw, sys::SDL_SensorType::SDL_SENSOR_GYRO) == sys::SDL_bool::SDL_TRUE
    };
    let motion = if has_motion {
        Some((port, guid.clone()))
    } else if is_steam_pad(&guid) {
        built_in_deck().map(|deck| (0, deck))
    } else {
        None
    };
    Some(Pad { name, instance: controller.instance_id(), guid, port, inputs, motion })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad() -> Pad {
        Pad { name: "Pad".into(), instance: 0, guid: "abc".into(), port: 0, inputs: vec![("button_a", "button:1".into()), ("button_b", "button:0".into())], motion: None }
    }

    #[test]
    fn sets_up_a_new_controller_but_keeps_a_matching_one() {
        let old = "[Controls]\nplayer_0_button_a\\default=false\nplayer_0_button_a=\"engine:sdl,port:0,guid:old,button:0\"\nplayer_0_button_b=\"engine:sdl,port:0,guid:old,button:1\"\nother=1\n";
        let new = apply(old, &Setup::Automatic, "", Some(&pad()), false);
        assert!(!new.contains("guid:old") && new.contains("other=1\n") && new.contains("player_0_connected=true"));
        // The old setup had A and B swapped, so the new one does too.
        assert_eq!(settings::face_buttons(&new), "swapped");
        assert_eq!(apply(&new, &Setup::Automatic, "", Some(&pad()), false), new);
        assert_eq!(apply(old, &Setup::LeaveAlone, "", Some(&pad()), false), old);
        assert_eq!(apply(old, &Setup::Automatic, "", None, false), old);
    }

    #[test]
    fn motion_is_bound_even_when_buttons_already_match() {
        let pad = Pad { motion: Some((0, deck_guid(0x0200))), ..pad() };
        let old = "[Controls]\nplayer_0_button_a=\"engine:sdl,port:0,guid:abc,button:5\"\n";
        let new = apply(old, &Setup::Automatic, "", Some(&pad), false);
        assert!(new.contains("button:5"), "keeps the button chosen in Eden");
        for side in ["motionleft", "motionright"] {
            assert!(new.contains(&format!(
                "player_0_{side}=\"engine:sdl,motion:0,port:0,guid:03000000de2800000512000000026800\""
            )));
        }
        assert_eq!(apply(&new, &Setup::Automatic, "", Some(&pad), false), new);
        assert_eq!((motion_source(old), motion_source(&new)), ("Not set", "Deck sensor"));
        let server = "[Controls]\nplayer_0_button_a=guid:abc\nplayer_0_motionleft=engine:cemuhookudp\nplayer_0_motionright=engine:cemuhookudp\n";
        assert_eq!(apply(server, &Setup::Automatic, "", Some(&pad), false), server);
    }

    #[test]
    fn the_motion_server_is_bound_once_installed() {
        let old = "[Controls]\nplayer_0_button_a=guid:abc\n";
        let new = apply(old, &Setup::Automatic, "", Some(&pad()), true);
        assert_eq!(motion_source(&new), "Motion server");
        assert_eq!(apply(&new, &Setup::Automatic, "", Some(&pad()), true), new);
    }

    #[test]
    fn reads_from_edens_log_whether_it_saw_a_gyro() {
        let pad = "x <Info> Input: Controller motion capabilities: accel=false gyro=false\n";
        let deck = "x <Info> Input: Controller motion capabilities: accel=true gyro=true\n";
        assert_eq!(eden_saw_gyro("nothing"), None);
        assert_eq!(eden_saw_gyro(pad), Some(false));
        assert_eq!(eden_saw_gyro(&format!("{pad}{deck}")), Some(true));
        assert_eq!(eden_log(Path::new("/a/user/config/qt-config.ini")), Path::new("/a/user/log/eden_log.txt"));
    }

    #[test]
    fn only_the_deck_is_taken_off_the_ignore_list() {
        assert_eq!(without_deck("0x054c/0x0ce6,0x28DE/0x1205,0x045e/0x028e"), "0x054c/0x0ce6,0x045e/0x028e");
        assert!(is_steam_pad("03000000de280000ff11000001000000"));
        assert!(!is_steam_pad(&deck_guid(0x0200)));
    }

    #[test]
    fn a_profile_replaces_player_one() {
        let profile = "[Controls]\ntype=1\nbutton_a=\"engine:keyboard,code:1\"\nprofile_name=x\n";
        let changed = apply("[Controls]\nplayer_0_type=0\n", &Setup::Profile("x".into()), profile, None, false);
        assert_eq!(changed, "[Controls]\nplayer_0_type=1\nplayer_0_button_a=\"engine:keyboard,code:1\"\n");
        assert_eq!(eden_guid([0x03, 0, 0x34, 0x12, 0xde, 0x28, 0, 0, 0xff, 0x11, 0, 0, 1, 0, 0, 0]), "03000000de280000ff11000001000000");
    }
}
