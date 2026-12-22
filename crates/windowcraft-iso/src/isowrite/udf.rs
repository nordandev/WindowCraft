// Made by Nordan
//! ECMA-167 / OSTA UDF 1.50 descriptors, OSTA CS0 encoding and extent splitting.

use crate::isowrite::crc::finalize_tag;
use crate::isowrite::iso9660::{BuildTime, SECTOR_SIZE, SECTOR_SIZE_U32, SECTOR_SIZE_U64};

pub(super) const UDF_REVISION: u16 = 0x0150;

/// Maximum bytes in one UDF short allocation descriptor (top 2 bits hold extent type).
/// Lowered under `cfg(test)` to exercise multi-extent files without writing gigabytes.
#[cfg(not(test))]
pub(super) const MAX_EXTENT_BYTES: u32 = (1 << 30) - SECTOR_SIZE_U32;
#[cfg(test)]
pub(super) const MAX_EXTENT_BYTES: u32 = 64 * 1024;

/// Maximum `short_ad` entries that fit directly inside a 2048-byte File Entry.
pub(super) const MAX_FE_SHORT_ADS: usize = (SECTOR_SIZE - 176) / 8; // 234
/// Maximum `short_ad` entries that fit inside a 2048-byte Allocation Extent Descriptor.
pub(super) const MAX_AED_SHORT_ADS: usize = (SECTOR_SIZE - 24) / 8; // 253

pub(super) const TAG_PRIMARY_VD: u16 = 1;
pub(super) const TAG_ANCHOR_VDP: u16 = 2;
pub(super) const TAG_IMPL_USE_VD: u16 = 4;
pub(super) const TAG_PARTITION_D: u16 = 5;
pub(super) const TAG_LOGICAL_VD: u16 = 6;
pub(super) const TAG_UNALLOC_SPACE_D: u16 = 7;
pub(super) const TAG_TERMINATING_D: u16 = 8;
pub(super) const TAG_LVID: u16 = 9;
pub(super) const TAG_FILE_SET_D: u16 = 256;
pub(super) const TAG_FILE_ID_D: u16 = 257;
pub(super) const TAG_ALLOC_EXTENT_D: u16 = 258;
pub(super) const TAG_FILE_ENTRY: u16 = 261;

pub(super) const FILE_TYPE_DIR: u8 = 4;
pub(super) const FILE_TYPE_REGULAR: u8 = 5;

const EXTENT_TYPE_NEXT_AD: u32 = 3 << 30;
const OS_CLASS_WIN_NT: u8 = 6;
const OS_ID_WIN_NT: u8 = 0;

/// Encodes a string as OSTA CS0 compressed Unicode (`dchars`, no trailing length byte).
///
/// Uses compression ID 8 when every scalar fits in Latin-1 (<= 0xFF) and
/// compression ID 16 (UTF-16BE) otherwise.
pub(super) fn encode_dchars(text: &str) -> Vec<u8> {
    if text.is_empty() {
        return Vec::new();
    }
    if text.chars().all(|c| (c as u32) <= 0xFF) {
        let mut out = Vec::with_capacity(1 + text.chars().count());
        out.push(8);
        for c in text.chars() {
            out.push(c as u8);
        }
        out
    } else {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut out = Vec::with_capacity(1 + units.len() * 2);
        out.push(16);
        for u in units {
            out.extend_from_slice(&u.to_be_bytes());
        }
        out
    }
}

/// Writes an OSTA CS0 `dstring` into a fixed-size field (last byte is total length).
pub(super) fn write_dstring(dest: &mut [u8], text: &str) {
    dest.fill(0);
    if text.is_empty() || dest.len() < 2 {
        return;
    }
    let max_payload = dest.len() - 1;
    let encoded = encode_dchars(text);
    let len = if encoded.len() <= max_payload {
        encoded.len()
    } else if encoded[0] == 16 {
        // Keep 1 compression byte + even number of UTF-16BE bytes.
        let pairs = (max_payload - 1) / 2;
        1 + pairs * 2
    } else {
        max_payload
    };
    dest[..len].copy_from_slice(&encoded[..len]);
    dest[dest.len() - 1] = len as u8;
}

/// Writes an OSTA CS0 `charspec` (64 bytes).
fn write_charspec(dest: &mut [u8]) {
    dest.fill(0);
    dest[0] = 0; // CS0
    dest[1..24].copy_from_slice(b"OSTA Compressed Unicode");
}

