// Made by Nordan
//! Pure-Rust ISO 9660 + El Torito + UDF 1.50 verifier and unit tests.

use super::*;
use crate::isowrite::crc::{DESCRIPTOR_VERSION, crc_itu_t, tag_checksum};
use crate::isowrite::eltorito::sector_count_512;
use crate::isowrite::iso9660::{README_TEXT, SECTOR_SIZE};
use crate::isowrite::udf::{
    FILE_TYPE_DIR, FILE_TYPE_REGULAR, MAX_AED_SHORT_ADS, MAX_EXTENT_BYTES, MAX_FE_SHORT_ADS, TAG_ALLOC_EXTENT_D,
    TAG_ANCHOR_VDP, TAG_FILE_ENTRY, TAG_FILE_ID_D, TAG_FILE_SET_D, TAG_IMPL_USE_VD, TAG_LOGICAL_VD, TAG_LVID,
    TAG_PARTITION_D, TAG_PRIMARY_VD, TAG_TERMINATING_D, TAG_UNALLOC_SPACE_D, UDF_REVISION,
};
use std::collections::{BTreeMap, BTreeSet};
use windowcraft_engine::EngineError;

// ---------------------------------------------------------------------------
// Pure-Rust ISO 9660 + El Torito + UDF 1.50 reader used by tests
// ---------------------------------------------------------------------------

fn le16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn le32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn be32(b: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn le64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes(b[off..off + 8].try_into().unwrap())
}

fn decode_dchars(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    match bytes[0] {
        8 => bytes[1..].iter().map(|&b| char::from(b)).collect(),
        16 => {
            assert!((bytes.len() - 1).is_multiple_of(2), "odd UTF-16BE byte count");
            let units: Vec<u16> = bytes[1..].as_chunks::<2>().0.iter().copied().map(u16::from_be_bytes).collect();
            String::from_utf16(&units).expect("valid UTF-16BE")
        }
        other => panic!("unexpected OSTA CS0 compression ID {other}"),
    }
}

fn decode_dstring(field: &[u8]) -> String {
    let len = usize::from(*field.last().unwrap());
    if len == 0 {
        return String::new();
    }
    assert!(len < field.len(), "dstring length {len} exceeds field {}", field.len());
    decode_dchars(&field[..len])
}

fn verify_tag(buf: &[u8], expected_id: u16, expected_loc: u32) -> u16 {
    assert!(buf.len() >= 16);
    let tag: [u8; 16] = buf[..16].try_into().unwrap();
    let tag_id = le16(&tag, 0);
    let version = le16(&tag, 2);
    let checksum = tag[4];
    let crc = le16(&tag, 8);
    let crc_len = le16(&tag, 10);
    let location = le32(&tag, 12);

    assert_eq!(tag_id, expected_id, "tag ID mismatch at location {expected_loc}");
    assert_eq!(version, DESCRIPTOR_VERSION, "descriptor version mismatch for tag {expected_id}");
    assert_eq!(checksum, tag_checksum(&tag), "tag checksum mismatch for tag {expected_id} at {expected_loc}");
    assert_eq!(location, expected_loc, "tag location mismatch for tag {expected_id}");
    let body_end = 16 + usize::from(crc_len);
    assert!(body_end <= buf.len(), "CRC length {crc_len} exceeds buffer {}", buf.len());
    assert_eq!(crc, crc_itu_t(&buf[16..body_end]), "descriptor CRC mismatch for tag {expected_id} at {expected_loc}");
    crc_len
}

#[derive(Debug)]
struct ParsedBootEntry {
    platform_id: u8,
    sector_count: u16,
    rba: u32,
}

#[derive(Debug)]
struct ParsedFile {
    bytes: Vec<u8>,
    extent_count: usize,
    aed_count: usize,
    first_data_lbn: Option<u32>,
}

#[derive(Debug)]
struct ParsedIso {
    iso_label: String,
    udf_pvd_label: String,
    udf_iuvd_label: String,
    udf_lvd_label: String,
    udf_fsd_lv_label: String,
    udf_fsd_fs_label: String,
    boot_entries: Vec<ParsedBootEntry>,
    lvid_files: u32,
    lvid_dirs: u32,
    partition_start: u32,
    dirs: BTreeSet<String>,
    files: BTreeMap<String, ParsedFile>,
}

struct IsoReader<'a> {
    data: &'a [u8],
}

