//! Main organize flow: scan the source tree in a deterministic order, copy
//! or move each regular file into the output tree (flat or by category),
//! detect content duplicates, and report what happened. See docs/SPEC.md.

use crate::category::{Category, classify};
use crate::dedup::DuplicateIndex;
use crate::display::display_path;
use crate::fs as safe_fs;
use crate::report::DuplicateReport;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::{self, File, Metadata};
use std::io;
use std::path::{Path, PathBuf};

/// How files are arranged under the output directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Flat,
    Folder,
}

/// The fully-resolved set of options a run proceeds with, after CLI
/// parsing and any interactive prompts have been answered.
pub struct Options {
    pub source: PathBuf,
    pub output: PathBuf,
    pub mode: Mode,
    pub do_move: bool,
    pub skip_unmatched: bool,
}

#[derive(Default)]
struct Counts {
    placed: u64,
    duplicates: u64,
    failed: u64,
}

struct RunContext<'a> {
    options: &'a Options,
    dedup: DuplicateIndex,
    report: Option<DuplicateReport>,
    // Per (destination directory, stem, extension), the next numbered
    // suffix to try on a name collision. Persists for the whole run; see
    // docs/SPEC.md's "Name collision handling".
    collision_counters: HashMap<(PathBuf, String, String), u32>,
    counts: Counts,
}

impl<'a> RunContext<'a> {
    fn new(options: &'a Options) -> Self {
        RunContext {
            options,
            dedup: DuplicateIndex::new(),
            report: None,
            collision_counters: HashMap::new(),
            counts: Counts::default(),
        }
    }

    fn record_duplicate(&mut self, duplicate_source: &Path, original_dest: &Path) {
        if let Err(e) = fs::create_dir_all(&self.options.output) {
            eprintln!(
                "Failed to create output directory '{}': {}",
                display_path(&self.options.output),
                e
            );
            return;
        }
        let report = self
            .report
            .get_or_insert_with(|| DuplicateReport::new(&self.options.output));
        if let Err(e) = report.record_duplicate(duplicate_source, original_dest) {
            eprintln!("Failed to write duplicates report: {e}");
        }
        self.counts.duplicates += 1;
    }
}

/// Run a full organize pass: scan `options.source`, place every eligible
/// file under `options.output`, and log a summary at the end. Per-file
/// errors are logged and counted, never fatal to the run as a whole.
pub fn run(options: &Options) {
    let mut ctx = RunContext::new(options);
    scan_and_process(&options.source, &mut ctx);
    print_summary(options, &ctx.counts);
}

/// The first category folder this run could write to that is a link leading
/// outside `output`, together with the place it leads to.
///
/// Meant to be called before the run starts: a file placed in such a folder
/// would land outside the output directory.
#[must_use]
pub fn find_category_link_outside(
    output: &Path,
    skip_unmatched: bool,
) -> Option<(PathBuf, PathBuf)> {
    Category::ALL
        .into_iter()
        .filter(|category| !(*category == Category::Other && skip_unmatched))
        .find_map(|category| {
            let folder = output.join(category.dir_name());
            let target = safe_fs::link_target_outside(&folder, output)?;
            Some((folder, target))
        })
}

/// Recursively scan `dir`: a directory's own file entries are processed
/// (in sorted order) before descending into its subdirectories (also in
/// sorted order), per docs/SPEC.md's "Traversal order". The output
/// directory's subtree is pruned from the scan so a re-run never re-reads
/// files it previously wrote there.
fn scan_and_process(dir: &Path, ctx: &mut RunContext) {
    let read_dir = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => {
            eprintln!("Failed to scan '{}': {}", display_path(dir), e);
            return;
        }
    };

    let mut listed: Vec<fs::DirEntry> = Vec::new();
    for entry in read_dir {
        match entry {
            Ok(e) => listed.push(e),
            Err(e) => eprintln!("Failed to scan '{}': {}", display_path(dir), e),
        }
    }
    listed.sort_by_cached_key(fs::DirEntry::file_name);

    let mut files: Vec<(PathBuf, Metadata)> = Vec::new();
    let mut dirs: Vec<PathBuf> = Vec::new();

    for entry in listed {
        let path = entry.path();
        // `DirEntry::metadata` does not follow symlinks: it reflects the
        // entry itself, so a symlink or a fifo is identified without ever
        // being opened.
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(e) => {
                eprintln!("Failed to inspect '{}': {}", display_path(&path), e);
                continue;
            }
        };
        let file_type = meta.file_type();
        if file_type.is_symlink() {
            eprintln!("Skipped symlink (not followed): {}", display_path(&path));
        } else if file_type.is_dir() {
            if is_output_dir(&path, &ctx.options.output) {
                // Prune the output subtree: never traversed, so a re-run
                // never re-ingests files it previously wrote there.
                continue;
            }
            dirs.push(path);
        } else if file_type.is_file() {
            files.push((path, meta));
        }
        // Anything else (fifo, socket, device node, ...) is filtered out
        // here silently -- no log line, unlike a symlink.
    }

    process_files_batch(&files, ctx);
    for sub in dirs {
        scan_and_process(&sub, ctx);
    }
}

