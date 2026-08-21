//! Public API of the media-organizer crate: CLI parsing/prompts, the main
//! organize flow, and the pieces it's built from (classification,
//! duplicate detection, the duplicate report, path display, and the
//! platform-safe filesystem layer). See docs/SPEC.md for the behaviour
//! contract.

pub mod category;
pub mod cli;
pub mod dedup;
pub mod display;
pub mod fs;
pub mod organize;
pub mod report;
