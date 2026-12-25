# MedyaOrganizer Behaviour Specification

## Purpose

Recursively scan a source directory and copy or move regular files into an output directory, organized by type according to file extension. Detect content-based duplicates using SHA-256 hashing, report them without re-processing, and reject traversal of symlinks and creation of destination files outside the output tree.

## Command line interface

### Flags

- `--source <PATH>`: Directory to scan. Default: current working directory.
- `--output <PATH>`: Output directory. Default: `<source>/OrganizedMedia`.
- `--mode {flat|folder}`: Organization mode. No default; if omitted, the tool prompts on stdout and reads the answer from stdin. The answer may come from a terminal or from a pipe -- `flat` piped in is as valid as `flat` typed in. If stdin reaches end-of-file before an answer arrives, exit with a non-zero status and a clear error.
- `--move`: Move files instead of copying. Prompts for confirmation and reads the answer from stdin, which may be a terminal or a pipe. Only `y` (case-insensitive, surrounding whitespace ignored) confirms; any other answer aborts without processing. If stdin reaches end-of-file before an answer arrives, exit with a non-zero status and a clear error. Default: off (copy instead).
- `--skip-unmatched`: Skip files whose extension does not match any known category. Default: off (place unmatched files in the `other` category).

- `--version`: Print the version and exit 0. Has no counterpart in the Python
  original, which is run from a source checkout; the port is distributed as a
  binary, so the running build must be identifiable.
- `--help`: Print usage and exit 0.

### Preconditions

- If `--output` and `--source` name the same directory, exit with a non-zero status and an error message. The directories are compared, not the text of the paths: another spelling (relative or absolute, `.` or `..` components, a symlink, another letter case on a case-insensitive filesystem) is still the same directory.
- In `folder` mode, if a category folder in the output directory (for example `photo`) is a link that leads outside the output directory, exit with a non-zero status before anything is copied or moved. The error names the folder and the link's target. A Windows junction counts as a link. A link that cannot be resolved counts as leading outside. A link that stays inside the output directory is allowed. Folders the run cannot write to are not checked: all of them in `flat` mode, and `other` with `--skip-unmatched`.
- If a prompt is required (`--mode` omitted, or `--move` passed) and stdin reaches end-of-file before an answer is read, exit with a non-zero status and an error message naming which answer was missing.

## Classification

Extensions are matched case-insensitively: the lowercase suffix is looked up in the table below.

| Category | Extensions |
|----------|-----------|
| photo | .jpg, .jpeg, .png, .gif, .bmp, .webp, .svg, .heic, .heif, .tiff, .tif, .ico |
| video | .mp4, .mov, .avi, .mkv, .webm, .flv, .wmv, .m4v, .mpg, .mpeg |
| document | .pdf, .docx, .doc, .xlsx, .xls, .pptx, .ppt, .txt, .md, .rtf, .odt, .csv |
| audio | .mp3, .wav, .flac, .aac, .ogg, .m4a, .wma |
| archive | .zip, .rar, .7z, .tar, .gz, .bz2, .xz, .tgz |
| code | .py, .js, .ts, .jsx, .tsx, .html, .css, .json, .go, .rs, .c, .cpp, .h, .hpp, .java, .sh, .yaml, .yml, .sql, .php, .rb, .swift, .kt |
| design | .psd, .ai, .sketch, .fig, .xd, .aseprite, .ase, .blend, .indd |
| font | .ttf, .otf, .woff, .woff2 |
| ebook | .epub, .mobi, .azw3 |
| installer | .exe, .msi, .dmg, .pkg, .deb, .appimage, .apk |

Files with no matching extension are placed in the `other` category, unless `--skip-unmatched` is passed, in which case they are skipped entirely.

## Placement

### Mode: flat
All files are placed directly in the output directory. The output directory is
created when the first file is placed in it, not when the run starts: a run over
an empty source directory, or one where every file is skipped, leaves no output
directory behind.

### Mode: folder
One subdirectory per category is created under the output directory, and files are placed in their respective subdirectories.

### Name collision handling
When placing a file, the tool attempts to claim a destination name. If the name already exists, the tool uses a numbered suffix instead: the second file with that name becomes `name_1.ext`, the third becomes `name_2.ext`, and so on. Within a single run the numbering persists across all files sharing a stem and extension in the same directory: once `name_5.ext` has been claimed, the next collision continues from 6 rather than searching from 1 again. A later run starts its numbering from scratch, but an existing file is never overwritten, so the observable result is unchanged -- the next free number is used either way.

Concretely: the first copy of `photo.jpg` to a directory gets the name `photo.jpg`. The second gets `photo_1.jpg`. The third gets `photo_2.jpg`. If later a collision occurs again for `photo.jpg`, the counter resumes from 3, yielding `photo_3.jpg`.

### Metadata preservation
After writing the file contents, the following are copied from source to destination:
- Modification time, at nanosecond precision.
- Access time, at nanosecond precision.
- Permission bits: only the nine lower bits (0o777) are copied; setuid (04000), setgid (02000), and sticky (01000) bits are always cleared at the destination.

### Traversal order

Directory entries are processed in sorted order by name, and a directory's own
entries are processed before descending into its subdirectories. The Python
original leaves this to the operating system's `readdir` order, which means the
choice of which file among several identical ones is kept as the original -- and
which becomes the numbered collision or the reported duplicate -- is not defined
there. The port defines it, so the same input tree always produces the same
output tree on every platform.

### Output directory exclusion
During the scan of the source directory, the output directory is not traversed, however `--output` spells it and even if it is created during the run. This allows a re-run with the same output location to skip processing files from the previous run without re-reading or comparing them.

## Duplicate detection

