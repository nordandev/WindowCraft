// Made by Nordan
//! ISO 9660 (ECMA-119) bridge volume descriptors, path tables and root directory.

use std::time::{SystemTime, UNIX_EPOCH};

pub(super) const SECTOR_SIZE: usize = 2048;
pub(super) const SECTOR_SIZE_U32: u32 = 2048;
pub(super) const SECTOR_SIZE_U64: u64 = 2048;

/// Same notice that oscdimg -u2 places in the ISO 9660 root directory.
pub(super) const README_TEXT: &[u8] =
    b"This disc contains a \"UDF\" file system and requires an operating system\r\nthat supports the ISO-13346 \"UDF\" file system specification.\r\n";

/// UTC build timestamp shared across ISO 9660 and UDF descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct BuildTime {
    pub year: i16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub unix_secs: u64,
}

impl BuildTime {
    /// Captures the current UTC time.
    pub(super) fn now_utc() -> Self {
        let unix_secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Self::from_unix_secs(unix_secs)
    }

    /// Converts seconds since 1970-01-01 00:00:00 UTC to calendar fields.
    pub(super) fn from_unix_secs(unix_secs: u64) -> Self {
        let days = (unix_secs / 86_400) as i64;
        let secs_of_day = (unix_secs % 86_400) as u32;
        let hour = (secs_of_day / 3600) as u8;
        let minute = ((secs_of_day % 3600) / 60) as u8;
        let second = (secs_of_day % 60) as u8;

        // Civil date from days since 1970-01-01 (Howard Hinnant algorithm).
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097) as u64;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = (yoe as i64) + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
        let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u8;
        let year = (y + i64::from(month <= 2)).clamp(1970, 9999) as i16;

        Self { year, month, day, hour, minute, second, unix_secs }
    }

    fn iso_short(&self) -> [u8; 7] {
        [
            (self.year - 1900).clamp(0, 255) as u8,
            self.month,
            self.day,
            self.hour,
            self.minute,
            self.second,
            0, // GMT offset in 15-minute intervals (0 = UTC)
        ]
    }

    fn iso_long(&self) -> [u8; 17] {
        let mut out = [0u8; 17];
        let text = format!(
            "{:04}{:02}{:02}{:02}{:02}{:02}00",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        );
        out[..16].copy_from_slice(text.as_bytes());
        out[16] = 0; // UTC
        out
    }
}

fn put_both16(buf: &mut [u8], offset: usize, value: u16) {
    buf[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    buf[offset + 2..offset + 4].copy_from_slice(&value.to_be_bytes());
}

fn put_both32(buf: &mut [u8], offset: usize, value: u32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    buf[offset + 4..offset + 8].copy_from_slice(&value.to_be_bytes());
}

fn write_d_chars(dest: &mut [u8], text: &str) {
    dest.fill(b' ');
    let bytes = text.bytes().filter_map(|b| {
        let up = b.to_ascii_uppercase();
        if up.is_ascii_uppercase() || up.is_ascii_digit() || up == b'_' { Some(up) } else { None }
    });
    for (slot, byte) in dest.iter_mut().zip(bytes) {
        *slot = byte;
    }
}

fn write_a_chars(dest: &mut [u8], text: &str) {
    dest.fill(b' ');
    for (slot, byte) in dest.iter_mut().zip(text.bytes().map(|b| if b.is_ascii_graphic() || b == b' ' { b } else { b' ' }))
    {
        *slot = byte;
    }
}

fn write_dir_record(
    buf: &mut [u8],
    offset: usize,
    extent_lba: u32,
    data_len: u32,
    time: BuildTime,
    flags: u8,
    file_id: &[u8],
) -> usize {
    let pad = usize::from(file_id.len().is_multiple_of(2));
    let record_len = 33 + file_id.len() + pad;
    let rec = &mut buf[offset..offset + record_len];
    rec.fill(0);
    rec[0] = record_len as u8;
    rec[1] = 0; // extended attribute record length
    put_both32(rec, 2, extent_lba);
    put_both32(rec, 10, data_len);
    rec[18..25].copy_from_slice(&time.iso_short());
    rec[25] = flags;
    rec[26] = 0; // file unit size
    rec[27] = 0; // interleave gap size
    put_both16(rec, 28, 1); // volume sequence number
    rec[32] = file_id.len() as u8;
    rec[33..33 + file_id.len()].copy_from_slice(file_id);
    record_len
}

/// Builds the ISO 9660 Primary Volume Descriptor (sector 16).
pub(super) fn primary_volume_descriptor(
    volume_label: &str,
    total_sectors: u32,
    l_path_table_sector: u32,
    m_path_table_sector: u32,
    root_dir_sector: u32,
    time: BuildTime,
) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    sec[0] = 0x01;
    sec[1..6].copy_from_slice(b"CD001");
    sec[6] = 0x01;

    write_a_chars(&mut sec[8..40], "");
    write_d_chars(&mut sec[40..72], volume_label);
    put_both32(&mut sec, 80, total_sectors);
    put_both16(&mut sec, 120, 1); // volume set size
    put_both16(&mut sec, 124, 1); // volume sequence number
    put_both16(&mut sec, 128, SECTOR_SIZE as u16);
    put_both32(&mut sec, 132, 10); // root-only path table is 10 bytes
    sec[140..144].copy_from_slice(&l_path_table_sector.to_le_bytes());
    sec[148..152].copy_from_slice(&m_path_table_sector.to_be_bytes());

    // Root directory record (34 bytes at 156..190).
    let len = write_dir_record(&mut sec, 156, root_dir_sector, SECTOR_SIZE_U32, time, 0x02, &[0x00]);
    debug_assert_eq!(len, 34);

    write_d_chars(&mut sec[190..318], "");
    write_a_chars(&mut sec[318..446], "");
    write_a_chars(&mut sec[446..574], "");
    write_a_chars(&mut sec[574..702], "WINDOWCRAFT");
    write_d_chars(&mut sec[702..739], "");
    write_d_chars(&mut sec[739..776], "");
    write_d_chars(&mut sec[776..813], "");

    let long_time = time.iso_long();
    sec[813..830].copy_from_slice(&long_time);
    sec[830..847].copy_from_slice(&long_time);
    sec[847..863].fill(b'0');
    sec[864..880].fill(b'0');
    sec[881] = 0x01; // file structure version
    sec
}