impl<'a> IsoReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        assert_eq!(data.len() % SECTOR_SIZE, 0, "ISO size is not a multiple of 2048");
        Self { data }
    }

    fn total_sectors(&self) -> u32 {
        (self.data.len() / SECTOR_SIZE) as u32
    }

    fn sector(&self, lba: u32) -> &'a [u8] {
        let start = (lba as usize) * SECTOR_SIZE;
        &self.data[start..start + SECTOR_SIZE]
    }

    fn parse(&self) -> ParsedIso {
        // 1. System area: 16 zero sectors.
        assert!(self.data[..16 * SECTOR_SIZE].iter().all(|&b| b == 0), "system area must be zero");

        // 2. ISO 9660 Primary Volume Descriptor at sector 16.
        let pvd = self.sector(16);
        assert_eq!(pvd[0], 0x01);
        assert_eq!(&pvd[1..6], b"CD001");
        assert_eq!(pvd[6], 0x01);
        let iso_label = std::str::from_utf8(&pvd[40..72]).unwrap().trim_end().to_owned();
        assert_eq!(le32(pvd, 80), self.total_sectors());
        assert_eq!(be32(pvd, 84), self.total_sectors());
        assert_eq!(le16(pvd, 128), SECTOR_SIZE as u16);

        // Verify ISO 9660 root directory and README.TXT.
        let iso_root_lba = le32(pvd, 156 + 2);
        let iso_root = self.sector(iso_root_lba);
        let dot_len = usize::from(iso_root[0]);
        let dotdot_len = usize::from(iso_root[dot_len]);
        let readme_rec = &iso_root[dot_len + dotdot_len..];
        let readme_name_len = usize::from(readme_rec[32]);
        assert_eq!(&readme_rec[33..33 + readme_name_len], b"README.TXT;1");
        let readme_lba = le32(readme_rec, 2);
        let readme_size = le32(readme_rec, 10) as usize;
        assert_eq!(&self.sector(readme_lba)[..readme_size], README_TEXT);

        // 3. Remaining ISO volume descriptors + El Torito Boot Record + UDF VRS.
        let mut cursor = 17u32;
        let mut boot_catalog_lba = None;
        loop {
            let vd = self.sector(cursor);
            assert_eq!(&vd[1..6], b"CD001");
            match vd[0] {
                0x00 => {
                    assert_eq!(&vd[7..30], b"EL TORITO SPECIFICATION");
                    boot_catalog_lba = Some(le32(vd, 71));
                }
                0xFF => {
                    cursor += 1;
                    break;
                }
                other => panic!("unexpected ISO 9660 volume descriptor type {other}"),
            }
            cursor += 1;
        }

        // UDF Volume Recognition Sequence: BEA01, NSR02, TEA01.
        assert_eq!(&self.sector(cursor)[1..6], b"BEA01");
        assert_eq!(&self.sector(cursor + 1)[1..6], b"NSR02");
        assert_eq!(&self.sector(cursor + 2)[1..6], b"TEA01");

        // 4. Parse El Torito Boot Catalog when present.
        let boot_entries = if let Some(cat_lba) = boot_catalog_lba {
            self.parse_boot_catalog(cat_lba)
        } else {
            Vec::new()
        };

        // 5. UDF Anchors at sector 256 and last sector (N - 1).
        let avdp_first = self.sector(256);
        verify_tag(avdp_first, TAG_ANCHOR_VDP, 256);
        let mvds_len = le32(avdp_first, 16);
        let mvds_loc = le32(avdp_first, 20);
        let rvds_len = le32(avdp_first, 24);
        let rvds_loc = le32(avdp_first, 28);

        let last_sector = self.total_sectors() - 1;
        let avdp_last = self.sector(last_sector);
        verify_tag(avdp_last, TAG_ANCHOR_VDP, last_sector);
        assert_eq!(le32(avdp_last, 16), mvds_len);
        assert_eq!(le32(avdp_last, 20), mvds_loc);
        assert_eq!(le32(avdp_last, 24), rvds_len);
        assert_eq!(le32(avdp_last, 28), rvds_loc);

        // 6. Verify both Main VDS and Reserve VDS.
        let main_vds = self.parse_vds(mvds_loc, mvds_len);
        let reserve_vds = self.parse_vds(rvds_loc, rvds_len);
        assert_eq!(main_vds, reserve_vds);

        // 7. Verify LVID + TD in LVIS.
        let lvid_sec = self.sector(main_vds.lvis_loc);
        verify_tag(lvid_sec, TAG_LVID, main_vds.lvis_loc);
        assert_eq!(le32(lvid_sec, 28), 1, "LVID must have Close Integrity (1)");
        assert_eq!(le32(lvid_sec, 72), 1, "LVID partition count");
        assert_eq!(le32(lvid_sec, 76), 46, "LVID impl use length");
        assert_eq!(le32(lvid_sec, 80), 0, "read-only free space is 0");
        assert_eq!(le32(lvid_sec, 84), main_vds.partition_len);
        let lvid_files = le32(lvid_sec, 120);
        let lvid_dirs = le32(lvid_sec, 124);
        assert_eq!(le16(lvid_sec, 128), UDF_REVISION);
        assert_eq!(le16(lvid_sec, 130), UDF_REVISION);
        assert_eq!(le16(lvid_sec, 132), UDF_REVISION);
        verify_tag(self.sector(main_vds.lvis_loc + 1), TAG_TERMINATING_D, main_vds.lvis_loc + 1);

        // 8. File Set Descriptor at partition start + fsd_lbn.
        let fsd_sec = self.sector(main_vds.partition_start + main_vds.fsd_lbn);
        verify_tag(fsd_sec, TAG_FILE_SET_D, main_vds.fsd_lbn);
        let udf_fsd_lv_label = decode_dstring(&fsd_sec[112..240]);
        let udf_fsd_fs_label = decode_dstring(&fsd_sec[304..336]);
        assert_eq!(&fsd_sec[417..436], b"*OSTA UDF Compliant");
        assert_eq!(le16(fsd_sec, 440), UDF_REVISION);
        let root_fe_lbn = le32(fsd_sec, 404);
        verify_tag(
            self.sector(main_vds.partition_start + main_vds.fsd_lbn + 1),
            TAG_TERMINATING_D,
            main_vds.fsd_lbn + 1,
        );

        // 9. Walk UDF tree starting from root File Entry.
        let mut dirs = BTreeSet::new();
        let mut files = BTreeMap::new();
        self.walk_udf_dir(main_vds.partition_start, root_fe_lbn, root_fe_lbn, "", &mut dirs, &mut files);

        ParsedIso {
            iso_label,
            udf_pvd_label: main_vds.pvd_label,
            udf_iuvd_label: main_vds.iuvd_label,
            udf_lvd_label: main_vds.lvd_label,
            udf_fsd_lv_label,
            udf_fsd_fs_label,
            boot_entries,
            lvid_files,
            lvid_dirs,
            partition_start: main_vds.partition_start,
            dirs,
            files,
        }
    }

    fn parse_boot_catalog(&self, cat_lba: u32) -> Vec<ParsedBootEntry> {
        let sec = self.sector(cat_lba);
        // Validation Entry (bytes 0..32).
        assert_eq!(sec[0], 0x01, "validation entry header ID");
        assert_eq!(sec[30], 0x55, "validation key byte 0x55");
        assert_eq!(sec[31], 0xAA, "validation key byte 0xAA");
        let sum: u16 = sec[0..32]
            .as_chunks::<2>()
            .0
            .iter()
            .fold(0u16, |acc, &c| acc.wrapping_add(u16::from_le_bytes(c)));
        assert_eq!(sum, 0, "validation entry 16-bit checksum must sum to 0");
        let default_platform = sec[1];

        // Initial/Default Entry (bytes 32..64).
        assert_eq!(sec[32], 0x88, "default entry must be bootable");
        assert_eq!(sec[33], 0x00, "default entry must be no-emulation");
        assert_eq!(le16(sec, 34), 0, "load segment must be 0");
        let mut entries = vec![ParsedBootEntry {
            platform_id: default_platform,
            sector_count: le16(sec, 38),
            rba: le32(sec, 40),
        }];

        // Optional Section Headers + Section Entries.
        let mut off = 64;
        while off + 32 <= SECTOR_SIZE && sec[off] != 0 {
            let header = sec[off];
            assert!(header == 0x90 || header == 0x91, "unexpected section header {header:#x}");
            let platform_id = sec[off + 1];
            let count = usize::from(le16(sec, off + 2));
            off += 32;
            for _ in 0..count {
                assert_eq!(sec[off], 0x88);
                assert_eq!(sec[off + 1], 0x00);
                assert_eq!(le16(sec, off + 2), 0);
                entries.push(ParsedBootEntry {
                    platform_id,
                    sector_count: le16(sec, off + 6),
                    rba: le32(sec, off + 8),
                });
                off += 32;
            }
            if header == 0x91 {
                break;
            }
        }
        entries
    }

    fn parse_vds(&self, start_lba: u32, len_bytes: u32) -> ParsedVds {
        let count = len_bytes / SECTOR_SIZE as u32;
        let mut pvd_label = None;
        let mut iuvd_label = None;
        let mut partition_start = None;
        let mut partition_len = None;
        let mut lvd_label = None;
        let mut fsd_lbn = None;
        let mut lvis_loc = None;
        let mut saw_usd = false;
        let mut saw_td = false;

        for i in 0..count {
            let lba = start_lba + i;
            let sec = self.sector(lba);
            let tag_id = le16(sec, 0);
            verify_tag(sec, tag_id, lba);
            match tag_id {
                TAG_PRIMARY_VD => pvd_label = Some(decode_dstring(&sec[24..56])),
                TAG_IMPL_USE_VD => {
                    assert_eq!(&sec[21..33], b"*UDF LV Info");
                    assert_eq!(le16(sec, 44), UDF_REVISION);
                    iuvd_label = Some(decode_dstring(&sec[116..244]));
                }
                TAG_PARTITION_D => {
                    assert_eq!(&sec[25..31], b"+NSR02");
                    assert_eq!(le32(sec, 184), 1, "read-only partition access type");
                    partition_start = Some(le32(sec, 188));
                    partition_len = Some(le32(sec, 192));
                }
                TAG_LOGICAL_VD => {
                    lvd_label = Some(decode_dstring(&sec[84..212]));
                    assert_eq!(le32(sec, 212), SECTOR_SIZE as u32);
                    assert_eq!(&sec[217..236], b"*OSTA UDF Compliant");
                    assert_eq!(le16(sec, 240), UDF_REVISION);
                    fsd_lbn = Some(le32(sec, 252));
                    lvis_loc = Some(le32(sec, 436));
                    assert_eq!(sec[440], 1, "Type 1 partition map");
                    assert_eq!(sec[441], 6, "Type 1 partition map length");
                }
                TAG_UNALLOC_SPACE_D => saw_usd = true,
                TAG_TERMINATING_D => {
                    saw_td = true;
                    break;
                }
                other => panic!("unexpected VDS tag {other} at sector {lba}"),
            }
        }
        assert!(saw_usd && saw_td, "VDS missing USD or Terminating Descriptor");
        ParsedVds {
            pvd_label: pvd_label.unwrap(),
            iuvd_label: iuvd_label.unwrap(),
            partition_start: partition_start.unwrap(),
            partition_len: partition_len.unwrap(),
            lvd_label: lvd_label.unwrap(),
            fsd_lbn: fsd_lbn.unwrap(),
            lvis_loc: lvis_loc.unwrap(),
        }
    }

    fn read_fe_stream(&self, part_start: u32, fe_lbn: u32, expected_type: u8) -> (Vec<u8>, usize, usize, Option<u32>, u16) {
        let fe = self.sector(part_start + fe_lbn);
        verify_tag(fe, TAG_FILE_ENTRY, fe_lbn);
        assert_eq!(le16(fe, 20), 4, "ICB strategy type 4");
        assert_eq!(fe[27], expected_type, "ICB file type mismatch at LBN {fe_lbn}");
        assert_eq!(le16(fe, 34) & 0x7, 0, "short_ad allocation descriptor flag");

        let link_count = le16(fe, 48);
        let info_len = le64(fe, 56);
        let blocks_recorded = le64(fe, 64);
        assert_eq!(blocks_recorded, info_len.div_ceil(SECTOR_SIZE as u64));

        let l_ea = le32(fe, 168) as usize;
        let l_ad = le32(fe, 172) as usize;
        assert_eq!(l_ea, 0);

        let mut extents: Vec<(u32, u32)> = Vec::new();
        let mut aed_count = 0usize;

        let mut ad_slice = &fe[176..176 + l_ad];
        loop {
            let mut next_aed = None;
            assert_eq!(ad_slice.len() % 8, 0);
            for ad in ad_slice.as_chunks::<8>().0 {
                let raw_len = le32(ad, 0);
                let lbn = le32(ad, 4);
                let ext_type = raw_len >> 30;
                let byte_len = raw_len & 0x3FFF_FFFF;
                match ext_type {
                    0 => extents.push((byte_len, lbn)),
                    3 => {
                        assert_eq!(byte_len, SECTOR_SIZE as u32);
                        next_aed = Some(lbn);
                        break;
                    }
                    other => panic!("unexpected short_ad extent type {other}"),
                }
            }
            let Some(aed_lbn) = next_aed else { break };
            aed_count += 1;
            let aed = self.sector(part_start + aed_lbn);
            verify_tag(aed, TAG_ALLOC_EXTENT_D, aed_lbn);
            let aed_l_ad = le32(aed, 20) as usize;
            ad_slice = &aed[24..24 + aed_l_ad];
        }

        let mut out = Vec::with_capacity(info_len as usize);
        for &(byte_len, lbn) in &extents {
            let start = ((part_start + lbn) as usize) * SECTOR_SIZE;
            out.extend_from_slice(&self.data[start..start + byte_len as usize]);
        }
        assert_eq!(out.len() as u64, info_len, "extent sum must equal InformationLength");
        let first_lbn = extents.first().map(|&(_, lbn)| lbn);
        (out, extents.len(), aed_count, first_lbn, link_count)
    }

    fn walk_udf_dir(
        &self,
        part_start: u32,
        fe_lbn: u32,
        expected_parent_fe_lbn: u32,
        rel_prefix: &str,
        dirs: &mut BTreeSet<String>,
        files: &mut BTreeMap<String, ParsedFile>,
    ) {
        let (stream, _, _, dir_start_lbn, link_count) = self.read_fe_stream(part_start, fe_lbn, FILE_TYPE_DIR);
        let dir_start_lbn = dir_start_lbn.expect("directory must have at least one extent");
        let mut offset = 0usize;
        let mut saw_parent = false;
        let mut child_dirs = 0u16;

        while offset < stream.len() {
            let fid = &stream[offset..];
            let expected_loc = dir_start_lbn + (offset / SECTOR_SIZE) as u32;
            let l_fi = usize::from(fid[19]);
            let l_iu = usize::from(le16(fid, 36));
            let padded = (38 + l_iu + l_fi + 3) & !3;
            verify_tag(&fid[..padded], TAG_FILE_ID_D, expected_loc);

            let chars = fid[18];
            let child_fe_lbn = le32(fid, 24);
            let name = decode_dchars(&fid[38 + l_iu..38 + l_iu + l_fi]);

            if (chars & 0x08) != 0 {
                assert_eq!(chars & 0x02, 0x02, "parent FID must also have Directory flag");
                assert!(name.is_empty(), "parent FID name must be empty");
                assert_eq!(child_fe_lbn, expected_parent_fe_lbn);
                saw_parent = true;
            } else {
                let child_path = if rel_prefix.is_empty() { name } else { format!("{rel_prefix}/{name}") };
                if (chars & 0x02) != 0 {
                    child_dirs += 1;
                    dirs.insert(child_path.clone());
                    self.walk_udf_dir(part_start, child_fe_lbn, fe_lbn, &child_path, dirs, files);
                } else {
                    let (bytes, extent_count, aed_count, first_data_lbn, file_links) =
                        self.read_fe_stream(part_start, child_fe_lbn, FILE_TYPE_REGULAR);
                    assert_eq!(file_links, 1);
                    files.insert(child_path, ParsedFile { bytes, extent_count, aed_count, first_data_lbn });
                }
            }
            offset += padded;
        }
        assert!(saw_parent, "directory {rel_prefix:?} missing parent FID");
        assert_eq!(link_count, 1 + child_dirs, "directory {rel_prefix:?} link count");
    }
}

