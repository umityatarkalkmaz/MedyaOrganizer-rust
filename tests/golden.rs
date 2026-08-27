//! Fixture-driven regression tests: for every scenario in
//! `tests/fixtures/*.json`, build the recorded input tree, run the compiled
//! `media-organizer` binary with the recorded arguments, and assert the
//! recorded exit code / stdout / stderr / output tree / source tree /
//! duplicate report.
//!
//! Two fixtures are deliberately *not* asserted verbatim here:
//!
//! - Fixture 06 (`exact_duplicate_different_names`): the file that "wins"
//!   the plain name vs. the one reported as a duplicate is a genuine
//!   disagreement between `docs/SPEC.md`'s sorted-traversal-order rule
//!   (which says `first.jpg` sorts before `second.png` and should win) and
//!   the fixture's recorded observation (`second.png` won, under the old,
//!   OS-dependent order). See the `exact_content_duplicate_...` test below
//!   for the loose assertion this produces, and the final report for the
//!   conflict itself.
//! - Fixtures 15 and 16 each record one field that documents an *old*
//!   Python behaviour the spec explicitly calls a deviation (source file
//!   left behind on a moved duplicate; exit code 0 on `--output` ==
//!   `--source`). Those specific fields are asserted in `tests/behavior.rs`
//!   from the spec instead; every other field of those fixtures is asserted
//!   here since it is unaffected by the deviation.

mod common;

#[cfg(unix)]
use common::write_file_with_mode;
use common::{
    Workspace, assert_dir_was_never_created, base_cmd, display, lines_of, report_body_lines, under,
    write_file,
};
#[cfg(unix)]
use media_organizer::display::escape_control_chars;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::path::Path;

/// Hex-encoded SHA-256 of a file's contents, for comparing against a
/// fixture's recorded `output_files[].sha256`.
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

#[cfg(unix)]
fn assert_mode(path: &Path, expected_octal: &str, context: &str) {
    common::assert_unix_mode(path, expected_octal, context);
}

#[test]
fn flat_mode_places_mixed_extensions_directly_in_output() {
    // Fixture 01: flat_mode_mixed_extensions.
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");
    write_file(&ws.source, "b.mp4", "BBBB");
    write_file(&ws.source, "c.pdf", "CCCC");
    write_file(&ws.source, "d.mp3", "DDDD");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0), "expected success exit code");
    assert!(
        lines_of(&output.stdout).is_empty(),
        "expected no stdout output"
    );
    assert_eq!(
        lines_of(&output.stderr),
        vec![format!("4 file(s) copied to '{}'.", display(&ws.output))]
    );

    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(entries, vec!["a.jpg", "b.mp4", "c.pdf", "d.mp3"]);

    let expected = [
        (
            "a.jpg",
            "63c1dd951ffedf6f7fd968ad4efa39b8ed584f162f46e715114ee184f8de9201",
        ),
        (
            "b.mp4",
            "4a8d8134f29b0b7b60c126f5532bc9f5d9bb73037373cf6fb872d81f1dcefdfd",
        ),
        (
            "c.pdf",
            "90b4853e06e722c63b4270463cf558684d7a1e77605d3ad36489d6146e42ab87",
        ),
        (
            "d.mp3",
            "3989c4e0b53b03fa44fba6af89eeaa5f4347e8496e934ce81364e132cfca25ed",
        ),
    ];
    for (name, hash) in expected {
        let path = ws.output.join(name);
        assert_eq!(sha256_hex(&path), hash, "content hash mismatch for {name}");
        #[cfg(unix)]
        assert_mode(&path, "0644", name);
    }

    let source_entries = common::list_non_dir_entries(&ws.source).expect("source directory exists");
    assert_eq!(
        source_entries,
        vec!["a.jpg", "b.mp4", "c.pdf", "d.mp3"],
        "copy mode must leave source files in place"
    );
}

