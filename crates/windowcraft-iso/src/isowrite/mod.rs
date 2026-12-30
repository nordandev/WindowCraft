// Made by Nordan
//! Native bootable ISO 9660 + El Torito + UDF 1.50 image writer.
//!
//! Plans every sector up front, streams file payloads sequentially through a
//! 4 MiB buffer into `<output>.partial` and renames on completion.

mod crc;
mod eltorito;
mod iso9660;
mod tree;
mod udf;

#[cfg(test)]
mod tests;

pub use tree::{BootImage, Platform, windows_boot_images};

use crate::error::{IsoError, Result};
use crate::isowrite::eltorito::{CatalogEntry, boot_catalog_sector};
use crate::isowrite::iso9660::{BuildTime, SECTOR_SIZE, SECTOR_SIZE_U32, SECTOR_SIZE_U64};
use crate::isowrite::tree::{ChildRef, MediaTree, ResolvedBoot, resolve_boot_images, walk_media};
use crate::isowrite::udf::{
    FILE_TYPE_DIR, FILE_TYPE_REGULAR, FileEntrySpec, MAX_EXTENT_BYTES, aed_count_for_size, anchor_vdp,
    build_file_entry_blocks, fid_padded_len, file_set_d, impl_use_vd, logical_vd, logical_volume_integrity_d,
    partition_d, primary_vd, push_fid, terminating_d, unallocated_space_d, vrs_sector,
};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use windowcraft_engine::jobs::CancelToken;

const IO_BUFFER_BYTES: usize = 4 * 1024 * 1024;

// Fixed sector layout before the UDF partition.
const L_PATH_TABLE_SECTOR: u32 = 22;
const M_PATH_TABLE_SECTOR: u32 = 23;
const ISO_ROOT_DIR_SECTOR: u32 = 24;
const ISO_README_SECTOR: u32 = 25;
const BOOT_CATALOG_SECTOR: u32 = 26;
const MVDS_START_SECTOR: u32 = 32;
const VDS_SECTORS: u32 = 16;
const RVDS_START_SECTOR: u32 = 48;
const LVIS_START_SECTOR: u32 = 64;
const LVIS_SECTORS: u32 = 2;
const FIRST_AVDP_SECTOR: u32 = 256;
const PARTITION_START_SECTOR: u32 = 257;

/// Options controlling the generated ISO image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsoOptions {
    pub volume_label: String,
    pub boot: Vec<BootImage>,
    pub dedupe: bool,
}

/// Removes `<output>.partial` on any error, cancel or panic unless disarmed.
struct PartialFileGuard {
    path: PathBuf,
    armed: bool,
}

impl PartialFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for PartialFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn partial_path(output: &Path) -> PathBuf {
    let mut os = output.as_os_str().to_os_string();
    os.push(".partial");
    PathBuf::from(os)
}

/// Only a partial file created by this call may be cleaned up on failure.
pub(crate) fn publish_file(
    output: &Path,
    cancel: &CancelToken,
    write: impl FnOnce(&mut File, &Path) -> Result<()>,
) -> Result<()> {
    cancel.check().map_err(IsoError::Engine)?;
    let partial = partial_path(output);
    let handle = File::create_new(&partial).map_err(|e| IsoError::io(partial.display().to_string(), e))?;
    let mut guard = PartialFileGuard::new(partial.clone());
    let mut file = handle;
    write(&mut file, &partial)?;
    file.sync_all().map_err(|e| IsoError::io(partial.display().to_string(), e))?;
    drop(file);
    cancel.check().map_err(IsoError::Engine)?;
    fs::rename(&partial, output).map_err(|e| IsoError::io(output.display().to_string(), e))?;
    guard.disarm();
    Ok(())
}

struct DirLayout {
    fe_lbn: u32,
    data_lbn: u32,
    stream_bytes: usize,
    data_sectors: u32,
}

struct IsoPlan {
    tree: MediaTree,
    boot: Vec<ResolvedBoot>,
    dir_layouts: Vec<DirLayout>,
    file_fe_lbns: Vec<u32>,
    extent_lbns: Vec<u32>,
    partition_sectors: u32,
    final_avdp_sector: u32,
    total_sectors: u32,
    max_extent_bytes: u32,
}