/// Writes an ECMA-167 `timestamp` (12 bytes): Type 1 (local) with timezone 0 (UTC).
fn write_timestamp(dest: &mut [u8], time: BuildTime) {
    dest.fill(0);
    // Bits 15..12 = Type 1, bits 11..0 = 0 minutes from UTC.
    let type_and_tz: u16 = 0x1000;
    dest[0..2].copy_from_slice(&type_and_tz.to_le_bytes());
    dest[2..4].copy_from_slice(&time.year.to_le_bytes());
    dest[4] = time.month;
    dest[5] = time.day;
    dest[6] = time.hour;
    dest[7] = time.minute;
    dest[8] = time.second;
}

fn write_entity_id(dest: &mut [u8], id: &[u8], suffix: &[u8; 8]) {
    dest.fill(0);
    dest[0] = 0; // flags
    let copy_len = id.len().min(23);
    dest[1..1 + copy_len].copy_from_slice(&id[..copy_len]);
    dest[24..32].copy_from_slice(suffix);
}

fn write_domain_id(dest: &mut [u8]) {
    let rev = UDF_REVISION.to_le_bytes();
    let suffix = [rev[0], rev[1], 0, 0, 0, 0, 0, 0];
    write_entity_id(dest, b"*OSTA UDF Compliant", &suffix);
}

fn write_udf_id(dest: &mut [u8], id: &[u8]) {
    let rev = UDF_REVISION.to_le_bytes();
    let suffix = [rev[0], rev[1], OS_CLASS_WIN_NT, OS_ID_WIN_NT, 0, 0, 0, 0];
    write_entity_id(dest, id, &suffix);
}

fn write_impl_id(dest: &mut [u8]) {
    let suffix = [OS_CLASS_WIN_NT, OS_ID_WIN_NT, 0, 0, 0, 0, 0, 0];
    write_entity_id(dest, b"*WindowCraft", &suffix);
}

fn write_extent_ad(dest: &mut [u8], length: u32, location: u32) {
    dest[0..4].copy_from_slice(&length.to_le_bytes());
    dest[4..8].copy_from_slice(&location.to_le_bytes());
}

fn write_long_ad(dest: &mut [u8], length: u32, lbn: u32, partition: u16, unique_id_low: u32) {
    dest.fill(0);
    dest[0..4].copy_from_slice(&length.to_le_bytes());
    dest[4..8].copy_from_slice(&lbn.to_le_bytes());
    dest[8..10].copy_from_slice(&partition.to_le_bytes());
    // OSTA UDF 1.50 2.3.10.1 / 3.2.1.1: ADImpUse flags=0 (bytes 10..12), uniqueId (bytes 12..16).
    dest[12..16].copy_from_slice(&unique_id_low.to_le_bytes());
}

fn write_short_ad(dest: &mut [u8], length_and_type: u32, lbn: u32) {
    dest[0..4].copy_from_slice(&length_and_type.to_le_bytes());
    dest[4..8].copy_from_slice(&lbn.to_le_bytes());
}

/// Builds a UDF Volume Recognition Sequence sector (`BEA01`, `NSR02`, or `TEA01`).
pub(super) fn vrs_sector(id: &[u8; 5]) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    sec[0] = 0x00;
    sec[1..6].copy_from_slice(id);
    sec[6] = 0x01;
    sec
}

/// Builds an Anchor Volume Descriptor Pointer (Tag ID 2).
pub(super) fn anchor_vdp(tag_location: u32, mvds_location: u32, rvds_location: u32, vds_bytes: u32) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    write_extent_ad(&mut sec[16..24], vds_bytes, mvds_location);
    write_extent_ad(&mut sec[24..32], vds_bytes, rvds_location);
    finalize_tag(&mut sec, TAG_ANCHOR_VDP, tag_location, 512 - 16);
    sec
}

