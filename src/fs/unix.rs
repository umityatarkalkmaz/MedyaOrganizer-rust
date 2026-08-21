//! Unix-specific safe file operations: `O_NOFOLLOW` guards both the read
//! and write paths, and a post-open regular-file check on the returned
//! handle's own metadata defends against a race between the caller's
//! earlier `lstat`-based check and this `open`.

use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

pub fn open_regular_for_read(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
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
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
}

pub fn apply_safe_permissions(dest: &Path, source: &Metadata) -> io::Result<()> {
    let mode = source.permissions().mode() & 0o777;
    std::fs::set_permissions(dest, std::fs::Permissions::from_mode(mode))
}
