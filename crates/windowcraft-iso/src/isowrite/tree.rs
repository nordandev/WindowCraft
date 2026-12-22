// Made by Nordan
//! Media tree walker, deterministic sorting, boot image lookup and extent deduplication.

use crate::error::{IsoError, Result};
use crate::isowrite::udf::encode_dchars;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use windowcraft_engine::jobs::CancelToken;

const QUICK_HASH_WINDOW: usize = 4096;
const COMPARE_CHUNK_BYTES: usize = 64 * 1024;

/// Target firmware for an El Torito boot image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Bios,
    Uefi,
}

/// A boot image inside the media tree to place in the El Torito catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootImage {
    pub platform: Platform,
    pub file: PathBuf,
}

/// Boot images present in a Windows media tree: BIOS `etfsboot.com` when present
/// (x64 media), and UEFI `efisys.bin` always (ARM64 media has UEFI only).
///
/// When `no_prompt` is false, selects `efi\microsoft\boot\efisys.bin`. When
/// `no_prompt` is true, prefers `efi\microsoft\boot\efisys_noprompt.bin` and
/// falls back to `efisys.bin` if the no-prompt image is absent.
pub fn windows_boot_images(media: &Path, no_prompt: bool) -> Result<Vec<BootImage>> {
    let mut images = Vec::new();
    let bios = media.join("boot").join("etfsboot.com");
    if bios.is_file() {
        images.push(BootImage { platform: Platform::Bios, file: bios });
    }

    let efi_dir = media.join("efi").join("microsoft").join("boot");
    let uefi = if no_prompt {
        let noprompt = efi_dir.join("efisys_noprompt.bin");
        if noprompt.is_file() { noprompt } else { efi_dir.join("efisys.bin") }
    } else {
        efi_dir.join("efisys.bin")
    };

    if !uefi.is_file() {
        return Err(IsoError::Invalid(format!("UEFI boot image not found at {}", uefi.display())));
    }
    images.push(BootImage { platform: Platform::Uefi, file: uefi });
    Ok(images)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChildRef {
    Dir(usize),
    File(usize),
}

#[derive(Debug)]
pub(super) struct DirNode {
    pub parent: usize,
    pub encoded_name: Vec<u8>,
    pub unique_id: u64,
    pub children: Vec<ChildRef>,
    pub child_dir_count: u16,
}

#[derive(Debug)]
pub(super) struct FileNode {
    pub encoded_name: Vec<u8>,
    pub rel_key: Vec<String>,
    pub size: u64,
    pub unique_id: u64,
    pub extent_id: Option<usize>,
}

#[derive(Debug)]
pub(super) struct ExtentSource {
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Debug)]
pub(super) struct MediaTree {
    pub dirs: Vec<DirNode>,
    pub files: Vec<FileNode>,
    pub extents: Vec<ExtentSource>,
    pub next_unique_id: u64,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ResolvedBoot {
    pub platform: Platform,
    pub extent_id: usize,
    pub size_bytes: u64,
}

fn alloc_unique_id(counter: &mut u64) -> u64 {
    if (*counter as u32) == 0 {
        *counter += 16;
    }
    let id = *counter;
    *counter += 1;
    id
}

fn validate_encoded_name(path: &Path, name: &str) -> Result<Vec<u8>> {
    let encoded = encode_dchars(name);
    if encoded.len() > usize::from(u8::MAX) {
        return Err(IsoError::Invalid(format!("file name exceeds UDF 255-byte identifier limit: {}", path.display())));
    }
    Ok(encoded)
}

/// Walks `media`, sorts every directory case-insensitively and optionally
/// deduplicates identical file payloads into shared extents.
pub(super) fn walk_media(media: &Path, dedupe: bool, cancel: &CancelToken) -> Result<MediaTree> {
    cancel.check().map_err(IsoError::Engine)?;
    let meta = fs::metadata(media).map_err(|e| IsoError::io(media.display().to_string(), e))?;
    if !meta.is_dir() {
        return Err(IsoError::Invalid(format!("media path is not a directory: {}", media.display())));
    }

    let mut dirs = vec![DirNode {
        parent: 0,
        encoded_name: Vec::new(),
        unique_id: 0,
        children: Vec::new(),
        child_dir_count: 0,
    }];
    let mut files = Vec::new();
    let mut file_paths = Vec::new();
    let mut next_unique_id: u64 = 16;

    walk_dir(
        media,
        0,
        &mut Vec::new(),
        &mut dirs,
        &mut files,
        &mut file_paths,
        &mut next_unique_id,
        cancel,
    )?;

    let canonical = if dedupe { find_duplicates(&files, &file_paths, cancel)? } else { vec![None; files.len()] };

    let mut extents = Vec::new();
    for (idx, file) in files.iter_mut().enumerate() {
        if file.size == 0 {
            file.extent_id = None;
            continue;
        }
        if let Some(canon_idx) = canonical[idx] {
            // Canonical index is always earlier in `files`, so its extent_id is already assigned.
            file.extent_id = Some(canon_idx);
        } else {
            let extent_id = extents.len();
            extents.push(ExtentSource { path: file_paths[idx].clone(), size: file.size });
            file.extent_id = Some(extent_id);
        }
    }

    // Remap deduplicated file indices to their canonical file's extent_id.
    for idx in 0..files.len() {
        if let Some(canon_idx) = canonical[idx] {
            files[idx].extent_id = files[canon_idx].extent_id;
        }
    }

    Ok(MediaTree { dirs, files, extents, next_unique_id })
}

#[allow(clippy::too_many_arguments)]
fn walk_dir(
    dir_path: &Path,
    dir_idx: usize,
    rel_parts: &mut Vec<String>,
    dirs: &mut Vec<DirNode>,
    files: &mut Vec<FileNode>,
    file_paths: &mut Vec<PathBuf>,
    next_unique_id: &mut u64,
    cancel: &CancelToken,
) -> Result<()> {
    cancel.check().map_err(IsoError::Engine)?;

    let mut raw_entries = Vec::new();
    for entry in fs::read_dir(dir_path).map_err(|e| IsoError::io(dir_path.display().to_string(), e))? {
        let entry = entry.map_err(|e| IsoError::io(dir_path.display().to_string(), e))?;
        let name = entry.file_name().to_str().map(str::to_owned).ok_or_else(|| {
            IsoError::Invalid(format!("non-UTF-8 file name in media tree: {}", entry.path().display()))
        })?;
        let kind = entry.file_type().map_err(|e| IsoError::io(entry.path().display().to_string(), e))?;
        raw_entries.push((name, entry.path(), kind));
    }

    // UDF directory ordering: case-insensitive sort with exact name tie-breaker.
    raw_entries.sort_by(|a, b| {
        let al = a.0.to_lowercase();
        let bl = b.0.to_lowercase();
        al.cmp(&bl).then_with(|| a.0.cmp(&b.0))
    });

    let mut children = Vec::with_capacity(raw_entries.len());
    let mut subdirs_to_visit = Vec::new();
    let mut child_dir_count: u16 = 0;

    for (name, path, kind) in raw_entries {
        cancel.check().map_err(IsoError::Engine)?;
        if kind.is_symlink() {
            return Err(IsoError::Invalid(format!("symlinks are not supported in ISO media: {}", path.display())));
        }
        let encoded_name = validate_encoded_name(&path, &name)?;
        if kind.is_dir() {
            let child_dir_idx = dirs.len();
            let unique_id = alloc_unique_id(next_unique_id);
            dirs.push(DirNode {
                parent: dir_idx,
                encoded_name,
                unique_id,
                children: Vec::new(),
                child_dir_count: 0,
            });
            children.push(ChildRef::Dir(child_dir_idx));
            child_dir_count = child_dir_count
                .checked_add(1)
                .ok_or_else(|| IsoError::Invalid(format!("directory has more than 65534 subdirectories: {}", dir_path.display())))?;
            subdirs_to_visit.push((child_dir_idx, name, path));
        } else if kind.is_file() {
            let meta = fs::metadata(&path).map_err(|e| IsoError::io(path.display().to_string(), e))?;
            let unique_id = alloc_unique_id(next_unique_id);
            let mut key = rel_parts.clone();
            key.push(name.to_lowercase());
            let file_idx = files.len();
            files.push(FileNode {
                encoded_name,
                rel_key: key,
                size: meta.len(),
                unique_id,
                extent_id: None,
            });
            file_paths.push(path);
            children.push(ChildRef::File(file_idx));
        }
    }

    dirs[dir_idx].children = children;
    dirs[dir_idx].child_dir_count = child_dir_count;

    for (child_dir_idx, name, path) in subdirs_to_visit {
        rel_parts.push(name.to_lowercase());
        walk_dir(&path, child_dir_idx, rel_parts, dirs, files, file_paths, next_unique_id, cancel)?;
        rel_parts.pop();
    }

    Ok(())
}

fn fnv1a_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn quick_hash(path: &Path, size: u64) -> Result<u64> {
    let mut file = File::open(path).map_err(|e| IsoError::io(path.display().to_string(), e))?;
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    let mut buf = [0u8; QUICK_HASH_WINDOW];

    let head_len = (size as usize).min(QUICK_HASH_WINDOW);
    file.read_exact(&mut buf[..head_len]).map_err(|e| IsoError::io(path.display().to_string(), e))?;
    hash = fnv1a_update(hash, &buf[..head_len]);

    if size > QUICK_HASH_WINDOW as u64 {
        let tail_len = ((size - QUICK_HASH_WINDOW as u64) as usize).min(QUICK_HASH_WINDOW);
        let tail_offset = size - tail_len as u64;
        file.seek(SeekFrom::Start(tail_offset)).map_err(|e| IsoError::io(path.display().to_string(), e))?;
        file.read_exact(&mut buf[..tail_len]).map_err(|e| IsoError::io(path.display().to_string(), e))?;
        hash = fnv1a_update(hash, &buf[..tail_len]);
    }
    Ok(hash)
}

fn files_identical(a: &Path, b: &Path, size: u64, cancel: &CancelToken) -> Result<bool> {
    let mut fa = File::open(a).map_err(|e| IsoError::io(a.display().to_string(), e))?;
    let mut fb = File::open(b).map_err(|e| IsoError::io(b.display().to_string(), e))?;
    let mut buf_a = vec![0u8; COMPARE_CHUNK_BYTES];
    let mut buf_b = vec![0u8; COMPARE_CHUNK_BYTES];
    let mut remaining = size;

    while remaining > 0 {
        cancel.check().map_err(IsoError::Engine)?;
        let chunk = (remaining as usize).min(COMPARE_CHUNK_BYTES);
        fa.read_exact(&mut buf_a[..chunk]).map_err(|e| IsoError::io(a.display().to_string(), e))?;
        fb.read_exact(&mut buf_b[..chunk]).map_err(|e| IsoError::io(b.display().to_string(), e))?;
        if buf_a[..chunk] != buf_b[..chunk] {
            return Ok(false);
        }
        remaining -= chunk as u64;
    }
    Ok(true)
}

/// For every duplicate file index, returns `Some(earlier_canonical_file_index)`.
fn find_duplicates(files: &[FileNode], paths: &[PathBuf], cancel: &CancelToken) -> Result<Vec<Option<usize>>> {
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for (idx, file) in files.iter().enumerate() {
        if file.size > 0 {
            by_size.entry(file.size).or_default().push(idx);
        }
    }

    let mut canonical = vec![None; files.len()];
    for (size, group) in by_size {
        if group.len() < 2 {
            continue;
        }
        cancel.check().map_err(IsoError::Engine)?;

        let mut by_quick: HashMap<u64, Vec<usize>> = HashMap::new();
        for idx in group {
            cancel.check().map_err(IsoError::Engine)?;
            let qh = quick_hash(&paths[idx], size)?;
            by_quick.entry(qh).or_default().push(idx);
        }

        for bucket in by_quick.into_values() {
            if bucket.len() < 2 {
                continue;
            }
            let mut uniques: Vec<usize> = Vec::new();
            for idx in bucket {
                let mut matched = None;
                for &canon_idx in &uniques {
                    if files_identical(&paths[canon_idx], &paths[idx], size, cancel)? {
                        matched = Some(canon_idx);
                        break;
                    }
                }
                if let Some(canon_idx) = matched {
                    canonical[idx] = Some(canon_idx);
                } else {
                    uniques.push(idx);
                }
            }
        }
    }
    Ok(canonical)
}

fn relative_key(media: &Path, file: &Path) -> Result<Vec<String>> {
    let rel = if let Ok(stripped) = file.strip_prefix(media) {
        stripped.to_path_buf()
    } else {
        let canon_media = fs::canonicalize(media).map_err(|e| IsoError::io(media.display().to_string(), e))?;
        let canon_file = fs::canonicalize(file).map_err(|e| IsoError::io(file.display().to_string(), e))?;
        canon_file
            .strip_prefix(&canon_media)
            .map_err(|_| {
                IsoError::Invalid(format!(
                    "boot image {} is outside the media root {}",
                    file.display(),
                    media.display()
                ))
            })?
            .to_path_buf()
    };

    let mut parts = Vec::new();
    for component in rel.components() {
        match component {
            Component::Normal(os) => {
                let text = os.to_str().ok_or_else(|| {
                    IsoError::Invalid(format!("boot image path is not valid UTF-8: {}", file.display()))
                })?;
                parts.push(text.to_lowercase());
            }
            Component::CurDir => {}
            _ => {
                return Err(IsoError::Invalid(format!(
                    "boot image {} is outside the media root {}",
                    file.display(),
                    media.display()
                )));
            }
        }
    }
    if parts.is_empty() {
        return Err(IsoError::Invalid(format!("boot image path points to media root: {}", file.display())));
    }
    Ok(parts)
}

/// Resolves each requested boot image to its file and shared extent in `tree`.
pub(super) fn resolve_boot_images(media: &Path, tree: &MediaTree, boot: &[BootImage]) -> Result<Vec<ResolvedBoot>> {
    if boot.is_empty() {
        return Ok(Vec::new());
    }
    let lookup: HashMap<&[String], usize> =
        tree.files.iter().enumerate().map(|(idx, f)| (f.rel_key.as_slice(), idx)).collect();

    let mut resolved = Vec::with_capacity(boot.len());
    for entry in boot {
        let key = relative_key(media, &entry.file)?;
        let Some(&file_idx) = lookup.get(key.as_slice()) else {
            return Err(IsoError::Invalid(format!(
                "boot image {} was not found in media tree",
                entry.file.display()
            )));
        };
        let file = &tree.files[file_idx];
        let Some(extent_id) = file.extent_id else {
            return Err(IsoError::Invalid(format!("boot image {} is empty", entry.file.display())));
        };
        resolved.push(ResolvedBoot { platform: entry.platform, extent_id, size_bytes: file.size });
    }
    Ok(resolved)
}
