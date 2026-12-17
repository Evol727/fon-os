# Fon OS

**从一半的工作分出两个方案，用同一条命令测试，自己选择要留下的改动。**

[English](README.md) · [下载预览版](https://github.com/Evol727/fon-os/releases/tag/v0.1.0-alpha.1) · [版本记录](CHANGELOG.md)

Fon 是用 Rust 写的本地命令行工具。它给编程助手一份独立的 Git 项目副本。做到一半，想试另一个办法，随时可以把当前文件复制到 B，保留 A 继续比较。无需先提交 A。

比如商店规定满 50 元包邮，程序以分为单位计价。下面这次测试中，A 漏掉了刚好 50 元的订单。B 只改了一行，测试就通过了。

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

> [!IMPORTANT]
> **当前没有安全沙箱。** Fon 把工作目录分开。运行的程序仍然拥有你的权限，可以读环境变量、访问原项目和网络。只在可信项目里运行可信程序。

## 第一次试用

1. 准备好 Git，下载 [Windows x64 压缩包](https://github.com/Evol727/fon-os/releases/download/v0.1.0-alpha.1/fon-v0.1.0-alpha.1-windows-x86_64.zip) 并完整解压。无需安装 Rust。
2. 双击 `demo.cmd`。程序会在系统临时目录新建一个小项目，使用预设改动，执行真实的 Git 检查。无需 AI 账号。
3. 看表格中的 FAIL（失败）和 PASS（通过）。输入 A 或 B 并按回车，选中的修改只会写回这个示例项目。直接按回车就保持原样。

演示结束后，窗口里的路径可以用来查看文件。每次运行会留下一个独立的临时目录。

Linux x64 用户可以解压 [Linux 版](https://github.com/Evol727/fon-os/releases/download/v0.1.0-alpha.1/fon-v0.1.0-alpha.1-linux-x86_64.tar.gz)，在解压目录运行 `FON_LANG=zh ./fon demo --choose`。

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

`dev.cmd` 优先使用项目内已有的 Rust 工具，也可以调用系统 Cargo。项目没有第三方 Rust 依赖。

- [main.rs](src/main.rs) 接收命令并显示结果。
- [workspace.rs](src/workspace.rs) 管理副本的创建、分叉和写回。
- [compare.rs](src/compare.rs) 对各方案执行相同的检查并汇总结果。
- [git.rs](src/git.rs) 生成和应用补丁。
- [cli.rs](tests/cli.rs) 在临时项目里测试真实命令。

[Apache License 2.0](LICENSE)
