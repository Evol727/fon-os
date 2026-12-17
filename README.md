# Fon OS

**Fork an unfinished coding task. Test both versions. Keep the patch you choose.**

[简体中文](README.zh-CN.md) · [Download the preview](https://github.com/Evol727/fon-os/releases/tag/v0.1.0-alpha.1) · [Changelog](CHANGELOG.md)

Fon is a small Rust CLI for local Git projects. Give a coding agent a separate directory, fork its changes before it commits, and run the same check in each copy. You decide what goes back into your project.

```console
$ fon compare A B -- cargo test --quiet
...
WORKSPACE   CHECK       FILES    ADDED  REMOVED
A           FAIL (101)      0        0        0
B           PASS            1        1        1

$ fon diff A B
...
-    cents > 5000
+    cents >= 5000
```

Here the test covers free shipping on an order of exactly 5,000 cents. Only B includes the boundary. Review the patch before you apply it.

> [!IMPORTANT]
> Only run trusted programs and repositories. Fon separates working files. Commands keep your user permissions, environment and network access, including access to the original project. **There is no security sandbox.**

## Try it without an AI account

Install Git and extract the [Windows x64 ZIP](https://github.com/Evol727/fon-os/releases/download/v0.1.0-alpha.1/fon-v0.1.0-alpha.1-windows-x86_64.zip) or [Linux x64 archive](https://github.com/Evol727/fon-os/releases/download/v0.1.0-alpha.1/fon-v0.1.0-alpha.1-linux-x86_64.tar.gz). From the extracted folder, run `.\fon.exe demo --choose` in PowerShell or `./fon demo --choose` on Linux. Windows users can also double-click `demo.cmd` for Chinese instructions.

The demo creates a temporary Git project, makes two preset edits, and checks whether debug mode is off using real Git commands. Choose A, B, or press Enter to keep the original. The printed folder stays available for inspection. Release archives include the program and docs. Building from source requires Rust.

## Use your own agent

Put `fon` on your PATH. Start in the root of a trusted Git project with an existing commit and a clean `git status`. This example assumes a Rust project and a separately installed Codex CLI. You can use another CLI or edit the directories shown by `fon list` yourself.

```sh
fon new A
fon run A -- codex
# Finish the session, leaving edits in A. No commit required.
fon fork A B
fon run B -- codex
# Ask for a different approach, then exit the session.
fon compare A B -- cargo test
fon diff A B
fon diff B
fon apply B --check
```

Read the whole patch from `fon diff B` before running **`fon apply B`**. It applies the changes relative to the original commit, leaving them unstaged. Use `git status` to see new files and `git diff` to inspect tracked files. Stop writers before comparing or applying. The check and the write are separate operations.

| Command | What it does |
| --- | --- |
| `fon new A` | Creates an independent, shallow local clone with no origin remote. |
| `fon run A -- PROGRAM ARGS...` | Runs a foreground command in A and waits for it. |
| `fon fork A B` | Copies A's current Git-visible files to B, including new non-ignored files. |
| `fon list` · `fon path A` | Lists attempts or prints an absolute working directory. |
| `fon compare A B C` | Reports file and line counts against the shared base. Binary files count as files only. |
| `fon compare A B -- COMMAND` | Runs a non-interactive check in each copy in order, then reports each result and its post-check changes. |
| `fon diff A` · `fon diff A B` | Shows the patch from the base to A or from A to B. |
| `fon apply A --check` · `fon apply A` | Checks the patch or writes it back. Refuses pending changes or a different base commit. |
| `fon discard A` | Moves A to `.fon/archive`, retaining its files on disk. |

## For harness authors

```sh
fon list --json
fon compare --json A B -- cargo test
```

`list` returns an array of `name`, full `base` commit ID and project-relative `path`. A successful comparison produces one JSON object containing `base` and `results`. Each row has `name`, `files`, `added`, `removed` and `exit_code` (null if no command ran, −1 for signal termination). In JSON mode check output is discarded. A failed check still produces results and exits 1. A setup or execution error writes diagnostics to stderr and exits 1 without a report. Child processes receive `FON_TASK` and `FON_BASE`.

## What stays local

- Each copy lives at `.fon/tasks/NAME/work` with its own Git data. Budget disk space for each checkout. Keep `.fon` out of commits and back it up before removing ignored files.
- Git-tracked secrets are copied too. New ignored files, empty directories, staging state, branch history, processes and conversations do not transfer. Git may retain unreferenced objects in a copy after a diff.
- Use ordinary Git repositories. Submodules, nested repositories, LFS and sparse checkouts are outside this preview. Do not change branches, rewrite the base, or run concurrent writers while using Fon.
- A check runs the code in that copy. Review changes to the tests themselves before accepting results. Fon cannot undo external effects.

## Build and contribute

Git and Rust 1.85+ are required. Fon has no third-party Rust dependencies.

```sh
cargo build --release --locked
cargo run --locked -- demo
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Run `fon --help` for the command summary. Set `FON_LANG=zh` for Chinese or `FON_LANG=en` for English. To [report a bug](https://github.com/Evol727/fon-os/issues), include your OS, Git and Fon versions, and a small reproduction with dummy files. Remove private paths, credentials and project contents.

[Apache License 2.0](LICENSE)
