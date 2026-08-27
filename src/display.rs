//! Rendering of filesystem paths for log lines and the duplicate report:
//! control characters are escaped so a crafted filename cannot inject
//! stray control bytes (e.g. a newline) into log output.

use std::fmt::Write as _;
use std::path::Path;

/// Escape control characters (0x00-0x1F and 0x7F) in `raw` as `\xNN`
/// (lowercase hex, exactly two digits), leaving every other character
/// untouched. See docs/SPEC.md's "Output to logs" section.
#[must_use]
pub fn escape_control_chars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let code = ch as u32;
        if code <= 0x1F || code == 0x7F {
            // Writing to a String never fails.
            let _ = write!(out, "\\x{code:02x}");
        } else {
            out.push(ch);
        }
    }
    out
}

/// Render `path` the way log lines and the duplicate report do: as UTF-8
/// (lossily, for the rare non-UTF-8 path), with control characters escaped.
#[must_use]
pub fn display_path(path: &Path) -> String {
    escape_control_chars(&path.to_string_lossy())
}
