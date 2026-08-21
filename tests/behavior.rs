//! Tests for the three intentional deviations from the Python original,
//! listed in docs/SPEC.md's "Deviations from the Python original" section.
//! These are asserted from the spec text alone, never from a fixture: every
//! fixture that touches one of these scenarios (16, 15, 19) recorded the
//! *old* Python behaviour, which is exactly what the spec says the port
//! must NOT reproduce.
//!
//! Deviation 3 ("End-of-file at a prompt") is narrower than an earlier
//! draft of docs/SPEC.md: the trigger is stdin reaching end-of-file before
//! an answer arrives, not stdin merely being a non-terminal pipe. The spec
//! is explicit that a piped answer must still be accepted ("`echo y |
//! media-organizer --move` and `echo flat | media-organizer` both work"),
//! so this file tests both the end-of-file failure and the piped-answer
//! success, plus the move confirmation's case/whitespace rule.

mod common;

use common::{Workspace, base_cmd, lines_of, write_file};

#[test]
fn output_equal_to_source_exits_with_a_non_zero_status() {
    // docs/SPEC.md, "Deviations from the Python original" #1: "The Python
    // version logs an error and returns successfully (exit 0) when
    // --output equals --source. The Rust port exits with a non-zero status
    // in this case." Fixture 16 recorded exit code 0 for this exact
    // scenario -- that is the old behaviour this test must NOT match. Only
    // the exit code is asserted here; the error message and untouched-tree
    // behaviour (unaffected by this deviation) are asserted from fixture 16
    // in tests/golden.rs.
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

    assert_ne!(
        output.status.code(),
        Some(0),
        "docs/SPEC.md requires a non-zero exit when --output equals --source; got {:?}",
        output.status.code()
    );
}

#[test]
fn duplicate_source_file_is_deleted_under_move() {
    // docs/SPEC.md, "Deviations from the Python original" #2: "The Python
    // version skips a duplicate but leaves it in the source tree
    // (accumulating duplicates across runs). The Rust port deletes the
    // source file, since its content already exists at the destination and
    // has been preserved there." Fixture 15 recorded the duplicate
    // (orig.jpg) surviving in source_files_after -- that is the old
    // behaviour this test must NOT match.
    //
    // "dupe.jpg" < "orig.jpg" lexicographically, so per docs/SPEC.md's
    // sorted-traversal-order rule dupe.jpg is processed (and moved) first;
    // orig.jpg is then found to be a content duplicate and, per this
    // deviation, must be deleted from source too.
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

    let source_entries = common::list_non_dir_entries(&ws.source)
        .expect("source directory itself must still exist, even though emptied of files");
    assert_eq!(
        source_entries,
        Vec::<String>::new(),
        "the duplicate's source file must be deleted, not left behind, under --move"
    );
}

#[test]
fn mode_omitted_with_stdin_eof_exits_non_zero_naming_the_missing_answer() {
    // docs/SPEC.md, "Deviations from the Python original" #3: "When a
    // prompt cannot be answered because stdin is exhausted -- --mode
    // omitted with stdin closed ... -- the Python version raises an
    // uncaught EOFError and prints a traceback. The Rust port reports which
    // answer was missing and exits with a non-zero status." Fixture 19
    // recorded this exact scenario crashing with an unhandled EOFError
    // traceback after already printing the mode prompt to stdout -- that is
    // the old behaviour this test must NOT match.
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");

    // No `.write_stdin(...)` call: assert_cmd still pipes stdin, but writes
    // nothing to it and closes the write end immediately, so the child
    // process's first read of stdin hits end-of-file with no answer ever
    // available -- exactly fixture 19's "__CLOSED__" stdin.
    let output = base_cmd(&ws).output().expect("run binary");

    assert_ne!(
        output.status.code(),
        Some(0),
        "expected a non-zero exit code"
    );
    let stderr_text = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.stderr.is_empty(),
        "expected an error message on stderr"
    );
    assert!(
        stderr_text.to_lowercase().contains("mode"),
        "docs/SPEC.md requires the error to name which answer was missing (the mode answer): {stderr_text:?}"
    );
    assert!(
        !stderr_text.contains("panicked at"),
        "expected a clear, user-facing error message, not a Rust panic dump: {stderr_text:?}"
    );
    assert!(
        !stderr_text.contains("Traceback"),
        "expected a clear, user-facing error message, not a Python-style traceback: {stderr_text:?}"
    );

    let source_entries = common::list_non_dir_entries(&ws.source).expect("source exists");
    assert_eq!(
        source_entries,
        vec!["a.jpg"],
        "nothing must be processed when the prompt cannot be answered"
    );
}