#[derive(Debug, PartialEq, Eq)]
struct ParsedVds {
    pvd_label: String,
    iuvd_label: String,
    partition_start: u32,
    partition_len: u32,
    lvd_label: String,
    fsd_lbn: u32,
    lvis_loc: u32,
}

fn deterministic_bytes(seed: u8, len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    let mut state = u32::from(seed).wrapping_mul(0x9E37_79B1).wrapping_add(1);
    for byte in &mut out {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *byte = (state >> 24) as u8;
    }
    out
}

fn build_fixture_media() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    fs::create_dir_all(root.join("boot")).unwrap();
    fs::create_dir_all(root.join(r"efi\microsoft\boot")).unwrap();
    fs::create_dir_all(root.join(r"nested\deep\folder")).unwrap();
    fs::create_dir_all(root.join("empty_dir")).unwrap();
    fs::create_dir_all(root.join("dups")).unwrap();

    // Fake BIOS (2048 B) and UEFI (1.44 MB) boot images.
    fs::write(root.join(r"boot\etfsboot.com"), deterministic_bytes(1, 2048)).unwrap();
    fs::write(root.join(r"efi\microsoft\boot\efisys.bin"), deterministic_bytes(2, 1_474_560)).unwrap();

    // Unicode (CS0 16-bit), Latin-1 (CS0 8-bit), empty file, nested file.
    fs::write(root.join("zażółć.txt"), "gęślą jaźń".as_bytes()).unwrap();
    fs::write(root.join("café.txt"), b"latin1").unwrap();
    fs::write(root.join("empty.txt"), b"").unwrap();
    fs::write(root.join(r"nested\deep\folder\payload.bin"), deterministic_bytes(3, 12_345)).unwrap();

    // 3 MB file: 48 extents under cfg(test) 64 KiB MAX_EXTENT_BYTES.
    fs::write(root.join("large_3mb.bin"), deterministic_bytes(4, 3 * 1024 * 1024)).unwrap();

    // Three identical 512 KiB files + one same-size file differing only in the middle.
    let dup_data = deterministic_bytes(5, 512 * 1024);
    let mut diff_middle = dup_data.clone();
    diff_middle[256 * 1024] ^= 0xFF;
    fs::write(root.join("dup_a.bin"), &dup_data).unwrap();
    fs::write(root.join(r"dups\dup_b.bin"), &dup_data).unwrap();
    fs::write(root.join(r"nested\dup_c.bin"), &dup_data).unwrap();
    fs::write(root.join(r"dups\same_size_diff.bin"), &diff_middle).unwrap();

    dir
}

