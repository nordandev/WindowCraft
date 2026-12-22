// Made by Nordan
//! CRC-ITU-T (CRC-16 CCITT) and ECMA-167 descriptor tag helpers.

/// UDF 1.50 uses ECMA-167 descriptor version 2 (NSR02).
pub(super) const DESCRIPTOR_VERSION: u16 = 2;
pub(super) const TAG_SERIAL_NUMBER: u16 = 1;

const CRC_POLY: u16 = 0x1021;

const fn build_table() -> [u16; 256] {
    let mut table = [0u16; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = (i as u16) << 8;
        let mut bit = 0;
        while bit < 8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ CRC_POLY;
            } else {
                crc <<= 1;
            }
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const CRC_TABLE: [u16; 256] = build_table();

/// Computes CRC-ITU-T (polynomial 0x1021, initial value 0) per ECMA-167 1/7.2.
pub(super) fn crc_itu_t(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &byte in data {
        let index = ((crc >> 8) ^ u16::from(byte)) as usize;
        crc = (crc << 8) ^ CRC_TABLE[index];
    }
    crc
}

/// Computes the ECMA-167 3/7.2.4 tag checksum over bytes 0..4 and 5..16.
pub(super) fn tag_checksum(tag: &[u8; 16]) -> u8 {
    let mut sum: u8 = 0;
    for &byte in &tag[..4] {
        sum = sum.wrapping_add(byte);
    }
    for &byte in &tag[5..16] {
        sum = sum.wrapping_add(byte);
    }
    sum
}

/// Writes the 16-byte ECMA-167 descriptor tag at `buf[0..16]`.
///
/// The CRC covers `buf[16..16 + crc_len]`. The body must already be filled in.
pub(super) fn finalize_tag(buf: &mut [u8], tag_id: u16, location: u32, crc_len: u16) {
    let body_end = 16 + usize::from(crc_len);
    let crc = crc_itu_t(&buf[16..body_end]);

    let mut tag = [0u8; 16];
    tag[0..2].copy_from_slice(&tag_id.to_le_bytes());
    tag[2..4].copy_from_slice(&DESCRIPTOR_VERSION.to_le_bytes());
    tag[5] = 0;
    tag[6..8].copy_from_slice(&TAG_SERIAL_NUMBER.to_le_bytes());
    tag[8..10].copy_from_slice(&crc.to_le_bytes());
    tag[10..12].copy_from_slice(&crc_len.to_le_bytes());
    tag[12..16].copy_from_slice(&location.to_le_bytes());
    tag[4] = tag_checksum(&tag);

    buf[0..16].copy_from_slice(&tag);
}
