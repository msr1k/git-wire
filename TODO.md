# TODO (v1.9.0+)

Planned features and improvements starting from the `v1.8.0` baseline.

## High Priority Features

- [x] **`check --diff` and `sync --dry-run`**
  - Show file content diffs (e.g., unified diff) in `git wire check --diff` instead of only listing missing, extra, and changed filenames (`src/check.rs`).
  - Add `--dry-run` to `git wire sync` so users can preview files/directories to be removed or overwritten before modifying `dst` (`src/sync.rs`).

- [ ] **`exclude` / `ignore` patterns**
  - Add an optional `"exclude"` field (e.g., glob patterns like `["**/*.test.rs", "README.md"]`) to `.gitwire` entries.
  - Skip matching paths during both `sync` and `check` to avoid importing unwanted files or flagging intentional local files.

- [x] **Management & verification commands (`list`, `validate`, revision pinning/update)**
  - `list`: Display configured entries (`name`, `dsc`, `rev`, `src`, `dst`, `mtd`) from `.gitwire` / `.gitwire_local`.
  - `validate`: Validate JSON syntax, unique `name` values, and path soundness without performing network access (useful as a CI pre-check).
  - Revision pinning / update support (e.g., `lock` or `update`): Resolve branch/tag `rev` values to commit hashes and check/update them to balance reproducibility and tracking upstream changes.

## Medium Priority Features

- [ ] **Multiple target selection and explicit config file path**
  - Allow specifying multiple targets via repeated `-n` / `-t` flags (or wildcard/glob matching) instead of a single exact `name`.
  - Add `-f` / `--file <path>` to specify a config file other than root `.gitwire` or cwd `.gitwire_local`.

- [x] **Single-file support and `direct-*` parity**
  - Support wiring individual files in addition to directories.
  - Add `--mtd` to `direct-sync` and `direct-check` to match `.gitwire` capabilities (`src/main.rs`).
  - Scope `--name`, `--target`, and `--local` to configuration commands (`sync`, `check`, `list`, `validate`, `lock`, `update`); reject them on `direct-*`, including before the subcommand.

- [x] **CI-friendly output and exit codes**
  - Add machine-readable output (`--format json`) and color control (`--no-color` / `NO_COLOR` support).
  - Distinguish diff detected (`Ok(false)`, exit code 1) from runtime errors (`Err(_)`, exit code 2); successful runs exit with 0.

## Bug Fixes & Code Improvements (v1.8.0 baseline)

- [x] **Remove process-wide `set_current_dir` in fetch (`src/common/fetch.rs`)**
  - `fetch_target_to_tempdir` calls `std::env::set_current_dir(tempdir.path())`, which races across threads in parallel mode and leaves the process cwd changed on error. All `git` commands already accept `-C <path>`, so changing process cwd is unnecessary.

- [ ] **Fix regex escaping and ref matching in `identify_commit_hash` (`src/common/fetch.rs`)**
  - Escape `parsed.rev` with `regex::escape` before interpolating it into the regex.
  - Prefer exact ref matching (`refs/heads/<rev>` / `refs/tags/<rev>`) over substring matching (`name.contains(&parsed.rev)`) to avoid unintended matches.

- [x] **Treat leading `/` paths as repository-root-relative and reject prefixes / bare root (`src/common.rs`, `src/common/parse.rs`, `src/sync.rs`, `src/check.rs`)**
  - Leading `/` paths (e.g., `/src/common`) are now normalized relative to the repo/temp root via `common::join_repo_relative` instead of letting `Path::join` discard the base path. `Component::Prefix`, bare `/`, and empty paths are rejected by `check_parsed_item_soundness`.

- [ ] **Make `sync` replacement safer / atomic (`src/sync.rs`)**
  - `move_from_temp` removes `dst` (`fs_extra::remove_items`) before calling `fs_extra::move_items`. If `src` is missing or moving fails, `dst` is left deleted. Verify source existence and swap via a staging directory/rename where possible.

- [x] **Handle missing directories in `check` (`src/check.rs`)**
  - Check that both source and destination directories exist before comparing. `FolderCompare::new` silently skips walk errors, so without this check an empty source and a missing destination could be reported as identical. Two comparisons remain necessary because `FolderCompare::new` only walks its first directory.

- [x] **Minor output, warning, and test fixes**
  - `src/common/sequence.rs`: Print a command-appropriate completion message instead of always printing `"All check tasks have done!"` (including for `sync`).
  - `src/common/sequence.rs`: Align the 0-based `No.{i}` prefix in `parallel()` with the 1-based `({}/{})` counter.
  - `src/common/parse/parse_test.rs`: Remove the unused `use crate::common::ErrorType::*;` import warning.
  - `tests/version_update_test.rs`: `readme_changelog_v1_8_0_entry_appears_before_v1_5_0` fails while `README.md` retains the `v1.9.0-rc` entry mentioning `v1.7.0` above `v1.8.0`. Align version, changelog, and test expectations when preparing `v1.9.0`.