fn collect_source_tree(root: &Path) -> (BTreeSet<String>, BTreeMap<String, Vec<u8>>) {
    fn visit(base: &Path, cur: &Path, dirs: &mut BTreeSet<String>, files: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(cur).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let rel = path.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            if entry.file_type().unwrap().is_dir() {
                dirs.insert(rel);
                visit(base, &path, dirs, files);
            } else {
                files.insert(rel, fs::read(&path).unwrap());
            }
        }
    }
    let mut dirs = BTreeSet::new();
    let mut files = BTreeMap::new();
    visit(root, root, &mut dirs, &mut files);
    (dirs, files)
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[test]
fn crc_itu_t_matches_standard_vectors() {
    assert_eq!(crc_itu_t(b""), 0x0000);
    assert_eq!(crc_itu_t(b"123456789"), 0x31C3);
}

#[test]
fn sector_count_rule_handles_bios_uefi_and_cap() {
    assert_eq!(sector_count_512(2048).unwrap(), 4);
    assert_eq!(sector_count_512(4096).unwrap(), 8);
    assert_eq!(sector_count_512(1_474_560).unwrap(), 2880);
    assert_eq!(sector_count_512(2_949_120).unwrap(), 5760);
    assert_eq!(sector_count_512(64 * 1024 * 1024).unwrap(), u16::MAX);
    assert!(sector_count_512(0).is_err());
}

