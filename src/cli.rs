//! CLI surface: flag parsing (via `clap`) plus the interactive prompts for
//! `--mode` and `--move`, both of which read a single line from stdin. The
//! answer may come from a terminal or a pipe alike (docs/SPEC.md, "Flags").

use crate::display::display_path;
use crate::organize::{Mode, Options, find_category_link_outside};
use clap::{Parser, ValueEnum};
use std::io::{BufRead, Write};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "media-organizer",
    // Reported so a user running a downloaded binary can say which build they
    // have. The Python original has no equivalent: it is run from a checkout,
    // where the answer is `git rev-parse`.
    version,
    about = "Organize files by type, with content-based duplicate detection."
)]
pub struct RawArgs {
    /// Directory to scan. Defaults to the current working directory.
    #[arg(long)]
    pub source: Option<PathBuf>,

    /// Output directory. Defaults to `<source>/OrganizedMedia`.
    #[arg(long)]
    pub output: Option<PathBuf>,

    /// Organization mode; prompted for interactively if omitted.
    #[arg(long, value_enum)]
    pub mode: Option<ModeArg>,

    /// Move files instead of copying them (asks for confirmation).
    #[arg(long = "move")]
    pub move_files: bool,

    /// Skip files whose extension does not match any known category.
    #[arg(long)]
    pub skip_unmatched: bool,
}

#[derive(Copy, Clone, Debug, ValueEnum)]
pub enum ModeArg {
    Flat,
    Folder,
}

impl From<ModeArg> for Mode {
    fn from(value: ModeArg) -> Self {
        match value {
            ModeArg::Flat => Mode::Flat,
            ModeArg::Folder => Mode::Folder,
        }
    }
}

/// A fatal error resolving the final set of options: either the
/// `--output`/`--source` precondition, or a required prompt whose answer
/// never arrived (stdin hit end-of-file).
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ResolveError(pub String);

/// Outcome of resolving CLI args plus any required prompts.
pub enum Resolved {
    Options(Options),
    /// The user declined the `--move` confirmation; nothing should be
    /// processed, and this is not an error.
    MoveAborted,
}

/// Turn parsed flags into a fully-resolved `Options`, prompting on stdin
/// for anything left unspecified (`--mode`) or requiring confirmation
/// (`--move`).
///
/// # Errors
///
/// Returns an error if `--source` was not given and the current working
/// directory cannot be determined, if the resolved `--output` equals the
/// resolved `--source`, if a category folder that would be written to is a
/// link leading outside the output directory, if writing or flushing an interactive prompt to
/// `stdout` fails, or if reading the answer from `stdin` fails or reaches
/// end-of-file before a line arrives (for `--mode` when omitted, or for
/// the `--move` confirmation when `--move` was given).
pub fn resolve_options(
    raw: RawArgs,
    stdin: &mut impl BufRead,
    stdout: &mut impl Write,
) -> Result<Resolved, ResolveError> {
    let source = match raw.source {
        Some(s) => s,
        None => std::env::current_dir()
            .map_err(|e| ResolveError(format!("failed to determine the current directory: {e}")))?,
    };
    let output = raw.output.unwrap_or_else(|| source.join("OrganizedMedia"));

    // A path that cannot be opened is not an error here: the output usually
    // does not exist yet, and a missing source is reported by the scan.
    if output == source || crate::fs::is_same_entry(&output, &source).unwrap_or(false) {
        return Err(ResolveError(format!(
            "--output must differ from --source (every file would be treated as existing output). Try --output {}/OrganizedMedia",
            display_path(&source)
        )));
    }

    let mode = match raw.mode {
        Some(m) => Mode::from(m),
        None => prompt_mode(stdin, stdout)?,
    };

    // Checked before the --move question, so nobody confirms a run that cannot
    // start.
    if mode == Mode::Folder
        && let Some((folder, target)) = find_category_link_outside(&output, raw.skip_unmatched)
    {
        return Err(ResolveError(format!(
            "category folder '{}' is a link that leads outside the output directory, to '{}'. Nothing was copied or moved. Remove the link or choose another --output",
            display_path(&folder),
            display_path(&target)
        )));
    }

    if raw.move_files && !prompt_move_confirmation(stdin, stdout)? {
        return Ok(Resolved::MoveAborted);
    }

    Ok(Resolved::Options(Options {
        source,
        output,
        mode,
        do_move: raw.move_files,
        skip_unmatched: raw.skip_unmatched,
    }))
}

/// Write `prompt` to `stdout` (no trailing newline, flushed immediately)
/// and read one line of answer from `stdin`. Fails with a message naming
/// `answer_name` if stdin reaches end-of-file before a line arrives.
fn read_answer(
    stdin: &mut impl BufRead,
    stdout: &mut impl Write,
    prompt: &str,
    answer_name: &str,
) -> Result<String, ResolveError> {
    write!(stdout, "{prompt}")
        .map_err(|e| ResolveError(format!("failed to write the {answer_name} prompt: {e}")))?;
    stdout
        .flush()
        .map_err(|e| ResolveError(format!("failed to flush the {answer_name} prompt: {e}")))?;

    let mut line = String::new();
    let read = stdin
        .read_line(&mut line)
        .map_err(|e| ResolveError(format!("failed to read the {answer_name} answer: {e}")))?;
    if read == 0 {
        return Err(ResolveError(format!(
            "no {answer_name} answer was given: stdin reached end-of-file"
        )));
    }
    Ok(line)
}

fn prompt_mode(stdin: &mut impl BufRead, stdout: &mut impl Write) -> Result<Mode, ResolveError> {
    let line = read_answer(
        stdin,
        stdout,
        "How would you like to organize files? [flat/folder]: ",
        "mode",
    )?;
    match line.trim().to_lowercase().as_str() {
        "flat" => Ok(Mode::Flat),
        "folder" => Ok(Mode::Folder),
        other => Err(ResolveError(format!(
            "invalid mode answer '{other}': expected 'flat' or 'folder'"
        ))),
    }
}

fn prompt_move_confirmation(
    stdin: &mut impl BufRead,
    stdout: &mut impl Write,
) -> Result<bool, ResolveError> {
    let line = read_answer(
        stdin,
        stdout,
        "This will MOVE (not copy) files - this cannot be undone. Continue? [y/N]: ",
        "move",
    )?;
    Ok(line.trim().eq_ignore_ascii_case("y"))
}