/// Whether the scanned directory `dir` is the output directory.
///
/// Asked for every directory rather than resolved once up front, because the
/// output may not exist yet when the run starts. An error means one of the two
/// cannot be opened; while the output does not exist, `dir` cannot be it.
fn is_output_dir(dir: &Path, output: &Path) -> bool {
    dir == output || safe_fs::is_same_entry(dir, output).unwrap_or(false)
}

/// Process one directory's own files (already sorted, per docs/SPEC.md's
/// "Traversal order") as a batch: figure out ahead of time which of them
/// will need a content hash, compute exactly those in parallel worker
/// threads (the only part of this function that is not strictly serial),
/// then place/report/count each file one at a time, in order, exactly as
/// the fully-serial implementation did.
///
/// A file needs a precomputed hash under precisely the condition the old
/// lazy, fully-inline algorithm would have hashed it: its size already has
/// placed entries from earlier in the traversal, or another file later or
/// earlier in *this* batch shares its size. Determining this is pure
/// bookkeeping over sizes already known from `Metadata` -- no I/O, so it
/// stays serial and cheap.
fn process_files_batch(files: &[(PathBuf, Metadata)], ctx: &mut RunContext) {
    if files.is_empty() {
        return;
    }

    let eligible: Vec<bool> = files
        .iter()
        .map(|(path, _)| !(classify(path) == Category::Other && ctx.options.skip_unmatched))
        .collect();

    let mut batch_size_counts: HashMap<u64, u32> = HashMap::new();
    for ((_, meta), &elig) in files.iter().zip(&eligible) {
        if elig {
            *batch_size_counts.entry(meta.len()).or_insert(0) += 1;
        }
    }

    let mut indices_to_hash: Vec<usize> = Vec::new();
    let mut paths_to_hash: Vec<PathBuf> = Vec::new();
    for (i, ((path, meta), &elig)) in files.iter().zip(&eligible).enumerate() {
        if !elig {
            continue;
        }
        let size = meta.len();
        let collides = ctx.dedup.has_entries_for_size(size) || batch_size_counts[&size] > 1;
        if collides {
            indices_to_hash.push(i);
            paths_to_hash.push(path.clone());
        }
    }

    // The only parallel step: SHA-256 every file flagged above. Results are
    // buffered here and replayed by the serial loop below in traversal
    // order -- never printed or acted on from a worker thread.
    let hash_results = crate::dedup::hash_files_parallel(&paths_to_hash);
    let mut precomputed: Vec<Option<io::Result<[u8; 32]>>> =
        (0..files.len()).map(|_| None).collect();
    for (idx, result) in indices_to_hash.into_iter().zip(hash_results) {
        precomputed[idx] = Some(result);
    }

    for ((path, meta), hash) in files.iter().zip(precomputed) {
        process_file(path, meta, hash, ctx);
    }
}

fn process_file(
    path: &Path,
    meta: &Metadata,
    precomputed_hash: Option<io::Result<[u8; 32]>>,
    ctx: &mut RunContext,
) {
    let category = classify(path);
    if category == Category::Other && ctx.options.skip_unmatched {
        return;
    }

    let size = meta.len();
    let candidate_hash = match precomputed_hash {
        Some(Ok(h)) => Some(h),
        Some(Err(e)) => {
            eprintln!("Failed to inspect '{}': {}", display_path(path), e);
            ctx.counts.failed += 1;
            return;
        }
        None => None,
    };

    match ctx
        .dedup
        .find_duplicate_with_candidate_hash(path, size, candidate_hash)
    {
        Ok(Some(original_dest)) => {
            // Last line of defence before a delete. A file this run has
            // placed can come up in the scan again when part of the output
            // lies inside the source in a way pruning cannot see. It matches
            // itself, and removing that "duplicate" removes the only copy.
            match safe_fs::is_same_entry(path, &original_dest) {
                Ok(false) => {}
                Ok(true) => {
                    eprintln!("Skipped file already in place: {}", display_path(path));
                    return;
                }
                Err(e) => {
                    eprintln!("Failed to inspect '{}': {}", display_path(path), e);
                    ctx.counts.failed += 1;
                    return;
                }
            }
            eprintln!("Duplicate skipped: {}", display_path(path));
            ctx.record_duplicate(path, &original_dest);
            if ctx.options.do_move
                && let Err(e) = fs::remove_file(path)
            {
                eprintln!(
                    "Failed to remove duplicate source '{}': {}",
                    display_path(path),
                    e
                );
            }
            return;
        }
        Ok(None) => {}
        Err(e) => {
            eprintln!("Failed to inspect '{}': {}", display_path(path), e);
            ctx.counts.failed += 1;
            return;
        }
    }

    let dest_dir = match ctx.options.mode {
        Mode::Flat => ctx.options.output.clone(),
        Mode::Folder => ctx.options.output.join(category.dir_name()),
    };

    match place_file(path, meta, &dest_dir, ctx) {
        Ok(dest_path) => {
            ctx.dedup
                .register_placed_with_hash(dest_path, size, candidate_hash);
            ctx.counts.placed += 1;
            if ctx.options.do_move
                && let Err(e) = fs::remove_file(path)
            {
                eprintln!("Failed to move '{}': {}", display_path(path), e);
            }
        }
        Err(e) => {
            let verb = if ctx.options.do_move { "move" } else { "copy" };
            eprintln!("Failed to {verb} '{}': {}", display_path(path), e);
            ctx.counts.failed += 1;
        }
    }
}

