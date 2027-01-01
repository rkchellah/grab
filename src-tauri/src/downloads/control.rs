//! Reads which pieces have arrived from aria2's control file, so that a
//! download from the last run can show them before it is resumed.
//!
//! Layout, version 1, big endian, under "Control File (*.aria2) Format":
//! https://aria2.github.io/manual/en/html/technical-notes.html
//! The page gives no bit order. A test compares with what aria2 reports.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use super::pieces;

/// Far more pieces than any real file has, and little enough to read.
const LARGEST_BITFIELD: u32 = 1 << 20;

/// The 60 parts, or `None` if the file is missing, damaged, of another version,
/// or about a file of another size. It is on disk, so nothing in it is trusted.
pub fn parts(path: &Path, total: u64) -> Option<Vec<bool>> {
    let (bitfield, piece_length) = read(File::open(path).ok()?, total).ok()??;
    let hex: String = bitfield.iter().map(|byte| format!("{byte:02x}")).collect();
    Some(pieces::parts(&hex, total, piece_length))
}

fn bytes<const N: usize>(file: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn read(mut file: impl Read, total: u64) -> io::Result<Option<(Vec<u8>, u64)>> {
    let version = u16::from_be_bytes(bytes(&mut file)?);
    let _extension: [u8; 4] = bytes(&mut file)?;
    // Only BitTorrent has an info hash.
    let info_hash_length = u32::from_be_bytes(bytes(&mut file)?);
    if version != 1 || info_hash_length != 0 {
        return Ok(None);
    }
    let piece_length = u64::from(u32::from_be_bytes(bytes(&mut file)?));
    let saved_total = u64::from_be_bytes(bytes(&mut file)?);
    let _uploaded: [u8; 8] = bytes(&mut file)?;
    let length = u32::from_be_bytes(bytes(&mut file)?);
    if piece_length == 0 || total == 0 || saved_total != total {
        return Ok(None);
    }
    // One bit for each piece, and no more.
    let expected = total.div_ceil(piece_length).div_ceil(8);
    if u64::from(length) != expected || length > LARGEST_BITFIELD {
        return Ok(None);
    }
    let mut bitfield = vec![0; length as usize];
    file.read_exact(&mut bitfield)?;
    Ok(Some((bitfield, piece_length)))
}

#[cfg(test)]
mod tests {
    use super::read;

    /// A 3 MiB file in 1 MiB pieces, with the first and last arrived.
    fn file() -> Vec<u8> {
        let mut file = vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0];
        file.extend((1u32 << 20).to_be_bytes());
        file.extend((3u64 << 20).to_be_bytes());
        file.extend(0u64.to_be_bytes());
        file.extend(1u32.to_be_bytes());
        file.push(0b1010_0000);
        file
    }

    #[test]
    fn only_a_whole_and_matching_file_is_used() {
        let good = file();
        let found = read(good.as_slice(), 3 << 20).unwrap();
        assert_eq!(found, Some((vec![0b1010_0000], 1 << 20)));
        assert_eq!(read(good.as_slice(), 4 << 20).unwrap(), None, "other size");

        for end in 0..good.len() {
            assert!(read(&good[..end], 3 << 20).is_err(), "cut at {end}");
        }
        // Version, info hash length, piece length and bitfield length.
        for (at, value) in [(1, 0), (9, 5), (11, 0), (33, 2), (30, 0xff)] {
            let mut damaged = good.clone();
            damaged[at] = value;
            let found = read(damaged.as_slice(), 3 << 20);
            assert!(!matches!(found, Ok(Some(_))), "byte {at}");
        }
    }
}
