# Fixtures for `organizer.py` → Rust port

Every `NN-scenario-name.json` file in this directory was produced by actually
running `python/organizer.py` (Python 3.14, stdlib only) against a real
directory tree and recording exactly what happened: exit code, stdout,
stderr, the resulting output tree (with content hashes and permission bits),
what was left behind in the source tree, and the duplicate report. Nothing in
`observed` was hand-written or guessed.

## Shape

```json
{
  "name": "...",
  "description": "one sentence, what this proves",
  "input": {
    "dirs": ["sub"],
    "files": [ { "path": "a.jpg", "content": "AAAA", "mode": "0644" } ],
    "symlinks": [ { "path": "link.jpg", "target": "a.jpg" } ],
    "fifos": ["pipe.dat"]
  },
  "args": ["--mode", "flat"],
  "stdin": null,
  "observed": {
    "exit_code": 0,
    "stdout_lines": [],
    "stderr_lines": [],
    "output_files": [ { "path": "a.jpg", "sha256": "...", "mode": "0644" } ],
    "source_files_after": ["a.jpg"],
    "report_lines": []
  },
  "nondeterministic": []
}
```

Build the fixture's `input` tree under a fresh temp dir, run the binary
under test with `--source <that dir>` and `--output <a sibling dir>` plus
`args`, feed `stdin` on the process's standard input (or close stdin if
`stdin` is the literal string `"__CLOSED__"` — see fixture 19), and compare:

- `exit_code` against the process's exit status.
- `stdout_lines` / `stderr_lines` against the process's stdout/stderr,
  **after** substituting `{SOURCE}` and `{OUTPUT}` (see below) — line by
  line, in order. A file may instead use `stderr_contains` (see fixture 19)
  when only a subsequence of substrings is meaningful.
- `output_files` against every file under the output directory: path
  (relative to the output dir), content hash (when the file's bytes matter),
  and permission bits.
- `source_files_after` against every regular file remaining under the source
  directory (relative paths) — this is what proves copy vs. move semantics.
- `report_lines` against the body lines of `<output>/duplicates_report.txt`,
  again after `{SOURCE}`/`{OUTPUT}` substitution — **excluding** the
  `# run <timestamp>` header line, which is never checked (see
  "Nondeterministic" below).

### `{SOURCE}` / `{OUTPUT}` placeholders

The Python program logs and reports using `Path.resolve()`d **absolute**
paths of the source and output directories (this also affects
`duplicates_report.txt` line content). Since the harness controls where the
temp source/output directories actually live, every recorded log/report line
that embeds one of those paths uses the literal placeholder tokens
`{SOURCE}` and `{OUTPUT}` in this fixture file. The test harness must
substitute these with the actual resolved absolute paths of the source/output
directories it created before comparing. `{SOURCE}/relative/path` means "the
resolved source directory, joined with this relative path" (same for
`{OUTPUT}`).

### File and directory fields

- `input.files[].content` — always short, printable ASCII (repeated
  characters where a specific size was needed). Never binary, never bytes
  you couldn't read by eye in the fixture.
- `input.files[].mode` — octal string, permission bits (and any suid/sgid
  bit) to set on the source file **before** running the program.
- `input.symlinks[].target` — a path relative to the symlink's own directory
  (matches what you'd pass to `ln -s target path`).
- `input.fifos` — list of paths (relative to source) to `mkfifo` before
  running. Fifos have no content/mode recorded; the program never opens them.
- `output_files[].mode` — the octal permission bits **observed on the
  destination file after the run**, not copied blindly from the source (see
  fixture 12: setuid is stripped).
- Paths in `output_files` are relative to the output directory; paths in
  `source_files_after` are relative to the source directory.

### `output_equals_source` (fixture 16 only)

A boolean flag meaning: instead of the harness's usual separate temp output
directory, pass `--output` pointing at the exact same resolved path as
`--source`. This is the one scenario that specifically exercises `--source`
== `--output`.

### Two-run scenarios (fixture 18 only)

Fixture 18's `observed` object has a different shape
(`first_run`/`second_run`/`source_files_after_second_run`) because it
requires running the program twice, back to back, over the same tree with
the **same** arguments, and diffing what changed between the two runs. Treat
it as a special case, not the general shape.

## Nondeterministic behaviour — read before asserting

- **Directory scan order.** Both Python's `os.scandir()` and (presumably)
  Rust's directory-reading iterate entries in whatever order the underlying
  `readdir()` syscall returns them, which is filesystem-defined and not
  alphabetical. This matters whenever two files can be assigned an
  "original vs. duplicate" or a "gets the plain name vs. gets `_1` suffix"
  role (fixtures 05, 06, 10, 11, 15): the specific winner recorded in
  `observed` is what was seen on this machine's tmpfs across repeated runs
  (verified stable across 3 reruns for fixture 05), but it is **not**
  guaranteed by the program's logic, and a correct Rust port could legally
  pick the other winner if its directory iteration order differs. Each
  affected fixture calls this out explicitly in its own `nondeterministic`
  list. Recommendation for the test author: either assert the
  order-independent invariants (e.g., "exactly one of {orig, dupe} appears in
  output, the other appears in source_files_after, and the report references
  the pair correctly") instead of the specific winner, or pin/patch directory
  order in the test fixture setup — this needs a decision from the lead.
- **`duplicates_report.txt` header timestamp.** The first line written to
  the report the first time it's touched in a run is
  `# run <ISO-8601 local-timezone timestamp, second precision>`. This is
  never included in any fixture's `report_lines` — treat the header line as
  present-but-unchecked, and only assert the duplicate-entry lines after it.
- **Fixture 19's Python traceback text.** The exact traceback (file paths,
  line numbers, PEP 657 caret annotations) is specific to this CPython
  install and to the Python source file's location on disk, and is not
  something the Rust port should or could reproduce byte-for-byte. Only the
  *class* of behaviour is meaningful: crash with a non-zero exit code after
  already having written the mode prompt to stdout, triggered by stdin EOF.
  See the fixture's own `nondeterministic` note.

## Known defects recorded as-is (not corrected)

These looked wrong when observed. They are recorded faithfully per
instructions — whether they're bugs or intended quirks is a call for the
lead, not for this fixture set:

1. **Fixture 15** — under `--move`, a file that turns out to be a
   content-duplicate is *never deleted from the source*. Non-duplicate files
   are removed from source after being moved; the duplicate is left behind
   untouched. This contradicts the tool's own confirmation prompt ("this
   cannot be undone").
2. **Fixture 16** — `--output` equal to `--source` is detected and logged as
   an error, but `main()` just `return`s — it never calls `sys.exit(1)` (or
   raises). The process exit code is **0**, indistinguishable from success,
   even though nothing was done.
3. **Fixture 19** — omitting `--mode` with stdin already closed/EOF crashes
   with an unhandled `EOFError` and a Python traceback on stderr, exit code
   1. There is no graceful "mode is required in non-interactive contexts"
   error message.
4. **Fixture 13** (arguably a defect, arguably intended) — a FIFO in the
   source tree is skipped completely silently: no warning is logged at all,
   unlike symlinks (which do log a warning). `iter_source_files` only checks
   `S_ISREG` and silently does nothing for anything else (fifos, sockets,
   device nodes, etc).
