//! Tests for docs/SPEC.md's "Security guarantees" section, plus the
//! traversal cases the task calls out explicitly: symlink to file, symlink
//! to directory, fifo, setuid bit, and control characters in a filename.
//!
//! Symlinks, fifos, and POSIX permission bits are Unix concepts; every test
//! that needs one of them is `#[cfg(unix)]`-gated (see the final report for
//! what, if anything, covers the same guarantee on Windows).

mod common;

use common::{Workspace, base_cmd, display, lines_of, under, write_file};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::path::Path;
#[cfg(unix)]
use std::time::Duration;

fn sha256_hex(path: &Path) -> String {
    let bytes =
        std::fs::read(path).unwrap_or_else(|e| panic!("read {} for hashing: {e}", path.display()));
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    hasher.finalize().iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

const AAAA_SHA256: &str = "63c1dd951ffedf6f7fd968ad4efa39b8ed584f162f46e715114ee184f8de9201";

// --- Guarantee 1: symlinks are never followed --------------------------

#[cfg(unix)]
#[test]
fn dangling_symlink_at_destination_name_is_not_followed_and_gets_numbered_suffix() {
    // docs/SPEC.md, "Security guarantees" #1: "When a destination path is
    // to be claimed, if a symlink exists at that path (including a
    // dangling symlink), the operation fails and the write does not follow
    // the symlink." Combined with guarantee #2, the observable result is
    // that the collision-numbering logic claims a different name instead.
    let ws = Workspace::new();
    common::mkdirs(&ws.root_path, "output");
    let dangling_target = ws.root_path.join("escape-target-dangling");
    common::write_symlink(
        &ws.output,
        "a.jpg",
        dangling_target.to_str().expect("utf-8 path"),
    );
    write_file(&ws.source, "a.jpg", "AAAA");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));

    let claimed = ws.output.join("a.jpg");
    let claimed_meta =
        std::fs::symlink_metadata(&claimed).expect("stat pre-existing symlink at a.jpg");
    assert!(
        claimed_meta.file_type().is_symlink(),
        "the pre-existing dangling symlink at a.jpg must not have been replaced"
    );
    assert_eq!(
        std::fs::read_link(&claimed).expect("read symlink target"),
        dangling_target,
        "the symlink's target must be unchanged"
    );

    let suffixed = ws.output.join("a_1.jpg");
    assert_eq!(
        sha256_hex(&suffixed),
        AAAA_SHA256,
        "the real file must be placed under a numbered suffix instead of through the symlink"
    );

    assert!(
        !dangling_target.exists(),
        "the write must never have followed the symlink to create anything at its (dangling) target"
    );
}

#[cfg(unix)]
#[test]
fn symlink_at_destination_name_pointing_to_a_real_file_is_not_overwritten() {
    // docs/SPEC.md, "Security guarantees" #1, the non-dangling case: a
    // symlink at the destination path that points to a real file elsewhere
    // must not be followed and overwritten -- that real file's content
    // must be untouched.
    let ws = Workspace::new();
    common::mkdirs(&ws.root_path, "output");
    let sentinel = write_file(&ws.root_path, "sentinel.txt", "SENTINEL-CONTENT");
    common::write_symlink(&ws.output, "a.jpg", sentinel.to_str().expect("utf-8 path"));
    write_file(&ws.source, "a.jpg", "AAAA");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        common::read_file_string(&sentinel),
        "SENTINEL-CONTENT",
        "the file the destination symlink points to must never be written through"
    );
    assert_eq!(sha256_hex(&ws.output.join("a_1.jpg")), AAAA_SHA256);
}

#[cfg(unix)]
#[test]
fn symlink_to_file_outside_source_root_is_skipped_not_followed() {
    // docs/SPEC.md, "Security guarantees" #1: "No file or directory is
    // ever created outside the output directory as a result of following a
    // symlink." A symlink whose target lives entirely outside the source
    // tree must still be skipped (never read), and the pointed-to file
    // must be left alone.
    let ws = Workspace::new();
    let outside = write_file(&ws.root_path, "outside.jpg", "OUTSIDE-CONTENT");
    common::write_symlink(
        &ws.source,
        "link.jpg",
        outside.to_str().expect("utf-8 path"),
    );

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        lines_of(&output.stderr),
        vec![
            format!(
                "Skipped symlink (not followed): {}",
                under(&ws.source, "link.jpg")
            ),
            format!("0 file(s) copied to '{}'.", display(&ws.output)),
        ]
    );
    common::assert_dir_was_never_created(
        &ws.output,
        "output directory when only a symlink was scanned",
    );
    assert_eq!(
        common::read_file_string(&outside),
        "OUTSIDE-CONTENT",
        "the file outside the source root that the symlink points to must be untouched"
    );
}