#[test]
fn aed_count_matches_fe_and_aed_boundaries() {
    assert_eq!(aed_count_for_size(0, 2048), 0);
    assert_eq!(aed_count_for_size(MAX_FE_SHORT_ADS as u64 * 2048, 2048), 0);
    assert_eq!(aed_count_for_size((MAX_FE_SHORT_ADS as u64 + 1) * 2048, 2048), 1);
    let one_aed_max = (MAX_FE_SHORT_ADS - 1 + MAX_AED_SHORT_ADS) as u64;
    assert_eq!(aed_count_for_size(one_aed_max * 2048, 2048), 1);
    assert_eq!(aed_count_for_size((one_aed_max + 1) * 2048, 2048), 2);
}

#[test]
fn full_dual_boot_iso_round_trip_with_and_without_dedupe() {
    assert_eq!(MAX_EXTENT_BYTES, 64 * 1024);
    let media = build_fixture_media();
    let (src_dirs, src_files) = collect_source_tree(media.path());
    let boot = windows_boot_images(media.path(), false).unwrap();
    assert_eq!(boot.len(), 2);

    let out_dir = tempfile::tempdir().unwrap();
    let iso_dedupe = out_dir.path().join("dedupe.iso");
    let iso_plain = out_dir.path().join("plain.iso");
    let cancel = CancelToken::new();

    let mut last_written = 0u64;
    let mut final_total = 0u64;
    write_iso(
        media.path(),
        &iso_dedupe,
        &IsoOptions { volume_label: "WIN11".to_owned(), boot: boot.clone(), dedupe: true },
        &mut |written, total| {
            assert!(written >= last_written, "progress went backwards");
            assert!(written <= total);
            last_written = written;
            final_total = total;
        },
        &cancel,
    )
    .unwrap();
    assert_eq!(last_written, final_total);
    assert!(!partial_path(&iso_dedupe).exists());

    write_iso(
        media.path(),
        &iso_plain,
        &IsoOptions { volume_label: "WIN11".to_owned(), boot: boot.clone(), dedupe: false },
        &mut |_, _| {},
        &cancel,
    )
    .unwrap();

    let bytes_dedupe = fs::read(&iso_dedupe).unwrap();
    let bytes_plain = fs::read(&iso_plain).unwrap();
    assert_eq!(bytes_dedupe.len() as u64, final_total);
    // Two 512 KiB duplicates are eliminated when dedupe is enabled.
    assert_eq!(bytes_plain.len() - bytes_dedupe.len(), 2 * 512 * 1024);

    for (label_mode, raw) in [("dedupe", &bytes_dedupe), ("plain", &bytes_plain)] {
        let reader = IsoReader::new(raw);
        let parsed = reader.parse();

        assert_eq!(parsed.iso_label, "WIN11", "{label_mode}");
        assert_eq!(parsed.udf_pvd_label, "WIN11", "{label_mode}");
        assert_eq!(parsed.udf_iuvd_label, "WIN11", "{label_mode}");
        assert_eq!(parsed.udf_lvd_label, "WIN11", "{label_mode}");
        assert_eq!(parsed.udf_fsd_lv_label, "WIN11", "{label_mode}");
        assert_eq!(parsed.udf_fsd_fs_label, "WIN11", "{label_mode}");
        assert_eq!(parsed.lvid_files as usize, src_files.len(), "{label_mode}");
        assert_eq!(parsed.lvid_dirs as usize, src_dirs.len() + 1, "{label_mode}");
        assert_eq!(parsed.dirs, src_dirs, "{label_mode}");
        assert_eq!(parsed.files.len(), src_files.len(), "{label_mode}");

        for (path, expected) in &src_files {
            let actual = parsed.files.get(path).unwrap_or_else(|| panic!("missing {path} in {label_mode}"));
            assert_eq!(&actual.bytes, expected, "content mismatch for {path} in {label_mode}");
        }

        // Verify multi-extent split on the 3 MB file (3 MiB / 64 KiB = 48 extents).
        let large = &parsed.files["large_3mb.bin"];
        assert_eq!(large.extent_count, 48, "{label_mode}");
        assert_eq!(large.aed_count, 0, "{label_mode}");

        // Verify empty file has no extents.
        let empty = &parsed.files["empty.txt"];
        assert_eq!(empty.extent_count, 0);
        assert_eq!(empty.first_data_lbn, None);

        // Verify El Torito boot entries point to the exact UDF file extents and bytes.
        assert_eq!(parsed.boot_entries.len(), 2);
        let bios = &parsed.boot_entries[0];
        let uefi = &parsed.boot_entries[1];
        assert_eq!(bios.platform_id, 0x00);
        assert_eq!(bios.sector_count, 4);
        assert_eq!(uefi.platform_id, 0xEF);
        assert_eq!(uefi.sector_count, 2880);

        let bios_udf_lbn = parsed.files["boot/etfsboot.com"].first_data_lbn.unwrap();
        let uefi_udf_lbn = parsed.files["efi/microsoft/boot/efisys.bin"].first_data_lbn.unwrap();
        assert_eq!(bios.rba, parsed.partition_start + bios_udf_lbn);
        assert_eq!(uefi.rba, parsed.partition_start + uefi_udf_lbn);

        let bios_bytes = &raw[(bios.rba as usize) * SECTOR_SIZE..(bios.rba as usize) * SECTOR_SIZE + 2048];
        assert_eq!(bios_bytes, src_files["boot/etfsboot.com"].as_slice());
        let uefi_bytes = &raw[(uefi.rba as usize) * SECTOR_SIZE..(uefi.rba as usize) * SECTOR_SIZE + 1_474_560];
        assert_eq!(uefi_bytes, src_files["efi/microsoft/boot/efisys.bin"].as_slice());

        // Check dedupe extent sharing vs distinct extents.
        let lbn_a = parsed.files["dup_a.bin"].first_data_lbn.unwrap();
        let lbn_b = parsed.files["dups/dup_b.bin"].first_data_lbn.unwrap();
        let lbn_c = parsed.files["nested/dup_c.bin"].first_data_lbn.unwrap();
        let lbn_diff = parsed.files["dups/same_size_diff.bin"].first_data_lbn.unwrap();
        if label_mode == "dedupe" {
            assert_eq!(lbn_a, lbn_b);
            assert_eq!(lbn_a, lbn_c);
            assert_ne!(lbn_a, lbn_diff);
        } else {
            assert_ne!(lbn_a, lbn_b);
            assert_ne!(lbn_b, lbn_c);
        }
    }
}

