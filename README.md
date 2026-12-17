# Fon OS

**Fork an unfinished coding task. Test both versions. Keep the patch you choose.**

[简体中文](README.zh-CN.md) · [Windows x64](https://github.com/Evol727/fon-os/releases/download/v0.1.0-alpha.2/fon-v0.1.0-alpha.2-windows-x86_64.zip) · [Linux x64](https://github.com/Evol727/fon-os/releases/download/v0.1.0-alpha.2/fon-v0.1.0-alpha.2-linux-x86_64.tar.gz) · [v0.1.0-alpha.2](https://github.com/Evol727/fon-os/releases/tag/v0.1.0-alpha.2)

Fon gives each coding attempt a separate local Git workspace. Fork an agent’s edits before it commits, compare the results in your terminal and decide what goes back into your project.

![Fon showing two attempts at the same shipping rule, three test results and the selected patch](docs/tui.png)

**What happens at exactly 50.00?** A lowers the free shipping threshold but still compares with `>`. B changes it to `>=`. The middle test catches the difference.

## Try the dashboard

Install Git, extract the archive for your platform and open a terminal in the extracted folder. No AI account needed.

| Platform | Launch |
| --- | --- |
| Windows PowerShell | `.\fon.exe tui --demo` or double-click `tui.cmd` for Chinese |
| Linux | `./fon tui --demo` |

The demo creates a temporary project. With Cargo available, it runs three offline Rust tests in each copy. Without Cargo, it uses Git to check two literal source fragments and labels the result **Source check only**. The terminal prints the demo folder on exit.

Select A with ↑ and press Tab to inspect its output. Switch to B and press Tab again to see the fix. Enter opens a confirmation prompt. Only Y writes the patch into the temporary project.

| Keys | Action |
| --- | --- |
| ↑ / ↓ · Tab | Select a workspace and switch between diff and check output |
| ← / → · PgUp / PgDn | Scroll by line or page |
| N · F | Create a workspace or fork the selected one |
| R · T | Reload files and clear old results, or rerun all checks |
| ? · Q | Help or quit |

> [!IMPORTANT]
> Run trusted programs and repositories only. Commands retain your user permissions, environment and network access, including access to the original project. **There is no security sandbox.**

## Open your own project

Put `fon` on your PATH and start at the root of a clean, committed Git repository. Run `fon tui` to browse workspaces or press N to create your first one. Use `fon tui -- cargo test` to run the same command in each copy. You can substitute another non-interactive check.

The view reflects the last refresh. Checks run sequentially and retain up to 64 KiB per output stream in memory. Exiting stops the direct child only. Review large patches (over 512 KiB or 20,000 lines) separately with `fon diff`. If the patch changes after review, Fon stops the write.

For the simpler Git-only example, run `fon demo --choose`.

## What would you want to rewind?

We’re exploring named checkpoints so you could return to an earlier file state within a single attempt. [Tell us where you’d want to save a checkpoint](https://github.com/Evol727/fon-os/issues). This is an idea for a future release.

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

Git and Rust 1.85+ are required. The dashboard uses Ratatui for layout and Crossterm for terminal input. Cargo downloads dependencies on the first build.

```sh
cargo build --release --locked
cargo run --locked -- demo
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Run `fon --help` for the command summary. Set `FON_LANG=zh` for Chinese or `FON_LANG=en` for English. To [report a bug](https://github.com/Evol727/fon-os/issues), include your OS, Git and Fon versions, and a small reproduction with dummy files. Remove private paths, credentials and project contents.

[Apache License 2.0](LICENSE)
