# Fon OS

**让编程助手从同一份代码试两种改法，跑同一组测试，由你选择写回哪一份。**

[English](README.md) · [Windows x64 下载](https://github.com/Evol727/fon-os/releases/download/v0.1.0-alpha.2/fon-v0.1.0-alpha.2-windows-x86_64.zip) · [Linux x64 下载](https://github.com/Evol727/fon-os/releases/download/v0.1.0-alpha.2/fon-v0.1.0-alpha.2-linux-x86_64.tar.gz) · [预览版 v0.1.0-alpha.2](https://github.com/Evol727/fon-os/releases/tag/v0.1.0-alpha.2)

![两个包邮方案的代码差异和测试结果](docs/tui.zh-CN.png)

**满 50 元包邮，刚好 50 元算不算？** A 改了金额，却还在用 `>`。B 把它改成 `>=`。左边那条 50.00 元的测试就能看出区别。

## 打开可视化终端

1. 装好 Git，下载并解压对应平台的程序包。无需 AI 账号。
2. Windows 双击 **`tui.cmd`**。Linux 在解压目录运行 `FON_LANG=zh ./fon tui --demo`。
3. 按 ↑ 选 A，再按 Tab 看[失败日志](docs/tui-log.zh-CN.png)。按 ↓ 回到 B，按 Tab 查看修复。按 Enter 再按 Y，只会把修改写入临时示例项目。

有 Cargo 时，程序会离线运行三项 Rust 测试。没有 Cargo 时，界面会标注“仅检查源码文本”，用 Git 匹配两处代码，不编译执行。退出后可以在终端查看临时目录路径。

> [!IMPORTANT]
> **当前没有安全沙箱。** Fon 把工作目录分开。运行的程序仍然拥有你的权限，可以读环境变量、访问原项目和网络。只在可信项目里运行可信程序。

| 按键 | 操作 |
| --- | --- |
| ↑ / ↓、Tab | 选择副本、切换代码差异和测试输出 |
| ← / →、PgUp / PgDn | 按行或翻页查看 |
| N、F | 新建副本、从当前副本分叉 |
| R、T | 重新读取文件并清除旧结果、重新运行所有检查 |
| Enter、Y | 打开写回提示，再按 Y 才会写回。其他键取消 |
| ?、Q | 帮助、退出 |

查看自己的项目时，在项目根目录运行新编译的 `fon tui`。附上命令，例如 `fon tui -- cargo test`，会在每份副本中依次执行。界面显示上次读取的文件，外部修改后按 R 刷新。已查看的副本改动有变化、原项目有待提交内容时，Fon 会拒绝写回。

程序输出和错误各最多保留 64 KiB。退出时只会停止直接启动的检查进程。超过 512 KiB 或两万行的补丁请用 `fon diff` 单独审阅。

喜欢简单的文字演示，也可以双击 `demo.cmd` 或运行 `fon demo --choose`。

## 下一步想试什么？

我们正在考虑给工作区加上能命名的检查点，让你随时回到某一步的文件状态。这个功能仍在构想中。[欢迎分享你最希望在哪一步存档](https://github.com/Evol727/fon-os/issues)。

## 第一次用自己的项目

先选一个小的练习项目。它需要有至少一次 Git 提交，且 `git status` 没有待提交的改动。先在解压目录打开 PowerShell，记住程序位置。

```powershell
$fon = (Resolve-Path .\fon.exe).Path
$env:FON_LANG = 'zh'
```

用 `cd` 进入练习项目根目录，再执行下面两行。

```powershell
& $fon new A
& $fon path A
```

打开输出的文件夹，手动修改一个文件并保存。也可以用 `& $fon run A -- codex` 在副本中启动已经安装的 Codex。请让程序结束写入，退出会话后再继续。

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
- [compare.rs](src/compare.rs) 对各方案执行相同的检查并汇总结果。
- [git.rs](src/git.rs) 生成和应用补丁。
- [cli.rs](tests/cli.rs) 在临时项目里测试真实命令。

[Apache License 2.0](LICENSE)
