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
///
/// Allocates its own scratch buffer; callers that hash many files in a
/// loop should prefer `hash_file_with_buf` with a buffer reused across
/// calls, to avoid repeatedly allocating (and, past glibc's mmap
/// threshold, mmap-ing) a fresh chunk on every call.
///
/// # Errors
///
/// Returns an error if `path` cannot be opened as a regular file (missing,
/// a symlink, or any other non-regular file type) or if reading its
/// contents fails partway through.
pub fn hash_file(path: &Path) -> io::Result<[u8; 32]> {
    let mut buf = vec![0u8; HASH_CHUNK_SIZE];
    hash_file_with_buf(path, &mut buf)
}

/// SHA-256 of a file's contents, read in chunks sized by `buf`, reusing
/// the caller-provided scratch buffer instead of allocating a new one.
///
/// If `buf` is smaller than `HASH_CHUNK_SIZE`, it is resized up first, so
/// a caller that (mis)constructs an under-sized buffer still gets a
/// correctly chunked read rather than silently degraded performance.
///
/// # Errors
///
/// Returns an error if `path` cannot be opened as a regular file (missing,
/// a symlink, or any other non-regular file type) or if reading its
/// contents fails partway through.
fn hash_file_with_buf(path: &Path, buf: &mut Vec<u8>) -> io::Result<[u8; 32]> {
    if buf.len() < HASH_CHUNK_SIZE {
        buf.resize(HASH_CHUNK_SIZE, 0u8);
    }
    let mut file = crate::fs::open_regular_for_read(path)?;
    let mut hasher = Sha256::new();
    loop {
        let read = file.read(buf)?;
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
pub struct DuplicateIndex {
    by_size: HashMap<u64, Vec<PlacedFile>>,
    /// Scratch buffer reused across hash calls in `find_duplicate`, to
    /// avoid a fresh 1 MB allocation (and, past glibc's mmap threshold, an
    /// mmap + page faults + munmap) on every hash.
    scratch: Vec<u8>,
}

impl Default for DuplicateIndex {
    fn default() -> Self {
        Self {
            by_size: HashMap::new(),
            scratch: vec![0u8; HASH_CHUNK_SIZE],
        }
    }
}

impl DuplicateIndex {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Check whether a candidate file (identified by its source path and
    /// size, not yet placed) duplicates any previously placed file of the
    /// same size. Returns the destination path of the original if so.
    ///
    /// # Errors
    ///
    /// Returns an error if hashing the candidate file fails, or if hashing
    /// a previously placed same-size file (on first comparison against it,
    /// when its hash is not yet cached) fails.
    pub fn find_duplicate(
        &mut self,
        candidate_source: &Path,
        size: u64,
    ) -> io::Result<Option<PathBuf>> {
        match self.by_size.get(&size) {
            Some(entries) if !entries.is_empty() => {}
            _ => return Ok(None),
        }
        let candidate_hash = hash_file_with_buf(candidate_source, &mut self.scratch)?;
        self.compare_against_entries(size, candidate_hash)
    }

    /// Same lookup as `find_duplicate`, but for a caller that has already
    /// computed the candidate's hash itself (e.g. a batch of files hashed
    /// ahead of time on worker threads -- see `hash_files_parallel`).
    ///
    /// `candidate_hash` of `None` means the caller determined in advance
    /// that this size could not possibly collide with anything placed so
    /// far; this falls back to `find_duplicate`'s own (lazy, lock-free)
    /// check so behaviour is identical even if that determination is ever
    /// wrong.
    ///
    /// # Errors
    ///
    /// Returns an error if `candidate_hash` was `None` and hashing
    /// `candidate_source` now fails, or if hashing a previously placed
    /// same-size entry (on first comparison against it) fails.
    pub fn find_duplicate_with_candidate_hash(
        &mut self,
        candidate_source: &Path,
        size: u64,
        candidate_hash: Option<[u8; 32]>,
    ) -> io::Result<Option<PathBuf>> {
        match candidate_hash {
            Some(h) => self.compare_against_entries(size, h),
            None => self.find_duplicate(candidate_source, size),
        }
    }

    /// Whether any previously placed file of `size` is currently indexed.
    /// A caller can use this ahead of time to decide whether a same-size
    /// candidate will actually need a hash comparison at all.
    #[must_use]
    pub fn has_entries_for_size(&self, size: u64) -> bool {
        self.by_size.get(&size).is_some_and(|v| !v.is_empty())
    }

    /// Shared tail of `find_duplicate` and `find_duplicate_with_candidate_hash`:
    /// compare an already-known candidate hash against every previously
    /// placed entry of `size`, hashing an entry lazily (and caching the
    /// result) the first time it is actually needed.
    fn compare_against_entries(
        &mut self,
        size: u64,
        candidate_hash: [u8; 32],
    ) -> io::Result<Option<PathBuf>> {
        let scratch = &mut self.scratch;
        let Some(entries) = self.by_size.get_mut(&size) else {
            return Ok(None);
        };
        for entry in entries.iter_mut() {
            let entry_hash = if let Some(h) = entry.hash {
                h
            } else {
                let h = hash_file_with_buf(&entry.dest_path, scratch)?;
                entry.hash = Some(h);
                h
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
        self.register_placed_with_hash(dest_path, size, None);
    }

    /// Same as `register_placed`, but for a caller that already knows the
    /// file's hash (e.g. it was just used as a candidate hash, and content
    /// is identical between the source it was hashed from and the
    /// destination it was just copied to). Storing it now means a future
    /// same-size candidate can compare against this entry without hashing
    /// it again.
    pub fn register_placed_with_hash(
        &mut self,
        dest_path: PathBuf,
        size: u64,
        hash: Option<[u8; 32]>,
    ) {
        self.by_size
            .entry(size)
            .or_default()
            .push(PlacedFile { dest_path, hash });
    }
}

/// Hash multiple files' contents in parallel worker threads. Each worker
/// owns its own scratch buffer -- never shared across threads, unlike
/// `DuplicateIndex`'s single reused `scratch` field, which is only ever
/// touched from the single serial thread that owns the index.
///
/// Results are returned in the same order as `paths`, so a caller can zip
/// them back onto whatever ordering matters to it (traversal order, for
/// this crate's callers).
///
/// # Errors
///
/// Each element of the returned vector carries its own `io::Result`; one
/// file's failure does not abort the batch or affect any other file's
/// result.
///
/// # Panics
///
/// Panics if a worker thread itself panics while hashing (propagated via
/// `JoinHandle::join`); a per-file I/O error does not cause this, since
/// those are captured as `Err` values in the returned vector instead.
#[must_use]
pub fn hash_files_parallel(paths: &[PathBuf]) -> Vec<io::Result<[u8; 32]>> {
    if paths.is_empty() {
        return Vec::new();
    }

    let worker_count = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(paths.len())
        .max(1);
    let chunk_size = paths.len().div_ceil(worker_count).max(1);

    std::thread::scope(|scope| {
        let handles: Vec<_> = paths
            .chunks(chunk_size)
            .map(|chunk| {
                scope.spawn(move || {
                    // Own buffer per worker: `hash_file_with_buf` reuses it
                    // across the files in this thread's chunk, but nothing
                    // is ever shared with another thread.
                    let mut buf = vec![0u8; HASH_CHUNK_SIZE];
                    chunk
                        .iter()
                        .map(|path| hash_file_with_buf(path, &mut buf))
                        .collect::<Vec<_>>()
                })
            })
            .collect();

        handles
            .into_iter()
            .flat_map(|handle| handle.join().expect("hashing worker thread panicked"))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::{DuplicateIndex, HASH_CHUNK_SIZE, hash_file};
    use std::io::Write;

    /// Deterministic, non-uniform byte at offset `i`: not a repeating
    /// pattern that could accidentally line up with the chunk size and
    /// mask a buffer-reuse bug.
    fn pattern_byte(i: usize) -> u8 {
        ((i as u64).wrapping_mul(2_654_435_761).wrapping_add(7) & 0xff) as u8
    }

    /// Hashing a file larger than one chunk (`HASH_CHUNK_SIZE`) exercises
    /// the read loop's second iteration, which is exactly the path a
    /// buffer-reuse regression (e.g. an empty scratch buffer from a
    /// mis-derived `Default`) would break. The expected digest is a fixed
    /// SHA-256 computed independently over the same byte sequence.
    #[test]
    fn hash_file_over_one_chunk_matches_expected_digest() {
        let large_size = 2 * HASH_CHUNK_SIZE + 512 * 1024; // 2.5 MiB
        let data: Vec<u8> = (0..large_size).map(pattern_byte).collect();

        let dir = tempfile::tempdir().expect("create temp dir");
        let path = dir.path().join("large.bin");
        std::fs::File::create(&path)
            .and_then(|mut f| f.write_all(&data))
            .expect("write large fixture file");

        let digest = hash_file(&path).expect("hash large file");
        let expected =
            hex::decode_fixed("3c4d2ddcc2f967385d40e805300997c59a397a3d0b27bf58b7333a58f0933f89");
        assert_eq!(
            digest, expected,
            "SHA-256 of the 2.5 MiB fixture must match"
        );
    }

    /// Two sequential hashes through the same `DuplicateIndex` (a large
    /// file's chunked read, followed by a small single-chunk file) must
    /// not contaminate each other via the reused scratch buffer: the
    /// second file's digest must be exactly its own content's SHA-256,
    /// not tainted by leftover bytes from the first, larger read.
    #[test]
    fn sequential_hashes_through_same_index_do_not_contaminate() {
        let large_size = 2 * HASH_CHUNK_SIZE + 512 * 1024;
        let large_data: Vec<u8> = (0..large_size).map(pattern_byte).collect();
        let small_data = b"small-file-after-large";

        let dir = tempfile::tempdir().expect("create temp dir");
        let large_path = dir.path().join("large.bin");
        let small_path = dir.path().join("small.bin");
        std::fs::File::create(&large_path)
            .and_then(|mut f| f.write_all(&large_data))
            .expect("write large fixture file");
        std::fs::File::create(&small_path)
            .and_then(|mut f| f.write_all(small_data))
            .expect("write small fixture file");

        let mut index = DuplicateIndex::new();

        // Route both hashes through the index's own reused scratch buffer
        // via `find_duplicate`: register the large file at its size, then
        // probe with a candidate of the same size to force a hash of the
        // registered entry, then do the same for the small file.
        index.register_placed(large_path.clone(), large_size as u64);
        let large_hit = index
            .find_duplicate(&large_path, large_size as u64)
            .expect("hash large candidate against registered large entry");
        assert_eq!(
            large_hit,
            Some(large_path.clone()),
            "large file must be detected as a duplicate of itself"
        );

        index.register_placed(small_path.clone(), small_data.len() as u64);
        let small_hit = index
            .find_duplicate(&small_path, small_data.len() as u64)
            .expect("hash small candidate against registered small entry");
        assert_eq!(
            small_hit,
            Some(small_path.clone()),
            "small file must be detected as a duplicate of itself, unaffected by the prior large hash"
        );

        // Also assert the small file's digest directly, independent of
        // the duplicate-matching logic, against its own expected SHA-256.
        let small_digest = hash_file(&small_path).expect("hash small file directly");
        let expected_small =
            hex::decode_fixed("7422aef376b5a5f93a5b16af0daf1792d8c3dbd1040248e0c60c9e1e4ea1eb14");
        assert_eq!(
            small_digest, expected_small,
            "small file's SHA-256 must be correct and not contaminated by the earlier large hash"
        );
    }

    /// Minimal fixed-length hex decoder for the 64-char SHA-256 digests
    /// used as expected values above, avoiding a new dependency just for
    /// test fixtures.
    mod hex {
        pub fn decode_fixed(s: &str) -> [u8; 32] {
            assert_eq!(s.len(), 64, "expected a 64-char hex SHA-256 digest");
            let mut out = [0u8; 32];
            for (i, chunk) in out.iter_mut().enumerate() {
                let byte_str = &s[i * 2..i * 2 + 2];
                *chunk = u8::from_str_radix(byte_str, 16).expect("valid hex digit pair");
            }
            out
        }
    }
}