#[test]
fn multi_extent_spills_into_single_and_chained_aeds() {
    let media = tempfile::tempdir().unwrap();
    // With 2048-byte max extents:
    // - exact_fe.bin: 234 extents (0 AEDs)
    // - one_aed.bin: 235 extents (1 AED)
    // - two_aeds.bin: 513 extents (233 in FE + 252 in AED 1 + 28 in AED 2, plus partial tail)
    let exact_fe = deterministic_bytes(10, MAX_FE_SHORT_ADS * SECTOR_SIZE);
    let one_aed = deterministic_bytes(11, (MAX_FE_SHORT_ADS + 1) * SECTOR_SIZE - 37);
    let two_aeds = deterministic_bytes(12, 512 * SECTOR_SIZE + 123);

    fs::write(media.path().join("exact_fe.bin"), &exact_fe).unwrap();
    fs::write(media.path().join("one_aed.bin"), &one_aed).unwrap();
    fs::write(media.path().join("two_aeds.bin"), &two_aeds).unwrap();

    let out_dir = tempfile::tempdir().unwrap();
    let iso_path = out_dir.path().join("aed.iso");
    let cancel = CancelToken::new();
    let opts = IsoOptions { volume_label: "AEDTEST".to_owned(), boot: Vec::new(), dedupe: false };

    write_iso_with_extent_limit(media.path(), &iso_path, &opts, SECTOR_SIZE as u32, &mut |_, _| {}, &cancel).unwrap();

    let raw = fs::read(&iso_path).unwrap();
    let parsed = IsoReader::new(&raw).parse();
    assert!(parsed.boot_entries.is_empty());

    assert_eq!(parsed.files["exact_fe.bin"].bytes, exact_fe);
    assert_eq!(parsed.files["exact_fe.bin"].extent_count, MAX_FE_SHORT_ADS);
    assert_eq!(parsed.files["exact_fe.bin"].aed_count, 0);

    assert_eq!(parsed.files["one_aed.bin"].bytes, one_aed);
    assert_eq!(parsed.files["one_aed.bin"].extent_count, MAX_FE_SHORT_ADS + 1);
    assert_eq!(parsed.files["one_aed.bin"].aed_count, 1);

    assert_eq!(parsed.files["two_aeds.bin"].bytes, two_aeds);
    assert_eq!(parsed.files["two_aeds.bin"].extent_count, 513);
    assert_eq!(parsed.files["two_aeds.bin"].aed_count, 2);
}

