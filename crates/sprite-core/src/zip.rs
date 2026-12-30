//! Reads zip files that may come from anywhere. Nothing in them can lead outside of
//! the folder that they are unpacked to, or take up more room than is allowed.

use std::io::Read as _;

/// How many files and folders there can be, and how large all of them together.
const MOST: usize = 20_000;
const MOST_BYTES: u64 = 256 << 20;
/// How long paths can be, and how many folders inside of each other they have.
const LONGEST: usize = 1024;
const DEEPEST: usize = 32;

/// A file or folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipEntry {
    /// The path, with a slash between its parts and none at the end.
    pub path: String,
    pub is_folder: bool,
    deflated: bool,
    packed: usize,
    size: usize,
    checksum: u32,
    /// Where it starts, with a header of its own.
    start: usize,
}

pub struct Zip<'a> {
    bytes: &'a [u8],
    entries: Vec<ZipEntry>,
}

const BROKEN: &str = key!("core.zip.the_zip_file_is_damaged");

fn number16(bytes: &[u8], at: usize) -> Result<usize, String> {
    let bytes = bytes.get(at..).and_then(|rest| rest.first_chunk()).ok_or(t!(BROKEN))?;
    Ok(u16::from_le_bytes(*bytes).into())
}

fn number32(bytes: &[u8], at: usize) -> Result<u32, String> {
    let bytes = bytes.get(at..).and_then(|rest| rest.first_chunk()).ok_or(t!(BROKEN))?;
    Ok(u32::from_le_bytes(*bytes))
}

fn place(bytes: &[u8], at: usize) -> Result<usize, String> {
    usize::try_from(number32(bytes, at)?).map_err(|_| t!(BROKEN).to_owned())
}

/// The path with only plain names in it, and slashes in between. `None` if it could
/// lead to somewhere else, on any system.
pub fn plain_path(path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    if path.starts_with('/') || path.len() > LONGEST {
        return None;
    }
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
    let plain = !parts.is_empty() && parts.len() <= DEEPEST && parts.iter().all(|part| is_plain_name(part));
    plain.then(|| parts.join("/"))
}

/// Whether something can be the name of a file or folder, and nothing else on any system.
pub fn is_plain_name(name: &str) -> bool {
    // Windows leaves out dots and spaces at the end, and takes some names for devices.
    let odd = |letter: char| letter.is_control() || "/\\:".contains(letter);
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered = |device| stem.strip_prefix(device).is_some_and(|rest: &str| rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit());
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT");
    !name.is_empty() && name.len() <= 255 && !name.contains(odd) && !name.ends_with(['.', ' ']) && !device
}

