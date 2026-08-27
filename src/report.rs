//! `duplicates_report.txt`: created on the first duplicate of a run and
//! appended to on every duplicate after that. Never overwritten, never
//! touched at all if a run finds zero duplicates. See docs/SPEC.md's
//! "Report format" section.

use crate::display::display_path;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

/// Appends duplicate entries to `duplicates_report.txt` in the output
/// directory, writing the `# run <timestamp>` header line exactly once per
/// process, the first time this run actually has a duplicate to record.
pub struct DuplicateReport {
    path: PathBuf,
    header_written: bool,
}

impl DuplicateReport {
    #[must_use]
    pub fn new(output_dir: &Path) -> Self {
        DuplicateReport {
            path: output_dir.join("duplicates_report.txt"),
            header_written: false,
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Append one duplicate entry, writing the run header first if this is
    /// the first entry this `DuplicateReport` has written.
    ///
    /// The file is opened fresh on every call rather than caching a handle.
    /// A cached handle would keep writing into an unlinked inode if the
    /// report file is removed mid-run (writes to an unlinked inode succeed,
    /// so nothing would signal the problem), and the report would never
    /// reappear at its path. Detecting that case would need a `metadata`
    /// check on every call anyway, which is the same syscall cost that
    /// caching the handle was meant to avoid, so the reopen-per-call cost is
    /// kept instead.
    ///
    /// # Errors
    ///
    /// Returns an error if the report file cannot be opened for append
    /// (created if missing), or if writing the header line (on the first
    /// call) or the entry line to it fails.
    pub fn record_duplicate(
        &mut self,
        duplicate_source: &Path,
        original_dest: &Path,
    ) -> io::Result<()> {
        let mut options = OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        {
            // Created with 0600 (never world/group readable); irrelevant
            // to an append on a file that already exists.
            options.mode(0o600);
        }
        let mut file = options.open(&self.path)?;

        if !self.header_written {
            writeln!(file, "# run {}", format_run_timestamp())?;
            self.header_written = true;
        }
        writeln!(
            file,
            "{}  (duplicate of {})",
            display_path(duplicate_source),
            display_path(original_dest)
        )?;
        Ok(())
    }
}

/// An ISO-8601 timestamp (seconds precision, UTC offset) for the report's
/// run header. Its exact value is never checked by the test suite (see
/// tests/fixtures/README.md's "Nondeterministic" section); only that the
/// first line of the report starts with `# run `.
fn format_run_timestamp() -> String {
    let now = SystemTime::now();
    let secs_since_epoch = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs().cast_signed());
    let days = secs_since_epoch.div_euclid(86_400);
    let secs_of_day = secs_since_epoch.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}+00:00")
}

/// Howard Hinnant's `civil_from_days`: converts a day count since the Unix
/// epoch (1970-01-01) into a proleptic-Gregorian (year, month, day).
/// Public-domain algorithm; see
/// <http://howardhinnant.github.io/date_algorithms.html#civil_from_days>
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 }.div_euclid(146_097);
    let doe = (z - era * 146_097).cast_unsigned(); // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe.cast_signed() + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let day =
        u32::try_from(doy - (153 * mp + 2) / 5 + 1).expect("civil_from_days: day is in [1, 31]"); // [1, 31]
    let month = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 })
        .expect("civil_from_days: month is in [1, 12]"); // [1, 12]
    let year = if month <= 2 { y + 1 } else { y };
    (year, month, day)
}