/// Builds a UDF Primary Volume Descriptor (Tag ID 1).
pub(super) fn primary_vd(tag_location: u32, volume_label: &str, time: BuildTime) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    sec[16..20].copy_from_slice(&0u32.to_le_bytes()); // VDS number
    sec[20..24].copy_from_slice(&0u32.to_le_bytes()); // PVD number
    write_dstring(&mut sec[24..56], volume_label);
    sec[56..58].copy_from_slice(&1u16.to_le_bytes()); // VolumeSequenceNumber
    sec[58..60].copy_from_slice(&1u16.to_le_bytes()); // MaximumVolumeSequenceNumber
    sec[60..62].copy_from_slice(&2u16.to_le_bytes()); // InterchangeLevel
    sec[62..64].copy_from_slice(&2u16.to_le_bytes()); // MaximumInterchangeLevel
    sec[64..68].copy_from_slice(&1u32.to_le_bytes()); // CharacterSetList
    sec[68..72].copy_from_slice(&1u32.to_le_bytes()); // MaximumCharacterSetList

    let vol_set_id = format!("{:016X}{}", time.unix_secs, volume_label);
    write_dstring(&mut sec[72..200], &vol_set_id);

    write_charspec(&mut sec[200..264]);
    write_charspec(&mut sec[264..328]);
    write_impl_id(&mut sec[344..376]);
    write_timestamp(&mut sec[376..388], time);
    write_impl_id(&mut sec[388..420]);

    finalize_tag(&mut sec, TAG_PRIMARY_VD, tag_location, 512 - 16);
    sec
}

/// Builds an Implementation Use Volume Descriptor (Tag ID 4) with `*UDF LV Info`.
pub(super) fn impl_use_vd(tag_location: u32, volume_label: &str) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    sec[16..20].copy_from_slice(&1u32.to_le_bytes()); // VDS number
    write_udf_id(&mut sec[20..52], b"*UDF LV Info");
    write_charspec(&mut sec[52..116]);
    write_dstring(&mut sec[116..244], volume_label);
    write_impl_id(&mut sec[352..384]);

    finalize_tag(&mut sec, TAG_IMPL_USE_VD, tag_location, 512 - 16);
    sec
}

/// Builds a Partition Descriptor (Tag ID 5) for read-only partition 0 (`+NSR02`).
pub(super) fn partition_d(tag_location: u32, partition_start: u32, partition_length: u32) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    sec[16..20].copy_from_slice(&2u32.to_le_bytes()); // VDS number
    sec[20..22].copy_from_slice(&1u16.to_le_bytes()); // PartitionFlags: allocated
    sec[22..24].copy_from_slice(&0u16.to_le_bytes()); // PartitionNumber: 0
    write_entity_id(&mut sec[24..56], b"+NSR02", &[0; 8]);
    sec[184..188].copy_from_slice(&1u32.to_le_bytes()); // AccessType: 1 = Read-Only
    sec[188..192].copy_from_slice(&partition_start.to_le_bytes());
    sec[192..196].copy_from_slice(&partition_length.to_le_bytes());
    write_impl_id(&mut sec[196..228]);

    finalize_tag(&mut sec, TAG_PARTITION_D, tag_location, 512 - 16);
    sec
}

/// Builds a Logical Volume Descriptor (Tag ID 6) with Type 1 partition map.
pub(super) fn logical_vd(
    tag_location: u32,
    volume_label: &str,
    lvis_location: u32,
    lvis_bytes: u32,
) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    sec[16..20].copy_from_slice(&3u32.to_le_bytes()); // VDS number
    write_charspec(&mut sec[20..84]);
    write_dstring(&mut sec[84..212], volume_label);
    sec[212..216].copy_from_slice(&SECTOR_SIZE_U32.to_le_bytes());
    write_domain_id(&mut sec[216..248]);
    // File Set Descriptor extent at partition 0, LBN 0 (2 sectors: FSD + TD).
    write_long_ad(&mut sec[248..264], 2 * SECTOR_SIZE_U32, 0, 0, 0);
    sec[264..268].copy_from_slice(&6u32.to_le_bytes()); // MapTableLength
    sec[268..272].copy_from_slice(&1u32.to_le_bytes()); // NumberOfPartitionMaps
    write_impl_id(&mut sec[272..304]);
    write_extent_ad(&mut sec[432..440], lvis_bytes, lvis_location);

    // Type 1 Partition Map (6 bytes at 440..446).
    sec[440] = 1; // Type 1
    sec[441] = 6; // Length
    sec[442..444].copy_from_slice(&1u16.to_le_bytes()); // VolumeSequenceNumber
    sec[444..446].copy_from_slice(&0u16.to_le_bytes()); // PartitionNumber

    finalize_tag(&mut sec, TAG_LOGICAL_VD, tag_location, 446 - 16);
    sec
}