impl<'a> Zip<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self, String> {
        // The end has a text of any length after it.
        const END: usize = 22;
        let from = bytes.len().saturating_sub(END + usize::from(u16::MAX));
        let mut places = (from..(bytes.len() + 1).saturating_sub(END)).rev();
        let end = places.find(|at| bytes[*at..].starts_with(b"PK\x05\x06")).ok_or(t!("core.zip.this_is_not_a_zip_file"))?;
        let count = number16(bytes, end + 10)?;
        if count != number16(bytes, end + 8)? {
            return Err(t!("core.zip.zip_files_in_several_parts_cant_be").to_owned());
        }
        if count > MOST {
            return Err(t!("core.zip.there_are_more_than_most_files_in", most = MOST));
        }
        let mut at = place(bytes, end + 16)?;
        let (mut entries, mut total) = (Vec::with_capacity(count), 0);
        for _ in 0..count {
            let (entry, next) = Self::entry(bytes, at)?;
            total += entry.size as u64;
            entries.push(entry);
            at = next;
        }
        if total > MOST_BYTES {
            return Err(t!("core.zip.it_would_take_up_more_than_value", value = MOST_BYTES >> 20));
        }
        Ok(Self { bytes, entries })
    }

    /// Reads what the list at the end says of one, and where the next one is.
    fn entry(bytes: &[u8], at: usize) -> Result<(ZipEntry, usize), String> {
        const HEADER: usize = 46;
        if !bytes.get(at..).is_some_and(|rest| rest.starts_with(b"PK\x01\x02")) {
            return Err(t!(BROKEN).to_owned());
        }
        let name_end = at + HEADER + number16(bytes, at + 28)?;
        let next = name_end + number16(bytes, at + 30)? + number16(bytes, at + 32)?;
        let name = bytes.get(at + HEADER..name_end).ok_or(t!(BROKEN))?;
        let name = str::from_utf8(name).map_or_else(|_| name.iter().map(|byte| char::from(*byte)).collect(), str::to_owned);
        let path = plain_path(&name).ok_or_else(|| t!("core.zip.it_has_a_file_with_a_path", name = name))?;
        if number16(bytes, at + 8)? & 1 != 0 {
            return Err(t!("core.zip.zip_files_with_a_password_cant_be").to_owned());
        }
        // What systems other than Windows know about the file.
        let kind = number32(bytes, at + 38)? >> 28;
        if !matches!(kind, 0 | 4 | 8) {
            return Err(t!("core.zip.it_has_a_link_or_something_else", path = path));
        }
        let deflated = match number16(bytes, at + 10)? {
            0 => false,
            8 => true,
            _ => return Err(t!("core.zip.path_is_packed_in_a_way_that", path = path)),
        };
        let entry = ZipEntry {
            is_folder: kind == 4 || name.ends_with(['/', '\\']),
            path,
            deflated,
            packed: place(bytes, at + 20)?,
            size: place(bytes, at + 24)?,
            checksum: number32(bytes, at + 16)?,
            start: place(bytes, at + 42)?,
        };
        Ok((entry, next))
    }

    pub fn entries(&self) -> &[ZipEntry] {
        &self.entries
    }

    /// What is in a file.
    pub fn read(&self, entry: &ZipEntry) -> Result<Vec<u8>, String> {
        const HEADER: usize = 30;
        let damaged = || t!("core.zip.path_is_damaged", path = entry.path);
        let rest = self.bytes.get(entry.start..).filter(|rest| rest.starts_with(b"PK\x03\x04")).ok_or_else(damaged)?;
        let start = HEADER + number16(rest, 26)? + number16(rest, 28)?;
        let packed = start.checked_add(entry.packed).and_then(|end| rest.get(start..end)).ok_or_else(damaged)?;
        let data = if entry.deflated {
            let mut data = Vec::new();
            // One more than there should be, to see whether that is all.
            let most = entry.size as u64 + 1;
            flate2::read::DeflateDecoder::new(packed).take(most).read_to_end(&mut data).map_err(|_| damaged())?;
            data
        } else {
            packed.to_owned()
        };
        let mut checksum = flate2::Crc::new();
        checksum.update(&data);
        if data.len() != entry.size || checksum.sum() != entry.checksum {
            return Err(damaged());
        }
        Ok(data)
    }
}