#[test]
fn folder_mode_places_files_under_category_subdirectories() {
    // Fixture 02: folder_mode_categories.
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");
    write_file(&ws.source, "b.mp4", "BBBB");
    write_file(&ws.source, "c.pdf", "CCCC");
    write_file(&ws.source, "d.mp3", "DDDD");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("folder")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        lines_of(&output.stderr),
        vec![format!("4 file(s) copied to '{}'.", display(&ws.output))]
    );

    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(
        entries,
        vec![
            "audio/d.mp3",
            "document/c.pdf",
            "photo/a.jpg",
            "video/b.mp4"
        ]
    );

    let expected = [
        (
            "photo/a.jpg",
            "63c1dd951ffedf6f7fd968ad4efa39b8ed584f162f46e715114ee184f8de9201",
        ),
        (
            "video/b.mp4",
            "4a8d8134f29b0b7b60c126f5532bc9f5d9bb73037373cf6fb872d81f1dcefdfd",
        ),
        (
            "document/c.pdf",
            "90b4853e06e722c63b4270463cf558684d7a1e77605d3ad36489d6146e42ab87",
        ),
        (
            "audio/d.mp3",
            "3989c4e0b53b03fa44fba6af89eeaa5f4347e8496e934ce81364e132cfca25ed",
        ),
    ];
    for (rel, hash) in expected {
        let path = ws.output.join(rel);
        assert_eq!(sha256_hex(&path), hash, "content hash mismatch for {rel}");
    }
}

#[test]
fn unmatched_extension_lands_in_other_category_in_folder_mode() {
    // Fixture 03: unmatched_extension_lands_in_other.
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");
    write_file(&ws.source, "weird.xyz", "ZZZZ");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("folder")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        lines_of(&output.stderr),
        vec![format!("2 file(s) copied to '{}'.", display(&ws.output))]
    );

    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(entries, vec!["other/weird.xyz", "photo/a.jpg"]);
    assert_eq!(
        sha256_hex(&ws.output.join("other/weird.xyz")),
        "967411641f205748bbbd223a23d4e06b6e609648102da0d886a709108a499889"
    );
}

#[test]
fn skip_unmatched_flag_drops_unrecognized_extension_file_entirely() {
    // Fixture 04: skip_unmatched_flag_drops_file.
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");
    write_file(&ws.source, "weird.xyz", "ZZZZ");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .arg("--skip-unmatched")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        lines_of(&output.stderr),
        vec![format!("1 file(s) copied to '{}'.", display(&ws.output))]
    );

    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(
        entries,
        vec!["a.jpg"],
        "the unmatched file must not appear anywhere in the output"
    );

    let source_entries = common::list_non_dir_entries(&ws.source).expect("source exists");
    assert_eq!(
        source_entries,
        vec!["a.jpg", "weird.xyz"],
        "skipped file stays untouched in source"
    );
}

#[test]
fn name_collision_in_flat_mode_gets_numbered_suffix_in_sorted_order() {
    // Fixture 05: name_collision_different_content. docs/SPEC.md's "Traversal
    // order" clause makes this deterministic: a directory's own entries are
    // processed before descending into subdirectories, and subdirectories
    // are visited in sorted order, so "dir1" is fully processed before
    // "dir2" -- dir1/same.jpg must claim the plain name and dir2/same.jpg
    // must become same_1.jpg. This matches what fixture 05 happened to
    // observe (dir1-first), so there is no spec/fixture conflict here.
    let ws = Workspace::new();
    write_file(&ws.source, "dir1/same.jpg", "AAAA");
    write_file(&ws.source, "dir2/same.jpg", "BBBB");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        lines_of(&output.stderr),
        vec![format!("2 file(s) copied to '{}'.", display(&ws.output))]
    );

    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(entries, vec!["same.jpg", "same_1.jpg"]);
    assert_eq!(
        sha256_hex(&ws.output.join("same.jpg")),
        "63c1dd951ffedf6f7fd968ad4efa39b8ed584f162f46e715114ee184f8de9201",
        "dir1/same.jpg (content AAAA) must claim the plain name"
    );
    assert_eq!(
        sha256_hex(&ws.output.join("same_1.jpg")),
        "4a8d8134f29b0b7b60c126f5532bc9f5d9bb73037373cf6fb872d81f1dcefdfd",
        "dir2/same.jpg (content BBBB) must become the _1 suffix"
    );
}

