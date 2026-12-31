//! Takes files out of a zip.

use flate2::read::DeflateDecoder;
use std::io::Read;

const DAMAGED: &str = "the zip is damaged";
/// No file in it may be bigger than this.
const MOST: usize = 256 << 20;

/// So many bytes from here on, as a number.
fn number(zip: &[u8], at: usize, bytes: usize) -> Result<usize, String> {
    let from = zip.get(at..).and_then(|z| z.get(..bytes)).ok_or(DAMAGED)?;
    Ok(from.iter().rev().fold(0, |n, b| n << 8 | *b as usize))
}

/// The file of this name, in whatever folder of the zip it is.
pub fn unpack(zip: &[u8], name: &str) -> Result<Vec<u8>, String> {
    // The list of what is in it is at the end, and where that begins is in the last 22 bytes, or before a remark.
    let last = zip.len().checked_sub(22).ok_or(DAMAGED)?;
    let end = (last.saturating_sub(0xffff)..=last).rev().find(|i| zip[*i..].starts_with(b"PK\x05\x06")).ok_or(DAMAGED)?;
    let (files, mut at) = (number(zip, end + 10, 2)?, number(zip, end + 16, 4)?);
    for _ in 0..files {
        if number(zip, at, 4)? != 0x0201_4b50 {
            return Err(DAMAGED.into());
        }
        let (packing, packed, size) = (number(zip, at + 10, 2)?, number(zip, at + 20, 4)?, number(zip, at + 24, 4)?);
        let long = [28, 30, 32].map(|i| number(zip, at + i, 2));
        let [named, extra, remark] = long;
        let (named, start) = (named?, number(zip, at + 42, 4)?);
        let path = zip.get(at + 46..).and_then(|z| z.get(..named)).ok_or(DAMAGED)?;
        at += 46 + named + extra? + remark?;
        if path.rsplit(|b| matches!(b, b'/' | b'\\')).next() != Some(name.as_bytes()) {
            continue;
        }
        if size > MOST {
            return Err(format!("{name} is too big"));
        }
        // The file itself comes after its name once more, and that place has its own idea of how long the rest is.
        let from = start + 30 + number(zip, start + 26, 2)? + number(zip, start + 28, 2)?;
        let inside = zip.get(from..).and_then(|z| z.get(..packed)).ok_or(DAMAGED)?;
        let mut file = Vec::with_capacity(size);
        match packing {
            0 => file.extend_from_slice(inside),
            8 => {
                let mut from = DeflateDecoder::new(inside).take(size as u64 + 1);
                from.read_to_end(&mut file).map_err(|e| format!("{name}: {e}"))?;
            }
            other => return Err(format!("{name} is packed in a way we do not know, {other}")),
        }
        return if file.len() == size { Ok(file) } else { Err(DAMAGED.into()) };
    }
    Err(format!("there is no {name} in the zip"))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::DeflateEncoder;
    use std::io::Write;

    /// A zip with these files in it, every other one packed.
    pub fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut zip, mut list) = (Vec::new(), Vec::new());
        let two = |n: usize| (n as u16).to_le_bytes();
        let four = |n: usize| (n as u32).to_le_bytes();
        for (i, (name, file)) in files.iter().enumerate() {
            let packed = if i % 2 == 0 {
                let mut to = DeflateEncoder::new(Vec::new(), Compression::fast());
                to.write_all(file).unwrap();
                to.finish().unwrap()
            } else {
                file.to_vec()
            };
            let start = zip.len();
            let how = two(if i % 2 == 0 { 8 } else { 0 });
            // Nothing here looks at the checksum or the time, so those are nought.
            let same = [&two(20)[..], &two(0), &how, &[0; 8], &four(packed.len()), &four(file.len()), &two(name.len())].concat();
            zip.extend([b"PK\x03\x04", &same[..], &two(3), name.as_bytes(), b"abc", &packed].concat());
            list.extend([b"PK\x01\x02", &two(20)[..], &same, &two(0), &two(2), &[0; 8], &four(start), name.as_bytes(), b"!!"].concat());
        }
        let n = two(files.len());
        let at = zip.len();
        zip.extend([&list[..], b"PK\x05\x06", &[0; 4], &n, &n, &four(list.len()), &four(at), &two(5), b"hello"].concat());
        zip
    }

    #[test]
    fn files_come_out_as_they_went_in() {
        let long: Vec<u8> = (0..100_000u32).map(|i| (i.wrapping_mul(i) >> 7) as u8).collect();
        let zip = pack(&[("A Folder/", b""), ("A Folder/The Game.exe", b"plain"), ("A Folder/Licences.txt", &long), ("empty", b"")]);
        assert_eq!(unpack(&zip, "The Game.exe").as_deref(), Ok(&b"plain"[..]));
        assert_eq!(unpack(&zip, "Licences.txt"), Ok(long));
        assert_eq!(unpack(&zip, "empty"), Ok(vec![]));
        assert!(unpack(&zip, "Game.exe").unwrap_err().contains("no Game.exe"));
    }

    /// It comes from the web, so nothing in it is taken for granted.
    #[test]
    fn a_damaged_zip_is_an_error_and_nothing_worse() {
        let zip = pack(&[("a/b.txt", b"some words, some words, some words"), ("c", b"more")]);
        for n in 0..zip.len() {
            let _ = unpack(&zip[..n], "c");
            for wrong in [0, 0x7f, 0xff] {
                let mut bad = zip.clone();
                bad[n] = wrong;
                for name in ["b.txt", "c", "d"] {
                    let _ = unpack(&bad, name);
                }
            }
        }
        assert!(unpack(b"", "c").is_err() && unpack(b"PK\x05\x06", "c").is_err());
    }
}