/// Builds an Unallocated Space Descriptor (Tag ID 7) with zero extents.
pub(super) fn unallocated_space_d(tag_location: u32) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    sec[16..20].copy_from_slice(&4u32.to_le_bytes()); // VDS number
    sec[20..24].copy_from_slice(&0u32.to_le_bytes()); // NumberOfAllocationDescriptors
    finalize_tag(&mut sec, TAG_UNALLOC_SPACE_D, tag_location, 24 - 16);
    sec
}

/// Builds a Terminating Descriptor (Tag ID 8).
pub(super) fn terminating_d(tag_location: u32) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    finalize_tag(&mut sec, TAG_TERMINATING_D, tag_location, 512 - 16);
    sec
}

/// Builds a closed Logical Volume Integrity Descriptor (Tag ID 9).
pub(super) fn logical_volume_integrity_d(
    tag_location: u32,
    partition_sectors: u32,
    num_files: u32,
    num_dirs: u32,
    next_unique_id: u64,
    time: BuildTime,
) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    write_timestamp(&mut sec[16..28], time);
    sec[28..32].copy_from_slice(&1u32.to_le_bytes()); // Close Integrity
    // LogicalVolumeContentsUse[0..8]: next unused UniqueID.
    sec[40..48].copy_from_slice(&next_unique_id.to_le_bytes());
    sec[72..76].copy_from_slice(&1u32.to_le_bytes()); // NumberOfPartitions
    sec[76..80].copy_from_slice(&46u32.to_le_bytes()); // LengthOfImplementationUse
    sec[80..84].copy_from_slice(&0u32.to_le_bytes()); // FreeSpaceTable[0] (read-only)
    sec[84..88].copy_from_slice(&partition_sectors.to_le_bytes()); // SizeTable[0]

    // ImplementationUse (46 bytes at 88..134).
    write_impl_id(&mut sec[88..120]);
    sec[120..124].copy_from_slice(&num_files.to_le_bytes());
    sec[124..128].copy_from_slice(&num_dirs.to_le_bytes());
    sec[128..130].copy_from_slice(&UDF_REVISION.to_le_bytes()); // MinUDFReadRevision
    sec[130..132].copy_from_slice(&UDF_REVISION.to_le_bytes()); // MinUDFWriteRevision
    sec[132..134].copy_from_slice(&UDF_REVISION.to_le_bytes()); // MaxUDFWriteRevision

    finalize_tag(&mut sec, TAG_LVID, tag_location, 134 - 16);
    sec
}

/// Builds a File Set Descriptor (Tag ID 256) at partition LBN 0.
pub(super) fn file_set_d(volume_label: &str, root_fe_lbn: u32, time: BuildTime) -> [u8; SECTOR_SIZE] {
    let mut sec = [0u8; SECTOR_SIZE];
    write_timestamp(&mut sec[16..28], time);
    sec[28..30].copy_from_slice(&3u16.to_le_bytes()); // InterchangeLevel
    sec[30..32].copy_from_slice(&3u16.to_le_bytes()); // MaximumInterchangeLevel
    sec[32..36].copy_from_slice(&1u32.to_le_bytes()); // CharacterSetList
    sec[36..40].copy_from_slice(&1u32.to_le_bytes()); // MaximumCharacterSetList
    sec[40..44].copy_from_slice(&0u32.to_le_bytes()); // FileSetNumber
    sec[44..48].copy_from_slice(&0u32.to_le_bytes()); // FileSetDescriptorNumber
    write_charspec(&mut sec[48..112]);
    write_dstring(&mut sec[112..240], volume_label);
    write_charspec(&mut sec[240..304]);
    write_dstring(&mut sec[304..336], volume_label);
    write_long_ad(&mut sec[400..416], SECTOR_SIZE_U32, root_fe_lbn, 0, 0);
    write_domain_id(&mut sec[416..448]);

    finalize_tag(&mut sec, TAG_FILE_SET_D, 0, 512 - 16);
    sec
}

/// Byte length of one 4-byte-padded File Identifier Descriptor.
pub(super) const fn fid_padded_len(encoded_name_len: usize) -> usize {
    (38 + encoded_name_len + 3) & !3
}