#[test]
fn exact_content_duplicate_is_reported_and_not_copied() {
    // Fixture 06: exact_duplicate_different_names.
    //
    // docs/SPEC.md's sorted-traversal-order rule post-dates fixture 06's
    // recording and settles which file wins: "first.jpg" sorts before
    // "second.png" lexicographically, so first.jpg is processed first and
    // keeps the plain name; second.png is the one reported as a duplicate.
    // This is the exact opposite of what fixture 06 happened to observe
    // under the Python original's OS-dependent (non-sorted) order -- the
    // spec wins, per the lead's resolution, so this asserts the pairing
    // exactly rather than accepting either winner.
    let ws = Workspace::new();
    write_file(&ws.source, "first.jpg", "SAMECONTENT");
    write_file(&ws.source, "second.png", "SAMECONTENT");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        lines_of(&output.stderr),
        vec![
            format!("Duplicate skipped: {}", under(&ws.source, "second.png")),
            format!("1 file(s) copied to '{}'.", display(&ws.output)),
            format!(
                "1 duplicate(s) skipped - see {}/duplicates_report.txt",
                display(&ws.output)
            ),
        ]
    );

    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(entries, vec!["duplicates_report.txt", "first.jpg"]);
    assert_eq!(
        sha256_hex(&ws.output.join("first.jpg")),
        "340a0299eff49883906fe8773274d1d2130dfc5e6c1097e1be26e1cb72bd066b"
    );

    let report_lines = report_body_lines(&ws.output);
    assert_eq!(
        report_lines,
        vec![format!(
            "{}  (duplicate of {})",
            under(&ws.source, "second.png"),
            under(&ws.output, "first.jpg")
        )]
    );

    #[cfg(unix)]
    assert_mode(
        &ws.output.join("duplicates_report.txt"),
        "0600",
        "duplicates_report.txt",
    );

    let source_entries = common::list_non_dir_entries(&ws.source).expect("source exists");
    assert_eq!(
        source_entries,
        vec!["first.jpg", "second.png"],
        "copy mode leaves both source files in place regardless of which one won"
    );
}

#[test]
fn same_size_different_content_is_not_treated_as_duplicate() {
    // Fixture 07: same_size_different_content_not_duplicate.
    let ws = Workspace::new();
    write_file(&ws.source, "x.jpg", "AAAA");
    write_file(&ws.source, "y.jpg", "BBBB");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        lines_of(&output.stderr),
        vec![format!("2 file(s) copied to '{}'.", display(&ws.output))]
    );

    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(
        entries,
        vec!["x.jpg", "y.jpg"],
        "no duplicates_report.txt must be created"
    );
}

#[test]
fn uppercase_extension_classified_into_same_category_case_preserved_on_disk() {
    // Fixture 08: uppercase_extension_classified_same.
    let ws = Workspace::new();
    write_file(&ws.source, "photo.JPG", "AAAA");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("folder")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(
        entries,
        vec!["photo/photo.JPG"],
        "uppercase extension classifies as photo, filename case preserved"
    );
}

#[test]
fn file_with_no_extension_lands_in_other_category() {
    // Fixture 09: file_with_no_extension.
    let ws = Workspace::new();
    write_file(&ws.source, "README", "AAAA");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("folder")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(entries, vec!["other/README"]);
}

