//! CLI entry point: parse arguments, resolve prompts, run the organize
//! flow, and map the outcome onto a process exit code.

use clap::Parser;
use media_organizer::cli::{RawArgs, Resolved, resolve_options};
use media_organizer::organize;
use std::io;

fn main() {
    let raw = RawArgs::parse();

    let stdin = io::stdin();
    let mut stdin_lock = stdin.lock();
    let stdout = io::stdout();
    let mut stdout_lock = stdout.lock();

    match resolve_options(raw, &mut stdin_lock, &mut stdout_lock) {
        Ok(Resolved::Options(options)) => {
            organize::run(&options);
        }
        Ok(Resolved::MoveAborted) => {
            eprintln!("Aborted by user.");
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