/// Appends one File Identifier Descriptor (Tag ID 257) to `stream`.
pub(super) fn push_fid(
    stream: &mut Vec<u8>,
    dir_start_lbn: u32,
    characteristics: u8,
    target_fe_lbn: u32,
    target_unique_id: u64,
    encoded_name: &[u8],
) {
    let start_offset = stream.len();
    let tag_location = dir_start_lbn + (start_offset / SECTOR_SIZE) as u32;
    let total_len = fid_padded_len(encoded_name.len());

    stream.resize(start_offset + total_len, 0);
    let fid = &mut stream[start_offset..start_offset + total_len];
    fid[16..18].copy_from_slice(&1u16.to_le_bytes()); // FileVersionNumber
    fid[18] = characteristics;
    fid[19] = encoded_name.len() as u8;
    write_long_ad(&mut fid[20..36], SECTOR_SIZE_U32, target_fe_lbn, 0, target_unique_id as u32);
    fid[36..38].copy_from_slice(&0u16.to_le_bytes()); // LengthOfImplementationUse
    fid[38..38 + encoded_name.len()].copy_from_slice(encoded_name);

    finalize_tag(fid, TAG_FILE_ID_D, tag_location, (total_len - 16) as u16);
}

/// Computes the number of data extents needed for a stream of `size` bytes.
pub(super) fn data_extent_count(size: u64, max_extent_bytes: u32) -> usize {
    if size == 0 {
        return 0;
    }
    debug_assert!(max_extent_bytes > 0 && max_extent_bytes.is_multiple_of(SECTOR_SIZE_U32));
    size.div_ceil(u64::from(max_extent_bytes)) as usize
}

/// Computes how many Allocation Extent Descriptors (Tag ID 258) a File Entry needs.
pub(super) fn aed_count_for_size(size: u64, max_extent_bytes: u32) -> u32 {
    let n = data_extent_count(size, max_extent_bytes);
    if n <= MAX_FE_SHORT_ADS {
        return 0;
    }
    // FE keeps (MAX_FE_SHORT_ADS - 1) data extents plus 1 continuation descriptor.
    let remaining = n - (MAX_FE_SHORT_ADS - 1);
    if remaining <= MAX_AED_SHORT_ADS {
        1
    } else {
        // Each non-final AED holds (MAX_AED_SHORT_ADS - 1) data extents plus 1 continuation.
        let overflow = remaining - MAX_AED_SHORT_ADS;
        1 + overflow.div_ceil(MAX_AED_SHORT_ADS - 1) as u32
    }
}

/// Builds the contiguous list of `(extent_length_bytes, start_lbn)` pairs for a stream.
fn split_data_extents(size: u64, start_lbn: u32, max_extent_bytes: u32) -> Vec<(u32, u32)> {
    if size == 0 {
        return Vec::new();
    }
    let max_u64 = u64::from(max_extent_bytes);
    let max_sectors = max_extent_bytes / SECTOR_SIZE_U32;
    let mut extents = Vec::with_capacity(data_extent_count(size, max_extent_bytes));
    let mut remaining = size;
    let mut lbn = start_lbn;
    while remaining > 0 {
        let len = remaining.min(max_u64) as u32;
        extents.push((len, lbn));
        remaining -= u64::from(len);
        lbn += max_sectors;
    }
    extents
}

/// Parameters for building a File Entry (Tag ID 261) and any trailing AED blocks.
pub(super) struct FileEntrySpec {
    pub fe_lbn: u32,
    pub file_type: u8,
    pub link_count: u16,
    pub size: u64,
    pub data_start_lbn: u32,
    pub unique_id: u64,
    pub time: BuildTime,
    pub max_extent_bytes: u32,
}