#[cfg(unix)]
#[test]
fn symlink_to_directory_outside_source_root_is_skipped_not_traversed() {
    // docs/SPEC.md, "Security guarantees" #1: symlinked directories must
    // never be traversed, including ones pointing entirely outside the
    // source tree, so files reachable only through such a symlink must
    // never be read or copied.
    let ws = Workspace::new();
    let outside_dir = common::mkdirs(&ws.root_path, "outside_dir");
    let secret = write_file(&outside_dir, "secret.jpg", "SECRET-CONTENT");
    common::write_symlink(
        &ws.source,
        "link_dir",
        outside_dir.to_str().expect("utf-8 path"),
    );

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        lines_of(&output.stderr),
        vec![
            format!(
                "Skipped symlink (not followed): {}",
                under(&ws.source, "link_dir")
            ),
            format!("0 file(s) copied to '{}'.", display(&ws.output)),
        ]
    );
    common::assert_dir_was_never_created(
        &ws.output,
        "output directory when only a symlinked directory was scanned",
    );
    assert_eq!(
        common::read_file_string(&secret),
        "SECRET-CONTENT",
        "a file reachable only through the symlinked directory must never be touched"
    );
}

// --- Guarantee 2: destination names are claimed exclusively ------------

#[test]
fn preexisting_regular_file_at_destination_name_is_never_overwritten() {
    // docs/SPEC.md, "Security guarantees" #2: "the operation fails if any
    // entry ... already exists at that location" and the tool retries with
    // a numbered suffix rather than overwriting it.
    let ws = Workspace::new();
    common::mkdirs(&ws.root_path, "output");
    let preexisting = write_file(&ws.output, "a.jpg", "PRESENT");
    write_file(&ws.source, "a.jpg", "AAAA");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        common::read_file_string(&preexisting),
        "PRESENT",
        "a pre-existing regular file at the destination name must never be overwritten"
    );
    assert_eq!(sha256_hex(&ws.output.join("a_1.jpg")), AAAA_SHA256);
}

#[test]
fn preexisting_directory_at_destination_name_forces_numbered_suffix() {
    // docs/SPEC.md, "Security guarantees" #2: any entry type at the
    // destination path -- including a directory -- blocks the claim.
    let ws = Workspace::new();
    common::mkdirs(&ws.root_path, "output");
    let occupying_dir = common::mkdirs(&ws.output, "a.jpg");
    let inner = write_file(&occupying_dir, "inner.txt", "INNER");
    write_file(&ws.source, "a.jpg", "AAAA");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert!(
        std::fs::metadata(&occupying_dir)
            .expect("stat a.jpg")
            .is_dir(),
        "the pre-existing directory occupying the destination name must remain a directory"
    );
    assert_eq!(
        common::read_file_string(&inner),
        "INNER",
        "contents of the occupying directory must be untouched"
    );
    assert_eq!(sha256_hex(&ws.output.join("a_1.jpg")), AAAA_SHA256);
}

// --- Guarantee 3: only regular files are opened for reading -------------

#[cfg(unix)]
#[test]
fn fifo_in_source_is_never_opened_for_reading_and_never_copied() {
    // docs/SPEC.md, "Security guarantees" #3 (now resolved -- silent
    // skipping is correct, not "rejected with an error message"): "Fifos,
    // device nodes, sockets, and other non-regular file types in the
    // source tree are never opened for reading, so a fifo in the source
    // can never block the run. They are filtered out during traversal and
    // skipped silently -- no log line is emitted for them, unlike
    // symlinks. Nothing corresponding to them appears in the output
    // directory." All three parts of that guarantee are asserted here:
    // never blocks (5-second timeout that is never hit -- opening a FIFO
    // with no writer connected blocks on open() itself in blocking mode,
    // so a prompt exit is itself evidence the implementation never
    // attempted to open it), never logged (no stderr line mentions the
    // fifo at all), and never copied.
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");
    common::write_fifo(&ws.source, "pipe.dat");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .timeout(Duration::from_secs(5))
        .output()
        .expect("run binary (or time out trying to open the fifo)");

    assert_eq!(
        output.status.code(),
        Some(0),
        "the process must exit promptly with success; a non-completing status here means something tried to open the fifo and blocked"
    );
    assert_eq!(
        lines_of(&output.stderr),
        vec![format!("1 file(s) copied to '{}'.", display(&ws.output))],
        "no log line may mention the fifo at all, unlike a symlink"
    );
    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(
        entries,
        vec!["a.jpg"],
        "the fifo must never appear in the output"
    );
}

