//! In folder mode each category has its own folder under the output directory.
//! When such a folder is a link that leads elsewhere, everything placed "in
//! the output" lands at the link's target. docs/SPEC.md promises that never
//! happens, so the run stops before it touches a single file.

mod common;

use common::{Workspace, cmd, list_non_dir_entries, mkdirs, write_file};
use std::path::Path;
use std::process::Output;

/// A source with one photo and one song, an empty output, and a directory
/// outside both that a link can lead to.
fn workspace() -> Workspace {
    let ws = Workspace::new();
    write_file(&ws.source, "a.jpg", "AAAA");
    write_file(&ws.source, "sub/b.mp3", "BBBBBB");
    mkdirs(&ws.root_path, "output");
    mkdirs(&ws.root_path, "elsewhere");
    ws
}

fn run(ws: &Workspace, mode: &str, extra: &[&str]) -> Output {
    let mut command = cmd();
    command.arg("--source").arg(&ws.source);
    command.arg("--output").arg(&ws.output);
    command.arg("--mode").arg(mode).args(extra);
    command.write_stdin("y\n").output().expect("run binary")
}

/// Asserts that the run stopped with an error naming `folder` and `target`,
/// and that no file moved or appeared anywhere.
fn assert_refused(ws: &Workspace, result: &Output, folder: &Path, target: &Path) {
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.status.code(), Some(1), "{stderr}");
    for path in [folder, target] {
        assert!(
            stderr.contains(&common::display(path)),
            "the error must name {}: {stderr}",
            path.display()
        );
    }
    assert_eq!(
        list_non_dir_entries(&ws.source).expect("source must exist"),
        vec!["a.jpg".to_string(), "sub/b.mp3".to_string()],
        "the source must stay untouched: {stderr}"
    );
    let elsewhere = ws.root_path.join("elsewhere");
    assert_eq!(list_non_dir_entries(&elsewhere), Some(Vec::new()));
    assert!(!ws.output.join("audio").exists(), "nothing may be placed");
}

#[cfg(unix)]
#[test]
fn a_category_link_leading_outside_stops_the_run() {
    for extra in [&["--move"][..], &[]] {
        let ws = workspace();
        let target = ws.root_path.join("elsewhere");
        let link = common::write_symlink(&ws.output, "photo", &common::display(&target));

        let result = run(&ws, "folder", extra);

        assert_refused(&ws, &result, &link, &target);
    }
}

#[cfg(unix)]
#[test]
fn a_relative_category_link_is_reported_with_its_real_target() {
    let ws = workspace();
    let link = common::write_symlink(&ws.output, "photo", "../elsewhere");

    let result = run(&ws, "folder", &["--move"]);

    assert_refused(&ws, &result, &link, &ws.root_path.join("elsewhere"));
}

#[cfg(unix)]
#[test]
fn a_category_link_back_into_the_source_stops_the_run() {
    let ws = workspace();
    let library = mkdirs(&ws.source, "library");
    let link = common::write_symlink(&ws.output, "photo", &common::display(&library));

    let result = run(&ws, "folder", &["--move"]);

    assert_refused(&ws, &result, &link, &library);
}

#[cfg(unix)]
#[test]
fn a_broken_category_link_stops_the_run() {
    // Typically a disk that is not mounted right now. Whether it leads outside
    // cannot be checked, and nothing could be placed there anyway.
    let ws = workspace();
    let target = ws.root_path.join("unplugged");
    let link = common::write_symlink(&ws.output, "photo", &common::display(&target));

    let result = run(&ws, "folder", &["--move"]);

    assert_refused(&ws, &result, &link, &target);
    assert!(!target.exists());
}

#[cfg(unix)]
#[test]
fn a_category_link_that_stays_inside_the_output_is_used() {
    let ws = workspace();
    mkdirs(&ws.output, "pictures");
    common::write_symlink(&ws.output, "photo", "pictures");

    let result = run(&ws, "folder", &["--move"]);

    assert_eq!(result.status.code(), Some(0));
    assert!(ws.output.join("pictures/a.jpg").is_file());
}

#[cfg(unix)]
#[test]
fn an_unused_category_link_does_not_stop_the_run() {
    // Flat mode has no category folders, and `other` is never written to with
    // --skip-unmatched.
    for (name, mode, extra) in [
        ("photo", "flat", &["--move"][..]),
        ("other", "folder", &["--move", "--skip-unmatched"][..]),
    ] {
        let ws = workspace();
        let target = ws.root_path.join("elsewhere");
        common::write_symlink(&ws.output, name, &common::display(&target));

        let result = run(&ws, mode, extra);

        assert_eq!(result.status.code(), Some(0), "{name} in {mode} mode");
        assert_eq!(list_non_dir_entries(&ws.source), Some(Vec::new()));
        assert_eq!(list_non_dir_entries(&target), Some(Vec::new()));
    }
}

/// A junction is the usual way to point a folder at another disk on Windows,
/// and unlike a symlink it needs no special privilege.
#[cfg(windows)]
#[test]
fn a_category_junction_leading_outside_stops_the_run() {
    // `cmd` does not take the `\\?\` prefix that canonicalized paths carry.
    fn plain(path: &Path) -> String {
        common::display(path)
            .trim_start_matches(r"\\?\")
            .to_string()
    }

    let ws = workspace();
    let target = ws.root_path.join("elsewhere");
    let link = ws.output.join("photo");
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J", &plain(&link), &plain(&target)])
        .output()
        .expect("run mklink");
    assert!(made.status.success(), "{made:?}");

    let result = run(&ws, "folder", &["--move"]);

    assert_refused(&ws, &result, &link, &target);
}
