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
| **编辑与导航** | 多光标、查找替换、拆分窗格、GB 级文件流畅滚动、系统输入法、文件树、快速打开、遵循 `.gitignore` 的全局搜索，以及支持预览/文件树/Git 日志的 Vim 模式 |
| **语法与格式化** | 预编译 DFA 语法高亮、轻量无 LSP 跳转定义与查找用法、LSP 客户端（`winc-lsp`），并支持调用 rustfmt、Prettier、Black、Ruff、gofmt 等外部格式化工具 |
| **富媒体预览** | Markdown（含公式与 Mermaid）、图片、SVG、PDF、Word 文档、表格预览与缩放平移，随时切回源码 |
| **Git、终端与远程** | 并排词级 Diff、按块暂存、按行提交、提交图、Blame；内置多窗格终端（`winc-pty`）与 `.winc/run.json`；SSH 远程编辑/搜索/Git/终端与 Windows WSL 支持 |
| **界面与本地化** | 16 套内置浅色/深色主题与 JSON 自定义主题、完整英文与简体中文界面 |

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
| `winc-syntax` | 语法高亮分析 |
| `winc-search` | 本地与远端共用的高性能搜索核心 |
| `winc-lsp` | 语言服务器客户端与文档同步 |
| `winc-editor` | 文档、标签、文件树、Git、格式化等无界面编辑器逻辑 |
| `winc-vim` | Vim 模式按键解析与命令求值 |
| `winc-backend` / `winc-server` / `winc-watch` | 本机/远端文件系统抽象、SSH 远端服务进程与目录监视器 |
| `winc-preview` / `winc-typeset` / `winc-emoji` | 图片/SVG/Markdown/PDF/文档预览解码、排版与 Emoji 规则 |
| `winc-pty` | 终端 VT 仿真与伪终端辅助进程 |
| `winc-config` / `winc-i18n` / `winc-version` | 用户配置、Fluent 多语言文案与版本管理 |
| `winc-app` / `winc` / `xtask` | CPUI 桌面应用本体、可执行入口与开发自动化脚本 |

## 上游归属与开源许可

- 本项目基于 [DEEIX-AI/Winc](https://github.com/DEEIX-AI/Winc)（Copyright 2026 Chenyme and DEEIX AI）并遵循相同的 **[GPL-3.0-or-later](./LICENSE)** 许可协议发布；第三方组件与 CPUI 版权声明详见 [NOTICE](./NOTICE)。
- Agent 核心与网关能力由 `sai-workspace/sai` 提供（`sai-core` / `sai-server` 双重许可 `GPL-3.0-or-later OR AGPL-3.0-or-later`）。