/// Builds the File Entry sector plus any immediately following Allocation Extent
/// Descriptor sectors (`fe_lbn + 1`, `fe_lbn + 2`, ...).
pub(super) fn build_file_entry_blocks(spec: &FileEntrySpec) -> Vec<[u8; SECTOR_SIZE]> {
    let data_extents = split_data_extents(spec.size, spec.data_start_lbn, spec.max_extent_bytes);
    let expected_aeds = aed_count_for_size(spec.size, spec.max_extent_bytes) as usize;
    let mut blocks = Vec::with_capacity(1 + expected_aeds);

    // Build the FE sector.
    let mut fe = [0u8; SECTOR_SIZE];

    // ICBTag (20 bytes at 16..36): Strategy 4, short_ad (flags = 0).
    fe[20..22].copy_from_slice(&4u16.to_le_bytes()); // StrategyType = 4
    fe[24..26].copy_from_slice(&1u16.to_le_bytes()); // MaximumNumberOfEntries = 1
    fe[27] = spec.file_type;
    fe[34..36].copy_from_slice(&0u16.to_le_bytes()); // Flags = short_ad (0)

    fe[36..40].copy_from_slice(&u32::MAX.to_le_bytes()); // Uid: unspecified
    fe[40..44].copy_from_slice(&u32::MAX.to_le_bytes()); // Gid: unspecified
    let permissions: u32 = if spec.file_type == FILE_TYPE_DIR { 0x14A5 } else { 0x1084 };
    fe[44..48].copy_from_slice(&permissions.to_le_bytes());
    fe[48..50].copy_from_slice(&spec.link_count.to_le_bytes());
    fe[56..64].copy_from_slice(&spec.size.to_le_bytes());
    let blocks_recorded = spec.size.div_ceil(SECTOR_SIZE_U64);
    fe[64..72].copy_from_slice(&blocks_recorded.to_le_bytes());
    write_timestamp(&mut fe[72..84], spec.time);
    write_timestamp(&mut fe[84..96], spec.time);
    write_timestamp(&mut fe[96..108], spec.time);
    fe[108..112].copy_from_slice(&1u32.to_le_bytes()); // Checkpoint
    write_impl_id(&mut fe[128..160]);
    fe[160..168].copy_from_slice(&spec.unique_id.to_le_bytes());
    fe[168..172].copy_from_slice(&0u32.to_le_bytes()); // LengthOfExtendedAttributes

    if data_extents.len() <= MAX_FE_SHORT_ADS {
        let l_ad = (data_extents.len() * 8) as u32;
        fe[172..176].copy_from_slice(&l_ad.to_le_bytes());
        for (i, &(len, lbn)) in data_extents.iter().enumerate() {
            write_short_ad(&mut fe[176 + i * 8..176 + (i + 1) * 8], len, lbn);
        }
        finalize_tag(&mut fe, TAG_FILE_ENTRY, spec.fe_lbn, (160 + l_ad) as u16);
        blocks.push(fe);
        return blocks;
    }

    // Spill into Allocation Extent Descriptors at fe_lbn + 1, fe_lbn + 2, ...
    let inline_count = MAX_FE_SHORT_ADS - 1;
    let fe_l_ad = (MAX_FE_SHORT_ADS * 8) as u32;
    fe[172..176].copy_from_slice(&fe_l_ad.to_le_bytes());
    for (i, &(len, lbn)) in data_extents[..inline_count].iter().enumerate() {
        write_short_ad(&mut fe[176 + i * 8..176 + (i + 1) * 8], len, lbn);
    }
    let first_aed_lbn = spec.fe_lbn + 1;
    write_short_ad(
        &mut fe[176 + inline_count * 8..176 + MAX_FE_SHORT_ADS * 8],
        EXTENT_TYPE_NEXT_AD | SECTOR_SIZE_U32,
        first_aed_lbn,
    );
    finalize_tag(&mut fe, TAG_FILE_ENTRY, spec.fe_lbn, (160 + fe_l_ad) as u16);
    blocks.push(fe);

    let mut cursor = inline_count;
    let mut aed_lbn = first_aed_lbn;
    while cursor < data_extents.len() {
        let mut aed = [0u8; SECTOR_SIZE];
        let remaining = data_extents.len() - cursor;
        let (take, has_next) = if remaining <= MAX_AED_SHORT_ADS {
            (remaining, false)
        } else {
            (MAX_AED_SHORT_ADS - 1, true)
        };
        let ad_count = take + usize::from(has_next);
        let l_ad = (ad_count * 8) as u32;

        // PreviousAllocationExtentLocation is 0 per OSTA UDF 1.50 2.3.11.
        aed[16..20].copy_from_slice(&0u32.to_le_bytes());
        aed[20..24].copy_from_slice(&l_ad.to_le_bytes());

        for (i, &(len, lbn)) in data_extents[cursor..cursor + take].iter().enumerate() {
            write_short_ad(&mut aed[24 + i * 8..24 + (i + 1) * 8], len, lbn);
        }
        if has_next {
            write_short_ad(
                &mut aed[24 + take * 8..24 + ad_count * 8],
                EXTENT_TYPE_NEXT_AD | SECTOR_SIZE_U32,
                aed_lbn + 1,
            );
        }

        // OSTA UDF 1.50 2.3.11: CRC covers the 8-byte AED body plus its allocation descriptors.
        finalize_tag(&mut aed, TAG_ALLOC_EXTENT_D, aed_lbn, (8 + l_ad) as u16);
        blocks.push(aed);

        cursor += take;
        aed_lbn += 1;
    }

    debug_assert_eq!(blocks.len(), 1 + expected_aeds);
    blocks
}
