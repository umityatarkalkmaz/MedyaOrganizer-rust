//! The same directory can be named in many ways: relative or absolute, with
//! `.` or `..` components, through a symlink, or in another letter case on a
//! case-insensitive filesystem.
//!
//! The output directory used to be recognised by comparing path text only.
//! When it lay inside the source under another spelling, the scan walked into
//! it, found every file it had just moved to be a duplicate of itself, and
//! deleted it. Every test here therefore checks the one thing that matters
//! most: after a run, each piece of content still exists.

mod common;

use common::{Workspace, cmd, list_non_dir_entries, mkdirs, write_file};
use std::path::{Path, PathBuf};

/// Two files at different depths, plus an output directory left behind by an
/// earlier run, so the scan meets it from the start.
fn nested_workspace() -> Workspace {
    let ws = Workspace::new_with_nested_output("OrganizedMedia");
    write_file(&ws.source, "a.jpg", "AAAA");
    write_file(&ws.source, "sub/b.jpg", "BBBBBB");
    mkdirs(&ws.source, "OrganizedMedia");
    ws
}

/// Runs `--mode folder` from inside the source directory.
fn run(ws: &Workspace, source: &Path, output: &Path, move_files: bool) -> std::process::Output {
    let mut command = cmd();
    command.current_dir(&ws.source);
    command.arg("--source").arg(source);
    command.arg("--output").arg(output);
    command.arg("--mode").arg("folder");
    if move_files {
        command.arg("--move").write_stdin("y\n");
    }
    command.output().expect("run binary")
}

/// Asserts that both files were moved into the output exactly once and that
/// nothing was taken for a duplicate.
fn assert_moved_once(ws: &Workspace, result: &std::process::Output, context: &str) {
    assert_eq!(
        list_non_dir_entries(&ws.source).expect("source must exist"),
        vec![
            "OrganizedMedia/photo/a.jpg".to_string(),
            "OrganizedMedia/photo/b.jpg".to_string(),
        ],
        "{context}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.status.code(), Some(0), "{context}");
}

/// Picks how one test case spells the source and the output, in that order.
type Spelling = fn(&Workspace) -> (PathBuf, PathBuf);

#[test]
fn moving_keeps_every_file_however_the_nested_output_is_spelled() {
    let spellings: [(&str, Spelling); 5] = [
        ("relative source, absolute output", |ws| {
            (".".into(), ws.output.clone())
        }),
        ("absolute source, relative output", |ws| {
            (ws.source.clone(), "OrganizedMedia".into())
        }),
        ("leading dot on one side only", |_| {
            ("../source".into(), "./OrganizedMedia".into())
        }),
        ("parent component in the output", |ws| {
            (ws.source.clone(), ws.source.join("sub/../OrganizedMedia"))
        }),
        ("identical spelling", |ws| {
            (ws.source.clone(), ws.output.clone())
        }),
    ];

    for (context, spell) in spellings {
        let ws = nested_workspace();
        let (source, output) = spell(&ws);
        let result = run(&ws, &source, &output, true);
        assert_moved_once(&ws, &result, context);
    }
}

#[test]
fn moving_keeps_every_file_when_the_output_appears_during_the_run() {
    // `a.jpg` is placed before `sub` is listed, so the output directory does
    // not exist when the run starts but does when the scan reaches it.
    let ws = Workspace::new_with_nested_output("sub/Out");
    write_file(&ws.source, "a.jpg", "AAAA");
    write_file(&ws.source, "sub/b.jpg", "BBBBBB");

    let result = run(&ws, Path::new("."), &ws.output, true);

    assert_eq!(
        list_non_dir_entries(&ws.source).expect("source must exist"),
        vec![
            "sub/Out/photo/a.jpg".to_string(),
            "sub/Out/photo/b.jpg".to_string(),
        ],
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn copying_does_not_read_its_own_output_under_another_spelling() {
    let ws = nested_workspace();

    for _ in 0..2 {
        let result = run(&ws, Path::new("."), &ws.output, false);
        assert_eq!(result.status.code(), Some(0));
    }

    let entries = list_non_dir_entries(&ws.output).expect("output must exist");
    assert_eq!(
        entries,
        vec![
            "photo/a.jpg".to_string(),
            "photo/a_1.jpg".to_string(),
            "photo/b.jpg".to_string(),
            "photo/b_1.jpg".to_string(),
        ],
        "each run copies the two source files and nothing else"
    );
}

#[test]
fn an_output_that_is_the_source_under_another_name_is_rejected() {
    for output in [".", "sub/..", "../source"] {
        let ws = Workspace::new();
        write_file(&ws.source, "a.jpg", "AAAA");
        mkdirs(&ws.source, "sub");

        let result = run(&ws, &ws.source, Path::new(output), true);

        assert_eq!(result.status.code(), Some(1), "--output {output}");
        assert_eq!(
            list_non_dir_entries(&ws.source).expect("source must exist"),
            vec!["a.jpg".to_string()],
            "--output {output} must leave the source untouched"
        );
    }
}

#[cfg(unix)]
#[test]
fn moving_keeps_every_file_when_the_output_is_a_symlink_into_the_source() {
    let ws = nested_workspace();
    let link = common::write_symlink(&ws.root_path, "link", "source/OrganizedMedia");

    let result = run(&ws, &ws.source, &link, true);

    assert_moved_once(&ws, &result, "output is a symlink");
}

#[cfg(unix)]
#[test]
fn an_output_symlink_to_the_source_is_rejected() {
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");
    let link = common::write_symlink(&ws.root_path, "link", "source");

    let result = run(&ws, &ws.source, &link, true);

    assert_eq!(result.status.code(), Some(1));
    assert!(ws.source.join("a.jpg").is_file());
}

#[cfg(unix)]
#[test]
fn a_placed_file_met_again_is_never_deleted_as_its_own_duplicate() {
    // The output itself is outside the source, but its `photo` folder is a
    // symlink back into it. Pruning the output cannot catch this one; the
    // check right before the delete has to.
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");
    let library = mkdirs(&ws.source, "library");
    mkdirs(&ws.root_path, "output");
    common::write_symlink(
        &ws.output,
        "photo",
        library.to_str().expect("utf-8 temp path"),
    );

    let result = run(&ws, &ws.source, &ws.output, true);

    assert_eq!(
        list_non_dir_entries(&ws.source).expect("source must exist"),
        vec!["library/a.jpg".to_string()],
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(
        !ws.output.join("duplicates_report.txt").exists(),
        "a file is not a duplicate of itself"
    );
}

/// Windows only: macOS volumes can be case-sensitive, Windows ones are not
/// by default.
#[cfg(windows)]
#[test]
fn letter_case_does_not_hide_the_output_or_the_source_on_windows() {
    let ws = nested_workspace();
    let result = run(&ws, &ws.source, &ws.source.join("ORGANIZEDMEDIA"), true);
    assert_moved_once(&ws, &result, "output in another letter case");

    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");
    let result = run(&ws, &ws.source, &ws.root_path.join("SOURCE"), true);
    assert_eq!(result.status.code(), Some(1), "output is the source");
    assert!(ws.source.join("a.jpg").is_file());
}
