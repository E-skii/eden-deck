//! Tells games, updates and DLC apart without any keys.
//!
//! An NSP is a plain `PFS0` archive. Its ticket, when it has one, is named after the
//! content's title ID, which stays readable even though the content itself is encrypted.

use std::{fs::File, io::{self, Read}, path::Path};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Content {
    Game,
    Update,
    Dlc,
}

/// Game IDs end in 000, updates in 800, and DLC in anything else.
pub fn from_title_id(id: &str) -> Content {
    if id.ends_with("000") {
        Content::Game
    } else if id.ends_with("800") {
        Content::Update
    } else {
        Content::Dlc
    }
}

/// The title IDs named by the tickets inside an NSP.
pub fn ticket_ids(path: &Path) -> Vec<String> {
    file_names(path)
        .unwrap_or_default()
        .iter()
        .filter_map(|name| name.strip_suffix(".tik"))
        .filter_map(|rights| rights.get(..16))
        .filter(|id| id.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_uppercase)
        .collect()
}

/// What a set of title IDs amounts to, or `None` if there are none to go by.
pub fn kind(ids: &[String]) -> Option<Content> {
    let kinds: Vec<Content> = ids.iter().map(|id| from_title_id(id)).collect();
    // A bundle that includes the game itself can be played.
    [Content::Game, Content::Update, Content::Dlc].into_iter().find(|k| kinds.contains(k))
}

/// Reads only the archive's index, so large files cost almost nothing.
fn file_names(path: &Path) -> io::Result<Vec<String>> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let mut file = File::open(path)?;
    let mut header = [0u8; 16];
    file.read_exact(&mut header)?;
    let number = |at: usize| u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]) as usize;
    let (count, strings) = (number(4), number(8));
    if &header[..4] != b"PFS0" || count > 4096 || strings > 1 << 20 {
        return Err(invalid());
    }
    let mut entries = vec![0u8; count * 24];
    file.read_exact(&mut entries)?;
    let mut table = vec![0u8; strings];
    file.read_exact(&mut table)?;
    entries
        .chunks_exact(24)
        .map(|entry| {
            let offset = u32::from_le_bytes([entry[16], entry[17], entry[18], entry[19]]) as usize;
            let rest = table.get(offset..).ok_or_else(invalid)?;
            let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
            Ok(String::from_utf8_lossy(&rest[..end]).into_owned())
        })
        .collect()
}

#[cfg(test)]
pub fn sample(names: &[&str]) -> Vec<u8> {
    let mut table = Vec::new();
    let mut entries = Vec::new();
    for name in names {
        entries.extend([0u8; 16]);
        entries.extend((table.len() as u32).to_le_bytes());
        entries.extend([0u8; 4]);
        table.extend(name.bytes().chain([0]));
    }
    let mut file = b"PFS0".to_vec();
    file.extend((names.len() as u32).to_le_bytes());
    file.extend((table.len() as u32).to_le_bytes());
    file.extend([0u8; 4]);
    file.extend(entries);
    file.extend(table);
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_kind_from_tickets() {
        let path = std::env::temp_dir().join(format!("eden-deck-{}.nsp", std::process::id()));
        for (names, expected) in [
            (&["a.nca", "0100abc0000100000000000000000009.tik"][..], Some(Content::Game)),
            (&["0100abc0000108000000000000000009.tik"], Some(Content::Update)),
            (&["0100abc0000110010000000000000009.tik"], Some(Content::Dlc)),
            (&["a.nca"], None),
        ] {
            std::fs::write(&path, sample(names)).unwrap();
            assert_eq!(kind(&ticket_ids(&path)), expected);
        }
        std::fs::write(&path, "not an archive at all").unwrap();
        assert!(ticket_ids(&path).is_empty());
        std::fs::remove_file(path).unwrap();
    }
}
