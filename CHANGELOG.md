# Changelog

## [0.1.0-alpha.5](https://github.com/Evol727/fon-os/releases/tag/v0.1.0-alpha.5) · Workspace Collaboration · 2026-12-19

- F9 opens the workspace inbox and project memory. Task commands and assistants receive a bounded JSON snapshot and can publish a single explicit result on success. Offline tools exchange data without access to the host message store.

- Click through the project picker, workspace list, saves, assistant picker and confirmation dialogs. F4 through F8 work alongside the original letter shortcuts.
- Open `fon studio` for offline checks and an optional, separately confirmed Codex session outside Fon's sandbox. F3 locks the session offline. Existing explicit sandbox settings take precedence.
- Use the Windows display language on first direct launch. View bilingual explanations of the shipping demo and switch to original code or logs with V.

## [0.1.0-alpha.4](https://github.com/Evol727/fon-os/releases/tag/v0.1.0-alpha.4) · Offline Sandbox · 2026-12-18

- Press F3 before a command, launch with `fon --sandbox home` or set `FON_SANDBOX=1` to use a temporary offline checkout. Windows uses AppContainer and a job object. Linux requires bubblewrap and user namespaces.
- Exclude common credential paths, including tracked files, from the sandbox. Reject returned protected paths and changes to Git ignore or attribute rules. Check the workspace again before importing edits.
- Limit each sandbox command to 300 seconds by default. Set `--timeout SECONDS` or `FON_TIMEOUT_SECS` to adjust it. A timeout discards edits and reports code 124.
- Verify isolation, protected paths, timeouts and rollback in native Windows and Linux integration tests. Host mode remains the default for interactive and online assistants.

## [0.1.0-alpha.3](https://github.com/Evol727/fon-os/releases/tag/v0.1.0-alpha.3) · Save Point · 2026-12-18

- Press F2 or select **Language / 语言** on Home to switch between English and Simplified Chinese. Fon remembers the choice across launches. Use `fon lang en` or `fon lang zh` from the command line.
- Open a trusted Git project, return to a recent folder, or try the shipping demo from `fon home`. Windows users can drop a directory onto `tui.cmd`.
- Press S to name a save, then L to restore it into a new workspace. The CLI equivalents are `fon save`, `fon saves` and `fon load`. Fon verifies the restored Git tree before making the new copy available.
- Press A to choose an installed coding assistant. Fon saves the workspace before starting the tool and refreshes the diff on return. Use `fon agents` and `fon agent A codex` from the CLI.
- Press T in a Rust project to run Cargo tests after confirmation. Use only trusted code. Commands still have host permissions.
- Avoid temporary directory collisions when two demos start at the same time.

## [0.1.0-alpha.2](https://github.com/Evol727/fon-os/releases/tag/v0.1.0-alpha.2) · 2026-12-17

- Open `fon tui` to review diffs, create and fork workspaces, and confirm a patch before applying it. A change to the reviewed patch stops the write.
- Run `fon tui -- COMMAND` to compare check output in the dashboard.
- Try `fon tui --demo` or double-click `tui.cmd` on Windows. The temporary shipping project uses Cargo when available and a labeled Git source check otherwise.

## [0.1.0-alpha.1](https://github.com/Evol727/fon-os/releases/tag/v0.1.0-alpha.1) · 2026-12-17

First public preview for Windows x64 and Linux x64.

- Create independent Git workspaces and fork edits without committing.
- Run trusted coding tools inside a copy. Compare the same check across copies with human-readable or JSON output.
- Review a patch between attempts, check it against the original and apply it without staging.
- Try a bilingual demo in a temporary project. No AI account required.

Fon needs Git on PATH. The preview separates working directories and provides no process, credential or network isolation.
