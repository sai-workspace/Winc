<p align="center">
  <img src="./crates/winc-app/assets/icon.svg" alt="winc" width="128" />
</p>

<h1 align="center">Winc (SAI Edition)</h1>

<p align="center">
  基于上游 <a href="https://github.com/DEEIX-AI/Winc">Winc</a> 构建的轻量高速桌面编辑器，原生集成 <code>sai</code> 多协议 AI Agent 工作区。
</p>

<p align="center">
  <a href="./README.md">English</a> | 简体中文
</p>

<p align="center">
  <code>GPL-3.0-or-later</code> · <code>Rust 2024</code> · <code>macOS | Linux | Windows</code> · <code>Agent: sai-core</code>
</p>

## 概述

本仓库（`sai-workspace/Winc`）基于 [DEEIX-AI/Winc](https://github.com/DEEIX-AI/Winc)（Rust + [CPUI](https://github.com/DEEIX-AI/cpui) 构建的高性能桌面编辑器），通过 `winc-agent` 薄适配层将 `sai-workspace/sai` 的 `sai-core` 无头内核与 `sai-server` 远程守护网关原生整合进桌面编辑界面。

在保留 Winc 毫秒级启动、大文件流畅编辑、Git、终端、SSH/WSL 远程与文档预览能力的同时，提供开箱即用的原生多后端 AI Agent 协作体验，并与 `sai` TUI、`sai-mobile` 移动端共享配置、会话与后台守护能力。

## 核心能力

### 1. 原生桌面 AI Agent 工作区（`winc-agent`）

| 方面 | 能力 |
| --- | --- |
| **多后端并发标签页** | 同时运行内置多协议内核（Anthropic / OpenAI / Gemini / DeepSeek / OpenRouter 等）与外部 ACP v1 后端（`agy`、`codex`、`claude`、`gemini`、`opencode` 及自定义命令），各标签页独立绑定工作区，与 `sai` 共用 `models.json`、`agent.json`、`acp.json` 拆分配置。 |
| **对话与上下文操控** | 支持流式卡片与折叠工作耗时栏、顶部粘性提示栏与跳转导览条、路径直达编辑器链接、文件/图片上传与内置可缩放旋转图片查看器、内联编辑历史用户消息并按分支重发（`/tree`）以及不打断当前回合的 `/btw` 旁路追问浮窗。 |
| **可视化内核控制台** | 内置供应商接入向导（`/connect`）、ACP 配置弹窗（`/acp-config`）、上下文窗口仪表盘（Treemap 占比、缓存统计、趋势折线与提示词/工具下钻，`/context`）、内置提示词编辑（`/prompt-config`）、双作用域记忆管理（`/memory`）、Skills 与 Jev 配置面板（`/skills`、`/jev`）、Code Mode JS 沙箱（`/codemode`）以及长程自主目标 HUD（`/goal`）。 |
| **Worker 与 Personal Bot** | 右上角 Worker HUD 与详情弹窗实时追踪并发 Worker；支持直接向守护进程 Worker 发消息、在独立子标签页打开 Bot Worker，并提供 `/bots`、`/inbox`、`/schedule` 桌面面板及内嵌 `sai-server` 远程网关对接 Web/移动端。 |

### 2. 编辑器基础能力（继承自上游 Winc）

| 方面 | 能力 |
| --- | --- |
| 编辑 | 多光标、查找替换、拆分窗格、系统输入法、GB 级文件中流畅滚动、交互式颜色选择器，以及可用于预览、文件树和 Git 日志的 Vim 模式 |
| 语法 | 常见编程语言、标记语言、数据和配置格式的高亮，以及不依赖语言服务器的跳转定义和查找用法 |
| LSP | 语言服务器协议支持：补全、悬停提示、诊断、内联提示、跳转定义、查找引用、重命名和代码操作，支持内置及项目级自定义服务器 |
| 格式化 | 调用 rustfmt、Prettier、Black、Ruff、gofmt 等外部工具格式化整个文件 |
| 预览 | 支持实时编辑、大纲、公式和 Mermaid 图的 Markdown 预览，以及图片、SVG、PDF 和 LaTeX（macOS 和 Windows；Linux 上预览 PDF 需安装 poppler-utils）、Word 文档、表格，随时切回源代码 |
| Git | 多仓库与工作树支持、并排差异（词级高亮）、在一个标签页中查看全部未提交的更改、暂存区或勾选提交、按块暂存、推送、含分支树与工作区对比的提交图、逐行追溯 |
| 项目 | 文件树、快速打开、遵循 `.gitignore` 与 `files.exclude` 的项目搜索，可在侧栏或对话框中使用，结果以列表或树形显示 |
| 终端 | 内置终端，支持拆分窗格、标签页组、独立浅/深色主题，自动加载项目内的 Python 虚拟环境；在 `.winc/run.json` 中保存运行配置，或在终端中直接运行当前的 Python、shell 脚本 |
| 远程 | SSH 远程：在 Linux、macOS 和 Windows 主机的目录中编辑、搜索、格式化、使用 Git 和终端；Windows 上可打开 WSL 发行版中的目录 |
| 插件 | 可扩展插件系统，支持自定义命令、主题、语言和语言服务器 |
| 界面 | 多套内置浅色和深色主题，支持用 JSON 文件自定义主题，完整的英文、简体中文和繁体中文界面 |
| 模块 | Git、终端、SSH 远程、LSP 和插件均可单独关闭；首次启动时在开始页设置外观、主题、语言和模块 |

有些语言服务器在保存时返回命令来修复问题或整理导入。要允许手动保存时执行特定命令，在用户设置中按服务器填写完整命令名，例如 `{"lsp":{"servers":{"dart":{"commandsOnSave":["dart.edit.fixAll","dart.edit.organizeImports"]}}}}`。请只允许可信的命令。Winc 将服务器通过协议请求的编辑限制在当前保存的文档中，但命令本身可能有其他副作用。项目设置不能授权，自动保存不执行这些命令。

在「设置 › 插件 › 浏览」中从 Winc 官方获取插件列表。安装时，Winc 从 GitHub 下载列表指定的提交，校验所选插件的文件，仅安装这个插件。通过列表安装的插件按收录版本检查更新。

手动安装时，在「添加插件」中选择 Git 地址、文件夹或 ZIP 压缩包。仓库中的插件位于 `plugins/<目录>/plugin.json`，可以选择仓库根目录、其中的 `plugins/` 目录或单个插件目录，也支持 GitHub 源码 ZIP。来源包含多个插件时，可选择需要安装的插件。从 Git 地址安装的插件按仓库默认分支检查更新，文件夹和 ZIP 安装通过重新安装新副本更新。

## 获取预编译版本

`sai-workspace/Winc` 通过独立 CI/Release 流程发布跨平台归档包（见 GitHub Releases）：

- **Linux**：`winc-linux-x86_64.tar.gz`、`winc-linux-aarch64.tar.gz`
- **Windows**：`winc-windows-x86_64.zip`（含 `winc.exe`、`winc-pty.exe`、`conpty.dll`、`OpenConsole.exe`）
- **macOS**：`winc-macos-arm64.tar.gz`、`winc-macos-x86_64.tar.gz`

## 命令行用法

```bash
winc .                      # 打开当前目录
winc -a .                   # 将当前目录添加到当前窗口
winc file.rs:12:5           # 打开文件并跳到指定的行和列
winc file.rs 12 5       # 行列号也可分开写，与已有文件或目录同名时优先按路径打开
winc --wait file            # 等待标签页关闭后再退出（如作为 Git 编辑器）
cargo build 2>&1 | winc -   # 读取标准输入
```

## 从源代码构建

本仓库依赖同级目录下的 `sai` 仓库（`Cargo.toml` 通过相对路径 `../sai/crates/sai-core` 与 `../sai/crates/sai-server` 引入），构建工具链由 `rust-toolchain.toml` 自动固定为 **Rust 1.99.1**。

```bash
# 1. 在同一父目录下并排克隆 Winc 与 sai
git clone git@github.com:sai-workspace/Winc.git
git clone git@github.com:sai-workspace/sai.git

# 2. 进入 Winc 构建并运行
cd Winc
cargo run --release                 # 构建并启动
cargo run --release -- <路径>        # 打开指定文件或目录
```

Linux 下构建 GUI 需预先安装系统开发依赖（以 Debian/Ubuntu 为例）：

```bash
sudo apt-get install -y build-essential pkg-config \
  libxkbcommon-dev libwayland-dev libx11-dev libxi-dev libxcursor-dev libxrandr-dev
```

## 开发与测试

```bash
# Agent 核心与桌面快照回归测试（与 sai-ci.yml 一致）
cargo clippy -p winc-config -p winc-agent -p winc-app --lib --tests --locked -- -D warnings
cargo test -p winc-agent --locked
cargo test -p winc-app --lib --locked -- snapshot::agent

# 全 workspace 检查与基准测试（macOS / Linux）
cargo xtask test
cargo xtask test --all
cargo xtask bench
```

Windows 下可使用 `cargo test --workspace --locked --no-fail-fast`。

### Crate 分层结构

| Crate | 职责 |
| --- | --- |
| `winc-agent` | Winc 桌面端 Agent 薄适配层，桥接 `sai-core`、`sai-server` 与 `winc-preview` 图片解码 |
| `winc-core` | 文本内核：位置换算、选区、编辑、撤销、光标移动（无 IO、无线程） |
| `winc-syntax` | 语法高亮：内置 `limn` 语法与运行时混合 DFA 语言定义 |
| `winc-search` | 项目搜索、`.gitignore` 与 `files.exclude` 过滤、后台搜索工作线程 |
| `winc-lsp` | 语言服务器协议客户端、服务生命周期与协议类型 |
| `winc-editor` | 文档、文件树、Git、格式化等编辑器逻辑 |
| `winc-vim` | Vim 模式按键解析与命令求值 |
| `winc-backend` / `winc-server` / `winc-watch` | 本机/远端文件系统抽象、SSH 远端服务进程与目录监视器 |
| `winc-preview` / `winc-typeset` / `winc-emoji` | 图片/SVG/Markdown/PDF/文档预览解码、排版与 Emoji 规则 |
| `winc-pty` | 终端 VT 仿真与伪终端辅助进程 |
| `winc-config` / `winc-i18n` / `winc-version` | 用户配置、Fluent 多语言文案与版本管理 |
| `winc-app` / `winc` / `xtask` | CPUI 桌面应用本体、可执行入口与开发自动化脚本 |

## 上游归属与开源许可

- 本项目基于 [DEEIX-AI/Winc](https://github.com/DEEIX-AI/Winc)（Copyright 2026 Chenyme and DEEIX AI）并遵循相同的 **[GPL-3.0-or-later](./LICENSE)** 许可协议发布；第三方组件与 CPUI 版权声明详见 [NOTICE](./NOTICE)。
- Agent 核心与网关能力由 `sai-workspace/sai` 提供（`sai-core` / `sai-server` 双重许可 `GPL-3.0-or-later OR AGPL-3.0-or-later`）。
