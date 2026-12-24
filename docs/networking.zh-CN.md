# mOne 工作台的联网权限

## mOne 工作台

首页在本机匹配文件夹名、顶层文件名和 README 开头的内容。输入需求和切换候选项目时不会调用模型。请先核对真实路径，再决定是否允许助手执行本轮任务。

工作台按 **F7** 可选择 ChatGPT 登录、mOne 隔离运行 (API) 或本地检查。只有检测到对应工具才会显示在线选项。助手选择和本轮联网授权互相独立。按 **F3** 会请求停止当前任务，并锁定离线直到退出。退出或读档无法撤回已经发送的内容和已消耗的额度。

### 使用本机 ChatGPT 登录

检测到本机 Codex 后，工作台优先显示这个选项。Windows 先查桌面应用附带的客户端，再查 PATH 中的 `codex.exe`。Linux 查找 PATH 中的 `codex`。请核对确认页的程序路径，只使用可信安装。打开项目本身不会启动 Codex。

按回车查看需求和数据范围，按 **Y** 授权本轮。mOne 检查副本是否变化并自动存档，导出临时工作目录，再调用本机 `codex login status`。只有检测到 ChatGPT 登录才会将需求通过标准输入交给 [Codex 非交互模式](https://developers.openai.com/codex/noninteractive)。该模式使用 [ChatGPT 登录](https://developers.openai.com/codex/auth) 对应的额度。mOne 不需要复制登录文件，也不会自动切换到 API 模式。登录失效时请先在 Codex 中重新登录，再回到成果页按 **C** 重试。

**边界**　这个客户端在 mOne 离线沙箱之外运行。mOne 请求 `workspace-write`，关闭命令网络、网页搜索和子任务，使用临时会话，跳过用户的 `config.toml`。Windows 请求 Codex 的[原生沙箱](https://developers.openai.com/codex/windows/)，请先完成本机配置。命令的实际权限和文件访问由 Codex 管理，可能读取临时目录之外的文件。代码、说明和命令输出可能发往 OpenAI。只打开可信项目，先移除不能发送的内容。文件快照无法撤销外部操作。

每轮重新确认，默认超时 300 秒。只有正常完成并通过目录校验后，mOne 才将修改导入当前副本。工作台根据实际文件差异显示成果，检查在离线沙箱中独立执行。写回原项目还需 **回车 → Y**。F6 只在当前工作台内附带上次回复的前 2000 字，切换助手会清除该上下文。接续历史对话可使用高级工具。

### 可选的 mOne 隔离模式 (API)

**「Codex · mOne 隔离运行 (API)」** 使用 Linux bubblewrap。Windows 版通过本机 WSL 2 的 Ubuntu 运行随包提供的 Linux 版 mOne。首次使用前双击解压目录内的 `setup-codex.cmd`，按 Y 从官方 npm 下载 `@openai/codex@0.179.0-linux-x64`。脚本先核对 SHA-512，再把 Codex、bubblewrap 和 rg 放入 `linux` 子目录。重开 mOne 后生效。此步骤不需要 API 密钥，不会全局安装程序。下载或验证失败时，请重新解压到空目录再试。工作目录是临时导出的副本。系统目录只读，用户目录和临时目录每轮重建。原项目、其他副本、桌面登录、历史会话和用户配置不挂载。普通项目检查仍使用 Windows AppContainer 或 Linux bubblewrap，且不导入检查生成的文件。

**授权范围**。回车后请核对提示词、程序、模型和副本，按 Y 才启动。F6 可以选择附带本次工作台内上次回复的前 2000 字，或从空白上下文开始。Codex 也可能把项目代码、项目说明和命令输出发给模型。密钥格式和敏感文件名检查不能保证拦下所有隐私信息。请使用可信项目，移除不能发给模型的数据。

**模型请求**。Codex 的 [Responses 提供方](https://developers.openai.com/codex/config-reference/) 指向隔离环境内部的临时回环地址。项目命令不具备直接联网权限。宿主 mOne 在独立管道收到请求后校验模型和输入类型，重建请求体，忽略自定义头和目标地址，排除托管工具。系统 curl 只向 `https://api.openai.com/v1/responses` 发送 HTTPS 请求，禁用代理、重定向和自动重试。只在宿主端使用 `FON_OPENAI_API_KEY`，不会复用桌面登录。API 单独计费。

每轮最多 12 次 `gpt-5.4-mini` 请求。单次请求体上限约 2 MiB，回复上限 256 KiB，单次连接器请求限时 30 秒，整轮默认 300 秒。每次最多请求 8192 个输出 token。长任务可能超过上限。回复先在宿主端缓冲，再返回沙箱。工作台只在助手正常结束、目录校验通过、目标副本未变化后导入文件，写回原项目仍需单独确认。

**停止**。Esc 请求停止，F3 禁止后续联网直到退出。已经发出的数据和费用不能撤销。缺少密钥、工具、WSL 或隔离能力会停止，工作台不会自动启动外部助手。可继续本地检查和存读档。WSL 的启动本身可能有延迟。隔离不限制全部 CPU、内存或磁盘消耗，宿主的 Git 操作和系统工具仍需要信任。

| 入口 | 工作环境 | 联网 |
| --- | --- | --- |
| 工作台的 ChatGPT 登录 | 本机 Codex 权限，临时文件副本 | 每轮授权，使用 ChatGPT 额度 |
| 工作台的隔离版 Codex | 临时副本和离线网络命名空间 | 每轮确认，由宿主转发模型请求 |
| 工作台 F10 | 本地诊断 | 另行授权一次只读提问 |
| 高级工具的交互式 Codex | 本机 CLI，使用本机登录和会话 | 明确选择并确认后，在 mOne 沙箱外运行 |
| 工作台 F3 后或显式要求沙箱 | 离线 | 不提供模型转发和外部登录 |
| 普通 `mOne home`、未指定沙箱的 `mOne agent` | 宿主权限 | 由用户启动的工具决定 |

## 打包本地预览

本机登录模式可直接运行 `.\scripts\package.ps1 -Preview`。另需带上 API 隔离工具时，Windows x64 使用 PowerShell 7.4、Rust 的 `x86_64-unknown-linux-musl` 目标和以下命令。需要已安装 WSL 2 和名为 `Ubuntu` 的发行版。项目和程序需在 WSL 默认挂载的本机盘符上。脚本校验包的 SHA-512，仅解包所需文件。没有全局安装步骤。

```powershell
New-Item -ItemType Directory -Force -Path target
npm.cmd pack @openai/codex@0.179.0-linux-x64 --ignore-scripts --pack-destination target
.\scripts\package.ps1 -Preview -CodexArchive .\target\openai-codex-0.179.0-linux-x64.tgz
```

保留生成目录里的 `linux` 文件夹和 `mOne.exe`。不传 `-CodexArchive` 可生成不含隔离版 Codex 的轻量预览。Linux 直接运行原生 mOne，需要 PATH 中可执行的原生 Codex 和 bwrap，不能只提供 npm 启动脚本。

## 高级工具 F7 在副本里使用本机 Codex

高级工具的交互式助手列表只允许内置的 Codex 请求本次联网。自定义程序即便名为 codex，也走离线流程。启动前再次解析程序路径，路径变化、取消确认或自动存档失败就停止。路径检查无法证明程序来源，用户仍需信任本机安装和项目。退出助手后，mOne 重新读取副本，写回原项目要单独确认。

选中 Codex 后，mOne 在 `CODEX_HOME` 或用户目录的 `.codex` 中按日期查找最近 1024 份本地会话文件。它解析每个文件的首行元数据和标题索引，只列出工作目录对应原项目根目录或本副本的用户会话。已归档、后台任务、其他副本以及早于同名副本重建的记录会跳过。跨设备、目录改名、旧版格式或不共享本地记录时可能没有匹配项。找不到时可以按 R 刷新或 N 选择新对话。

接入原项目时，授权和自动存档成功后，mOne 通过 [Codex 本地服务的 thread/fork](https://developers.openai.com/codex/app-server) 为副本创建独立会话。这个短时进程使用只读请求，不启动模型对话。mOne 核对来源、编号和工作目录，确认进程退出后，再用 [resume](https://developers.openai.com/codex/cli/reference/#codex-resume) 打开副本里的会话。已有副本对话可直接继续。若创建后启动中断，按 F7 查看是否已有「继续副本」。

高级工具中的交互式启动不自动发送提示词。mOne 不将聊天正文写入项目或存档。第一次接入保留当时的历史，之后双方各自继续。旧对话中的绝对路径仍然可能指向原项目。Codex 如询问是否信任文件夹，请先核对路径是否落在当前副本内。

联网时 mOne 向 Codex 请求 `workspace-write` 和 `on-request`，显式关闭其工作区沙箱命令的网络并清空附加可写目录配置。实际执行和额外授权由 Codex 管理，详见 [Codex 配置参考](https://developers.openai.com/codex/config-reference/)。请核对任何扩大权限的请求。

Codex 可能读取本机文件、使用已登录的账号并上传项目内容。离线沙箱的敏感路径过滤和超时不适用于它。存档可以恢复快照中的项目文件，不能撤回已经发送的数据、外部操作或费用。

## F10 智能沙箱的只读问答

**先试本地诊断。** 在任务页、成果页或高级工具的副本上按 F10。mOne 根据当前页面对应的检查结果，区分未测试、通过、失败、超时、可能缺少离线依赖和检查出错。只检查空白字符时会明确标出未运行测试。这个过程不启动 Codex，也不请求网络。按 F3 可以将整个工作台锁定离线直到退出。

**需要模型建议时。** 在 F10 填写最多 160 字的问题，也可留空使用默认问题。回车后检查将发出的全文。自动附带的信息仅有检查类别及增删行数。mOne 不附加源码、文件名、路径、原始日志、协作消息或历史对话。不要手工粘贴敏感信息，关键字检查只能拦截部分凭据。显示不全时无法发送。

**连接设置。** 发送需要系统自带的 curl 和启动 mOne 时可用的环境变量 `FON_OPENAI_API_KEY`。请通过可信的凭据管理工具注入密钥，避免写入项目、启动脚本或命令历史。mOne 启动 Git、项目命令和编程助手时移除这个变量。F7 的 Codex 登录与这项可选的 API 服务分开。未配置时仍可体验本地诊断和预览。

**仅授权一次。** 只有确认页按 Y 才向 `https://api.openai.com/v1/responses` 发送一次请求，使用 [GPT-5.4 mini](https://developers.openai.com/api/docs/models/gpt-5.4-mini)，最多输出 1024 个 token，可能产生 API 费用。连接器不跟随跳转、不自动重试、不读取项目配置和系统代理设置。请求使用 `store: false`，具体保留政策见 [OpenAI 数据说明](https://developers.openai.com/api/docs/guides/your-data)。

30 秒超时，Esc 取消等待，F3 中止并锁定离线。已发出的内容和费用无法撤回。回复只显示为文字，模型不能借此执行命令、读取或写入文件。项目检查仍走 mOne 离线沙箱，失败时不会回退到宿主运行。设置目录里的 `last-request.tsv` 只保留最近一次可发送预览的明确允许或取消决定、时间和服务地址，不记录密钥、问题或回复。

当前尚未支持把完整的交互式编程助手放进这个只读通道。F7 和 F10 的授权彼此独立。