fn add_sectors(base: u32, delta: u64) -> Result<u32> {
    let delta_u32 = u32::try_from(delta).map_err(|_| IsoError::Invalid("ISO image exceeds 8 TiB limit".to_owned()))?;
    base.checked_add(delta_u32).ok_or_else(|| IsoError::Invalid("ISO image exceeds 8 TiB limit".to_owned()))
}

impl IsoPlan {
    fn build(media: &Path, options: &IsoOptions, max_extent_bytes: u32, cancel: &CancelToken) -> Result<Self> {
        let tree = walk_media(media, options.dedupe, cancel)?;
        let boot = resolve_boot_images(media, &tree, &options.boot)?;

        // Partition LBN 0 is File Set Descriptor, LBN 1 is Terminating Descriptor.
        let mut cursor_lbn: u32 = 2;

        let mut dir_layouts = Vec::with_capacity(tree.dirs.len());
        for dir in &tree.dirs {
            let mut stream_bytes = fid_padded_len(0); // parent `..` FID
            for &child in &dir.children {
                let encoded_len = match child {
                    ChildRef::Dir(idx) => tree.dirs[idx].encoded_name.len(),
                    ChildRef::File(idx) => tree.files[idx].encoded_name.len(),
                };
                stream_bytes += fid_padded_len(encoded_len);
            }
            let fe_lbn = cursor_lbn;
            let aeds = aed_count_for_size(stream_bytes as u64, max_extent_bytes);
            cursor_lbn = add_sectors(cursor_lbn, 1 + u64::from(aeds))?;

            let data_lbn = cursor_lbn;
            let data_sectors = (stream_bytes as u64).div_ceil(SECTOR_SIZE_U64);
            cursor_lbn = add_sectors(cursor_lbn, data_sectors)?;

            dir_layouts.push(DirLayout {
                fe_lbn,
                data_lbn,
                stream_bytes,
                data_sectors: data_sectors as u32,
            });
        }

        let mut file_fe_lbns = Vec::with_capacity(tree.files.len());
        for file in &tree.files {
            file_fe_lbns.push(cursor_lbn);
            let aeds = aed_count_for_size(file.size, max_extent_bytes);
            cursor_lbn = add_sectors(cursor_lbn, 1 + u64::from(aeds))?;
        }

        let mut extent_lbns = Vec::with_capacity(tree.extents.len());
        for extent in &tree.extents {
            extent_lbns.push(cursor_lbn);
            let sectors = extent.size.div_ceil(SECTOR_SIZE_U64);
            cursor_lbn = add_sectors(cursor_lbn, sectors)?;
        }

        let partition_sectors = cursor_lbn;
        let final_avdp_sector = add_sectors(PARTITION_START_SECTOR, u64::from(partition_sectors))?;
        let total_sectors = add_sectors(final_avdp_sector, 1)?;

        Ok(Self {
            tree,
            boot,
            dir_layouts,
            file_fe_lbns,
            extent_lbns,
            partition_sectors,
            final_avdp_sector,
            total_sectors,
            max_extent_bytes,
        })
    }

    fn total_bytes(&self) -> u64 {
        u64::from(self.total_sectors) * SECTOR_SIZE_U64
    }
}

struct SectorWriter<W: Write> {
    inner: W,
    target: String,
    sectors_written: u32,
    bytes_written: u64,
}

impl<W: Write> SectorWriter<W> {
    fn new(inner: W, target: String) -> Self {
        Self { inner, target, sectors_written: 0, bytes_written: 0 }
    }

    fn write_sector(&mut self, sector: &[u8; SECTOR_SIZE]) -> Result<()> {
        self.inner.write_all(sector).map_err(|e| IsoError::io(&self.target, e))?;
        self.sectors_written += 1;
        self.bytes_written += SECTOR_SIZE_U64;
        Ok(())
    }

    fn write_zeros_until(&mut self, target_sector: u32) -> Result<()> {
        debug_assert!(self.sectors_written <= target_sector);
        let zero = [0u8; SECTOR_SIZE];
        while self.sectors_written < target_sector {
            self.write_sector(&zero)?;
        }
        Ok(())
    }

