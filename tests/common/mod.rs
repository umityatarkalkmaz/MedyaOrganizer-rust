//! Shared helpers for building fixture-shaped input trees and driving the
//! compiled `media-organizer` binary through `assert_cmd`.
//!
//! Every scenario in `tests/fixtures/*.json` builds a small directory tree,
//! runs the binary against it, and compares exit code / stdout / stderr /
//! resulting trees / duplicate report. This module exists only to avoid
//! repeating that plumbing nineteen times; it asserts nothing itself.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

/// A fresh, isolated source/output pair for one test.
///
/// `root_path` is fully canonicalized once, up front, so that every path
/// built under it (source, output, and anything joined onto them later) is
/// already the resolved, symlink-free absolute path the program itself would
/// compute -- without requiring `output` to exist yet, since the tool creates
/// it lazily.
pub struct Workspace {
    _root: tempfile::TempDir,
    pub root_path: PathBuf,
    pub source: PathBuf,
    pub output: PathBuf,
}

impl Workspace {
    /// The common shape: `<tmp>/source` and `<tmp>/output` as siblings.
    pub fn new() -> Self {
        let root = tempfile::tempdir().expect("create temp workspace root");
        let root_path = fs::canonicalize(root.path()).expect("canonicalize temp workspace root");
        let source = root_path.join("source");
        let output = root_path.join("output");
        fs::create_dir_all(&source).expect("create source directory");
        Workspace {
            _root: root,
            root_path,
            source,
            output,
        }
    }

    /// `--output` nested inside `--source` (fixture 18's shape), e.g.
    /// `<tmp>/source/OrganizedMedia`.
    pub fn new_with_nested_output(output_name: &str) -> Self {
        let root = tempfile::tempdir().expect("create temp workspace root");
        let root_path = fs::canonicalize(root.path()).expect("canonicalize temp workspace root");
        let source = root_path.join("source");
        fs::create_dir_all(&source).expect("create source directory");
        let output = source.join(output_name);
        Workspace {
            _root: root,
            root_path,
            source,
            output,
        }
    }
}

/// Write `content` to `base/relative`, creating parent directories as needed.
/// Returns the full path written.
pub fn write_file(base: &Path, relative: &str, content: &str) -> PathBuf {
    let full = base.join(relative);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).expect("create parent directories for fixture file");
    }
    fs::write(&full, content).expect("write fixture file content");
    full
}

/// Write a file and set its permission bits from an octal string (e.g.
/// "0644", "4755") exactly as fixtures record `input.files[].mode`.
/// Unix-only: POSIX permission bits do not exist on other platforms, and
/// silently discarding `mode_octal` there would let a test that calls this
/// expecting real permission bits to be set instead test nothing. Callers
/// must gate the *test* with `#[cfg(unix)]` rather than relying on this
/// function to silently do nothing elsewhere.
#[cfg(unix)]
pub fn write_file_with_mode(
    base: &Path,
    relative: &str,
    content: &str,
    mode_octal: &str,
) -> PathBuf {
    let path = write_file(base, relative, content);
    set_mode(&path, parse_octal_mode(mode_octal));
    path
}

#[cfg(unix)]
pub fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .unwrap_or_else(|e| panic!("set permissions {mode:o} on {path:?}: {e}"));
}

pub fn parse_octal_mode(mode_octal: &str) -> u32 {
    u32::from_str_radix(mode_octal, 8)
        .unwrap_or_else(|e| panic!("'{mode_octal}' is not a valid octal mode string: {e}"))
}

/// Create a symlink at `base/relative` pointing at `target` (interpreted the
/// same way `ln -s target path` would: relative to the symlink's own
/// directory). Unix-only: symlink creation on Windows needs privileges CI
/// runners may not grant.
#[cfg(unix)]
pub fn write_symlink(base: &Path, relative: &str, target: &str) -> PathBuf {
    let full = base.join(relative);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).expect("create parent directories for fixture symlink");
    }
    std::os::unix::fs::symlink(target, &full).expect("create fixture symlink");
    full
}

/// Attempt to create a Windows *file* symlink at `base/relative` pointing at
/// `target`. Windows-only. Returns the `io::Result` unchanged rather than
/// panicking or silently falling back, so a caller whose runner lacks
/// `SeCreateSymbolicLinkPrivilege` (not elevated / Developer Mode off) can
/// turn that into a loud "this guarantee is unverified on this platform"
/// test failure -- never a skip, never a silent pass.
#[cfg(windows)]
pub fn try_write_windows_file_symlink(
    base: &Path,
    relative: &str,
    target: &Path,
) -> std::io::Result<PathBuf> {
    let full = base.join(relative);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).expect("create parent directories for fixture symlink");
    }
    std::os::windows::fs::symlink_file(target, &full)?;
    Ok(full)
}

/// Attempt to create a Windows *directory* symlink at `base/relative`
/// pointing at `target`. Windows-only; see `try_write_windows_file_symlink`
/// for why this returns a `Result` instead of panicking itself.
#[cfg(windows)]
pub fn try_write_windows_dir_symlink(
    base: &Path,
    relative: &str,
    target: &Path,
) -> std::io::Result<PathBuf> {
    let full = base.join(relative);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).expect("create parent directories for fixture symlink");
    }
    std::os::windows::fs::symlink_dir(target, &full)?;
    Ok(full)
}

/// Create a FIFO (named pipe) at `base/relative` via the `mkfifo` utility.
/// Unix-only: FIFOs are not a Windows concept.
#[cfg(unix)]
pub fn write_fifo(base: &Path, relative: &str) -> PathBuf {
    let full = base.join(relative);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).expect("create parent directories for fixture fifo");
    }
    let status = std::process::Command::new("mkfifo")
        .arg(&full)
        .status()
        .expect("run mkfifo to create fixture fifo");
    assert!(status.success(), "mkfifo failed for {full:?}");
    full
}

