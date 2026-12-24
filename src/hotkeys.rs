//! Presses Eden's own keyboard shortcuts, so changes apply to the running game.

use std::ptr;
use x11_dl::{xlib::Xlib, xtest::Xf86vmode as XTest};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hotkey {
    Screenshot,
    Docked,
    Filter,
    GpuMode,
    SpeedLimit,
    Mute,
    VolumeDown,
    VolumeUp,
}

const CONTROL: u64 = 0xffe3;

impl Hotkey {
    /// Eden's default bindings as X keysyms: (needs Ctrl, key).
    fn keys(self) -> (bool, u64) {
        match self {
            Hotkey::Screenshot => (true, 0x70),  // Ctrl+P
            Hotkey::Docked => (false, 0xffc7),   // F10
            Hotkey::Filter => (false, 0xffc5),   // F8
            Hotkey::GpuMode => (false, 0xffc6),  // F9
            Hotkey::SpeedLimit => (true, 0x75),  // Ctrl+U
            Hotkey::Mute => (true, 0x6d),        // Ctrl+M
            Hotkey::VolumeDown => (false, 0x2d), // -
            Hotkey::VolumeUp => (false, 0x3d),   // =
        }
    }

    /// Sends the shortcut to whichever X window has focus.
    pub fn send(self) -> Result<(), String> {
        let xlib = Xlib::open().map_err(|e| e.to_string())?;
        let xtest = XTest::open().map_err(|e| e.to_string())?;
        let (control, key) = self.keys();
        // SAFETY: the display is checked for null and closed before returning.
        unsafe {
            let display = (xlib.XOpenDisplay)(ptr::null());
            if display.is_null() {
                return Err("no X display".into());
            }
            let code = |sym: u64| (xlib.XKeysymToKeycode)(display, sym as _) as u32;
            let mut codes = vec![code(key)];
            if control {
                codes.insert(0, code(CONTROL));
            }
            for &c in &codes {
                (xtest.XTestFakeKeyEvent)(display, c, 1, 0);
            }
            (xlib.XFlush)(display);
            // Qt ignores a shortcut released in the same instant it was pressed.
            std::thread::sleep(std::time::Duration::from_millis(40));
            for &c in codes.iter().rev() {
                (xtest.XTestFakeKeyEvent)(display, c, 0, 0);
            }
            (xlib.XCloseDisplay)(display);
        }
        Ok(())
    }
}