    fn write_padded_bytes(&mut self, data: &[u8]) -> Result<()> {
        self.inner.write_all(data).map_err(|e| IsoError::io(&self.target, e))?;
        let rem = data.len() % SECTOR_SIZE;
        if rem != 0 {
            let pad = SECTOR_SIZE - rem;
            let zero = [0u8; SECTOR_SIZE];
            self.inner.write_all(&zero[..pad]).map_err(|e| IsoError::io(&self.target, e))?;
        }
        let sectors = data.len().div_ceil(SECTOR_SIZE) as u32;
        self.sectors_written += sectors;
        self.bytes_written += u64::from(sectors) * SECTOR_SIZE_U64;
        Ok(())
    }

    fn stream_file(
        &mut self,
        path: &Path,
        expected_size: u64,
        copy_buf: &mut [u8],
        total_bytes: u64,
        progress: &mut dyn FnMut(u64, u64),
        cancel: &CancelToken,
    ) -> Result<()> {
        let mut src = File::open(path).map_err(|e| IsoError::io(path.display().to_string(), e))?;
        let mut remaining = expected_size;
        while remaining > 0 {
            cancel.check().map_err(IsoError::Engine)?;
            let want = (remaining as usize).min(copy_buf.len());
            let n = src.read(&mut copy_buf[..want]).map_err(|e| IsoError::io(path.display().to_string(), e))?;
            if n == 0 {
                return Err(IsoError::Invalid(format!(
                    "file shrank while building ISO: {} (expected {expected_size} bytes)",
                    path.display()
                )));
            }
            self.inner.write_all(&copy_buf[..n]).map_err(|e| IsoError::io(&self.target, e))?;
            remaining -= n as u64;
            self.bytes_written += n as u64;
            progress(self.bytes_written, total_bytes);
        }

        let rem = (expected_size % SECTOR_SIZE_U64) as usize;
        if rem != 0 {
            let pad = SECTOR_SIZE - rem;
            let zero = [0u8; SECTOR_SIZE];
            self.inner.write_all(&zero[..pad]).map_err(|e| IsoError::io(&self.target, e))?;
            self.bytes_written += pad as u64;
        }
        self.sectors_written += expected_size.div_ceil(SECTOR_SIZE_U64) as u32;
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        self.inner.flush().map_err(|e| IsoError::io(&self.target, e))
    }
}

/// Writes a bootable ISO 9660 + El Torito + UDF 1.50 image from `media` to `output`.
pub fn write_iso(
    media: &Path,
    output: &Path,
    options: &IsoOptions,
    progress: &mut dyn FnMut(u64, u64),
    cancel: &CancelToken,
) -> Result<()> {
    write_iso_with_extent_limit(media, output, options, MAX_EXTENT_BYTES, progress, cancel)
}

pub(crate) fn write_iso_with_extent_limit(
    media: &Path,
    output: &Path,
    options: &IsoOptions,
    max_extent_bytes: u32,
    progress: &mut dyn FnMut(u64, u64),
    cancel: &CancelToken,
) -> Result<()> {
    cancel.check().map_err(IsoError::Engine)?;

    let plan = IsoPlan::build(media, options, max_extent_bytes, cancel)?;
    let time = BuildTime::now_utc();
    let total_bytes = plan.total_bytes();
    crate::preflight::paths::check_output_space(output, total_bytes)
        .map_err(|issue| IsoError::Preflight(vec![issue]))?;
    publish_file(output, cancel, |file, partial| {
        let buffered = BufWriter::with_capacity(IO_BUFFER_BYTES, file);
        let mut writer = SectorWriter::new(buffered, partial.display().to_string());
        write_image_sectors(&mut writer, &plan, options, time, progress, cancel)?;
        writer.flush()?;
        debug_assert_eq!(writer.sectors_written, plan.total_sectors);
        debug_assert_eq!(writer.bytes_written, total_bytes);
        Ok(())
    })?;
    progress(total_bytes, total_bytes);
    Ok(())
}

fn write_vds<W: Write>(
    writer: &mut SectorWriter<W>,
    start_sector: u32,
    label: &str,
    partition_sectors: u32,
    time: BuildTime,
) -> Result<()> {
    let lvis_bytes = LVIS_SECTORS * SECTOR_SIZE_U32;
    writer.write_sector(&primary_vd(start_sector, label, time))?;
    writer.write_sector(&impl_use_vd(start_sector + 1, label))?;
    writer.write_sector(&partition_d(start_sector + 2, PARTITION_START_SECTOR, partition_sectors))?;
    writer.write_sector(&logical_vd(start_sector + 3, label, LVIS_START_SECTOR, lvis_bytes))?;
    writer.write_sector(&unallocated_space_d(start_sector + 4))?;
    writer.write_sector(&terminating_d(start_sector + 5))?;
    writer.write_zeros_until(start_sector + VDS_SECTORS)
}

