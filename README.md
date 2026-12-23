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
    "src": "source directory of the target repository",
    "dst": "directory where to put the `src` on this repository"
  },
  ...
]
```

### name: Optional key to identify the item
Optionally, you can define `"name"` which is the key to identify the item.

It can be used to narrow down the scope of the command into particular item.

```json
[
  {
    "name": "any string can be a name, it must be unique within a .gitwire file",
    "url": "url-of-the-repository",
    "rev": "revision (commit hash or branch name or tag name)",
    "src": "source directory of the target repository",
    "dst": "directory where to put the `src` on this repository"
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
    "src": "source directory of the target repository",
    "dst": "directory where to put the `src` on this repository"
  },
  ...
]
```

### Single files

`src` can name a single file as well as a directory. For a file source, `dst`
is the exact destination filename (it may differ from the source filename).
`sync` creates missing parent directories and overwrites an existing file.
An existing directory at `dst` is an error and is left intact.
`check` compares file contents; a missing destination, a directory at `dst`,
or different contents yields exit code 1.

For example: `"src": "src/utils.rs", "dst": "vendor/utils.rs"`.
All three checkout methods support single files.

### mtd: Optional key to specify checkout method
Optionally, you can select a method, `"shallow"`, `"shallow_no_sparse"`, and `"partial"` to checkout src like below.

```json
[
  {
    "url": "url-of-the-repository",
    "rev": "revision (commit hash or branch name or tag name)",
    "src": "source directory of the target repository",
    "dst": "directory where to put the `src` on this repository",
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

Please note that it always clears the destination before sync started for each item.

    $ git wire sync

### check

Check sources depending on the definition of the `.gitwire`.

If there are some differences, this command reports each of them all,
and returns with exit code 1, otherwise returns with 0.
Runtime errors return exit code 2.

    $ git wire check

For CI, use `--format json` to emit one JSON result (`success`, `difference`,
or `error`) without progress output. For example:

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

Options for main commands
----

### name

`-n <name>` or `--name <name>` selects an entry for `sync`, `check`,
`list`, `validate`, `lock`, and `update`.

When you add this option, command will be executed only for an item that has specified name.

### target

`-t <name>` or `--target <name>` works with the same configuration commands.

This option is an alias of `--name` and `-n`.
Both selection options are rejected by `direct-sync` and `direct-check`,
whether supplied before or after the subcommand.

### singlethread

If you set this, `-s` or `--singlethread`, commands work on single thread.

Unless you specify this option, commands work on multiple threads.

### local

`-l` or `--local` selects the local configuration for `sync`, `check`,
`list`, `validate`, `lock`, and `update`. Using it with `direct-sync` or
`direct-check` is an argument error (exit code 2).

When you add this option, the command reads `.gitwire_local` from the current
working directory instead of reading `.gitwire` from the repository root.

This is useful when you want to maintain a local override of the wire
configuration without committing it to the repository.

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
to select one entry by exact name. Without a name, all entries are selected.
The configuration must still be valid as a whole, including unique names.
A named `validate` confirms that the selected entry exists and reports one
entry. An unknown name gives exit code 2. Named `lock` and `update` resolve
and change only the selected entry.

    $ git wire list
    $ git wire validate
    $ git wire lock
    $ git wire update --name common

### direct-sync

Both `direct-sync` and `direct-check` accept `--mtd shallow`,
`--mtd shallow_no_sparse`, or `--mtd partial`, with `shallow` as the default.
They support directory and single-file sources. For example:

    $ git wire direct-sync --url <repository> --rev main --src src/utils.rs --dst vendor/utils.rs --mtd shallow


Almost same as `sync` but it is performed based on arguments given instead `.gitwire` definition.

    $ git wire direct-sync --help

The meaning of arguments are equivalent to the corresponding `.gitwire` JSON key-value.

### direct-check

Almost same as `check` but it is performed based on arguments given instead `.gitwire` definition.

    $ git wire direct-check --help

The meaning of arguments are equivalent to the corresponding `.gitwire` JSON key-value.


A sample .gitwire
-----------------

This `.gitwire` sample wires this repository's `src/common`
at revision v1.0.0 and v1.1.0 into `src_common_v1.0.0`, `src_common_v1.1.0` directory respectively.

https://github.com/msr1k/git-wire/blob/main/.gitwire

## Changelog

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
