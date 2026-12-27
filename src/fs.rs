//! Platform-independent safe file API used by the rest of the crate.
//!
//! Every filesystem operation that touches paths derived from (untrusted)
//! source file names goes through here, so the platform-specific guards
//! against symlink-following and non-regular files live in exactly one
//! place per platform. Every function is reachable through safe standard
//! library APIs (`OpenOptions::custom_flags`, `File::metadata`); the crate
//! forbids `unsafe` outright (see Cargo.toml).

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as platform;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

/// Open `path` for reading, refusing to follow a symlink at the final
/// component and refusing anything that is not a regular file once opened
/// (defense in depth against a TOCTOU race between the traversal's type
/// check and this open call). Fifos, device nodes, sockets, and other
/// non-regular file types are never opened -- this call fails for them
/// instead of blocking or reading garbage.
///
/// # Errors
///
/// Returns an error if `path` does not exist, if its final component is a
/// symlink, or if the opened entry's own metadata shows it is not a
/// regular file (fifo, device node, socket, directory, ...).
pub fn open_regular_for_read(path: &Path) -> io::Result<File> {
    platform::open_regular_for_read(path)
}

/// Whether `a` and `b` name the same existing file or directory, however the
/// two paths are spelled: relative or absolute, through a symlink, or in
/// another letter case on a case-insensitive filesystem.
///
/// # Errors
///
/// Returns an error if either path does not exist or cannot be opened.
pub fn is_same_entry(a: &Path, b: &Path) -> io::Result<bool> {
    same_file::is_same_file(a, b)
}

/// Where the entry `link` leads, if it is a link that does not stay inside the
/// directory `root`. `None` if `link` does not exist, is not a link, or leads
/// to a place under `root`.
///
/// Windows junctions and mounted folders count as links. A link that cannot be
/// resolved (for example to a disk that is not mounted) counts as leading
/// outside, because nothing shows that it stays inside.
#[must_use]
pub fn link_target_outside(link: &Path, root: &Path) -> Option<PathBuf> {
    let is_link = std::fs::symlink_metadata(link).is_ok_and(|meta| meta.is_symlink());
    if !is_link {
        return None;
    }
    match (std::fs::canonicalize(link), std::fs::canonicalize(root)) {
        (Ok(target), Ok(root)) if target.starts_with(&root) => None,
        (Ok(target), _) => Some(target),
        // Not resolvable: show what the link itself says.
        (Err(_), _) => Some(std::fs::read_link(link).unwrap_or_else(|_| link.to_path_buf())),
    }
}

/// Create a new file at `path`, failing if any entry already exists there
/// (of any type -- regular file, directory, symlink, or other node), and
/// never following a symlink planted at that path (including a dangling
/// one). An entry planted between a prior existence check and this call
/// cannot redirect the write outside the intended directory.
///
/// # Errors
///
/// Returns an error if any entry (regular file, directory, symlink -- including
/// dangling -- or other node) already exists at `path`, or if the
/// underlying create call otherwise fails (e.g. the parent directory does
/// not exist or is not writable).
pub fn create_new_exclusive(path: &Path) -> io::Result<File> {
    platform::create_new_exclusive(path)
}

/// Copy permission bits from `source` metadata onto `dest`, restricted to
/// the low 9 bits (owner/group/other read-write-execute); setuid, setgid,
/// and sticky bits are always cleared. On platforms without POSIX
/// permission bits, this is a no-op.
///
/// # Errors
///
/// Returns an error if setting permissions on `dest` fails (e.g. `dest`
/// does not exist or the process lacks permission to change its mode).
pub fn apply_safe_permissions(dest: &Path, source: &std::fs::Metadata) -> io::Result<()> {
    platform::apply_safe_permissions(dest, source)
}

/// Copy modification and access times from `source` metadata onto `dest`,
/// at nanosecond precision.
///
/// # Errors
///
/// Returns an error if setting the file times on `dest` fails (e.g.
/// `dest` does not exist or the process lacks permission to change it).
pub fn copy_times(dest: &Path, source: &std::fs::Metadata) -> io::Result<()> {
    let mtime = filetime::FileTime::from_last_modification_time(source);
    let atime = filetime::FileTime::from_last_access_time(source);
    filetime::set_file_times(dest, atime, mtime)
}