// --- Guarantee 4: special permission bits are never preserved -----------

#[cfg(unix)]
#[test]
fn setuid_setgid_and_sticky_bits_are_all_cleared_at_destination() {
    // docs/SPEC.md, "Security guarantees" #4: "The setuid bit, setgid bit,
    // and sticky bit are never set on any file in the output directory."
    // Fixture 12 only exercises setuid (4755); this exercises all three
    // special bits at once (7755) to guarantee none of them survive, not
    // just setuid.
    let ws = Workspace::new();
    common::write_file_with_mode(&ws.source, "prog.exe", "AAAA", "7755");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    let path = ws.output.join("prog.exe");
    assert_eq!(sha256_hex(&path), AAAA_SHA256);
    common::assert_unix_mode(
        &path,
        "0755",
        "prog.exe (setuid+setgid+sticky must all be stripped)",
    );
}

// --- Traversal case: control characters in a filename --------------------

#[cfg(unix)]
#[test]
fn control_character_del_0x7f_in_filename_is_escaped_as_x7f_in_report() {
    // docs/SPEC.md, "Duplicate detection" > "Report format": "control
    // characters (0x00-0x1F and 0x7F) escaped as \xNN (e.g., ... DEL
    // becomes \x7f)." No fixture exercises 0x7F (DEL) specifically (fixture
    // 11 only has a tab); this is sourced directly from the spec text.
    // Building a filename containing a raw DEL byte needs a POSIX
    // filesystem API, so this is Unix-only (see final report).
    let ws = Workspace::new();
    write_file(&ws.source, "orig.jpg", "SAMECONTENT");
    let dup_name = "dup\u{7f}name.jpg";
    write_file(&ws.source, dup_name, "SAMECONTENT");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    // "dup\x7fname.jpg" < "orig.jpg" lexicographically ('d' < 'o'), so per
    // the sorted-traversal-order rule the control-char file is processed
    // (and kept) first; orig.jpg is the duplicate.
    let report_lines = common::report_body_lines(&ws.output);
    assert_eq!(
        report_lines,
        vec![format!(
            "{}  (duplicate of {}/dup\\x7fname.jpg)",
            under(&ws.source, "orig.jpg"),
            display(&ws.output)
        )]
    );

    let on_disk = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert!(
        on_disk.contains(&dup_name.to_string()),
        "the raw DEL byte must be preserved verbatim in the actual filesystem entry name, got {on_disk:?}"
    );
}

// --- Windows counterparts of the symlink guarantees ----------------------
//
// std::os::windows::fs::symlink_file/symlink_dir require
// SeCreateSymbolicLinkPrivilege -- ordinarily granted only to an elevated
// process, or to any process once Developer Mode is enabled (Windows 10+).
// Per the lead's instruction: a runner that lacks this privilege must see
// these tests FAIL with a message saying the guarantee is unverified here
// -- never skip, never `#[ignore]`, never silently pass. A red CI job
// caused by an unverifiable guarantee is the intended outcome.

#[cfg(windows)]
fn require_windows_file_symlink(base: &Path, relative: &str, target: &Path) -> std::path::PathBuf {
    common::try_write_windows_file_symlink(base, relative, target).unwrap_or_else(|e| {
        panic!(
            "cannot verify the symlink-safety guarantee on this platform: creating a Windows file \
             symlink failed ({e}). This is almost always SeCreateSymbolicLinkPrivilege being \
             unavailable (process not elevated, or Developer Mode is off) rather than a bug in the \
             port -- the guarantee is UNVERIFIED here, not passing. Grant the privilege (run \
             elevated, or enable Developer Mode) to actually exercise this test."
        )
    })
}

#[cfg(windows)]
fn require_windows_dir_symlink(base: &Path, relative: &str, target: &Path) -> std::path::PathBuf {
    common::try_write_windows_dir_symlink(base, relative, target).unwrap_or_else(|e| {
        panic!(
            "cannot verify the symlink-safety guarantee on this platform: creating a Windows \
             directory symlink failed ({e}). This is almost always SeCreateSymbolicLinkPrivilege \
             being unavailable (process not elevated, or Developer Mode is off) rather than a bug \
             in the port -- the guarantee is UNVERIFIED here, not passing. Grant the privilege (run \
             elevated, or enable Developer Mode) to actually exercise this test."
        )
    })
}

