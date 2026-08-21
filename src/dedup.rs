//! Content-based duplicate detection: files are indexed by size, and only a
//! size collision triggers a SHA-256 hash comparison, computed lazily (only
//! when a same-size candidate actually needs to be compared). See
//! docs/SPEC.md's "Duplicate detection" section.

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const HASH_CHUNK_SIZE: usize = 1024 * 1024;

/// SHA-256 of a file's contents, read in 1 MB chunks. Opens the file
/// through `crate::fs::open_regular_for_read`, so a symlink or non-regular
/// file planted at `path` is refused rather than followed or blocked on.
pub fn hash_file(path: &Path) -> io::Result<[u8; 32]> {
    let mut file = crate::fs::open_regular_for_read(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; HASH_CHUNK_SIZE];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(hasher.finalize().into())
}

/// One previously placed file, indexed by size; its hash is computed
/// lazily, the first time a same-size candidate needs to be compared
/// against it.
struct PlacedFile {
    dest_path: PathBuf,
    hash: Option<[u8; 32]>,
}

/// Size-indexed duplicate detector: a file with a unique size can never be
/// a duplicate, so no hash is ever computed for it.
#[derive(Default)]
pub struct DuplicateIndex {
    by_size: HashMap<u64, Vec<PlacedFile>>,
}

impl DuplicateIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Check whether a candidate file (identified by its source path and
    /// size, not yet placed) duplicates any previously placed file of the
    /// same size. Returns the destination path of the original if so.
    pub fn find_duplicate(
        &mut self,
        candidate_source: &Path,
        size: u64,
    ) -> io::Result<Option<PathBuf>> {
        let entries = match self.by_size.get_mut(&size) {
            Some(entries) if !entries.is_empty() => entries,
            _ => return Ok(None),
        };
        let candidate_hash = hash_file(candidate_source)?;
        for entry in entries.iter_mut() {
            let entry_hash = match entry.hash {
                Some(h) => h,
                None => {
                    let h = hash_file(&entry.dest_path)?;
                    entry.hash = Some(h);
                    h
                }
            };
            if entry_hash == candidate_hash {
                return Ok(Some(entry.dest_path.clone()));
            }
        }
        Ok(None)
    }

    /// Register a newly placed file (not a duplicate of anything already
    /// indexed) so future candidates of the same size can be compared
    /// against it.
    pub fn register_placed(&mut self, dest_path: PathBuf, size: u64) {
        self.by_size.entry(size).or_default().push(PlacedFile {
            dest_path,
            hash: None,
        });
    }
}
