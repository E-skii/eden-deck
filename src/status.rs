//! Clock and battery for the header.

use std::fs;

pub fn clock() -> String {
    // SAFETY: `localtime_r` only writes into the struct we pass it.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
    }
}

pub fn battery() -> Option<u8> {
    ["BAT1", "BAT0"]
        .iter()
        .find_map(|b| fs::read_to_string(format!("/sys/class/power_supply/{b}/capacity")).ok())
        .and_then(|level| level.trim().parse().ok())
}