/// Builds the El Torito Boot Record Volume Descriptor (sector 17).
pub(super) fn boot_record_descriptor(boot_catalog_sector: u32) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    sec[0] = 0x00;
    sec[1..6].copy_from_slice(b"CD001");
    sec[6] = 0x01;
    sec[7..30].copy_from_slice(b"EL TORITO SPECIFICATION");
    sec[71..75].copy_from_slice(&boot_catalog_sector.to_le_bytes());
    sec
}

/// Builds the ISO 9660 Volume Descriptor Set Terminator.
pub(super) fn terminator_descriptor() -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    sec[0] = 0xFF;
    sec[1..6].copy_from_slice(b"CD001");
    sec[6] = 0x01;
    sec
}

/// Builds the Type-L (little-endian) path table with only the root directory.
pub(super) fn path_table_l(root_dir_sector: u32) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    sec[0] = 1; // identifier length
    sec[1] = 0; // extended attribute length
    sec[2..6].copy_from_slice(&root_dir_sector.to_le_bytes());
    sec[6..8].copy_from_slice(&1u16.to_le_bytes());
    sec[8] = 0x00;
    sec[9] = 0x00; // padding
    sec
}

/// Builds the Type-M (big-endian) path table with only the root directory.
pub(super) fn path_table_m(root_dir_sector: u32) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    sec[0] = 1;
    sec[1] = 0;
    sec[2..6].copy_from_slice(&root_dir_sector.to_be_bytes());
    sec[6..8].copy_from_slice(&1u16.to_be_bytes());
    sec[8] = 0x00;
    sec[9] = 0x00;
    sec
}

/// Builds the ISO 9660 root directory containing `.`, `..` and `README.TXT;1`.
pub(super) fn root_directory_sector(root_dir_sector: u32, readme_sector: u32, time: BuildTime) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    let mut offset = 0;
    offset += write_dir_record(&mut sec, offset, root_dir_sector, SECTOR_SIZE_U32, time, 0x02, &[0x00]);
    offset += write_dir_record(&mut sec, offset, root_dir_sector, SECTOR_SIZE_U32, time, 0x02, &[0x01]);
    let _ = write_dir_record(&mut sec, offset, readme_sector, README_TEXT.len() as u32, time, 0x00, b"README.TXT;1");
    sec
}

/// Builds the single-sector `README.TXT` file payload for ISO 9660 readers.
pub(super) fn readme_sector() -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    sec[..README_TEXT.len()].copy_from_slice(README_TEXT);
    sec
}