#[cfg(windows)]
#[test]
fn windows_symlink_to_file_outside_source_root_is_skipped_not_followed() {
    // Windows counterpart of symlink_to_file_outside_source_root_is_skipped_not_followed:
    // a symlink in the source tree must be skipped, never followed, even
    // when it points entirely outside the source root.
    let ws = Workspace::new();
    let outside = write_file(&ws.root_path, "outside.jpg", "OUTSIDE-CONTENT");
    require_windows_file_symlink(&ws.source, "link.jpg", &outside);

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        lines_of(&output.stderr),
        vec![
            format!(
                "Skipped symlink (not followed): {}",
                under(&ws.source, "link.jpg")
            ),
            format!("0 file(s) copied to '{}'.", display(&ws.output)),
        ]
    );
    common::assert_dir_was_never_created(
        &ws.output,
        "output directory when only a symlink was scanned",
    );
    assert_eq!(
        common::read_file_string(&outside),
        "OUTSIDE-CONTENT",
        "the file outside the source root that the symlink points to must be untouched"
    );
}

#[cfg(windows)]
#[test]
fn windows_symlink_to_directory_outside_source_root_is_skipped_not_traversed() {
    // Windows counterpart of symlink_to_directory_outside_source_root_is_skipped_not_traversed.
    let ws = Workspace::new();
    let outside_dir = common::mkdirs(&ws.root_path, "outside_dir");
    let secret = write_file(&outside_dir, "secret.jpg", "SECRET-CONTENT");
    require_windows_dir_symlink(&ws.source, "link_dir", &outside_dir);

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        lines_of(&output.stderr),
        vec![
            format!(
                "Skipped symlink (not followed): {}",
                under(&ws.source, "link_dir")
            ),
            format!("0 file(s) copied to '{}'.", display(&ws.output)),
        ]
    );
    common::assert_dir_was_never_created(
        &ws.output,
        "output directory when only a symlinked directory was scanned",
    );
    assert_eq!(
        common::read_file_string(&secret),
        "SECRET-CONTENT",
        "a file reachable only through the symlinked directory must never be touched"
    );
}

#[cfg(windows)]
#[test]
fn windows_dangling_symlink_at_destination_name_is_not_followed_and_gets_numbered_suffix() {
    // Windows counterpart of
    // dangling_symlink_at_destination_name_is_not_followed_and_gets_numbered_suffix:
    // a symlink planted at a destination name must never be written
    // through, even a dangling one.
    let ws = Workspace::new();
    common::mkdirs(&ws.root_path, "output");
    let dangling_target = ws.root_path.join("escape-target-dangling");
    require_windows_file_symlink(&ws.output, "a.jpg", &dangling_target);
    write_file(&ws.source, "a.jpg", "AAAA");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));

    let claimed = ws.output.join("a.jpg");
    let claimed_meta =
        std::fs::symlink_metadata(&claimed).expect("stat pre-existing symlink at a.jpg");
    assert!(
        claimed_meta.file_type().is_symlink(),
        "the pre-existing dangling symlink at a.jpg must not have been replaced"
    );
    // `Workspace` canonicalizes its root, which on Windows yields a verbatim
    // (`\\?\`) path, while `read_link` returns the target as stored. Compare
    // with that prefix stripped from both sides rather than letting a purely
    // cosmetic difference mask the assertion that follows it.
    let strip_verbatim =
        |p: &std::path::Path| p.to_string_lossy().trim_start_matches(r"\\?\").to_string();
    assert_eq!(
        strip_verbatim(&std::fs::read_link(&claimed).expect("read symlink target")),
        strip_verbatim(&dangling_target),
        "the symlink's target must be unchanged"
    );

    let suffixed = ws.output.join("a_1.jpg");
    assert_eq!(
        sha256_hex(&suffixed),
        AAAA_SHA256,
        "the real file must be placed under a numbered suffix instead of through the symlink"
    );

    assert!(
        !dangling_target.exists(),
        "the write must never have followed the symlink to create anything at its (dangling) target"
    );
}

#[cfg(windows)]
#[test]
fn windows_symlink_at_destination_name_pointing_to_a_real_file_is_not_overwritten() {
    // Windows counterpart of
    // symlink_at_destination_name_pointing_to_a_real_file_is_not_overwritten.
    let ws = Workspace::new();
    common::mkdirs(&ws.root_path, "output");
    let sentinel = write_file(&ws.root_path, "sentinel.txt", "SENTINEL-CONTENT");
    require_windows_file_symlink(&ws.output, "a.jpg", &sentinel);
    write_file(&ws.source, "a.jpg", "AAAA");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        common::read_file_string(&sentinel),
        "SENTINEL-CONTENT",
        "the file the destination symlink points to must never be written through"
    );
    assert_eq!(sha256_hex(&ws.output.join("a_1.jpg")), AAAA_SHA256);
}