#[cfg(unix)]
#[test]
fn symlink_to_file_and_symlink_to_dir_are_both_skipped_with_a_warning_each() {
    // Fixture 10: symlink_to_file_and_symlink_to_dir_skipped. Symlink
    // creation needs privileges CI runners may not grant on Windows (see
    // common::write_symlink), so this is Unix-only; nothing exercises this
    // on Windows in this suite (see final report).
    //
    // docs/SPEC.md's sorted-traversal-order rule makes the order of the two
    // warning lines deterministic too: "link_to_dir" < "link_to_file.jpg"
    // lexicographically, matching what fixture 10 happened to observe.
    let ws = Workspace::new();
    write_file(&ws.source, "realfile.jpg", "AAAA");
    write_file(&ws.source, "realdir/inner.jpg", "BBBB");
    common::write_symlink(&ws.source, "link_to_file.jpg", "realfile.jpg");
    common::write_symlink(&ws.source, "link_to_dir", "realdir");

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
                under(&ws.source, "link_to_dir")
            ),
            format!(
                "Skipped symlink (not followed): {}",
                under(&ws.source, "link_to_file.jpg")
            ),
            format!("2 file(s) copied to '{}'.", display(&ws.output)),
        ]
    );

    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(entries, vec!["inner.jpg", "realfile.jpg"]);

    let source_entries = common::list_non_dir_entries(&ws.source).expect("source exists");
    assert_eq!(
        source_entries,
        vec![
            "link_to_dir",
            "link_to_file.jpg",
            "realdir/inner.jpg",
            "realfile.jpg"
        ],
        "symlinks and real files are all untouched in the source afterwards"
    );
}

#[cfg(unix)]
#[test]
fn control_characters_in_filename_are_escaped_in_the_duplicate_report() {
    // Fixture 11: control_characters_in_filename. The fixture was
    // originally internally inconsistent (input.files[].path recorded only
    // a tab, but observed.report_lines[0] escaped both a tab and a 0x01);
    // it has since been corrected so the filename carries both raw control
    // bytes (a tab and 0x01), matching what was actually observed when
    // replayed against the Python original. This test builds the name from
    // the corrected fixture.
    //
    // Filenames containing raw ASCII control bytes cannot be created
    // through the ordinary Windows filesystem API (Win32 forbids
    // codepoints 0-31 in filenames), so this is Unix-only; nothing in this
    // suite exercises control-character escaping on Windows (see final
    // report).
    let ws = Workspace::new();
    write_file(&ws.source, "orig.jpg", "SAMECONTENT");
    let dup_name = "dup\tname\x01.jpg";
    write_file(&ws.source, dup_name, "SAMECONTENT");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    // "dup\tname\x01.jpg" < "orig.jpg" lexicographically ('d' < 'o'), so per
    // the sorted-traversal-order rule the control-char file is processed
    // first and kept; orig.jpg is the duplicate. This matches what fixture
    // 11 happened to observe.
    assert_eq!(
        lines_of(&output.stderr),
        vec![
            format!("Duplicate skipped: {}", under(&ws.source, "orig.jpg")),
            format!("1 file(s) copied to '{}'.", display(&ws.output)),
            format!(
                "1 duplicate(s) skipped - see {}/duplicates_report.txt",
                display(&ws.output)
            ),
        ]
    );

    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    // Byte order: the tab at index 3 sorts before the 'l' of "duplicates",
    // so the escaped-name file precedes the report in the sorted listing.
    assert_eq!(entries, vec![dup_name, "duplicates_report.txt"]);
    assert_eq!(
        sha256_hex(&ws.output.join(dup_name)),
        "340a0299eff49883906fe8773274d1d2130dfc5e6c1097e1be26e1cb72bd066b"
    );

    let escaped_dup_name = escape_control_chars(dup_name);
    let report_lines = report_body_lines(&ws.output);
    assert_eq!(
        report_lines,
        vec![format!(
            "{}  (duplicate of {}/{})",
            under(&ws.source, "orig.jpg"),
            display(&ws.output),
            escaped_dup_name
        )]
    );

    assert_mode(
        &ws.output.join("duplicates_report.txt"),
        "0600",
        "duplicates_report.txt",
    );
}

#[cfg(unix)]
#[test]
fn setuid_bit_is_stripped_leaving_only_the_low_nine_bits() {
    // Fixture 12: setuid_bit_stripped_on_copy. Permission bits in this
    // sense do not exist on Windows, so this is Unix-only; nothing in this
    // suite exercises permission-bit stripping on Windows (see final
    // report).
    let ws = Workspace::new();
    write_file_with_mode(&ws.source, "prog.exe", "AAAA", "4755");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    let path = ws.output.join("prog.exe");
    assert_eq!(
        sha256_hex(&path),
        "63c1dd951ffedf6f7fd968ad4efa39b8ed584f162f46e715114ee184f8de9201"
    );
    assert_mode(&path, "0755", "prog.exe (setuid must be stripped)");
}

