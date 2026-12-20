# Fon OS

**先存档，再让 AI 动手。用离线沙箱运行检查，随时从存档开一个新副本。**

[English](README.md) · [Windows x64 下载](https://github.com/Evol727/fon-os/releases/download/v0.1.0-alpha.6/fon-v0.1.0-alpha.6-windows-x86_64.zip) · [Linux x64 下载](https://github.com/Evol727/fon-os/releases/download/v0.1.0-alpha.6/fon-v0.1.0-alpha.6-linux-x86_64.tar.gz) · [发行说明](https://github.com/Evol727/fon-os/releases/tag/v0.1.0-alpha.6) · [反馈](https://github.com/Evol727/fon-os/issues)

**v0.1.0-alpha.6 · 继续上次工作** 是面向 Windows 和 Linux 的预览版。下载后可用 [SHA-256 校验文件](https://github.com/Evol727/fon-os/releases/download/v0.1.0-alpha.6/SHA256SUMS)核对程序包。

## 开始使用工作台

安装 Git，下载上方对应平台的压缩包并解压。在解压目录打开终端，Windows 运行 `.\fon.exe studio`，Linux 安装 bubblewrap 后运行 `./fon studio`。使用预编译包无需安装 Rust。

如果希望单独保留 Windows 体验版，可用 PowerShell 7.4 或更新版本运行 `.\scripts\package.ps1 -Preview`。脚本会重新编译，核对程序和关键命令，在 `dist` 下生成新目录。用该目录里的 `fon.exe studio` 启动。脚本不会改动桌面图标或发布文件。

1. **先试一次读档。** 首页按 **D** 进入包邮演示，选中 B，按 **F6** 查看时间线。按 **Tab** 定位到「AI 动手前 · 本地模拟」，两次回车创建 C。C 是修改前的文件，B 的改动还在。模拟使用本地脚本，无需 AI 账号。
2. **检查环境。** 首页点 **F1 环境检查**，查看 Git、Codex 和离线沙箱的基础条件，按 **R** 重新检测。Fon 只查找助手程序，不会登录。Windows 会尝试创建并释放临时 AppContainer 配置，Linux 检查 bubblewrap 和用户命名空间设置。每次运行时仍要实际建立隔离。
3. **继续上次工作。** 按 **P** 打开可信项目，按 **F4** 创建 A。退出重开后，点击「继续」回到上次选中的副本。首页点星号或按 **F** 收藏，**Del** 移除记录。项目搬家后打开旧记录，可粘贴新位置并确认。演示不替换上次项目。「继续」只打开文件视图，不重启助手、不重跑检查，也不沿用联网授权。
4. **回到助手修改前。** 从 **F7** 启动助手前会自动存档，失败就停止。**F6** 按本机时间从新到旧列出各副本的存档。**Tab** 跳到当前副本最近一次助手启动前，回车核对新副本名，再回车读档。旧版存档保留标题并标为「旧版」，仍可手动选择。写回原项目始终需要另外确认。

### 在副本里接着聊

在工作台选中 A，按 **F7 → Codex → 回车**。第一次选「接入原项目」，按标题、时间和编号尾段核对要带过来的对话。按回车查看启动信息，确认后选择「仅允许本次」。下次选「继续副本」，就能接着 A 自己的进度聊。**N** 选空白对话，**R** 刷新。原来的对话保留，两边的后续消息分别记录。

Fon 只查找当前项目根目录和本副本对应的本机记录。需要支持[本地会话分叉](https://developers.openai.com/codex/app-server)和 [resume](https://developers.openai.com/codex/cli/reference/#codex-resume) 的 Codex CLI。历史里的绝对路径仍可能指向原项目，执行操作前请核对当前目录。存档只恢复项目文件。

### 智能沙箱预览

选中副本按 **F10**。本地诊断会根据最近的检查结果提示下一步。想进一步提问时，输入问题，回车核对发给 OpenAI 的全文。Fon 只附加检查状态和增删行数。**Y** 授权一次，回复仅供阅读。项目命令继续在离线沙箱中运行。

本地诊断和预览无需账号。在线提问单独使用系统 curl 和环境变量 `FON_OPENAI_API_KEY`，可能产生 API 费用。**F3** 锁定离线后仍可看本地诊断。详见[联网范围和限制](docs/networking.zh-CN.md)。

## 工作区协作

### 两个助手怎么交接工作

先安装 Git。Windows 用户解压后双击 **[relay-demo.cmd](relay-demo.cmd)**，无需安装 Rust。Linux 用户安装 bubblewrap 后运行 `./fon --sandbox tui --demo`。等检查结束，选中 **B**，点 **F9 协作**。A 把包邮门槛 5000 分写进共享记忆，又单独告诉 B，恰好 50 元的订单仍会收运费。B 从共享记忆读取数字来生成自己的方案。整个演示使用临时项目，不需要联网或登录 AI。

点「写结论」默认更新当前副本的项目共享笔记。按 **Tab** 切换为指定副本，输入一条结论后点「发送」。切到接收方，按 **F9** 即可查看。已经打开协作面板时，再按 F9 刷新。

只有明确发送的内容才会记入协作记录。下次启动助手时，Fon 自动提供消息和共享记忆快照。助手需要支持读取这些数据，运行中的聊天不会自动插入新指令。详见[命令、脚本与安全边界](docs/relay.zh-CN.md)。

### 常用操作

运行 `fon studio` 打开工作台。单击首页的「体验包邮演示」，等检查结束后点「存档」，输入标题或直接确认。点「读档」，选择记录并确认新副本名称。原副本会保留。

| 操作 | 按钮和功能键 | 字母快捷键 |
| --- | --- | --- |
| 新建副本 | F4 | N |
| 存档 | F5 | S |
| 读档到新副本 | F6 | L |
| 选择助手 | F7 | A |
| 重新检查 | F8 | T |

中文输入法正在组词时，直接点按钮或按功能键即可。列表内滚轮切换选中项，详情区滚轮滚动正文。点击上方标签切换改动和日志。点「Esc 首页」返回项目列表。

**在工作台里用 Codex**　打开可信且已提交的 Git 项目，点「新建」并确认，再点「助手」→「Codex」→「选择对话」→「核对」。核对程序路径和副本。只有选择「仅允许本次」且自动存档成功，才会启动联网 Codex。退出助手后查看差异。写回原项目需要另行确认。

**权限范围**　联网 Codex 在 Fon 的离线沙箱外使用本机账号，可能读取本机文件并把项目内容发送到云端。Fon 请求 Codex 使用 `workspace-write` 和 `on-request`，实际权限由 Codex 管理。Fon 的敏感路径过滤和超时限制不覆盖这次会话。首次使用时 Codex 可能要求你确认是否信任文件夹，只信任自己了解的项目。

工作台里的其他助手、自定义程序和检查仍在离线沙箱内。按 **F3** 会关闭本次工作台的联网选项直到退出。显式使用 `--sandbox`、`--timeout` 或 `FON_SANDBOX=1` 启动也会保持纯离线。Fon 自己的 Git 管理操作仍在本机执行。[联网权限设计](docs/networking.zh-CN.md)

## 先试一次存档和读档

建议先按上面的步骤启动工作台。Windows 双击 `tui.cmd` 或 Linux 运行 `./fon home` 会打开默认使用本机权限的普通首页。

**在 alpha.6 中按 F2 或点击右上角语言名称。** 用方向键或鼠标选中「简体中文」或「English」，回车确认并记住偏好。Esc 取消，已经输入的内容会保留。

![Fon 项目首页](docs/home.zh-CN.png)

1. 按 **D** 进入临时演示。无需 AI 账号。等检查结束，默认选中方案 B。
2. 按 **S**，输入“第一次通过”，按回车。也可以留空快速保存。
3. 按 **L**，用上下键选择存档。回车查看新副本名称，再按回车接受默认名 C。
4. A、B 和新建的 C 都能继续使用。按 Esc 返回首页，按 Q 退出。

![按 L 浏览各个副本的存档](docs/saves.zh-CN.png)

## 让助手在自己的项目里工作

1. 选择一个可信的本地 Git 项目。新建副本前，要有至少一次提交，且没有待提交的改动。
2. 在首页浏览目录，或按 **P** 粘贴路径。Windows 也可以把文件夹拖到 `tui.cmd` 上。按 **N** 再回车，创建副本 A。
3. 按 **A**，选择本机已安装的 Codex、Claude Code、Gemini CLI、OpenCode，或指定自定义程序。回车查看程序路径，**Y** 确认。Fon 先自动存档，成功后才会启动助手。登录和费用由所选工具决定。
4. 直接在助手中输入任务。退出助手后，Fon 会重新读取副本的代码差异。按 **L** 可以找回启动前的进度。Rust 项目可按 **T** 再按 Y，依次运行各副本的 `cargo test`。
5. 检查过改动后，按 **Enter** 再按 **Y** 才会写回原项目。写回不会自动提交。

![选择已安装的助手](docs/agents.zh-CN.png)

> [!IMPORTANT]
> **普通入口 `fon home`、`tui.cmd` 默认使用宿主权限。** 助手和测试可以读取环境变量、访问原项目和网络。运行离线工具前，可在首页或工作区按 **F3** 开启安全沙箱。存档不能撤销外部操作。

## 离线安全沙箱

在首页先按 **F3**，再按 **D** 体验。沙箱会保持开启直到退出 Fon，界面会显示每次运行的时限。若检查在启动时自动执行，请在子命令前加 `--sandbox`，或提前设置环境变量 `FON_SANDBOX=1`。

```powershell
fon --sandbox home
fon --sandbox --timeout 60 run A -- cmd.exe /d /c "echo hello>result.txt"
fon --sandbox compare --json A B -- findstr.exe /L hello result.txt
```

- Windows 使用 AppContainer 和作业对象，需要能创建用户级 AppContainer 配置。请选择容器有权加载的 `.exe`。Fon 只给临时目录授权，不会为工具放宽安装目录的访问权限。
- Windows PowerShell 在容器里可能将当前位置显示为 `C:\`。脚本可用 `[Environment]::CurrentDirectory` 获取实际工作目录，用 `[IO.File]::ReadAllText('文件名')` 读取文件。
- Linux 需要安装 bubblewrap（Ubuntu 可用 `sudo apt install bubblewrap`）并允许用户命名空间。可以试试 `fon --sandbox run A -- sh -c 'echo hello > result.txt'`。系统程序目录只读，工作目录为 `/work`，临时目录为 `/tmp`。
- `run`、`agent`、`compare`、终端界面的助手和测试都使用同一规则。沙箱启动失败会停止执行。沙箱不联网，不接收交互输入，不传入本机登录凭据和任意环境变量。程序仍能读取 `FON_TASK`、`FON_BASE`，助手还会得到 `FON_SAVE`。需要联网、交互登录或依赖本机缓存的工具可能无法运行。
- 每次命令都在临时目录运行。命令成功后，Fon 会校验文件，再将改动带回选中的副本。命令失败、取消、出现链接或保留路径、检测到副本被同时修改，都会放弃导入。写回原项目仍需另行确认。
- **敏感路径保护**会排除 `.env`、`.env.*`、`.ssh`、`.aws`、`.npmrc`、常见凭据文件和 `.pem`、`.key`、`.pfx` 等密钥文件，即使它们已被 Git 跟踪。具体见[文件名匹配规则](https://github.com/Evol727/fon-os/blob/v0.1.0-alpha.6/src/protection.rs)。此外还排除 `.git` 和新增的忽略文件。沙箱内创建受保护的路径，或改动任何目录里的 `.gitignore`、`.gitattributes`，整次改动都不会导入。暂不支持 Git 过滤器属性，以及合计超过 8 MiB 的 Git 规则文件。
- **每条沙箱命令从启动起默认限时 300 秒**。在子命令前加 `--timeout 60` 就会开启沙箱并改为 60 秒。也可以用环境变量 `FON_TIMEOUT_SECS` 设置沙箱时限。只接受 1 到 86400 的整数秒，命令行参数优先。超时后停止执行，放弃改动并返回 124。比较多个副本时，该行记录 124，后续副本继续运行。宿主模式和 Git 准备阶段不计时。
- 保护规则按名称匹配。写在其他文件内容或命令参数里的密钥仍可能被读取。本机副本、存档和差异也可能包含敏感文件，请把凭据放在项目外。强行关闭 Fon 可能在磁盘上留下临时副本。
- 请使用可信的原仓库、Git 配置和系统工具。Fon 的 Git 操作在宿主上执行。系统对应用开放的资源仍可能可读，沙箱没有完整的 CPU、内存或磁盘配额。命令输出按文本处理，标准输出和错误各保留前 64 KiB。沙箱演示仅检查源码文本。

## 试试两种包邮方案

![两个包邮方案的代码差异和测试结果](docs/tui.zh-CN.png)

**满 50 元包邮，刚好 50 元算不算？** A 改了金额，却还在用 `>`。B 把它改成 `>=`。左边那条 50.00 元的测试就能看出区别。

在首页按 **D**，或直接运行 `fon tui --demo`。按 **↑** 选 A，它漏掉了刚好 50 元的订单。按 **↓** 切回 B，看看它怎样修好这个问题。演示中写回只会更改临时项目。

按 **Tab** 在改动和检查结果之间切换。演示默认用文字解释示例，按 **V** 可查看原始代码差异和日志，再按一次返回说明。

普通模式下，安装了 Cargo 就会离线运行三项 Rust 测试。沙箱模式下或没有 Cargo 时，演示仅检查源码中的两处条件，界面会标注“仅检查源码文本”。重新启动演示会生成新的临时项目。要继续原演示，可在退出时记下演示目录，再从首页打开这个目录。

| 按键 | 操作 |
| --- | --- |
| F2 | 选择语言，回车确认，Esc 取消 |
| F10 | 智能沙箱的本地诊断和单次问答（alpha.6 工作台） |
| F3 | 开启离线沙箱，直到退出本次会话 |
| ↑ / ↓、Tab | 选择副本、切换改动和检查结果 |
| V | 在演示说明和原文之间切换 |
| F9 | 查看协作消息、刷新或写结论 |
| ← / →、PgUp / PgDn | 按行或翻页查看 |
| N、F | 新建副本、从当前副本分叉 |
| S、L | 保存当前进度、从历史存档恢复到新副本 |
| A | 选择助手，确认后自动存档并启动 |
| R、T | 重新读取文件并清除旧结果、重新运行所有检查 |
| Enter、Y | 打开写回提示，再按 Y 才会写回。其他键取消 |
| ?、Q | 帮助、退出 |

查看自己的项目时，在项目根目录运行新编译的 `fon tui`。附上命令，例如 `fon tui -- cargo test`，会在每份副本中依次执行。界面显示上次读取的文件，外部修改后按 R 刷新。已查看的副本改动有变化、原项目有待提交内容时，Fon 会拒绝写回。

程序输出和错误各最多保留 64 KiB。未开启沙箱时，退出只会停止直接启动的检查进程。超过 512 KiB 或两万行的补丁请用 `fon diff` 单独审阅。

喜欢简单的文字演示，也可以双击 `demo.cmd` 或运行 `fon demo --choose`。

## 存档保留了什么

存档保存在原项目的 `.fon/saves`，包括起始提交编号和 Git 能看到的文件改动。文本按 Git 的换行规则处理。新建的忽略文件、暂存状态、对话、运行中的进程都不在存档中。不要把它当作独立备份，读档需要原仓库仍可读取起始提交。清理忽略文件前请备份 `.fon`。

读档会校验恢复的文件内容，只在成功后显示新副本。原项目已经切换提交或有未提交改动时，仍可读档查看，写回会被阻止。重名存档分别保留，可按编号选择。

```sh
fon save A "登录完成"
fon saves
fon load "登录完成" B
fon agents
fon agent B codex
```

首页保留五个最近的非收藏项目，收藏单独保留。记录目录在 Windows 为 `%LOCALAPPDATA%\fon`，在 Linux 为 `$XDG_STATE_HOME/fon`，后者默认使用 `~/.local/state/fon`。可用 `FON_STATE_DIR` 指定其他绝对路径。alpha.6 使用 `projects.tsv` 保存路径、收藏标志和选中的副本名。首次读取时兼容 alpha.5 的 `recent.txt`，不改写旧文件。Del 仅移除当前版本的记录，项目文件不受影响。

## 从命令行比较两种方案

`fon lang` 显示当前语言。`fon lang en` 和 `fon lang zh` 分别保存英文和简体中文偏好，保存在最近项目记录旁的 `language.txt` 中。Windows 启动脚本首次默认中文。直接启动 `fon.exe` 时，若未设置偏好，会根据 Windows 显示语言选择中文或英文。手动设置的环境变量 `FON_LANG` 会在启动时优先使用，不会改写已保存的偏好。

先选一个小的练习项目。它需要有至少一次 Git 提交，且 `git status` 没有待提交的改动。先在解压目录打开 PowerShell，记住程序位置。

```powershell
$fon = (Resolve-Path .\fon.exe).Path
```

用 `cd` 进入练习项目根目录，再执行下面两行。

```powershell
& $fon new A
& $fon path A
```

打开输出的文件夹，手动修改一个文件并保存。也可以用 `& $fon agent A codex` 在副本中自动存档并启动已经安装的 Codex。普通的 `fon run` 命令不会自动存档。请让程序结束写入，退出会话后再继续。

```powershell
& $fon fork A B
& $fon list
```

B 已带上 A 的改动。打开 B 的目录，试另一种修改。回到原项目根目录比较两个方案。

```powershell
& $fon compare A B
& $fon diff A B
& $fon diff B
& $fon apply B --check
```

- `compare` 列出相对起点的改动量。对 Rust 项目，可用 `& $fon compare A B -- cargo test` 依次测试两份副本。检查失败也会继续测试下一份。
- `diff A B` 只看从 A 到 B 有哪些变化。**`diff B` 才是写回前要检查的全部改动**。同时检查测试本身有没有被修改。
- `apply B --check` 只检查。决定采用 B 后，执行 `& $fon apply B`，再用 `git status` 看新增文件，用 `git diff` 看原文件的改动。Fon 不自动暂存或提交。
- 原项目出现待提交改动或切换了提交，Fon 会停止写回。检查和写入分两步进行，请勿同时编辑。
- `& $fon discard A` 会把 A 移到 `.fon/archive`，仍占用磁盘。当前副本保存在 `.fon/tasks/名称/work`。请勿提交 `.fon`，清理被 Git 忽略的文件前先备份。

## 当前限制

每份副本都是独立的浅克隆，不保留原仓库的远程连接。已被 Git 跟踪的密钥也会复制，请留意。分叉和写回只传递 Git 可见的文件改动。新增且被忽略的文件、空目录、暂存状态、提交历史、运行中的进程和 AI 对话不会跟着过去。外部操作无法撤销。

目前面向普通 Git 项目。子模块、嵌套仓库、Git LFS 和稀疏检出不在支持范围。请保持起点不变，避免在同一份副本里并发写入。

要接入自己的 Harness，可以用 `fon list --json` 和 `fon compare --json A B -- cargo test`。字段和退出码见[英文说明](README.md#for-harness-authors)。

## 读第一段 Rust 代码

下载源码后，先打开 [src/demo.rs](src/demo.rs)，改一句欢迎提示。用 Git 和 Rust 1.85 或更新版本在源码目录执行以下命令。

```powershell
.\dev.cmd build --release --locked
.\demo.cmd
```

`dev.cmd` 优先使用项目内已有的 Rust 工具，也可以调用系统 Cargo。终端界面使用 Ratatui 排版，用 Crossterm 读取按键。首次编译需要下载依赖。

- [main.rs](src/main.rs) 接收命令并显示结果。
- [tui](src/tui) 处理按键、运行检查和绘制终端面板。
- [workspace.rs](src/workspace.rs) 管理副本的创建、分叉和写回。
- [save.rs](src/save.rs) 保存文件改动，恢复到新副本并核验内容。
- [agent.rs](src/agent.rs) 查找编程助手并在运行前存档。
- [sandbox.rs](src/sandbox.rs) 隔离命令，校验临时文件并导入补丁。
- [compare.rs](src/compare.rs) 对各方案执行相同的检查并汇总结果。
- [git.rs](src/git.rs) 生成和应用补丁。
- [cli.rs](tests/cli.rs) 在临时项目里测试真实命令。

[Apache License 2.0](LICENSE)