fn write_image_sectors<W: Write>(
    writer: &mut SectorWriter<W>,
    plan: &IsoPlan,
    options: &IsoOptions,
    time: BuildTime,
    progress: &mut dyn FnMut(u64, u64),
    cancel: &CancelToken,
) -> Result<()> {
    let total_bytes = plan.total_bytes();
    let label = options.volume_label.as_str();
    let has_boot = !plan.boot.is_empty();

    // Sectors 0..16: System Area.
    writer.write_zeros_until(16)?;

    // Volume Descriptor Set (ISO 9660 + El Torito + UDF VRS).
    writer.write_sector(&iso9660::primary_volume_descriptor(
        label,
        plan.total_sectors,
        L_PATH_TABLE_SECTOR,
        M_PATH_TABLE_SECTOR,
        ISO_ROOT_DIR_SECTOR,
        time,
    ))?;
    if has_boot {
        writer.write_sector(&iso9660::boot_record_descriptor(BOOT_CATALOG_SECTOR))?;
    }
    writer.write_sector(&iso9660::terminator_descriptor())?;
    writer.write_sector(&vrs_sector(b"BEA01"))?;
    writer.write_sector(&vrs_sector(b"NSR02"))?;
    writer.write_sector(&vrs_sector(b"TEA01"))?;
    writer.write_zeros_until(L_PATH_TABLE_SECTOR)?;

    // ISO 9660 path tables, root directory and README.TXT.
    writer.write_sector(&iso9660::path_table_l(ISO_ROOT_DIR_SECTOR))?;
    writer.write_sector(&iso9660::path_table_m(ISO_ROOT_DIR_SECTOR))?;
    writer.write_sector(&iso9660::root_directory_sector(ISO_ROOT_DIR_SECTOR, ISO_README_SECTOR, time))?;
    writer.write_sector(&iso9660::readme_sector())?;

    // El Torito Boot Catalog at sector 26 (when boot images are present).
    if has_boot {
        let catalog_entries: Vec<CatalogEntry> = plan
            .boot
            .iter()
            .map(|b| CatalogEntry {
                platform: b.platform,
                rba: PARTITION_START_SECTOR + plan.extent_lbns[b.extent_id],
                size_bytes: b.size_bytes,
            })
            .collect();
        writer.write_sector(&boot_catalog_sector(&catalog_entries)?)?;
    }
    writer.write_zeros_until(MVDS_START_SECTOR)?;

    // UDF Main and Reserve Volume Descriptor Sequences.
    write_vds(writer, MVDS_START_SECTOR, label, plan.partition_sectors, time)?;
    write_vds(writer, RVDS_START_SECTOR, label, plan.partition_sectors, time)?;

    // UDF Logical Volume Integrity Sequence (sectors 64..66).
    let num_files = u32::try_from(plan.tree.files.len())
        .map_err(|_| IsoError::Invalid("file count exceeds u32".to_owned()))?;
    let num_dirs = u32::try_from(plan.tree.dirs.len())
        .map_err(|_| IsoError::Invalid("directory count exceeds u32".to_owned()))?;
    writer.write_sector(&logical_volume_integrity_d(
        LVIS_START_SECTOR,
        plan.partition_sectors,
        num_files,
        num_dirs,
        plan.tree.next_unique_id,
        time,
    ))?;
    writer.write_sector(&terminating_d(LVIS_START_SECTOR + 1))?;

    // Anchor Volume Descriptor Pointer at sector 256.
    writer.write_zeros_until(FIRST_AVDP_SECTOR)?;
    let vds_bytes = VDS_SECTORS * SECTOR_SIZE_U32;
    writer.write_sector(&anchor_vdp(FIRST_AVDP_SECTOR, MVDS_START_SECTOR, RVDS_START_SECTOR, vds_bytes))?;

    // Partition 0 starts at sector 257 (LBN 0 = FSD, LBN 1 = TD).
    debug_assert_eq!(writer.sectors_written, PARTITION_START_SECTOR);
    writer.write_sector(&file_set_d(label, plan.dir_layouts[0].fe_lbn, time))?;
    writer.write_sector(&terminating_d(1))?;

    // Directory File Entries and FID streams.
    for (dir_idx, dir) in plan.tree.dirs.iter().enumerate() {
        cancel.check().map_err(IsoError::Engine)?;
        let layout = &plan.dir_layouts[dir_idx];
        debug_assert_eq!(writer.sectors_written, PARTITION_START_SECTOR + layout.fe_lbn);

        let fe_blocks = build_file_entry_blocks(&FileEntrySpec {
            fe_lbn: layout.fe_lbn,
            file_type: FILE_TYPE_DIR,
            link_count: 1 + dir.child_dir_count,
            size: layout.stream_bytes as u64,
            data_start_lbn: layout.data_lbn,
            unique_id: dir.unique_id,
            time,
            max_extent_bytes: plan.max_extent_bytes,
        });
        for block in &fe_blocks {
            writer.write_sector(block)?;
        }

        debug_assert_eq!(writer.sectors_written, PARTITION_START_SECTOR + layout.data_lbn);
        let mut fid_stream = Vec::with_capacity(layout.stream_bytes);
        let parent_dir = &plan.tree.dirs[dir.parent];
        push_fid(&mut fid_stream, layout.data_lbn, 0x0A, plan.dir_layouts[dir.parent].fe_lbn, parent_dir.unique_id, &[]);
        for &child in &dir.children {
            match child {
                ChildRef::Dir(c_idx) => {
                    let c = &plan.tree.dirs[c_idx];
                    push_fid(
                        &mut fid_stream,
                        layout.data_lbn,
                        0x02,
                        plan.dir_layouts[c_idx].fe_lbn,
                        c.unique_id,
                        &c.encoded_name,
                    );
                }
                ChildRef::File(f_idx) => {
                    let f = &plan.tree.files[f_idx];
                    push_fid(
                        &mut fid_stream,
                        layout.data_lbn,
                        0x00,
                        plan.file_fe_lbns[f_idx],
                        f.unique_id,
                        &f.encoded_name,
                    );
                }
            }
        }
        debug_assert_eq!(fid_stream.len(), layout.stream_bytes);
        writer.write_padded_bytes(&fid_stream)?;
        debug_assert_eq!(writer.sectors_written, PARTITION_START_SECTOR + layout.data_lbn + layout.data_sectors);
    }

    // File File Entries and any Allocation Extent Descriptors.
    for (file_idx, file) in plan.tree.files.iter().enumerate() {
        cancel.check().map_err(IsoError::Engine)?;
        let fe_lbn = plan.file_fe_lbns[file_idx];
        debug_assert_eq!(writer.sectors_written, PARTITION_START_SECTOR + fe_lbn);
        let data_start_lbn = file.extent_id.map_or(0, |eid| plan.extent_lbns[eid]);
        let fe_blocks = build_file_entry_blocks(&FileEntrySpec {
            fe_lbn,
            file_type: FILE_TYPE_REGULAR,
            link_count: 1,
            size: file.size,
            data_start_lbn,
            unique_id: file.unique_id,
            time,
            max_extent_bytes: plan.max_extent_bytes,
        });
        for block in &fe_blocks {
            writer.write_sector(block)?;
        }
    }
    progress(writer.bytes_written, total_bytes);

    // Unique file data extents streamed sequentially through a 4 MiB buffer.
    let mut copy_buf = vec![0u8; IO_BUFFER_BYTES];
    for (extent_idx, extent) in plan.tree.extents.iter().enumerate() {
        cancel.check().map_err(IsoError::Engine)?;
        debug_assert_eq!(writer.sectors_written, PARTITION_START_SECTOR + plan.extent_lbns[extent_idx]);
        writer.stream_file(&extent.path, extent.size, &mut copy_buf, total_bytes, progress, cancel)?;
    }

    // Trailing Anchor Volume Descriptor Pointer at sector N - 1.
    debug_assert_eq!(writer.sectors_written, plan.final_avdp_sector);
    writer.write_sector(&anchor_vdp(plan.final_avdp_sector, MVDS_START_SECTOR, RVDS_START_SECTOR, vds_bytes))?;
    Ok(())
}
