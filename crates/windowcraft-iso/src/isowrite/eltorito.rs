// Made by Nordan
//! El Torito 1.0 boot catalog builder for BIOS and UEFI no-emulation images.

use crate::error::{IsoError, Result};
use crate::isowrite::Platform;
use crate::isowrite::iso9660::SECTOR_SIZE;

const BOOTABLE: u8 = 0x88;
const NO_EMULATION: u8 = 0x00;
const HEADER_MORE_SECTIONS: u8 = 0x90;
const HEADER_FINAL_SECTION: u8 = 0x91;

/// Resolved boot image placed in the ISO image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CatalogEntry {
    pub platform: Platform,
    /// Absolute 2048-byte sector number (Load RBA).
    pub rba: u32,
    /// Size of the boot image file in bytes.
    pub size_bytes: u64,
}

impl Platform {
    pub const fn el_torito_id(self) -> u8 {
        match self {
            Self::Bios => 0x00,
            Self::Uefi => 0xEF,
        }
    }
}

/// Virtual 512-byte sector count for an El Torito no-emulation entry.
///
/// Rounds up to 512-byte sectors and caps at `u16::MAX` (33,553,920 bytes).
/// A 2048-byte `etfsboot.com` produces 4; a 4096-byte one produces 8; a
/// 1.44 MB `efisys.bin` produces 2880.
pub(super) fn sector_count_512(size_bytes: u64) -> Result<u16> {
    if size_bytes == 0 {
        return Err(IsoError::Invalid("boot image file is empty".to_owned()));
    }
    let sectors = size_bytes.div_ceil(512);
    Ok(sectors.min(u64::from(u16::MAX)) as u16)
}

fn write_validation_entry(slot: &mut [u8], platform: Platform) {
    slot.fill(0);
    slot[0] = 0x01; // Header ID
    slot[1] = platform.el_torito_id();
    slot[4..15].copy_from_slice(b"WindowCraft");
    slot[30] = 0x55;
    slot[31] = 0xAA;

    let mut sum: u16 = 0;
    for &chunk in slot.as_chunks::<2>().0 {
        sum = sum.wrapping_add(u16::from_le_bytes(chunk));
    }
    let checksum = 0u16.wrapping_sub(sum);
    slot[28..30].copy_from_slice(&checksum.to_le_bytes());
}

fn write_boot_entry(slot: &mut [u8], entry: CatalogEntry) -> Result<()> {
    slot.fill(0);
    slot[0] = BOOTABLE;
    slot[1] = NO_EMULATION;
    // Load segment 0 selects the default 0x07C0 for BIOS and is ignored by UEFI.
    slot[2..4].copy_from_slice(&0u16.to_le_bytes());
    slot[6..8].copy_from_slice(&sector_count_512(entry.size_bytes)?.to_le_bytes());
    slot[8..12].copy_from_slice(&entry.rba.to_le_bytes());
    Ok(())
}

fn write_section_header(slot: &mut [u8], platform: Platform, is_final: bool) {
    slot.fill(0);
    slot[0] = if is_final { HEADER_FINAL_SECTION } else { HEADER_MORE_SECTIONS };
    slot[1] = platform.el_torito_id();
    slot[2..4].copy_from_slice(&1u16.to_le_bytes());
}

/// Builds the 2048-byte El Torito boot catalog sector.
///
/// The first entry becomes the Validation + Initial/Default entry (platform 0
/// for dual BIOS/UEFI, or 0xEF for UEFI-only ARM64). Each additional entry
/// gets its own Section Header and Section Entry.
pub(super) fn boot_catalog_sector(entries: &[CatalogEntry]) -> Result<[u8; SECTOR_SIZE]> {
    let Some((&first, rest)) = entries.split_first() else {
        return Err(IsoError::Invalid("boot catalog requires at least one boot image".to_owned()));
    };
    let required_bytes = 64 + rest.len() * 64;
    if required_bytes > SECTOR_SIZE {
        return Err(IsoError::Invalid("too many boot images for a single El Torito catalog sector".to_owned()));
    }

    let mut sec = [0u8; SECTOR_SIZE];
    write_validation_entry(&mut sec[0..32], first.platform);
    write_boot_entry(&mut sec[32..64], first)?;

    let mut offset = 64;
    for (index, &entry) in rest.iter().enumerate() {
        let is_final = index + 1 == rest.len();
        write_section_header(&mut sec[offset..offset + 32], entry.platform, is_final);
        offset += 32;
        write_boot_entry(&mut sec[offset..offset + 32], entry)?;
        offset += 32;
    }

    Ok(sec)
}