/// Claim a destination name under `dest_dir` for `source_path`, retrying
/// with a numbered suffix on collision (docs/SPEC.md's "Name collision
/// handling"), write the content and metadata, and return the final
/// destination path.
fn place_file(
    source_path: &Path,
    source_meta: &Metadata,
    dest_dir: &Path,
    ctx: &mut RunContext,
) -> io::Result<PathBuf> {
    fs::create_dir_all(dest_dir)?;

    let file_name = source_path
        .file_name()
        .expect("scanned file has a file name");
    let (stem, ext) = split_stem_ext(file_name);
    let key = (dest_dir.to_path_buf(), stem.clone(), ext.clone());
    let mut suffix = *ctx.collision_counters.get(&key).unwrap_or(&0);

    loop {
        let candidate_path = dest_dir.join(build_candidate_name(&stem, &ext, suffix));
        match safe_fs::create_new_exclusive(&candidate_path) {
            Ok(dest_file) => {
                ctx.collision_counters.insert(key, suffix + 1);
                return finalize_write(source_path, source_meta, dest_file, &candidate_path);
            }
            Err(e) => {
                // Any entry (regular file, directory, symlink -- including
                // dangling -- or other node) already at this path means the
                // name is taken; move on to the next suffix. Anything else
                // is a real error to propagate.
                if fs::symlink_metadata(&candidate_path).is_ok() {
                    suffix += 1;
                    continue;
                }
                return Err(e);
            }
        }
    }
}

fn finalize_write(
    source_path: &Path,
    source_meta: &Metadata,
    mut dest_file: File,
    dest_path: &Path,
) -> io::Result<PathBuf> {
    let result = (|| -> io::Result<()> {
        let mut source_file = safe_fs::open_regular_for_read(source_path)?;
        io::copy(&mut source_file, &mut dest_file)?;
        drop(dest_file);
        safe_fs::apply_safe_permissions(dest_path, source_meta)?;
        safe_fs::copy_times(dest_path, source_meta)?;
        Ok(())
    })();

    match result {
        Ok(()) => Ok(dest_path.to_path_buf()),
        Err(e) => {
            // A failed write must not leave an empty placeholder behind.
            let _ = fs::remove_file(dest_path);
            Err(e)
        }
    }
}

/// Split a file name into (stem, extension-without-dot). A name with no
/// extension (or a leading-dot-only name like ".hidden") yields an empty
/// extension.
fn split_stem_ext(file_name: &OsStr) -> (String, String) {
    let name = file_name.to_string_lossy();
    match name.rfind('.') {
        Some(idx) if idx > 0 => (name[..idx].to_string(), name[idx + 1..].to_string()),
        _ => (name.to_string(), String::new()),
    }
}

fn build_candidate_name(stem: &str, ext: &str, suffix: u32) -> String {
    let base = if suffix == 0 {
        stem.to_string()
    } else {
        format!("{stem}_{suffix}")
    };
    if ext.is_empty() {
        base
    } else {
        format!("{base}.{ext}")
    }
}

fn print_summary(options: &Options, counts: &Counts) {
    let verb = if options.do_move { "moved" } else { "copied" };
    eprintln!(
        "{} file(s) {} to '{}'.",
        counts.placed,
        verb,
        display_path(&options.output)
    );
    if counts.duplicates > 0 {
        eprintln!(
            "{} duplicate(s) skipped - see {}/duplicates_report.txt",
            counts.duplicates,
            display_path(&options.output)
        );
    }
    if counts.failed > 0 {
        eprintln!("{} file(s) failed.", counts.failed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_placed_file_met_again_is_never_deleted_as_its_own_duplicate() {
        // Pruning the output and refusing category links keep the scan away
        // from placed files. The check right before the delete must hold on
        // its own as well, so the scan is bypassed here.
        let dir = tempfile::tempdir().expect("create temp dir");
        let placed = dir.path().join("a.jpg");
        fs::write(&placed, "AAAA").expect("write file");
        let meta = fs::metadata(&placed).expect("read metadata");
        let options = Options {
            source: dir.path().to_path_buf(),
            output: dir.path().join("output"),
            mode: Mode::Folder,
            do_move: true,
            skip_unmatched: false,
        };
        let mut ctx = RunContext::new(&options);
        ctx.dedup.register_placed(placed.clone(), meta.len());

        process_file(&placed, &meta, None, &mut ctx);

        assert!(placed.is_file(), "the only copy was deleted");
        assert_eq!(ctx.counts.duplicates, 0);
    }
}