#[test]
fn arm64_uefi_only_boot_catalog_sets_default_platform_to_efi() {
    let media = tempfile::tempdir().unwrap();
    fs::create_dir_all(media.path().join(r"efi\microsoft\boot")).unwrap();
    let efisys = deterministic_bytes(7, 1_474_560);
    fs::write(media.path().join(r"efi\microsoft\boot\efisys.bin"), &efisys).unwrap();

    let boot = windows_boot_images(media.path(), false).unwrap();
    assert_eq!(boot.len(), 1);
    assert_eq!(boot[0].platform, Platform::Uefi);

    let out_dir = tempfile::tempdir().unwrap();
    let iso_path = out_dir.path().join("arm64.iso");
    let cancel = CancelToken::new();
    let opts = IsoOptions { volume_label: "WIN11".to_owned(), boot, dedupe: true };
    write_iso(media.path(), &iso_path, &opts, &mut |_, _| {}, &cancel).unwrap();

    let raw = fs::read(&iso_path).unwrap();
    let parsed = IsoReader::new(&raw).parse();
    assert_eq!(parsed.boot_entries.len(), 1);
    assert_eq!(parsed.boot_entries[0].platform_id, 0xEF);
    assert_eq!(parsed.boot_entries[0].sector_count, 2880);
    let rba = parsed.boot_entries[0].rba as usize;
    assert_eq!(&raw[rba * SECTOR_SIZE..rba * SECTOR_SIZE + efisys.len()], efisys.as_slice());
}

