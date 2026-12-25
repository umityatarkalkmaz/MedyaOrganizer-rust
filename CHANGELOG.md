# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Releases before this file existed are listed on the
[releases page](https://github.com/umityatarkalkmaz/MedyaOrganizer-rust/releases).

## [Unreleased]

### Fixed

- **Data loss:** `--move` deleted the files it had just moved when the output directory lay
  inside the source and the two paths were spelled differently, for example `--source .`
  with an absolute `--output`.
- Copying into such an output directory no longer reads and copies its own output again.
- `--output` naming the source directory under another spelling (relative path, symlink,
  another letter case on Windows) is rejected.

### Changed

- In `folder` mode the run stops before touching any file if a category folder in the output
  (such as `photo`) is a link that leads outside the output directory. Files used to be
  written to the link's target.
- Building from source needs Rust 1.99.
