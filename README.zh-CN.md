# Fon OS

**先存档，再让 AI 动手。想换条路，就从存档开一个新副本。**

[English](README.md) · [Windows x64 下载](https://github.com/Evol727/fon-os/releases/download/v0.1.0-alpha.3/fon-v0.1.0-alpha.3-windows-x86_64.zip) · [Linux x64 下载](https://github.com/Evol727/fon-os/releases/download/v0.1.0-alpha.3/fon-v0.1.0-alpha.3-linux-x86_64.tar.gz) · [发行说明](https://github.com/Evol727/fon-os/releases/tag/v0.1.0-alpha.3) · [反馈](https://github.com/Evol727/fon-os/issues)

**v0.1.0-alpha.3 · 存档点** 是面向 Windows 和 Linux 的预览版。下载后可用 [SHA-256 校验文件](https://github.com/Evol727/fon-os/releases/download/v0.1.0-alpha.3/SHA256SUMS)核对程序包。

## 先试一次存档和读档

安装 Git，解压程序包。Windows 双击 **`tui.cmd`**，Linux 在解压目录运行 `./fon home`。

**按 F2 即可切换简体中文和 English。** 也可以在首页用方向键选中 **Language / 语言** 再按回车。切换时会保留正在输入的内容，下次打开会记住偏好。项目文件、存档名称和其他工具的输出保留原文。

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
> **当前没有安全沙箱。** 助手和测试程序能使用你的系统权限，读取环境变量、访问原项目和网络。请只运行可信程序。存档不能撤销程序在副本之外的操作。

## 试试两种包邮方案

![两个包邮方案的代码差异和测试结果](docs/tui.zh-CN.png)

**满 50 元包邮，刚好 50 元算不算？** A 改了金额，却还在用 `>`。B 把它改成 `>=`。左边那条 50.00 元的测试就能看出区别。

在首页按 D，或直接运行 `fon tui --demo`。按 ↑ 选 A，再按 Tab 看[失败日志](docs/tui-log.zh-CN.png)。按 ↓ 切回 B 查看修复。演示中写回只会更改临时项目。

有 Cargo 时，程序会离线运行三项 Rust 测试。没有 Cargo 时，界面会标注“仅检查源码文本”，用 Git 匹配两处代码。重新启动演示会生成新的临时项目。要继续原演示，可在退出时记下演示目录，再从首页打开这个目录。

| 按键 | 操作 |
| --- | --- |
| F2 | 在当前界面切换简体中文和英文 |
| ↑ / ↓、Tab | 选择副本、切换代码差异和测试输出 |
| ← / →、PgUp / PgDn | 按行或翻页查看 |
| N、F | 新建副本、从当前副本分叉 |
| S、L | 保存当前进度、从历史存档恢复到新副本 |
| A | 选择助手，确认后自动存档并启动 |
| R、T | 重新读取文件并清除旧结果、重新运行所有检查 |
| Enter、Y | 打开写回提示，再按 Y 才会写回。其他键取消 |
| ?、Q | 帮助、退出 |

查看自己的项目时，在项目根目录运行新编译的 `fon tui`。附上命令，例如 `fon tui -- cargo test`，会在每份副本中依次执行。界面显示上次读取的文件，外部修改后按 R 刷新。已查看的副本改动有变化、原项目有待提交内容时，Fon 会拒绝写回。

程序输出和错误各最多保留 64 KiB。退出时只会停止直接启动的检查进程。超过 512 KiB 或两万行的补丁请用 `fon diff` 单独审阅。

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

首页最多保留五个最近项目路径。选中后按 Del 只会移除记录。记录保存在 Windows 的 `%LOCALAPPDATA%\fon\recent.txt` 或 Linux 的 `$XDG_STATE_HOME/fon/recent.txt`，后者默认使用 `~/.local/state`。可用 `FON_STATE_DIR` 指定记录目录。

## 从命令行比较两种方案

`fon lang` 显示当前语言。`fon lang en` 和 `fon lang zh` 分别保存英文和简体中文偏好，保存在最近项目记录旁的 `language.txt` 中。Windows 启动脚本首次默认中文。手动设置的环境变量 `FON_LANG` 会在启动时优先使用，不会改写已保存的偏好。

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
- [compare.rs](src/compare.rs) 对各方案执行相同的检查并汇总结果。
- [git.rs](src/git.rs) 生成和应用补丁。
- [cli.rs](tests/cli.rs) 在临时项目里测试真实命令。

[Apache License 2.0](LICENSE)
