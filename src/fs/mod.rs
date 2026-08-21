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
use std::path::Path;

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
pub fn open_regular_for_read(path: &Path) -> io::Result<File> {
    platform::open_regular_for_read(path)
}

/// Create a new file at `path`, failing if any entry already exists there
/// (of any type -- regular file, directory, symlink, or other node), and
/// never following a symlink planted at that path (including a dangling
/// one). An entry planted between a prior existence check and this call
/// cannot redirect the write outside the intended directory.
pub fn create_new_exclusive(path: &Path) -> io::Result<File> {
    platform::create_new_exclusive(path)
}

/// Copy permission bits from `source` metadata onto `dest`, restricted to
/// the low 9 bits (owner/group/other read-write-execute); setuid, setgid,
/// and sticky bits are always cleared. On platforms without POSIX
/// permission bits, this is a no-op.
pub fn apply_safe_permissions(dest: &Path, source: &std::fs::Metadata) -> io::Result<()> {
    platform::apply_safe_permissions(dest, source)
}

/// Copy modification and access times from `source` metadata onto `dest`,
/// at nanosecond precision.
pub fn copy_times(dest: &Path, source: &std::fs::Metadata) -> io::Result<()> {
    let mtime = filetime::FileTime::from_last_modification_time(source);
    let atime = filetime::FileTime::from_last_access_time(source);
    filetime::set_file_times(dest, atime, mtime)
}
