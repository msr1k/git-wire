git-wire
========

A git subcommand
which wires part of other repository's source code
into the repository in a declarative manner.

installation
------------

- If your environment have rust installed:

    ```
    $ cargo install git-wire
    ```

    Or you can build from source if you clone [this repository](https://github.com/msr1k/git-wire).

- In other cases:

    Currently not supported.


Preparation
-----------

Create a file named `.gitwire` at the root of the repository with following JSON format.

```json
[
  {
    "url": "url-of-the-repository",
    "rev": "revision (commit hash or branch name or tag name)",
    "src": "source file or directory in the target repository",
    "dst": "destination file or directory in this repository"
  },
  ...
]
```

### src / dst: Source and destination paths

`src` can name a directory or a single file in the source repository.
`dst` specifies the destination path in this repository. For a file source,
`dst` is the exact destination filename, which may differ from the source name.

For example: `"src": "src/utils.rs", "dst": "vendor/utils.rs"`.
All three checkout methods support directories and single files.

### name: Optional key to identify the item
Optionally, you can define `"name"` which is the key to identify the item.

It can be used to narrow down the scope of the command into particular item.

```json
[
  {
    "name": "any string can be a name, it must be unique within a .gitwire file",
    "url": "url-of-the-repository",
    "rev": "revision (commit hash or branch name or tag name)",
    "src": "source file or directory in the target repository",
    "dst": "destination file or directory in this repository"
  },
  ...
]
```

### dsc: Optional key to describe the item
Optionally, you can also define `"dsc"` to describe the item.

```json
[
  {
    "dsc": "a description of the item can be written here if you want",
    "url": "url-of-the-repository",
    "rev": "revision (commit hash or branch name or tag name)",
    "src": "source file or directory in the target repository",
    "dst": "destination file or directory in this repository"
  },
  ...
]
```

### exclude: Optional glob patterns

Add `"exclude"` to an entry in `.gitwire` or `.gitwire_local`:

```json
"exclude": ["**/*.test.rs", "README.md", "local"]
```

Patterns match paths relative to `src` and `dst`, using `/` as the separator.
`*` and `?` match within a path component; `**` matches across directories.
For example, `**/*.test.rs` excludes test files at any depth, while `README.md`
excludes only the root README. Matching a directory (such as `local`) excludes
its entire subtree. Matching is case sensitive; dotfiles are matched normally.
These are glob patterns, not `.gitignore` rules: there is no `!` reinclusion.
For a single-file entry, patterns match the source filename even if `dst` renames it.
Omitting `exclude` or using `[]` keeps the default behavior.

`sync` skips excluded source paths and preserves excluded destination paths,
including local files absent upstream. It still removes non-excluded stale paths.
A directory containing excluded files cannot be replaced with a file; this is
reported before any changes to that entry. For a non-excluded single-file entry,
a directory at `dst` always causes an error. `sync --dry-run` lists the same
planned changes without touching the destination. `check` and `check --diff` ignore
excluded paths on both sides. `validate` rejects malformed patterns.

Source symlinks are followed and their contents are copied. Patterns match the
logical paths through those links. Missing source link targets and directory
link cycles cause `sync` and its dry-run to fail before changing the destination,
unless those paths are excluded. Destination links are removed as links when
replacing them; their target contents are not modified. `check` compares file
contents, ignoring executable-bit differences, with or without exclusions.

### mtd: Optional key to specify checkout method
Optionally, you can select a method, `"shallow"`, `"shallow_no_sparse"`, and `"partial"` to checkout src like below.

```json
[
  {
    "url": "url-of-the-repository",
    "rev": "revision (commit hash or branch name or tag name)",
    "src": "source file or directory in the target repository",
    "dst": "destination file or directory in this repository",
    "mtd": "shallow/shallow_no_sparse/partial"
  },
  ...
]
```

### About checkout methods

#### shallow (default)
This method gets all the files under a specified `src` at once from specified `rev`.
In almost all cases, it will be the best choice.

If you omit `"mtd"` key, `"shallow"` method will be used automatically.


#### shallow_no_sparse
`"shallow_no_sparse"` gets all the files managed by that repository at once from specified `rev`,
it inherently requires more memory and temporary storage than `"shallow"` and `"partial"`,
but it must be faster than `"partial"` if there are many files to `sync`.  
(It must not be faster than `"shallow"`.)

I assume that it is the alternative method when you face some problems by using `"shallow"`.

#### partial (not recommended)
`"partial"` gets all the files under a specified directory ONE BY ONE.
Since it performs downloading for each file respectively (it is mere git command behavior),
it could be significantly slow as the number of files grows.
(In the worst case, you might get an error)

There is a faint chance that it might be superior to `"shallow"` in terms of memory consumption.
But basically it seems no motivation to use this method.

Main Commands
--------

### sync

Sync sources depending on the definition of the `.gitwire`.

For a directory source, `sync` removes the existing destination and replaces
it with the source directory.
For a single-file source, it creates missing parent directories and overwrites
an existing destination file. If `dst` is a directory, it returns an error
without removing that directory.

    $ git wire sync

Use `--dry-run` to preview destination changes without writing them:

    $ git wire sync --dry-run

The preview lists files and directories to remove, files to overwrite or create,
and directories to create. Directory synchronization replaces the whole destination,
so even unchanged files appear as removals followed by creations.
When selected entries have identical destination paths or one destination path is
an ancestor of another, dry-run reports an error (exit code 2). Use `--name`
to preview an individual named entry in such a configuration.
The source is still fetched into temporary storage; network access may be required.
A successful preview returns exit code 0, even when changes are planned. Errors
return exit code 2. A preview does not guarantee that a later sync will succeed
(for example, write permissions or upstream contents may change).

### check

Check sources depending on the definition of the `.gitwire`.

If there are some differences, this command reports each of them all,
and returns with exit code 1, otherwise returns with 0.
Runtime errors return exit code 2.

For a single-file source, `check` compares file contents. Different contents,
a missing destination, or a directory at `dst` is a difference (exit code 1).

    $ git wire check

Use `--diff` to show unified content diffs, including added and removed files:

    $ git wire check --diff

Diffs run from the current destination (`before/target`) to the fetched source
(`after/target`); for directories, paths below `target` are relative to that directory.
Each diff is labeled with its configured `src`, `dst`, and optional `name`.
Binary differences are reported without printing binary contents. Empty directories
have no content diff, but missing destinations still count as differences.
The destination is never modified, and the usual exit codes (0, 1, 2) apply.

Other Commands
--------

### list / validate / lock / update

`list` displays entries from `.gitwire` (or `.gitwire_local` with `--local`).
`validate` checks JSON syntax, unique names, and source/destination path soundness
without contacting remote repositories. Both support `--format json`.

`lock` resolves each configured branch or tag name to its remote commit hash and
writes the pinned hashes back to the configuration while recording the original
ref in `track`. You can also run `update` first: when `rev` is a branch or
tag, it pins the current commit and saves that ref in `track`. Later updates
resolve `track` again. Entries containing only a commit hash stay pinned.

Use `--name NAME` (or `-n`, `--target`, `-t`) on any of these four commands
to select entries by exact name. Repeat or mix these flags to select multiple
entries. Without a name, all entries are selected, including unnamed entries.
The configuration must still be valid as a whole, including unique names.
`validate` confirms that every selected name exists and reports the selected
entry count. An unknown name gives exit code 2 before any fetch or write.
`lock` and `update` resolve and change only the selected entries in the chosen
config file, preserving other fields and unselected entries.

    $ git wire list
    $ git wire validate
    $ git wire lock
    $ git wire update --name common

### direct-sync / direct-check

`direct-sync` synchronizes sources and `direct-check` checks for differences,
with the same behavior and exit codes as `sync` and `check`. They take the
source and destination from command-line arguments instead of a configuration file.

Both commands require `--url`, `--rev`, `--src`, and `--dst`. Their meanings
match the corresponding `.gitwire` keys, including support for single files.
The optional `--mtd` accepts `shallow`, `shallow_no_sparse`, or `partial`,
with `shallow` as the default. See [About checkout methods](#about-checkout-methods)
for details.

    $ git wire direct-sync --url <repository> --rev main --src src/utils.rs --dst vendor/utils.rs --mtd shallow
    $ git wire direct-check --url <repository> --rev main --src src/utils.rs --dst vendor/utils.rs --mtd shallow

`direct-sync` also accepts `--dry-run`, and `direct-check` accepts `--diff`,
with the same preview behavior described above.

Use `git wire direct-sync --help` or `git wire direct-check --help` to see
all available arguments.

Configuration options
---------------------

These options apply to `sync`, `check`, `list`, `validate`, `lock`, and `update`.
They can appear before or after the subcommand. Using them with `direct-sync`
or `direct-check` is an argument error (exit code 2).

### name

`-n <name>` or `--name <name>` selects an entry by exact name. Repeat it or
mix it with `-t` / `--target` to select multiple entries. Names supplied before
and after the subcommand combine. Selected entries retain configuration order
and each entry is selected once, even if its name is repeated. Names are literal;
wildcards are not supported.

Without selectors, all entries are selected, including unnamed entries. Any
unknown name fails with exit code 2 before fetching or writing anything.

    $ git wire -n common sync -t utilities -n common

### target

`-t <name>` or `--target <name>` is an alias of `--name` and `-n`.

### local

`-l` or `--local` reads `.gitwire_local` from the current
working directory instead of reading `.gitwire` from the repository root.

This is useful when you want to maintain a local override of the wire
configuration without committing it to the repository.

### file

`-f <path>` or `--file <path>` reads the specified JSON configuration file.
Relative file paths resolve from the current working directory; absolute paths
are also accepted. This works outside a Git repository. Destination paths resolve
relative to the config file's parent directory, including leading `/` paths.
The default `.gitwire` repository root and `--local` current-directory bases
remain unchanged.

`--file` and `--local` cannot be combined, even across the subcommand. Specify
`--file` only once, either before or after the subcommand.

    $ git wire sync --file configs/vendor.json -n common -t utilities
    $ git wire -f /path/to/vendor.json lock -n common

Execution and output options
----------------------------

### singlethread

`-s` or `--singlethread` runs `sync`, `check`, `direct-sync`, and `direct-check`
sequentially. By default, these commands process entries in parallel.

### Output format and color

For CI, use `--format json` to emit one JSON result without progress output.
For example, `check` reports `success`, `difference`, or `error`:

    $ git wire check --format json

Colored output can be disabled with `--no-color` or by setting `NO_COLOR`.
These options are available on all commands.

### JSON output for scripts

With `--format json`, a command writes one JSON value to stdout. Use the exit
code and JSON fields when scripting. Help text and diagnostic prose may change.

| Command or result | Exit code | JSON on stdout |
| --- | --- | --- |
| `sync`, `check`, or their `direct-*` equivalents succeed | 0 | `{"status":"success"}` |
| `check` or `direct-check` finds differences | 1 | `{"status":"difference"}` |
| `list` succeeds | 0 | Array of selected configuration entries |
| `validate` succeeds | 0 | `{"status":"valid","items":1}` |
| `lock` or `update` succeeds | 0 | `{"status":"updated","changed":1}` |
| Command execution fails | 2 | `{"status":"error","message":"…"}` |

`items` and `changed` are nonnegative integer counts. The error `message` is
for display. Consumers should accept additional fields and any JSON whitespace
or key order. Invalid CLI arguments are reported on stderr with exit code 2,
including when `--format json` is supplied.

With `sync --dry-run` or `check --diff` (including `direct-*`), the JSON result
also contains a `previews` array. Each entry identifies `name` (or `null`), `src`,
and `dst`. Dry-run entries include `actions`, whose objects contain `action`
(`remove`, `overwrite`, `create_file`, or `create_directory`) and an absolute
`path`. Diff entries include a `diff` string, empty when there is no content diff.
Preview entries are sorted by destination, source, and name, even when processing
runs in parallel. On errors, previews may contain only the completed entries.
Without these flags, the JSON output is unchanged.

A sample .gitwire
-----------------

This `.gitwire` sample wires this repository's `src/common`
at revision v1.0.0 and v1.1.0 into `src_common_v1.0.0`, `src_common_v1.1.0` directory respectively.

https://github.com/msr1k/git-wire/blob/main/.gitwire

## Changelog

- v1.10.0 (2026/12/27)

    - Added single-file sources and destinations to all checkout methods,
      with `--mtd` support on `direct-sync` and `direct-check`.
    - Added `sync --dry-run` to preview file operations and `check --diff`
      to show unified content differences, including JSON previews for scripts.
    - Added per-entry `exclude` glob patterns to preserve matching local paths
      during sync and ignore them during check and diff.
    - Added repeated `--name` / `--target` selection and `--file` for reading
      a configuration outside the default `.gitwire` or `.gitwire_local`.
      Destinations for `--file` are relative to that file's parent directory.
    - Improved handling of single files, symlinks, and missing paths in sync,
      check, and previews. `sync --dry-run` rejects selected entries with
      duplicate or nested destination paths before fetching.

- v1.9.0 (2026/12/20)

    - Added `list`, `validate`, `lock`, and `update` commands for inspecting,
      validating, pinning, and updating configuration entries. These commands
      support `--local` and selection by `--name` / `--target`.
    - Added `--format json` for scripts and CI, plus `--no-color` / `NO_COLOR`
      support. Exit codes are 0 for success, 1 for detected differences, and
      2 for errors.
    - Fixed parallel fetches by removing process-wide working directory changes.
    - Treat leading `/` in source and destination paths as repository-relative;
      reject empty paths, bare roots, and platform-specific path prefixes.
    - Fixed `check` handling of missing source and destination directories.
    - Reject `--local` on `direct-sync` and `direct-check` instead of silently
      ignoring it.
    - Corrected task completion messages and numbering.

- v1.8.0 (2026/03/30)

    Revert v1.7.0, because a problem was found.

- v1.7.0 (2026/03/29)

    - Multi-threading performance improvements.
        - Reuses other temporary clones to checking or syncing.  
          (It minimizes the number of clone operations.)
    - No changes in functionality.

- v1.6.0 (2026/03/29)

    - Added `--local` (`-l`) option to `sync` and `check` commands.
      When specified, the command reads `.gitwire_local` from the current
      working directory instead of `.gitwire` from the repository root.

- v1.5.0 (2024/09/6)

    - Added `direct-sync` and `direct-check` commands

- v1.4.0 (2024/06/15)

    - Make command execution multi-threaded.
    - `-s`, `--singlethread` option added to forcibly execute a command with single thread.
    - `-t`, `--target` option added which is same as existing `-n` and `--name`.

- v1.3.1 (2024/06/09)

    - Some document and output enhancements. (README, `--help` and console output format)
    - Color output support.

- v1.3.0 (2024/06/08)

    Added optional `name` and `dsc` key to the .gitwire json object.

    - `name` can be used to narrow down the scope of the commands.
    - `dsc` can be used to describe the item

- v1.2.1 (2024/03/19)

    Updated dependent crates, no functional changes included.

- v1.2.0 (2023/09/22)

    Added sparse-checkout feature into `"shallow"` checkout method.
    In almost all cases it is the best in terms of memory & time consumption.

    And previous `"shallow"` checkout method renamed as `"shallow_no_sparse"`,
    it could be an alternative to `"shallow"` if you encount some problems with `"shallow"`.

    In addition, several tiny improvements have been done.

- v1.1.3 (2023/09/21)

    Fixed: if target repository placed somewhere including `.git`,
    `git wire check` wrongly ignores all the files in this repository,
    and no changes detected if it exists.

- v1.1.2

    Update all dependent crate's versions.  
    Fix a typo.

- v1.1.1

    Change default checkout method from `"partial"` to `"shallow"`,
    since it seems that, in most cases, `"shallow"` is faster and stabler.

- v1.1.0

    Added optional `"mtd"` (method) setting which can control the way to checkout target source code.

- v1.0.1

    Replace one dependent crate with one of others to reduce unwanted dependencies.  
    (No functionality changes have been made from v1.0.0.)

- v1.0.0

    Initial Version.


License
-------

The MIT License
