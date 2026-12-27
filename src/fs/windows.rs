//! Windows-specific safe file operations. Symlinks and other reparse
//! points are surfaced via `FILE_FLAG_OPEN_REPARSE_POINT` (passed through
//! the safe `custom_flags`), which -- like Unix's `O_NOFOLLOW` -- opens the
//! reparse point itself instead of transparently following it, so it can
//! be rejected on the handle's own metadata rather than silently
//! traversed.

use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;

pub fn open_regular_for_read(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    Ok(file)
}

pub fn create_new_exclusive(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

// The Unix twin can fail; both share one signature.
#[allow(clippy::unnecessary_wraps)]
pub fn apply_safe_permissions(_dest: &Path, _source: &Metadata) -> io::Result<()> {
    // POSIX permission bits (docs/SPEC.md's "Metadata preservation") do not
    // exist on Windows; nothing to copy.
    Ok(())
}
