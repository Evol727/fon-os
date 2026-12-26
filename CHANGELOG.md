# Changelog

## [0.3.0](https://github.com/Evol727/mOne/releases/tag/v0.3.0) · mOne Desktop · 2026-12-26

- Open a light Windows desktop workspace with a mouse-driven sidebar, animated controls, project suggestions, favorites, review dialogs and an offline demo. Keep the entire extracted folder together. Terminal Studio is available with `mOne studio --terminal`.
- Connect an API by URL and key, fetch model IDs on demand, filter results locally and switch profiles. Windows can protect keys for the current account. Linux retains keys in memory only.
- Keep local Codex tools and the existing approval flow. Use Responses directly or translate Chat Completions and Anthropic Messages locally. The adapters incorporate [CC Switch code under the MIT license](docs/CC-Switch-MIT.md).
- Review the destination and prompt before each online task. Check the file diff and approve write-back separately. Linux packages keep the terminal interface.

## [0.2.1](https://github.com/Evol727/mOne/releases/tag/v0.2.1) · mOne Studio · 2026-12-24

- Fon OS is now **mOne**. Use `mOne.exe` on Windows or `mOne` on Linux. Existing settings, `FON_*` variables, saves and workspace directories remain compatible.
- Type a request as soon as Studio opens. Match local projects by folder name, README title or keywords. Check the path before starting a turn. Tied matches require an explicit selection.
- Keep a draft while browsing projects with Tab or reviewing pending edits. A project name alone opens the project. An empty prompt continues the last one.
- Refresh the terminal title, bilingual interface and screenshots. The Windows executable includes a multi-size mOne icon. Compact windows keep the task editor and project choices visible.

## [0.2.0](https://github.com/Evol727/mOne/releases/tag/v0.2.0) · ChatGPT in Studio · 2026-12-23

- Open a project and type a task using the installed Codex CLI and ChatGPT sign-in. Windows can use the desktop CLI without WSL or an API key.
- Review permissions before each turn. Codex manages access outside Fon's sandbox. The separate API sandbox and offline checks remain available through F7. Failed tasks never switch modes automatically.
- Save before each turn, stage work in a temporary checkout and validate changes before import. Review the diff and confirm before writing back. Switching assistants clears reply context and keeps the draft.
- Distinguish a reply with no new edits from earlier pending changes. Keep the original prompt for retries and reopen plain folders even without previous Fon metadata.
- Test sign-in, cancellation, invalid edits, file import and writeback on Windows and Linux. Windows also passed a live single-turn ChatGPT edit on a temporary text file.

## [0.1.0-alpha.9](https://github.com/Evol727/mOne/releases/tag/v0.1.0-alpha.9) · Folder snapshots and isolated Codex · 2026-12-22

- Use native file snapshots for ordinary folders and when Git is unavailable. Keep older Git copies and saves accessible with Git installed.
- Run guided Codex inside bubblewrap with a fresh profile and a host-side Responses connector. Windows includes the matching Linux Fon helper for Ubuntu on WSL 2. Run `setup-codex.cmd` to fetch and verify the optional upstream tools. Shell commands have no direct network access.
- Confirm each turn separately. F6 selects fresh context or the last reply. The separate Advanced interactive CLI still uses host permissions and requires explicit consent.
- Include tested offline cancellation, conflict, binary save, ignored-file and sandbox checks. No automatic fallback to external assistants.

## 0.1.0-alpha.8 · Local preview included in alpha.9 · 2026-12-22

- Open Studio by default in a terminal. Browse to a plain folder, press N to create a project, or start from an existing Git working tree with local edits.
- Keep a private starting point in `.fon/bases` without staging or committing in the original project. Recheck the source before work and writeback. Press C after applying to start the next task.
- Show UTF-8 filenames during review. Block common credential literals in Studio prompts and refuse writes to known sensitive paths.
- Open Smart Sandbox with F10 on the task and results screens. Distinguish missing tools, offline dependencies and whitespace checks from a successful test run.

## [0.1.0-alpha.7](https://github.com/Evol727/mOne/releases/tag/v0.1.0-alpha.7) · Guided Studio · 2026-12-21

- Open a project, describe a task, and review a Codex turn in Studio. Reuse verified chat history, request a stop, refine, restore the last automatic save, or explicitly apply reviewed edits.
- Scale the project picker and task view to the terminal. Keep manual workspace controls under Advanced.
- Keep the folder, selection and path draft after a failed open. Show the reason, offer a retry and point to the containing Git project when browsing subdirectories.
- Run recognized project checks in a disposable offline sandbox. Label whitespace-only checks separately. Try two turns in the local scripted demo without an AI account.

## [0.1.0-alpha.6](https://github.com/Evol727/mOne/releases/tag/v0.1.0-alpha.6) · Continue Your Work · 2026-12-20