/// Writes a zip file, with folders for paths that end in a slash.
pub fn write_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut zip, mut list) = (Vec::new(), Vec::new());
    let short = |number: usize| u16::try_from(number).unwrap_or(u16::MAX).to_le_bytes();
    let long = |number: usize| u32::try_from(number).unwrap_or(u32::MAX).to_le_bytes();
    for (path, data) in files {
        let mut packer = flate2::read::DeflateEncoder::new(*data, flate2::Compression::default());
        let mut packed = Vec::new();
        // Reading from memory never fails.
        let _ = packer.read_to_end(&mut packed);
        let mut checksum = flate2::Crc::new();
        checksum.update(data);
        let start = zip.len();
        // The version, that names are UTF-8, deflated, and the first day there is.
        let about = [[20, 0], [0, 8], [8, 0], [0, 0], [0x21, 0]].concat();
        let about = [&about[..], &checksum.sum().to_le_bytes(), &long(packed.len()), &long(data.len()), &short(path.len()), &[0; 2]].concat();
        zip.extend([b"PK\x03\x04", &about[..], path.as_bytes(), &packed].concat());
        list.extend([b"PK\x01\x02", &[20, 0][..], &about, &[0; 10], &long(start), path.as_bytes()].concat());
    }
    let count = short(files.len());
    let end = [b"PK\x05\x06", &[0; 4][..], &count, &count, &long(list.len()), &long(zip.len()), &[0; 2]].concat();
    zip.extend(list);
    zip.extend(end);
    zip
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The place of a text, counted from the end of the file.
    fn last(bytes: &[u8], text: &[u8]) -> usize {
        bytes.windows(text.len()).rposition(|window| window == text).unwrap()
    }

    #[test]
    fn files_come_out_as_they_went_in() {
        let long = b"again ".repeat(5000);
        let zip = write_zip(&[("a/", b""), ("a/\u{fc}.txt", b"hello"), ("a\\b\\.\\long", &long), ("empty", b"")]);
        assert!(zip.len() < 1000);
        // Something may come before and after it.
        let zip = [&zip[..], b"PK"].concat();
        let zip = Zip::open(&zip).unwrap();
        let paths: Vec<_> = zip.entries().iter().map(|entry| (entry.path.as_str(), entry.is_folder)).collect();
        assert_eq!(paths, [("a", true), ("a/\u{fc}.txt", false), ("a/b/long", false), ("empty", false)]);
        let read: Vec<_> = zip.entries().iter().map(|entry| zip.read(entry).unwrap()).collect();
        assert_eq!(read, [&b""[..], b"hello", &long, b""]);
    }

    #[test]
    fn stored_files_are_read_too() {
        let mut zip = write_zip(&[("a", b"")]);
        // An empty file takes two bytes when deflated.
        let list = last(&zip, b"PK\x01\x02");
        zip[list + 10] = 0;
        zip[list + 20] = 0;
        let zip = Zip::open(&zip).unwrap();
        assert_eq!(zip.read(&zip.entries()[0]), Ok(Vec::new()));
    }

    #[test]
    fn nothing_leads_outside() {
        for path in ["../a", "a/../../b", "/etc/a", "\\a", "C:\\a", "c:a", "a/..\\b", "a\0b", "a/.. /b", "a/...", "nul", "a/COM1.txt", "", "."] {
            assert_eq!(plain_path(path), None, "{path}");
            assert!(Zip::open(&write_zip(&[("ok", b""), (path, b"x")])).is_err(), "{path}");
        }
        assert!(plain_path(&"a/".repeat(100)).is_none() && plain_path(&"a".repeat(300)).is_none());
        for (path, plain) in [("./a//b.txt", "a/b.txt"), ("a/", "a"), ("..a/b..c", "..a/b..c"), ("console/com10", "console/com10")] {
            assert_eq!(plain_path(path).as_deref(), Some(plain));
        }
    }

    #[test]
    fn links_and_passwords_are_refused() {
        let zip = write_zip(&[("a", b"/etc")]);
        let list = last(&zip, b"PK\x01\x02");
        let with = |at: usize, value: u8| {
            let mut zip = zip.clone();
            zip[list + at] = value;
            Zip::open(&zip).err()
        };
        assert_eq!(with(41, 0x81), None);
        assert!(with(41, 0xa1).unwrap().contains("link"));
        assert!(with(8, 1).unwrap().contains("password"));
        assert!(with(10, 12).unwrap().contains("packed"));
    }

    #[test]
    fn sizes_are_what_they_say() {
        let zip = write_zip(&[("a", &[0; 100_000])]);
        let list = last(&zip, b"PK\x01\x02");
        let with = |size: u32| {
            let mut zip = zip.clone();
            zip[list + 24..list + 28].copy_from_slice(&size.to_le_bytes());
            Zip::open(&zip).and_then(|zip| zip.read(&zip.entries()[0]))
        };
        assert!(with(100_000).is_ok());
        for size in [0, 10, 100_001, 200 << 20] {
            assert_eq!(with(size), Err("a is damaged.".to_owned()));
        }
        assert!(with(u32::MAX).unwrap_err().contains("256 MB"));
    }

    #[test]
    fn broken_files_are_errors() {
        let zip = write_zip(&[("a/b", b"hello hello hello"), ("c", b"d")]);
        let read = |bytes: &[u8]| -> Result<(), String> {
            let zip = Zip::open(bytes)?;
            zip.entries().iter().try_for_each(|entry| zip.read(entry).map(drop))
        };
        assert_eq!(read(&zip), Ok(()));
        for length in 0..zip.len() {
            assert!(read(&zip[..length]).is_err(), "{length}");
            assert!(read(&zip[zip.len() - length..]).is_err(), "{length}");
        }
        for at in 0..zip.len() {
            for value in [0, 1, 0x7f, 0xff] {
                let mut zip = zip.clone();
                zip[at] = value;
                // Whatever comes of it, but without a panic.
                let _ = read(&zip);
            }
        }
    }
}
