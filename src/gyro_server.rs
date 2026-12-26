//! Gives Eden the Deck's gyro over the motion-server protocol (cemuhook, "DSU") it has built in.
//!
//! Eden cannot reliably open the Deck's controller under Steam Input, but Eden Deck can read its
//! reports, so it passes them on. Packet layout: `input_common/helpers/udp_protocol.h` in Eden.

use crate::gyro::{self, Motion};
use std::{
    io::Read,
    net::{SocketAddr, UdpSocket},
    sync::{atomic::{AtomicBool, AtomicU64, Ordering}, Arc},
    thread,
    time::{Duration, Instant},
};

/// Not the usual 26760, so another motion server can stay installed beside us.
pub const PORT: u16 = 26761;

const PORT_INFO: u32 = 0x0010_0001;
const PAD_DATA: u32 = 0x0010_0002;
/// Eden asks again every three seconds.
const PATIENCE: Duration = Duration::from_secs(10);

/// What the rest of the app may ask of the running server.
#[derive(Clone, Default)]
pub struct Server {
    enabled: Arc<AtomicBool>,
    /// Motion packets sent since the last game started.
    pub sent: Arc<AtomicU64>,
}

impl Server {
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn start() -> Result<Self, String> {
        let socket = UdpSocket::bind(("127.0.0.1", PORT)).map_err(|e| format!("Gyro for games is unavailable: {e}"))?;
        socket.set_nonblocking(true).map_err(|e| e.to_string())?;
        let server = Self::default();
        let shared = server.clone();
        thread::spawn(move || shared.run(socket));
        Ok(server)
    }

    fn run(&self, socket: UdpSocket) {
        let mut client: Option<(SocketAddr, Instant)> = None;
        let mut devices = Vec::new();
        let (mut counter, started) = (0u32, Instant::now());
        let mut request = [0u8; 128];
        let mut report = [0u8; 64];
        loop {
            while let Ok((length, from)) = socket.recv_from(&mut request) {
                match request_type(&request[..length]) {
                    Some(PORT_INFO) => {
                        let _ = socket.send_to(&port_info(), from);
                    }
                    Some(PAD_DATA) => client = Some((from, Instant::now())),
                    _ => {}
                }
            }
            let listener = client.filter(|(_, asked)| asked.elapsed() < PATIENCE && self.enabled.load(Ordering::Relaxed));
            let Some((address, _)) = listener else {
                // The controller is only read while Eden is listening.
                devices.clear();
                thread::sleep(Duration::from_millis(200));
                continue;
            };
            if devices.is_empty() {
                devices = gyro::deck_devices();
            }
            let mut latest = None;
            for device in &mut devices {
                for _ in 0..256 {
                    let Ok(length @ 1..) = device.read(&mut report) else { break };
                    latest = gyro::deck_motion(&report[..length]).or(latest);
                }
            }
            if let Some(motion) = latest {
                counter = counter.wrapping_add(1);
                let packet = pad_data(counter, started.elapsed().as_micros() as u64, &motion);
                if socket.send_to(&packet, address).is_ok() {
                    self.sent.fetch_add(1, Ordering::Relaxed);
                }
            }
            thread::sleep(Duration::from_millis(4));
        }
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg()))
    })
}

/// The message type of a request from a client.
fn request_type(packet: &[u8]) -> Option<u32> {
    if packet.len() < 20 || &packet[..4] != b"DSUC" {
        return None;
    }
    Some(u32::from_le_bytes(packet[16..20].try_into().ok()?))
}

/// A header for `kind` around `body`, with the checksum filled in.
fn message(kind: u32, body: &[u8]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(20 + body.len());
    packet.extend_from_slice(b"DSUS");
    packet.extend_from_slice(&1001u16.to_le_bytes());
    packet.extend_from_slice(&(body.len() as u16 + 4).to_le_bytes());
    packet.extend_from_slice(&[0; 8]); // checksum, then server ID
    packet.extend_from_slice(&kind.to_le_bytes());
    packet.extend_from_slice(body);
    let checksum = crc32(&packet);
    packet[8..12].copy_from_slice(&checksum.to_le_bytes());
    packet
}

/// Slot 0: connected, full gyro, USB.
const PAD: [u8; 11] = [0, 2, 2, 1, 0, 0, 0, 0, 0, 0, 5];

fn port_info() -> Vec<u8> {
    let mut body = PAD.to_vec();
    body.push(0);
    message(PORT_INFO, &body)
}

fn pad_data(counter: u32, microseconds: u64, motion: &Motion) -> Vec<u8> {
    let mut body = [0u8; 80];
    body[..11].copy_from_slice(&PAD);
    body[11] = 1; // active
    body[12..16].copy_from_slice(&counter.to_le_bytes());
    body[20..24].fill(128); // sticks at rest
    body[48..56].copy_from_slice(&microseconds.to_le_bytes());
    for (i, value) in motion.accel.iter().chain(&motion.gyro).enumerate() {
        body[56 + i * 4..60 + i * 4].copy_from_slice(&value.to_le_bytes());
    }
    message(PAD_DATA, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_match_what_eden_checks() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        let motion = Motion { accel: [1.0, 2.0, 3.0], gyro: [4.0, 5.0, 6.0] };
        let mut packet = pad_data(7, 9, &motion);
        assert_eq!(packet.len(), 100);
        assert_eq!(u16::from_le_bytes([packet[6], packet[7]]), 84);
        assert_eq!(&packet[32..36], &7u32.to_le_bytes());
        assert_eq!(&packet[76..80], &1.0f32.to_le_bytes());
        assert_eq!(&packet[96..100], &6.0f32.to_le_bytes());
        let sent = u32::from_le_bytes(packet[8..12].try_into().unwrap());
        packet[8..12].fill(0);
        assert_eq!(crc32(&packet), sent);
        assert_eq!(port_info().len(), 32);
    }

    #[test]
    fn answers_a_client_asking_about_pads() {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = socket.local_addr().unwrap();
        socket.set_nonblocking(true).unwrap();
        thread::spawn(move || Server::default().run(socket));
        let client = UdpSocket::bind("127.0.0.1:0").unwrap();
        client.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut request = [0u8; 28];
        request[..4].copy_from_slice(b"DSUC");
        request[16..20].copy_from_slice(&PORT_INFO.to_le_bytes());
        client.send_to(&request, address).unwrap();
        let mut answer = [0u8; 100];
        assert_eq!(client.recv(&mut answer).unwrap(), 32);
        assert_eq!(&answer[..4], b"DSUS");
    }
}