### Algorithm
Files are indexed by size. A file with a unique size cannot be a duplicate; no hash is computed.

When a new file of a size that is already present (a "size collision") is encountered:
1. Compute the SHA-256 hash of its contents, read in 1 MB chunks.
2. Compare this hash against the hashes of all previously placed files of the same size, computing their hashes lazily (only when needed).
3. If a match is found, the file is a duplicate; report it but do not place it.
4. If no match is found, place the file normally.

### Under `--move`
When a duplicate is detected, the source file is deleted (unlike the Python version, which leaves it in place). It is still recorded in the report.

A file is never a duplicate of itself. If the scan meets a file that this run has placed, it is left alone: not deleted, not reported and not counted.

### Report format
The duplicates report is a file named `duplicates_report.txt` in the output directory. It is appended to, never overwritten. On the first duplicate of a run, a header line is written:

```
# run <ISO-8601 timestamp with seconds precision and timezone offset>
```

Then, for each duplicate detected, one line is appended:

```
<path to duplicate>  (duplicate of <path to original>)
```

Both paths are rendered with control characters (0x00–0x1F and 0x7F) escaped as `\xNN` (e.g., newline becomes `\x0a`, DEL becomes `\x7f`).

The report is written in UTF-8. The two spaces before the opening parenthesis are literal.

## Security guarantees

1. **Symlinks are never followed.** When scanning the source directory, symlinks are skipped; their contents are never examined or traversed. When a destination path is to be claimed, if a symlink exists at that path (including a dangling symlink), the operation fails and the write does not follow the symlink. A category folder that is a link leading outside the output directory stops the run before it starts (see Preconditions), so no file or directory is created outside the output directory as a result of following a symlink. This check is made once, at the start; a link put in place of a category folder during the run is not detected.

2. **Destination names are claimed exclusively.** When the tool attempts to place a file at a destination path, the operation fails if any entry (regular file, directory, symlink, or other node) already exists at that location. An entry planted at the destination path after the tool checks but before the tool writes cannot redirect the write outside the output directory; instead, the tool uses a numbered suffix and retries.

3. **Only regular files are opened for reading.** Fifos, device nodes, sockets, and other non-regular file types in the source tree are never opened for reading, so a fifo in the source can never block the run. They are filtered out during traversal and skipped silently -- no log line is emitted for them, unlike symlinks. Nothing corresponding to them appears in the output directory.

4. **Special permission bits are not preserved.** The setuid bit, setgid bit, and sticky bit are never set on any file in the output directory. Only the nine lower permission bits (read, write, execute for owner, group, other) are copied from source to destination.

## Deviations from the Python original

1. **Exit codes.** The Python version logs an error and returns successfully (exit 0) when `--output` equals `--source`. The Rust port exits with a non-zero status in this case, as this is a configuration error.

2. **Duplicates under `--move`.** The Python version skips a duplicate but leaves it in the source tree (accumulating duplicates across runs). The Rust port deletes the source file, since its content already exists at the destination and has been preserved there. The duplicate is still recorded in the report.

3. **End-of-file at a prompt.** When a prompt cannot be answered because stdin is exhausted -- `--mode` omitted with stdin closed, or `--move` set with stdin closed -- the Python version raises an uncaught `EOFError` and prints a traceback. The Rust port reports which answer was missing and exits with a non-zero status.

   Note what this deliberately does *not* do: it does not reject a piped answer. `echo y | media-organizer --move` and `echo flat | media-organizer` both work, exactly as they do in the Python version. The failure being corrected is an unanswerable prompt, not a non-interactive one.

4. **Linked category folders.** The Rust port refuses to start if a category folder is a link leading outside the output directory. Earlier versions of the port wrote through such a link.

## Error handling

### Files and directories that are skipped (without stopping the scan)
- Symlinks are skipped with a warning logged.
- Fifos, device nodes and other non-regular files are skipped silently: they are
  filtered out during traversal, so no log line is emitted for them. This is
  deliberately unlike symlinks, which do produce a warning.
- Any file whose extension does not match the classification table is placed in `other` (or skipped if `--skip-unmatched` is set).

### Files that fail during processing
If an error occurs while inspecting, reading, hashing, or writing a file, the error is logged and that file is skipped. The total count of failed files is reported at the end.

### A failed write does not leave an empty placeholder
If an error occurs after the destination file is created (e.g., during content copy or metadata application), the destination file is deleted before the error is propagated. The scan continues.

### Scan errors
If a directory cannot be opened or scanned (e.g., permission denied), the error is logged and that directory is skipped; the scan continues with other directories.

### Fatal errors that stop processing
- `--output` and `--source` naming the same directory: exit non-zero.
- A category folder that is a link leading outside the output directory: exit non-zero.
- A required prompt (`--mode` omitted, or `--move` passed) hits end-of-file before an answer is read: exit non-zero.
- EOF encountered at an interactive prompt (mode selection or move confirmation): exit non-zero with a clear error.

### Output to logs
At the end of the scan, the following are logged:
- The number of files successfully placed (copied or moved).
- The number of duplicates skipped (if any).
- The path to the duplicates report (if any duplicates were found).
- The number of files that failed (if any).

### Log messages
- When a file is skipped as a duplicate: `Duplicate skipped: <path>`
- When the scan meets a file this run has placed: `Skipped file already in place: <path>`
- When a file fails during copy or move: `Failed to {copy|move} '<path>': <error>`
- When a symlink is encountered: `Skipped symlink (not followed): <path>`
- When a directory scan fails: `Failed to scan '<path>': <error>`
- When a file cannot be inspected during traversal: `Failed to inspect '<path>': <error>`

All paths in log lines and report lines have control characters (0x00–0x1F and 0x7F) escaped as `\xNN`.
