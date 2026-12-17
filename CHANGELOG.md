# Changelog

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