#[cfg(unix)]
#[test]
fn fifo_in_source_is_skipped_without_being_copied_or_logged() {
    // Fixture 13: fifo_in_source_silently_skipped. FIFOs are created via
    // `mkfifo`, a Unix-only concept; nothing in this suite exercises this
    // exact scenario on Windows (see final report). The invariant that a
    // FIFO is never opened for reading is instead covered cross-context by
    // tests/security.rs's timeout-based check.
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");
    common::write_fifo(&ws.source, "pipe.dat");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        lines_of(&output.stderr),
        vec![format!("1 file(s) copied to '{}'.", display(&ws.output))],
        "a FIFO must produce no warning line at all, unlike a symlink"
    );

    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(
        entries,
        vec!["a.jpg"],
        "the FIFO itself must never appear in the output"
    );
}

#[test]
fn move_flag_confirmed_removes_source_files_after_placing_them() {
    // Fixture 14: move_flag_removes_source_files.
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");
    write_file(&ws.source, "b.mp4", "BBBB");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .arg("--move")
        .write_stdin("y\n")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "This will MOVE (not copy) files - this cannot be undone. Continue? [y/N]: "
    );
    assert_eq!(
        lines_of(&output.stderr),
        vec![format!("2 file(s) moved to '{}'.", display(&ws.output))]
    );

    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(entries, vec!["a.jpg", "b.mp4"]);

    let source_entries = common::list_non_dir_entries(&ws.source);
    assert!(
        source_entries.is_none() || source_entries == Some(Vec::new()),
        "move mode must remove every source file, got {source_entries:?}"
    );
}

#[test]
fn move_with_duplicate_still_reports_and_places_the_non_duplicate() {
    // Fixture 15: move_with_duplicate_leaves_source_file_behind.
    //
    // This test intentionally does NOT assert `source_files_after`: the
    // fixture recorded the duplicate (orig.jpg) surviving untouched in the
    // source tree, which docs/SPEC.md's "Deviations from the Python
    // original" #2 explicitly calls a Python bug that the Rust port fixes
    // (the duplicate's source file must be deleted under --move). That
    // deviation is asserted from the spec alone in tests/behavior.rs.
    // Everything else below (which file wins, stderr text, the report
    // content, the output tree) is unaffected by that deviation and is
    // asserted here.
    //
    // "dupe.jpg" < "orig.jpg" lexicographically ('d' < 'o'), so per the
    // sorted-traversal-order rule dupe.jpg is processed (and moved) first;
    // orig.jpg is then found to be a content duplicate. This matches what
    // fixture 15 happened to observe.
    let ws = Workspace::new();
    write_file(&ws.source, "orig.jpg", "SAMECONTENT");
    write_file(&ws.source, "dupe.jpg", "SAMECONTENT");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .arg("--move")
        .write_stdin("y\n")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        lines_of(&output.stderr),
        vec![
            format!("Duplicate skipped: {}", under(&ws.source, "orig.jpg")),
            format!("1 file(s) moved to '{}'.", display(&ws.output)),
            format!(
                "1 duplicate(s) skipped - see {}/duplicates_report.txt",
                display(&ws.output)
            ),
        ]
    );

    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    // Byte order: "dupe" sorts before "dupl", so the report comes second.
    assert_eq!(entries, vec!["dupe.jpg", "duplicates_report.txt"]);
    assert_eq!(
        sha256_hex(&ws.output.join("dupe.jpg")),
        "340a0299eff49883906fe8773274d1d2130dfc5e6c1097e1be26e1cb72bd066b"
    );

    let report_lines = report_body_lines(&ws.output);
    assert_eq!(
        report_lines,
        vec![format!(
            "{}  (duplicate of {})",
            under(&ws.source, "orig.jpg"),
            under(&ws.output, "dupe.jpg")
        )]
    );

    #[cfg(unix)]
    assert_mode(
        &ws.output.join("duplicates_report.txt"),
        "0600",
        "duplicates_report.txt",
    );
}