- Choose a local Codex chat in Studio. Fork from the original project, resume a specific copy or start blank. Each launch still requires a fresh approval and a successful save.
- F2 and the language button open one picker. Confirm explicitly or cancel without losing a draft.
- F10 previews Smart Sandbox. Diagnose checks locally and optionally review a single text request before sending it to OpenAI. Project checks stay offline and F3 locks both online entry points.
- Reuse the local Windows Rust toolchain when running this repository's `dev.cmd` inside a Fon copy.
- Check Git, Codex and platform sandbox prerequisites on Home with F1. Git ownership errors now have a separate explanation from repositories with no commits.
- Pin projects, update missing paths and continue with the last selected copy. Demos, commands and permission grants stay out of project history.
- Browse manual and automatic saves by local time, source and reason. Tab in F6 selects the latest pre-edit save for the active copy. The shipping demo includes a simulated save. Earlier saves remain readable.
- Keep text entry separate from shortcuts and show why an assistant stayed closed when automatic saving failed.

## [0.1.0-alpha.5](https://github.com/Evol727/mOne/releases/tag/v0.1.0-alpha.5) · Workspace Collaboration · 2026-12-19

- F9 opens the workspace inbox and project memory. Task commands and assistants receive a bounded JSON snapshot and can publish a single explicit result on success. Offline tools exchange data without access to the host message store.

- Click through the project picker, workspace list, saves, assistant picker and confirmation dialogs. F4 through F8 work alongside the original letter shortcuts.
- Open `fon studio` for offline checks and an optional, separately confirmed Codex session outside Fon's sandbox. F3 locks the session offline. Existing explicit sandbox settings take precedence.
- Use the Windows display language on first direct launch. View bilingual explanations of the shipping demo and switch to original code or logs with V.

## [0.1.0-alpha.4](https://github.com/Evol727/mOne/releases/tag/v0.1.0-alpha.4) · Offline Sandbox · 2026-12-18

- Press F3 before a command, launch with `fon --sandbox home` or set `FON_SANDBOX=1` to use a temporary offline checkout. Windows uses AppContainer and a job object. Linux requires bubblewrap and user namespaces.
- Exclude common credential paths, including tracked files, from the sandbox. Reject returned protected paths and changes to Git ignore or attribute rules. Check the workspace again before importing edits.
- Limit each sandbox command to 300 seconds by default. Set `--timeout SECONDS` or `FON_TIMEOUT_SECS` to adjust it. A timeout discards edits and reports code 124.
- Verify isolation, protected paths, timeouts and rollback in native Windows and Linux integration tests. Host mode remains the default for interactive and online assistants.

## [0.1.0-alpha.3](https://github.com/Evol727/mOne/releases/tag/v0.1.0-alpha.3) · Save Point · 2026-12-18

- Press F2 or select **Language / 语言** on Home to switch between English and Simplified Chinese. Fon remembers the choice across launches. Use `fon lang en` or `fon lang zh` from the command line.
- Open a trusted Git project, return to a recent folder, or try the shipping demo from `fon home`. Windows users can drop a directory onto `tui.cmd`.
- Press S to name a save, then L to restore it into a new workspace. The CLI equivalents are `fon save`, `fon saves` and `fon load`. Fon verifies the restored Git tree before making the new copy available.
- Press A to choose an installed coding assistant. Fon saves the workspace before starting the tool and refreshes the diff on return. Use `fon agents` and `fon agent A codex` from the CLI.
- Press T in a Rust project to run Cargo tests after confirmation. Use only trusted code. Commands still have host permissions.
- Avoid temporary directory collisions when two demos start at the same time.

## [0.1.0-alpha.2](https://github.com/Evol727/mOne/releases/tag/v0.1.0-alpha.2) · 2026-12-17

- Open `fon tui` to review diffs, create and fork workspaces, and confirm a patch before applying it. A change to the reviewed patch stops the write.
- Run `fon tui -- COMMAND` to compare check output in the dashboard.
- Try `fon tui --demo` or double-click `tui.cmd` on Windows. The temporary shipping project uses Cargo when available and a labeled Git source check otherwise.

## [0.1.0-alpha.1](https://github.com/Evol727/mOne/releases/tag/v0.1.0-alpha.1) · 2026-12-17

First public preview for Windows x64 and Linux x64.

- Create independent Git workspaces and fork edits without committing.
- Run trusted coding tools inside a copy. Compare the same check across copies with human-readable or JSON output.
- Review a patch between attempts, check it against the original and apply it without staging.
- Try a bilingual demo in a temporary project. No AI account required.

Fon needs Git on PATH. The preview separates working directories and provides no process, credential or network isolation.