/// Create an (empty) directory at `base/relative`.
pub fn mkdirs(base: &Path, relative: &str) -> PathBuf {
    let full = base.join(relative);
    fs::create_dir_all(&full).expect("create fixture directory");
    full
}

/// Render `base` joined with a single relative path component, using the
/// platform's native separator -- the same way the program's own path
/// `Display` would, so expected message strings match on both Unix and
/// Windows.
pub fn under(base: &Path, relative: &str) -> String {
    base.join(relative).to_string_lossy().into_owned()
}

pub fn display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Escape control characters (0x00-0x1F and 0x7F) as `\xNN`, per
/// docs/SPEC.md's "Output to logs" section. Used to compute expected
/// log/report text for filenames containing raw control characters.
pub fn escape_control_chars(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        let code = ch as u32;
        if code <= 0x1F || code == 0x7F {
            out.push_str(&format!("\\x{code:02x}"));
        } else {
            out.push(ch);
        }
    }
    out
}

/// Split process output bytes into lines the way the fixtures record
/// `stdout_lines` / `stderr_lines`: newline-separated, no trailing empty
/// element for a stream that ends with '\n', and an empty vector for empty
/// output.
pub fn lines_of(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    if text.is_empty() {
        return Vec::new();
    }
    text.lines().map(str::to_string).collect()
}

pub fn read_file_string(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path:?} as UTF-8: {e}"))
}

/// Every non-directory entry (regular file, symlink, fifo, ...) reachable
/// under `root`, as paths relative to `root` with forward-slash separators
/// (for cross-platform comparability), sorted. Returns `None` if `root` does
/// not exist at all -- matching the fact that the output directory is
/// created lazily and may never come into being. This is distinct from
/// `Some(vec![])`, which means the directory exists but is empty: callers
/// that expect the directory to have been created must `.expect(...)` the
/// `Option` rather than treating absence and emptiness as the same thing.
pub fn list_non_dir_entries(root: &Path) -> Option<Vec<String>> {
    if !root.exists() {
        return None;
    }
    let mut out = Vec::new();
    for entry in walkdir::WalkDir::new(root).min_depth(1) {
        let entry = entry.expect("walk directory tree");
        if entry.file_type().is_dir() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(root)
            .expect("walked entry is under its own root");
        out.push(relative.to_string_lossy().replace('\\', "/"));
    }
    out.sort();
    Some(out)
}

/// Assert that `root` was never created at all -- the strong form of "empty",
/// used by scenarios where the spec promises the output directory is created
/// lazily only when a file/report is actually written (see fixture 17). This
/// is deliberately distinct from asserting an empty entry list, which would
/// also (wrongly) pass if the path were merely mistyped.
pub fn assert_dir_was_never_created(root: &Path, context: &str) {
    assert!(
        !root.exists(),
        "expected {context} ({root:?}) to have never been created, but it exists"
    );
}

/// The permission bits (including any setuid/setgid/sticky bits) of a file,
/// masked to the low 12 bits. Unix-only.
#[cfg(unix)]
pub fn mode_bits(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .unwrap_or_else(|e| panic!("stat {path:?}: {e}"))
        .permissions()
        .mode()
        & 0o7777
}

/// Assert that `path`'s permission bits equal `expected_octal` (e.g.
/// "0644"). Unix-only: permission bits in this sense do not exist on other
/// platforms, so callers must gate the *test* with `#[cfg(unix)]` rather
/// than relying on this function to silently do nothing elsewhere.
#[cfg(unix)]
pub fn assert_unix_mode(path: &Path, expected_octal: &str, context: &str) {
    let expected = parse_octal_mode(expected_octal);
    let actual = mode_bits(path);
    assert_eq!(
        actual, expected,
        "unexpected permission bits for {context} ({path:?}): expected 0o{expected_octal}, got 0o{actual:o}"
    );
}

/// Body lines of `<output>/duplicates_report.txt`, i.e. everything except
/// the first `# run <timestamp>` header line (never checked for its exact
/// timestamp value -- see tests/fixtures/README.md's "Nondeterministic"
/// section). Panics if the first line is not actually a `# run ` header:
/// silently dropping whatever the first line happens to be would let a port
/// that omits the header pass with shifted-and-therefore-wrong comparisons.
pub fn report_body_lines(output: &Path) -> Vec<String> {
    let text = read_file_string(&output.join("duplicates_report.txt"));
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    assert!(
        !lines.is_empty(),
        "duplicates_report.txt is empty; expected at least a '# run ' header line"
    );
    assert!(
        lines[0].starts_with("# run "),
        "duplicates_report.txt's first line does not start with '# run ': {:?}",
        lines[0]
    );
    lines.remove(0);
    lines
}

pub fn report_header_line(output: &Path) -> String {
    let text = read_file_string(&output.join("duplicates_report.txt"));
    text.lines()
        .next()
        .expect("duplicates_report.txt has at least a header line")
        .to_string()
}

/// A fresh `Command` pointed at the compiled `media-organizer` binary.
pub fn cmd() -> assert_cmd::Command {
    assert_cmd::Command::cargo_bin("media-organizer")
        .expect("locate compiled media-organizer binary")
}

/// A `Command` pre-populated with `--source <ws.source> --output <ws.output>`.
pub fn base_cmd(ws: &Workspace) -> assert_cmd::Command {
    let mut command = cmd();
    command.arg("--source").arg(&ws.source);
    command.arg("--output").arg(&ws.output);
    command
}