#[test]
fn output_equals_source_is_rejected_and_leaves_everything_untouched() {
    // Fixture 16: output_equals_source_refused.
    //
    // This test does NOT assert the exit code: the fixture recorded exit
    // code 0 for this case, which docs/SPEC.md's "Deviations from the
    // Python original" #1 explicitly calls out as a Python bug the Rust
    // port must fix (non-zero exit expected instead). That deviation is
    // asserted from the spec alone in tests/behavior.rs. The error message,
    // and the fact that nothing is written or removed, are unaffected by
    // that deviation and are asserted here.
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");

    let output = common::cmd()
        .arg("--source")
        .arg(&ws.source)
        .arg("--output")
        .arg(&ws.source)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(
        lines_of(&output.stderr),
        vec![format!(
            "--output must differ from --source (every file would be treated as existing output). Try --output {}/OrganizedMedia",
            display(&ws.source)
        )]
    );

    assert_dir_was_never_created(
        &ws.source.join("OrganizedMedia"),
        "output directory nested under source",
    );
    let source_entries = common::list_non_dir_entries(&ws.source).expect("source exists");
    assert_eq!(
        source_entries,
        vec!["a.jpg"],
        "the source file must be untouched"
    );
}

#[test]
fn empty_source_directory_produces_zero_summary_and_never_creates_output_dir() {
    // Fixture 17: empty_source_directory. Uses assert_dir_was_never_created
    // rather than an empty-list check, so a typo'd/wrong output path could
    // not accidentally make this pass (defect #3 fix in tests/common).
    let ws = Workspace::new();

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        lines_of(&output.stderr),
        vec![format!("0 file(s) copied to '{}'.", display(&ws.output))]
    );
    assert_dir_was_never_created(&ws.output, "output directory over an empty source");
}

#[test]
fn rerun_over_source_containing_output_prunes_the_output_subtree_from_the_scan() {
    // Fixture 18: rerun_over_tree_containing_output_prunes_it. Two-run
    // shape per tests/fixtures/README.md: same command, run twice in a row
    // over a source tree whose --output is nested inside --source.
    let ws = Workspace::new_with_nested_output("OrganizedMedia");
    write_file(&ws.source, "a.jpg", "AAAA");
    write_file(&ws.source, "b.mp4", "BBBB");

    let run = |ws: &Workspace| {
        base_cmd(ws)
            .arg("--mode")
            .arg("flat")
            .output()
            .expect("run binary")
    };

    let first = run(&ws);
    assert_eq!(first.status.code(), Some(0));
    assert_eq!(
        lines_of(&first.stderr),
        vec![format!("2 file(s) copied to '{}'.", display(&ws.output))]
    );
    let first_entries =
        common::list_non_dir_entries(&ws.output).expect("output exists after first run");
    assert_eq!(first_entries, vec!["a.jpg", "b.mp4"]);

    let second = run(&ws);
    assert_eq!(second.status.code(), Some(0));
    assert_eq!(
        lines_of(&second.stderr),
        vec![format!("2 file(s) copied to '{}'.", display(&ws.output))],
        "the second run must only re-process the two top-level source files, not the copies inside OrganizedMedia"
    );

    let second_entries =
        common::list_non_dir_entries(&ws.output).expect("output exists after second run");
    assert_eq!(second_entries, vec!["a.jpg", "a_1.jpg", "b.mp4", "b_1.mp4"]);
    assert_eq!(
        sha256_hex(&ws.output.join("a_1.jpg")),
        "63c1dd951ffedf6f7fd968ad4efa39b8ed584f162f46e715114ee184f8de9201"
    );
    assert_eq!(
        sha256_hex(&ws.output.join("b_1.mp4")),
        "4a8d8134f29b0b7b60c126f5532bc9f5d9bb73037373cf6fb872d81f1dcefdfd"
    );

    let source_entries = common::list_non_dir_entries(&ws.source).expect("source exists");
    assert_eq!(
        source_entries,
        vec![
            "OrganizedMedia/a.jpg",
            "OrganizedMedia/a_1.jpg",
            "OrganizedMedia/b.mp4",
            "OrganizedMedia/b_1.mp4",
            "a.jpg",
            "b.mp4",
        ]
    );
}
