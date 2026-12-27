//! Round C-0: pins today's "reopen the report file on every call" behaviour
//! of `DuplicateReport::record_duplicate` (see `src/report.rs`), *before*
//! `record_duplicate` is changed to open the file lazily and keep the
//! handle around (round C-1). None of the three behaviours below was
//! previously covered by any test, so the optimization could otherwise
//! silently change them.
//!
//! Behaviours 1 and 3 are gated `#[cfg(unix)]`: both provoke a failed open
//! via `open()` on an existing directory (POSIX `EISDIR`), which is not a
//! portably-provokable condition. Behaviour 2 is exercised directly against
//! the public `DuplicateReport` API and needs no gate (file deletion
//! behaves the same on every target `std` supports). Behaviour 3 goes
//! through the compiled binary, since it lives in `organize.rs`'s
//! `RunContext::record_duplicate`, which is private.

mod common;

#[cfg(unix)]
use common::{Workspace, base_cmd, display, lines_of, under, write_file};
use media_organizer::display::display_path;
use media_organizer::report::DuplicateReport;
use std::fs;
use std::path::Path;

fn expected_entry_line(duplicate_source: &Path, original_dest: &Path) -> String {
    format!(
        "{}  (duplicate of {})",
        display_path(duplicate_source),
        display_path(original_dest)
    )
}

/// Behaviour 1, "self-healing first open": today, `record_duplicate` opens
/// a fresh `OpenOptions` handle on every call. That means a `DuplicateReport`
/// never caches or gets poisoned by a failed open -- if the first attempt
/// fails, a later call on the *same* `DuplicateReport` can still succeed
/// once the blocker is gone.
///
/// Provoked the same way as behaviour 3 below: `duplicates_report.txt`
/// pre-exists as a *directory*, so `open()` fails with `EISDIR`. (A
/// missing parent directory is not usable here: `output_dir` itself is
/// pre-created on purpose, since round C-1's `record_duplicate` also
/// creates it as part of the lazy-open branch, which would silently "fix"
/// a missing-directory trigger instead of failing on it.) Gated
/// `#[cfg(unix)]` for the same reason as behaviour 3: it relies on POSIX
/// `open()`-on-a-directory semantics.
#[cfg(unix)]
#[test]
fn record_duplicate_recovers_after_first_open_fails() {
    let root = tempfile::tempdir().expect("create temp dir");
    let output_dir = root.path().join("output");
    fs::create_dir_all(&output_dir).expect("create output directory");
    let mut report = DuplicateReport::new(&output_dir);
    fs::create_dir_all(report.path()).expect("block the report path with a directory");

    let dup1 = output_dir.join("dup1.jpg");
    let orig1 = output_dir.join("orig1.jpg");
    let first_result = report.record_duplicate(&dup1, &orig1);
    assert!(
        first_result.is_err(),
        "opening the report while its path is blocked by a directory must fail"
    );
    assert!(
        report.path().is_dir(),
        "the blocking directory must still be there; nothing overwrote it"
    );

    // The blocker clears.
    fs::remove_dir(report.path()).expect("remove the blocking directory");

    let dup2 = output_dir.join("dup2.jpg");
    let orig2 = output_dir.join("orig2.jpg");
    report
        .record_duplicate(&dup2, &orig2)
        .expect("a later call must succeed once the output directory exists");

    let body = fs::read_to_string(report.path()).expect("read recovered report");
    let mut lines = body.lines();
    assert!(
        lines.next().unwrap_or_default().starts_with("# run "),
        "the header must be written on the first *successful* open"
    );
    assert_eq!(
        lines.next(),
        Some(expected_entry_line(&dup2, &orig2).as_str()),
        "only the entry from the recovered call is present"
    );
    assert_eq!(lines.next(), None, "no entry from the failed first attempt");
}

