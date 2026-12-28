//! Minimal pure-Rust stored-entry ZIP archive writer (zero extra crate dependencies).
#![forbid(unsafe_code)]

use std::{
    fs::File,
    io::{BufWriter, Read, Write},
    path::Path,
};

/// Compute standard IEEE 802.3 CRC-32 checksum.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Write a ZIP archive at `archive_path` containing each `(file_path, entry_name)` using STORE (method 0)
/// for deterministic, fast cross-platform archives compatible with Explorer, unzip, and PowerShell Expand-Archive.
pub fn write_zip_archive(archive_path: &Path, entries: &[(&Path, &str)]) -> Result<(), String> {
    let file =
        File::create(archive_path).map_err(|err| format!("{}: {err}", archive_path.display()))?;
    let mut out = BufWriter::new(file);
    let mut central: Vec<CentralEntry> = Vec::with_capacity(entries.len());
    let mut offset: u32 = 0;

    for &(src, name) in entries {
        let mut src_file = File::open(src).map_err(|err| format!("{}: {err}", src.display()))?;
        let mut data = Vec::new();
        src_file
            .read_to_end(&mut data)
            .map_err(|err| format!("{}: {err}", src.display()))?;
        let len_u32 = u32::try_from(data.len())
            .map_err(|_| format!("ZIP entry exceeds 4 GiB limit: {name}"))?;
        let crc = crc32(&data);
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len())
            .map_err(|_| format!("ZIP entry name too long: {name}"))?;

        let local_offset = offset;
        let mut hdr = Vec::with_capacity(30 + name_bytes.len());
        hdr.extend_from_slice(&0x0403_4B50_u32.to_le_bytes()); // local file header sig
        hdr.extend_from_slice(&20_u16.to_le_bytes()); // version needed: 2.0
        hdr.extend_from_slice(&0x0800_u16.to_le_bytes()); // UTF-8 filename flag
        hdr.extend_from_slice(&0_u16.to_le_bytes()); // compression method: STORE
        hdr.extend_from_slice(&0_u16.to_le_bytes()); // mod time (deterministic)
        hdr.extend_from_slice(&0x0021_u16.to_le_bytes()); // mod date: 1980-01-01
        hdr.extend_from_slice(&crc.to_le_bytes());
        hdr.extend_from_slice(&len_u32.to_le_bytes()); // compressed size
        hdr.extend_from_slice(&len_u32.to_le_bytes()); // uncompressed size
        hdr.extend_from_slice(&name_len.to_le_bytes());
        hdr.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        hdr.extend_from_slice(name_bytes);

        out.write_all(&hdr)
            .map_err(|err| format!("write ZIP header: {err}"))?;
        out.write_all(&data)
            .map_err(|err| format!("write ZIP payload: {err}"))?;
        offset = offset
            .checked_add(u32::try_from(hdr.len()).unwrap_or(u32::MAX))
            .and_then(|v| v.checked_add(len_u32))
            .ok_or_else(|| "ZIP archive exceeds 4 GiB offset limit".to_owned())?;

        central.push(CentralEntry {
            name: name.to_owned(),
            crc,
            size: len_u32,
            local_offset,
        });
    }

    let cd_start = offset;
    let mut cd_size: u32 = 0;
    for entry in &central {
        let name_bytes = entry.name.as_bytes();
        let name_len = u16::try_from(name_bytes.len())
            .map_err(|_| format!("ZIP entry name too long: {}", entry.name))?;
        let mut cd = Vec::with_capacity(46 + name_bytes.len());
        cd.extend_from_slice(&0x0201_4B50_u32.to_le_bytes()); // central dir header sig
        cd.extend_from_slice(&20_u16.to_le_bytes()); // version made by
        cd.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        cd.extend_from_slice(&0x0800_u16.to_le_bytes()); // UTF-8 flag
        cd.extend_from_slice(&0_u16.to_le_bytes()); // STORE
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0x0021_u16.to_le_bytes());
        cd.extend_from_slice(&entry.crc.to_le_bytes());
        cd.extend_from_slice(&entry.size.to_le_bytes());
        cd.extend_from_slice(&entry.size.to_le_bytes());
        cd.extend_from_slice(&name_len.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        cd.extend_from_slice(&0_u16.to_le_bytes()); // comment len
        cd.extend_from_slice(&0_u16.to_le_bytes()); // disk number
        cd.extend_from_slice(&0_u16.to_le_bytes()); // internal attrs
        cd.extend_from_slice(&0_u32.to_le_bytes()); // external attrs
        cd.extend_from_slice(&entry.local_offset.to_le_bytes());
        cd.extend_from_slice(name_bytes);
        out.write_all(&cd)
            .map_err(|err| format!("write ZIP central dir: {err}"))?;
        cd_size = cd_size
            .checked_add(u32::try_from(cd.len()).unwrap_or(u32::MAX))
            .ok_or_else(|| "ZIP central directory overflow".to_owned())?;
    }

    let count = u16::try_from(central.len()).map_err(|_| "too many ZIP entries".to_owned())?;
    let mut eocd = Vec::with_capacity(22);
    eocd.extend_from_slice(&0x0605_4B50_u32.to_le_bytes()); // EOCD sig
    eocd.extend_from_slice(&0_u16.to_le_bytes()); // disk num
    eocd.extend_from_slice(&0_u16.to_le_bytes()); // cd start disk
    eocd.extend_from_slice(&count.to_le_bytes());
    eocd.extend_from_slice(&count.to_le_bytes());
    eocd.extend_from_slice(&cd_size.to_le_bytes());
    eocd.extend_from_slice(&cd_start.to_le_bytes());
    eocd.extend_from_slice(&0_u16.to_le_bytes()); // comment len
    out.write_all(&eocd)
        .map_err(|err| format!("write ZIP EOCD: {err}"))?;
    out.flush().map_err(|err| format!("flush ZIP: {err}"))
}

struct CentralEntry {
    name: String,
    crc: u32,
    size: u32,
    local_offset: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_and_zip_archive_signatures_are_valid() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let dir = tempfile::tempdir().ok();
        assert!(dir.is_some());
        if let Some(dir) = dir {
            let f1 = dir.path().join("hello.txt");
            assert!(std::fs::write(&f1, b"numera-zip-test").is_ok());
            let zip_path = dir.path().join("out.zip");
            assert!(write_zip_archive(&zip_path, &[(&f1, "hello.txt")]).is_ok());
            let bytes = std::fs::read(&zip_path).unwrap_or_default();
            assert_eq!(bytes.get(..4), Some(b"PK\x03\x04".as_slice()));
            assert!(bytes.windows(4).any(|w| w == b"PK\x01\x02"));
            assert!(bytes.windows(4).any(|w| w == b"PK\x05\x06"));
            assert!(bytes.windows(15).any(|w| w == b"numera-zip-test"));
        }
    }
}
