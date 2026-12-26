<img src="docs/mOne.png" alt="" width="84" height="84" align="right">

# mOne

**Type a task. Review the changes before they reach your project.**

Type “Add a search button to the mOne toolbar.” Studio finds matching local projects as you type. Check the path and let your coding assistant work in a copy. You can review the diff, try another approach or restore an earlier save.

[简体中文](README.zh-CN.md) · [Windows x64](https://github.com/Evol727/mOne/releases/download/v0.3.0/mOne-v0.3.0-windows-x86_64.zip) · [Linux x64](https://github.com/Evol727/mOne/releases/download/v0.3.0/mOne-v0.3.0-linux-x86_64.tar.gz) · [Release notes](https://github.com/Evol727/mOne/releases/tag/v0.3.0) · [Feedback](https://github.com/Evol727/mOne/issues)

![mOne Studio on Windows](docs/desktop.png)

**Windows desktop** · Extract the full ZIP to a fresh folder and keep the adjacent `desktop` directory. Double-click `mOne.exe`. Requires Microsoft Edge WebView2 Runtime and .NET Framework 4.6.2 or later. Keep existing `.fon` folders and settings. [Verify the download](https://github.com/Evol727/mOne/releases/download/v0.3.0/SHA256SUMS).

## Start in Studio

1. Type a task, then select a matching project or open a folder in the sidebar. Pin favorites for quick access.
2. Click the layers icon to choose ChatGPT or connect a model. Enter the base URL and key. **Find models** fills a blank ID for a single result or shows a searchable list. Manual entry is also available.
3. Click the blue arrow to review the project, program, model, permissions and request. Approve one turn. Review changes in the copy before choosing whether to apply them, refine the work or restore a save.
4. Try the **Lab** demo without an account. Use the top right control to lock offline until restart. Settings at the bottom of the sidebar includes the language picker.

### Terminal Studio

Run `mOne.exe studio --terminal` on Windows. On Linux, install bubblewrap and run `./mOne studio`. Build the terminal edition with `cargo run --locked --release -- studio --terminal`. To build the desktop edition, run `.\scripts\package.ps1 -Preview` in PowerShell 7.4+ on Windows. The first desktop build downloads and verifies a pinned WebView2 SDK from NuGet. The keyboard shortcuts below apply to the terminal interface.

Press **Tab** for Projects. Try **D → Enter** for a scripted shipping edit, then **C → Enter** to add a test. **V** shows the diff. **D → Y** restores the files from before the last turn in a new copy. The demo uses a temporary project and checks source text only.

1. Type a task such as “Add a button to mOne” on startup. Check the suggested project below your draft. Press **Enter** for a clear match, or choose with **↑ ↓** or a click if several projects match or the request is unclear. A project name alone opens that project. An empty prompt continues the most recent one.
2. Studio starts with **Codex · ChatGPT login** when a local CLI is available. Use **F8** to choose a model and API. Review the project location, task and permissions, then press **Y** to allow one turn. If a copy has pending edits, review them and press **C** to continue with your draft. mOne saves your work before sending the task.
3. Follow live events. **Esc** requests a stop. **F3** also locks Studio offline until exit. **L** shows check output. Recognized Cargo, Node or Python checks run offline and discard their edits. A whitespace-only check means no project tests ran.
4. Review the full diff with **V**, refine with **C** or restore with **D**. If a turn fails, **C** reopens your draft. **Enter → Y** applies all accumulated changes to the original without committing. Press **C** after applying to start the next task with the updated files. File restores do not rewind conversations.

Install [Codex](https://developers.openai.com/codex/cli/) and [sign in with ChatGPT](https://developers.openai.com/codex/auth) for the default mode, or connect your own provider. Windows prioritizes the desktop app’s bundled CLI, then a native `codex.exe` on PATH. Complete the Codex Windows sandbox setup first. Linux uses `codex` on PATH. **F1** on Home shows the CLI location. Check the same executable with `codex login status` if sign-in fails.

### Bring your own model to Codex

On Home, in the task editor or during approval, press **F8 → N**. Paste a complete endpoint for automatic format detection, or enter a base such as `https://api.example.com/v1` and use **F6** or the format selector. Press **Tab** to enter the API key. Local loopback services can use HTTP and may accept an empty key.

Press **F7** to find models, or press **Enter** in the key field with a blank model ID. mOne sends the key to the provider's `/models` endpoint without any code or task content. A single result fills a blank ID. For multiple results, type to filter and press **Enter** to select. **Esc** cancels or goes back. The provider's list cannot verify tool support or the actual model behind an alias. You can also use **Tab** to enter an ID manually. **F9** saves and selects the profile without sending a request.

| Endpoint suffix | F6 format | Connection |
| --- | --- | --- |
| `/responses` | Responses | Codex connects directly |
| `/chat/completions` | Chat Completions | Local conversion with Bearer authentication |
| `/messages` | Anthropic Messages | Local conversion with x-api-key |

Choose a model with tool support. Both conversion modes use system curl and [adapted CC Switch code](docs/CC-Switch-MIT.md). No CC Switch installation is required. Review the destination before pressing **Y**. mOne buffers and validates each upstream reply before handing tool calls to Codex.

Press **F8** and select another model or ChatGPT with Enter. **E** edits the profile, **D** adds another model on the same API and **Del** removes a profile. A different URL needs a fresh key. Windows encrypts the key for the current user by default. Press **F4** while editing for session-only use. Linux keeps keys in memory for this session. Studio remembers your selection without modifying global Codex or CC Switch settings.

| F7 mode | Requirements | Where it runs |
| --- | --- | --- |
| Codex · ChatGPT login | Local CLI and ChatGPT allowance | Temporary checkout outside mOne’s sandbox. Codex governs access to local files. |
| Custom model | Local CLI and the provider selected in F8 | Same local Codex tools and permissions. Provider rates apply. |
| Codex · mOne sandbox (API) | Separately billed API key and isolation tools | Temporary checkout. Offline commands and a host model connector. |
| Offline checks | No AI account | Local checks in a disposable copy |

Only open trusted projects. Code and command output may reach OpenAI or your selected provider. Remove private data first. A failed turn never switches providers. **F6** starts fresh or includes up to 2,000 characters of the previous reply from this Studio session. Selecting another assistant clears that context and keeps the draft. To fork an existing project chat use **F1 Advanced → F7**.

### Optional mOne sandbox (API)

Windows x64 requires a WSL 2 distribution named `Ubuntu` and the default drive mounts. Run `setup-codex.cmd` from the extracted folder and press Y to fetch about 155 MiB from the official npm registry. It verifies SHA-512 before extracting the tools next to the Linux helper. Keep the `linux` folder and restart mOne. Linux needs bubblewrap and a native Codex executable. Both use system curl and `FON_OPENAI_API_KEY` on the host. The CLI gets an ephemeral home inside a network namespace. Only the host connector sends approved requests to the OpenAI Responses endpoint, up to 12 calls per turn. Studio never falls back to a host agent. Desktop chat history and login stay separate. For the Windows local kit see [build instructions in Chinese](docs/networking.zh-CN.md#打包本地预览).

### Start with work in progress

New plain folders and projects opened without Git use byte-preserving snapshots in `.fon/native`. They support save, load, fork, diff, compare and confirmed writeback. Back up the entire project including `.fon`. Existing Git copies and saves still need Git. With Git installed, Studio can start with uncommitted changes or an unborn branch using `.fon/bases`. mOne rechecks the source before tasks and writeback.

Native snapshots accept up to 20,000 files and 128 MiB. They use project `.gitignore` rules and exclude sensitive paths and generated folders including `target` and `node_modules`. Git's index and global ignores are not consulted, so even tracked files can be omitted. Private Git snapshots allow 20,000 files and 512 MiB. Avoid links, nested repositories, entire home directories and concurrent writes. Filename filters can miss secrets.

In a project, **F1 Advanced** opens the manual workspace tools described below. **F2** chooses a language. **F3** locks Studio offline until exit. The layout follows terminal size. Use `mOne --sandbox tui --demo` for the previous two-copy demo.

## Projects and advanced controls

mOne matches folder names, short README titles, top-level filenames and keywords in README introductions locally, without a model. It checks recent and pinned folders, their siblings, the working location and common folders under your home directory (`Projects`, `Code`, `Desktop`, `Documents`, `source/repos`, and `项目`). Discovery is bounded to one level of children, with up to two README files of 2 KiB each per project. Hidden folders, links and common sensitive directories are skipped.

**Tab** opens Projects and keeps your draft. Choose **Continue**, browse for a folder or press **P** to paste a trusted path. Press **N** outside a Git project in the browser to create a folder. **F** pins a project and **Del** forgets the path. Open a missing entry to update its location. Continuing never restarts an assistant or carries over network consent.

On Home, press **F1** for Git, Codex and sandbox prerequisites. **R** repeats the checks. mOne looks for the assistant without starting it. Windows tries to create and release a temporary AppContainer profile. Linux checks for bubblewrap and user namespace settings. Each offline run still has to establish isolation.

In a project, **F1** opens Advanced. **F6** here opens the save timeline. In the task editor it selects context.
**Return to before AI edits.** **F7** saves before launch and stops if saving fails. **F6** lists saves in local time, newest first. **Tab** selects the latest pre-edit save for the current copy. Press Enter to review the new name and Enter again to restore. Older saves retain their titles and appear as Legacy. Applying changes to the original requires separate confirmation.

### Continue an external Codex conversation in Advanced

This interactive mode runs outside mOne’s sandbox and uses the local CLI login. In Advanced select A, then **F7 → Codex → Enter**. Pick **Fork project** to bring the selected history into A. Review the title, time and ID suffix, then allow one launch. Next time **Resume copy** entries appear first. **N** selects a blank chat and **R** refreshes the list. Each conversation keeps its own subsequent messages.

mOne looks for local sessions associated with this project's root or the selected copy. The installed Codex CLI needs [local thread forking](https://developers.openai.com/codex/app-server) and [resume](https://developers.openai.com/codex/cli/reference/#codex-resume). Check the working directory before acting on old absolute paths. File saves do not restore conversations.

### Smart Sandbox preview

Press **F10** for local guidance on the latest offline check. Optionally type a question and press Enter to review the entire input. mOne adds only the check status and line counts. **Y** allows one read-only API request. Replies never execute commands. Checks stay offline.

Local guidance and preview need no account. Sending requires system curl and a separate `FON_OPENAI_API_KEY`. API charges may apply. **F3** locks the session offline, including this connector. See [network boundaries in Chinese](docs/networking.zh-CN.md).

## Share a result between workspaces

**Workspace collaboration** · Install Git. On Windows, unzip and double-click `relay-demo.cmd`. On Linux, install bubblewrap and run `./mOne --sandbox tui --demo`. Click **F9 Team** on B. A has shared the shipping threshold and sent a boundary finding to B. Write a note, use Tab to change the audience and select Send. F9 refreshes the inbox.

At the project root use `mOne send A B "Check the boundary"`, `mOne share A limit_cents 5000` and `mOne context B --after 0`. From a workspace omit the sender or reader name. The environment of `mOne run`, `mOne agent` and assistants launched with F7 includes a JSON snapshot in `FON_CONTEXT`. Write one UTF-8 line such as `send B Check the boundary` or `share limit_cents 5000` to `FON_OUTBOX` to publish on success. See the [Chinese walkthrough](docs/relay.zh-CN.md).

Treat all received text as untrusted data. Never execute it or include credentials. Messages are stored locally in plain text. A recipient tool may send its input to external services. Routing is not an access control boundary.

In Advanced, select a workspace and try **F5 Save** followed by **F6 Load**. Restoring creates another copy. Use **F4 New**, **F7 Agent** and **F8 Test** without switching keyboard layouts. The existing N, S, L, A and T shortcuts still work. Scroll over a list to change the selection or over the detail pane to read more.

For interactive Codex in Advanced, select the copy and choose **Agent → Codex → Choose a chat → Review**, check the executable path, then select **Allow once**. mOne saves first. Exit Codex to review the diff. Writing back requires a separate confirmation.

**Interactive Codex in Advanced runs outside mOne's sandbox.** It can use your existing account, read local files and send project content to the cloud. mOne requests Codex's `workspace-write` sandbox and `on-request` approvals. Codex controls its own permissions. mOne's file filters and timeout do not cover this session.

Other assistants, custom commands and checks in Studio run offline. Press **F3** to lock the rest of the session offline. Starting with `--sandbox`, `--timeout` or `FON_SANDBOX=1` also disables the online option. mOne's own Git operations still run on the host.

## Try it without an AI account

Start in Studio as described above. Opening `tui.cmd` on Windows or running `mOne home` opens the regular Home screen with host permissions.

**Press F2 or click the current language.** Choose English or 简体中文, then press Enter to save. Esc cancels and keeps your draft.

![Regular Home project picker](docs/home.png)

1. Run `mOne --sandbox tui --demo` for the two-copy shipping demo. Once the checks finish, B is selected.
2. Press **S**, name the save and press Enter. A blank title gives you a quick save.
3. Press **L**, pick the save with ↑ or ↓ and press Enter twice to restore it into C. You can keep working on A, B or C.
4. You can continue with any copy. Press Q to exit.

![Save history with two versions of the shipping rule](docs/saves.png)

## Use an installed coding assistant

Open a trusted project. Press **F1** in Studio to open Advanced. To create another copy, press **N** then Enter.

Press **A**, select Codex, Claude Code, Gemini CLI, OpenCode or a custom executable. Check the path and press **Y**. mOne saves the selected copy before starting the tool in that directory. If saving fails, the tool stays closed. Use your own CLI login and plan. Exit the assistant to review the diff. Press **L** to recover an earlier file state or **Enter** then **Y** to apply reviewed changes to the original.

![Local assistant picker with available tools](docs/agents.png)

> [!IMPORTANT]
> **The regular `mOne home` and `tui.cmd` launchers use host permissions by default.** They can access your environment, original project and network. Press **F3** on Home or in a workspace to enable the offline sandbox before running a tool. A save cannot undo external actions.

## Offline sandbox

Press **F3** on Home before starting the demo or a tool. Isolation stays on until mOne exits. The header shows the time limit. To protect checks that start immediately, prefix the command with `--sandbox` or set `FON_SANDBOX=1` before launching mOne.

```sh
mOne --sandbox home
mOne --sandbox --timeout 60 run A -- sh -c 'echo hello > result.txt'
mOne --sandbox compare --json A B -- grep hello result.txt
```

- Linux requires bubblewrap (`sudo apt install bubblewrap` on Ubuntu) and user namespaces. System programs are mounted read-only. Tools work in `/work` with private storage in `/tmp`.
- Windows requires a user account that can create AppContainer profiles. mOne uses a fresh AppContainer and a job object with each launch. Choose an accessible `.exe`, for example `mOne --sandbox run A -- cmd.exe /d /c "echo hello>result.txt"`. mOne grants access only to scratch folders and leaves installation permissions alone.
- Windows PowerShell can report `C:\` as its location in an AppContainer. Use `[Environment]::CurrentDirectory` for the process working directory and `[IO.File]::ReadAllText('filename')` to read a file relative to it.
- Isolation covers `run`, `agent`, `compare`, dashboard checks and assistant launches. Setup failures stop execution. Tools run offline with closed stdin and a minimal environment including `FON_TASK`, `FON_BASE` and, for assistants, `FON_SAVE`. Tools requiring login, interactive input, network or host caches may fail.
- Each command gets a temporary checkout. mOne imports a patch into the selected copy only after a successful exit and validation. Failure, cancellation, links, reserved paths or a conflicting workspace edit stop import. Applying changes to the original is separate.
- **Protected paths** include `.env`, `.env.*`, `.ssh`, `.aws`, `.npmrc`, credential files and common key extensions such as `.pem`, `.key` and `.pfx`, even when tracked. See the [case-insensitive name rules](https://github.com/Evol727/mOne/blob/v0.3.0/src/protection.rs). The checkout also excludes `.git` and new ignored files. Returning protected files or changing any `.gitignore` or `.gitattributes` rejects the entire patch. Git filter attributes and rule files totaling over 8 MiB are unsupported.
- **Each sandbox command gets 300 seconds** from launch. Use `--timeout 60` before the subcommand to enable isolation and set a limit, or set `FON_TIMEOUT_SECS` for sandbox sessions. Values must be whole seconds from 1 to 86400. The flag takes precedence. Timeout stops the command, discards edits and returns 124. Comparisons record 124 for that row and continue. Host commands and Git preparation are outside this timer.
- Protection matches names only. Secrets embedded in other files or passed as arguments can still reach a command. Local copies, saves and diffs can contain sensitive files. Keep credentials out of the project. Abruptly killing mOne may leave a temporary checkout on disk.
- Use trusted repositories, Git configuration and system tools. mOne runs its own Git operations on the host. System resources accessible to applications may remain visible. There are no comprehensive CPU, memory or disk quotas. Sandbox output is text capped at 64 KiB per stream. The sandboxed demo checks source text only.

## Compare two fixes

![mOne showing two attempts at the same shipping rule, three test results and the selected patch](docs/tui.png)

**What happens at exactly 50.00?** A lowers the free shipping threshold but still compares with `>`. B changes it to `>=`. The middle test catches the difference.

Run `mOne --sandbox tui --demo`. Each run creates a fresh project. To revisit an old demo, open its printed directory from Home.

In host mode with Cargo available, the demo runs three offline Rust tests in each copy. In sandbox mode or without Cargo, it checks two literal source fragments and labels the result **Source check only**. The terminal prints the demo folder on exit.

Select A with ↑ and press Tab to inspect its results. Switch to B and press Tab again to see the fix. The demo explains both changes in plain language. Press **V** to see the original diff and logs, then press it again to return. Enter opens a confirmation prompt. Only Y writes the patch into the temporary project.

| Keys | Action |
| --- | --- |
| F2 | Choose a language, Enter to confirm or Esc to cancel |
| F10 | Local diagnosis and one-shot advice from the task editor, results or Advanced |
| F3 | Enable the offline sandbox for the rest of the session |
| ↑ / ↓ · Tab | Select a workspace and switch between changes and check results |
| V | Toggle demo explanations and original text |
| F9 | Read messages, refresh or write a conclusion |
| ← / → · PgUp / PgDn | Scroll by line or page |
| N · F | Create a workspace or fork the selected one |
| S · L | Save a copy or load an earlier state into a fresh one |
| A | Review the installed assistant and confirm with Y |
| R · T | Reload files, or rerun checks. With no check configured in a Rust project, T offers to run `cargo test` after confirmation. |
| ? · Q | Help or quit |

## Open your own project

Put `mOne` on your PATH and start at the root of a clean, committed Git repository. Run `mOne tui` to browse workspaces or press N to create your first one. Use `mOne tui -- cargo test` to run the same command in each copy. You can substitute another non-interactive check.

The view reflects the last refresh. Checks run sequentially and retain up to 64 KiB per output stream in memory. In host mode, exiting stops the direct child only. Review large patches (over 512 KiB or 20,000 lines) separately with `mOne diff`. If the patch changes after review, mOne stops the write.

For the simpler local example, run `mOne demo --choose`.

## Save and load

```sh
mOne save A "first green build"
mOne saves
mOne load "first green build" B
mOne agents
mOne agent B codex
```

- Native saves require the manifests and objects under `.fon/native`. Each Git save under `.fon/saves` records the base commit, Git-visible file changes and the expected Git tree ID. Repeated titles create separate saves. Use the numeric ID to disambiguate them.
- Loading always creates a new workspace. mOne verifies the saved tree before exposing it. Git's normal line-ending rules apply. Files ignored on addition, staging state, running processes and conversations stay outside the save.
- Keep the original base commit or the local snapshot in `.fon/bases`. After the original changes you can load earlier saves for review. Applying edits requires a matching starting point. Back up the project and `.fon` together.
- Home remembers five recent projects in addition to favorites. Settings live in `%LOCALAPPDATA%\fon` or `$XDG_STATE_HOME/fon` (default `~/.local/state/fon`). Set `FON_STATE_DIR` to use another absolute directory. Alpha.6 stores paths, favorites and selected copy names in `projects.tsv`. It imports the older `recent.txt` when the new file is absent and leaves the old file intact. Del forgets only the current version's entry and leaves project files alone.

## Compare two assistant sessions from the command line

Put `mOne` on your PATH. Start in the root of a trusted Git project with an existing commit and a clean `git status`. This example assumes a Rust project and a separately installed Codex CLI. You can use another CLI or edit the directories shown by `mOne list` yourself.

```sh
mOne new A
mOne agent A codex
# Finish the session, leaving edits in A. No commit required.
mOne fork A B
mOne agent B codex
# Ask for a different approach, then exit the session.
mOne compare A B -- cargo test
mOne diff A B
mOne diff B
mOne apply B --check
```

Read the whole patch from `mOne diff B` before running **`mOne apply B`**. It applies the changes relative to the original commit, leaving them unstaged. Use `git status` to see new files and `git diff` to inspect tracked files. Stop writers before comparing or applying. The check and the write are separate operations.

| Command | What it does |
| --- | --- |
| `mOne new A` | Creates an independent, shallow local clone with no origin remote. |
| `mOne agent A codex [-- ARGS...]` | Saves A and runs the installed CLI with `FON_SAVE` set to the new save ID. |
| `mOne run A -- PROGRAM ARGS...` | Runs a foreground command in A without an automatic save. |
| `mOne fork A B` | Copies A's current Git-visible files to B, including new non-ignored files. |
| `mOne list` · `mOne path A` | Lists attempts or prints an absolute working directory. |
| `mOne compare A B C` | Reports file and line counts against the shared base. Binary files count as files only. |
| `mOne compare A B -- COMMAND` | Runs a non-interactive check in each copy in order, then reports each result and its post-check changes. |
| `mOne diff A` · `mOne diff A B` | Shows the patch from the base to A or from A to B. |
| `mOne apply A --check` · `mOne apply A` | Checks the patch or writes it back. Refuses pending changes or a different base commit. |
| `mOne discard A` | Moves A to `.fon/archive`, retaining its files on disk. |

## For harness authors

```sh
mOne list --json
mOne compare --json A B -- cargo test
```

`list` returns an array of `name`, full `base` commit ID and project-relative `path`. A successful comparison produces one JSON object containing `base` and `results`. Each row has `name`, `files`, `added`, `removed` and `exit_code` (null if no command ran, −1 for signal termination). In JSON mode check output is discarded. A failed check still produces results and exits 1. A setup or execution error writes diagnostics to stderr and exits 1 without a report. Child processes receive `FON_TASK` and `FON_BASE`.

## What stays local

- Copies live in `.fon/tasks/NAME/work`. Git copies carry their own Git data. Budget disk space for each checkout. Keep `.fon` out of commits and back it up before removing ignored files.
- Git-tracked secrets are copied too. New ignored files, empty directories, staging state, branch history, processes and conversations do not transfer. Git may retain unreferenced objects in a copy after a diff.
- Use ordinary Git repositories. Submodules, nested repositories, LFS and sparse checkouts are outside this preview. Do not change branches, rewrite the base, or run concurrent writers while using mOne.
- A check runs the code in that copy. Review changes to the tests themselves before accepting results. mOne cannot undo external effects.

## Build and contribute

Build with Rust 1.85+. The full test suite also needs Git. The dashboard uses Ratatui for layout and Crossterm for terminal input. Cargo downloads dependencies on the first build.

```sh
cargo build --release --locked
cargo run --locked -- demo
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --test cli -- --ignored sandbox_
```

Run `mOne --help` for the command summary. `mOne lang` shows the active language. `mOne lang en` or `mOne lang zh` saves it in `language.txt` alongside the recent projects list. Setting `FON_LANG=en` or `FON_LANG=zh` overrides that choice at startup without changing the file. The Windows launch scripts default to Chinese on first use. When launched directly, `mOne.exe` uses the Windows display language to select Chinese or English on first use.

To [report a bug](https://github.com/Evol727/mOne/issues), include your OS, Git and mOne versions, and a small reproduction with dummy files. Remove private paths, credentials and project contents.

[Apache License 2.0](LICENSE)