/// Behaviour 2, "recreate after unlink": if the report file is deleted
/// mid-run (by anything external to this process), the next
/// `record_duplicate` call recreates it -- and, because `header_written` is
/// a field on `DuplicateReport` and is already `true` from the earlier
/// successful write, the recreated file does NOT get a second `# run`
/// header line.
#[test]
fn record_duplicate_recreates_file_after_external_removal_without_rewriting_header() {
    let root = tempfile::tempdir().expect("create temp dir");
    let output_dir = root.path().join("output");
    fs::create_dir_all(&output_dir).expect("create output directory");
    let mut report = DuplicateReport::new(&output_dir);

    let dup1 = output_dir.join("dup1.jpg");
    let orig1 = output_dir.join("orig1.jpg");
    report
        .record_duplicate(&dup1, &orig1)
        .expect("first record must succeed");

    let body_before = fs::read_to_string(report.path()).expect("read report after first write");
    let mut lines_before = body_before.lines();
    assert!(
        lines_before
            .next()
            .unwrap_or_default()
            .starts_with("# run ")
    );
    assert_eq!(
        lines_before.next(),
        Some(expected_entry_line(&dup1, &orig1).as_str())
    );
    assert_eq!(lines_before.next(), None);

    fs::remove_file(report.path()).expect("remove report file to simulate mid-run deletion");
    assert!(!report.path().exists());

    let dup2 = output_dir.join("dup2.jpg");
    let orig2 = output_dir.join("orig2.jpg");
    report
        .record_duplicate(&dup2, &orig2)
        .expect("record after external deletion must succeed by recreating the file");

    let body_after = fs::read_to_string(report.path()).expect("read recreated report");
    let mut lines_after = body_after.lines();
    assert_eq!(
        lines_after.next(),
        Some(expected_entry_line(&dup2, &orig2).as_str()),
        "recreated file starts directly with the new entry, no header line"
    );
    assert_eq!(
        lines_after.next(),
        None,
        "no header re-emitted (header_written was already true) and no leftover entry from before the deletion"
    );
}

/// Behaviour 3, "per-record error surfacing": a write failure is reported
/// immediately at `organize.rs:75`, for the specific record that hit it --
/// not collected and deferred to the end-of-run summary. Provoked by
/// pre-creating `duplicates_report.txt` as a *directory* inside the output
/// directory, so opening it for append fails with `EISDIR`. This relies on
/// POSIX `open()` semantics and is gated `#[cfg(unix)]` accordingly; a
/// permission- or path-based equivalent is not reliably portable to
/// Windows.
#[cfg(unix)]
#[test]
fn duplicate_report_write_failure_is_reported_immediately_for_the_record_that_hit_it() {
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "SAMECONTENT");
    write_file(&ws.source, "b.jpg", "SAMECONTENT");

    // Block the report path with a directory before the run ever starts --
    // pure pre-run setup, no mid-run intervention needed.
    fs::create_dir_all(ws.output.join("duplicates_report.txt"))
        .expect("pre-create blocking directory at the report path");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .output()
        .expect("run binary");

    assert_eq!(
        output.status.code(),
        Some(0),
        "a report write failure must not be fatal to the run"
    );

    let stderr_lines = lines_of(&output.stderr);
    assert_eq!(
        stderr_lines.len(),
        4,
        "expected duplicate-skip, immediate write-failure, and the two summary lines, got: {stderr_lines:?}"
    );
    assert_eq!(
        stderr_lines[0],
        format!("Duplicate skipped: {}", under(&ws.source, "b.jpg"))
    );
    assert!(
        stderr_lines[1].starts_with("Failed to write duplicates report: "),
        "the write failure must be reported right after the record that hit it, not deferred: {stderr_lines:?}"
    );
    assert_eq!(
        stderr_lines[2],
        format!("1 file(s) copied to '{}'.", display(&ws.output))
    );
    assert_eq!(
        stderr_lines[3],
        format!(
            "1 duplicate(s) skipped - see {}/duplicates_report.txt",
            display(&ws.output)
        )
    );

    // The blocking directory is untouched: nothing was ever actually
    // written since the open itself failed.
    assert!(ws.output.join("duplicates_report.txt").is_dir());
}