#[test]
fn windows_boot_images_handles_prompt_noprompt_and_missing_uefi() {
    let media = tempfile::tempdir().unwrap();
    assert!(windows_boot_images(media.path(), false).is_err());

    let efi_dir = media.path().join(r"efi\microsoft\boot");
    fs::create_dir_all(&efi_dir).unwrap();
    fs::write(efi_dir.join("efisys.bin"), b"prompt").unwrap();

    // ARM64: only UEFI present; no_prompt falls back to efisys.bin if noprompt is missing.
    let prompt_only = windows_boot_images(media.path(), false).unwrap();
    assert_eq!(prompt_only.len(), 1);
    assert!(prompt_only[0].file.ends_with("efisys.bin"));
    let fallback = windows_boot_images(media.path(), true).unwrap();
    assert!(fallback[0].file.ends_with("efisys.bin"));

    // Add noprompt and BIOS image.
    fs::write(efi_dir.join("efisys_noprompt.bin"), b"noprompt").unwrap();
    fs::create_dir_all(media.path().join("boot")).unwrap();
    fs::write(media.path().join(r"boot\etfsboot.com"), b"bios").unwrap();

    let dual_prompt = windows_boot_images(media.path(), false).unwrap();
    assert_eq!(dual_prompt.len(), 2);
    assert_eq!(dual_prompt[0].platform, Platform::Bios);
    assert_eq!(dual_prompt[1].platform, Platform::Uefi);
    assert!(dual_prompt[1].file.ends_with("efisys.bin"));

    let dual_noprompt = windows_boot_images(media.path(), true).unwrap();
    assert_eq!(dual_noprompt.len(), 2);
    assert!(dual_noprompt[1].file.ends_with("efisys_noprompt.bin"));
}

#[test]
fn cancelled_and_failed_runs_leave_no_output_or_partial_file() {
    let media = build_fixture_media();
    let out_dir = tempfile::tempdir().unwrap();
    let opts = IsoOptions { volume_label: "WIN11".to_owned(), boot: Vec::new(), dedupe: true };

    // 1. Already cancelled before starting.
    let pre_out = out_dir.path().join("pre_cancelled.iso");
    let cancel = CancelToken::new();
    cancel.cancel();
    let err = write_iso(media.path(), &pre_out, &opts, &mut |_, _| {}, &cancel).unwrap_err();
    assert!(matches!(err, IsoError::Engine(EngineError::Cancelled)));
    assert!(!pre_out.exists());
    assert!(!partial_path(&pre_out).exists());

    // 2. Cancelled mid-write after bytes have been written to `<output>.partial`.
    let mid_out = out_dir.path().join("mid_cancelled.iso");
    let mid_cancel = CancelToken::new();
    let cancel_trigger = mid_cancel.clone();
    let err = write_iso(
        media.path(),
        &mid_out,
        &opts,
        &mut |written, _| {
            if written > 0 {
                cancel_trigger.cancel();
            }
        },
        &mid_cancel,
    )
    .unwrap_err();
    assert!(matches!(err, IsoError::Engine(EngineError::Cancelled)));
    assert!(!mid_out.exists());
    assert!(!partial_path(&mid_out).exists());

    // 3. Failure from an invalid boot image path outside the media tree.
    let bad_out = out_dir.path().join("bad_boot.iso");
    let bad_opts = IsoOptions {
        volume_label: "WIN11".to_owned(),
        boot: vec![BootImage { platform: Platform::Uefi, file: out_dir.path().join("outside.bin") }],
        dedupe: false,
    };
    assert!(write_iso(media.path(), &bad_out, &bad_opts, &mut |_, _| {}, &CancelToken::new()).is_err());
    assert!(!bad_out.exists());
    assert!(!partial_path(&bad_out).exists());
}

/// Writes an ISO and mounts it with Windows virtual disk APIs, then compares
/// the mounted tree against the source media. Runs only in the Hyper-V test VM.
#[test]
#[ignore]
fn live_iso_mounts_in_windows() {
    let media = build_fixture_media();
    let (src_dirs, src_files) = collect_source_tree(media.path());
    let boot = windows_boot_images(media.path(), false).unwrap();

    let out_dir = tempfile::tempdir().unwrap();
    let iso_path = out_dir.path().join("live_mount.iso");
    let opts = IsoOptions { volume_label: "WIN11".to_owned(), boot, dedupe: true };
    write_iso(media.path(), &iso_path, &opts, &mut |_, _| {}, &CancelToken::new()).unwrap();

    let mounted = crate::mount::MountedIso::attach(&iso_path).unwrap();
    let (mounted_dirs, mounted_files) = collect_source_tree(mounted.root());
    assert_eq!(mounted_dirs, src_dirs);
    assert_eq!(mounted_files, src_files);
}