#[test]
fn move_flag_with_stdin_eof_exits_non_zero_naming_the_missing_answer() {
    // docs/SPEC.md, "Deviations from the Python original" #3, the --move
    // half: "--move set with stdin closed" must report which answer was
    // missing and exit non-zero, without moving anything.
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .arg("--move")
        .output()
        .expect("run binary");

    assert_ne!(
        output.status.code(),
        Some(0),
        "expected a non-zero exit code"
    );
    let stderr_text = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.stderr.is_empty(),
        "expected an error message on stderr"
    );
    assert!(
        stderr_text.to_lowercase().contains("move"),
        "docs/SPEC.md requires the error to name which answer was missing (the move confirmation): {stderr_text:?}"
    );

    let source_entries = common::list_non_dir_entries(&ws.source).expect("source exists");
    assert_eq!(
        source_entries,
        vec!["a.jpg"],
        "nothing may be moved when the prompt cannot be answered"
    );
}

#[test]
fn mode_prompt_accepts_a_piped_answer_without_a_terminal() {
    // docs/SPEC.md, "Flags" > --mode: "The answer may come from a terminal
    // or from a pipe -- `flat` piped in is as valid as `flat` typed in."
    // This is the positive case the earlier (incorrect) TTY-based design
    // would have silently broken: a piped, non-terminal answer must be
    // read and honoured, not rejected. No fixture exercises this (every
    // fixture either passes --mode explicitly or hits stdin EOF), so this
    // is sourced from the spec text alone.
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");

    let output = base_cmd(&ws)
        .write_stdin("flat\n")
        .output()
        .expect("run binary");

    assert_eq!(
        output.status.code(),
        Some(0),
        "a piped 'flat' answer must be accepted, not rejected"
    );
    assert!(
        !output.stdout.is_empty(),
        "expected the mode prompt to have been written to stdout"
    );

    let entries = common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(
        entries,
        vec!["a.jpg"],
        "the piped answer 'flat' must select flat mode (file placed directly in output, no category subdirectory)"
    );
}

#[test]
fn move_confirmation_accepts_uppercase_y_with_surrounding_whitespace() {
    // docs/SPEC.md, "Flags" > --move: "Only y (case-insensitive,
    // surrounding whitespace ignored) confirms." Fixture 14 only exercises
    // a bare lowercase "y\n"; this exercises the case-insensitivity and
    // whitespace-trimming explicitly, sourced from the spec text.
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .arg("--move")
        .write_stdin("  Y  \n")
        .output()
        .expect("run binary");

    assert_eq!(
        output.status.code(),
        Some(0),
        "'  Y  ' must confirm the move (case-insensitive, whitespace ignored)"
    );
    let source_entries = common::list_non_dir_entries(&ws.source)
        .expect("source directory itself must still exist, even though emptied of files");
    assert_eq!(
        source_entries,
        Vec::<String>::new(),
        "the confirmed move must remove the source file"
    );
    let output_entries =
        common::list_non_dir_entries(&ws.output).expect("output directory must exist");
    assert_eq!(output_entries, vec!["a.jpg"]);
}

#[test]
fn move_confirmation_aborts_without_processing_on_a_non_y_answer() {
    // docs/SPEC.md, "Flags" > --move: "any other answer aborts without
    // processing." Fixture 14's own note records the previously-verified
    // Python behaviour for this exact case: answering "n" logs "Aborted by
    // user." to stderr, exit code 0, no output directory created, source
    // tree untouched. This is unaffected by any of the three deviations
    // (aborting was already correct in the Python original), so it is
    // asserted exactly.
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");

    let output = base_cmd(&ws)
        .arg("--mode")
        .arg("flat")
        .arg("--move")
        .write_stdin("n\n")
        .output()
        .expect("run binary");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        lines_of(&output.stderr),
        vec!["Aborted by user.".to_string()]
    );
    common::assert_dir_was_never_created(&ws.output, "output directory after an aborted move");
    let source_entries = common::list_non_dir_entries(&ws.source).expect("source exists");
    assert_eq!(
        source_entries,
        vec!["a.jpg"],
        "an aborted move must leave the source file untouched"
    );
}
