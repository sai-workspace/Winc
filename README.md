<p align="center">
  <img src="./crates/winc-app/assets/icon.svg" alt="winc" width="128" />
</p>

<h1 align="center">Winc (SAI Edition)</h1>

<p align="center">
  A lightweight, fast desktop editor based on upstream <a href="https://github.com/DEEIX-AI/Winc">Winc</a>, natively integrated with the <code>sai</code> multi-protocol AI Agent workspace.
</p>

<p align="center">
  English | <a href="./README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <code>GPL-3.0-or-later</code> · <code>Rust 2024</code> · <code>macOS | Linux | Windows</code> · <code>Agent: sai-core</code>
</p>

## Overview

This repository (`sai-workspace/Winc`) builds on [DEEIX-AI/Winc](https://github.com/DEEIX-AI/Winc)—a high-performance desktop editor written in Rust with [CPUI](https://github.com/DEEIX-AI/cpui)—and integrates the headless `sai-core` kernel and `sai-server` remote daemon gateway from `sai-workspace/sai` directly into the editor through the `winc-agent` facade crate.

It preserves Winc's fast cold start, gigabyte-scale file handling, Git tools, integrated terminal, SSH/WSL remote editing, and rich previews while adding a native multi-backend AI Agent workspace that shares configuration, sessions, and background daemon state with the `sai` TUI and `sai-mobile`.

## Features

### 1. Native Desktop AI Agent Workspace (`winc-agent`)

| Area | Capabilities |
| --- | --- |
| **Multi-Backend Concurrent Tabs** | Run the built-in multi-protocol kernel (Anthropic, OpenAI, Gemini, DeepSeek, OpenRouter, etc.) alongside external ACP v1 backends (`agy`, `codex`, `claude`, `gemini`, `opencode`, or custom commands). Each tab binds its own workspace and shares split `models.json`, `agent.json`, and `acp.json` configs with `sai`. |
| **Conversation & Context Controls** | Streaming tool cards and collapsible worked-duration bars, docked sticky prompt bar and overview jump rail, clickable file-path links into the editor, file/image uploads with a built-in zoom/pan/rotate image viewer, inline history message editing with tree-branch resend (`/tree`), and an ephemeral `/btw` side-question panel. |
| **Visual Kernel Consoles** | Provider connect wizard (`/connect`), ACP config modal (`/acp-config`), context window dashboard with treemap, cache stats, trend sparkline, and prompt/tool drill-down (`/context`), built-in prompt config (`/prompt-config`), dual-scope memory manager (`/memory`), Skills and Jev config panels (`/skills`, `/jev`), Code Mode JS sandbox (`/codemode`), and long-running goal HUD (`/goal`). |
| **Workers & Personal Bots** | Top-right Worker HUD and detail modal for live concurrent workers; send messages directly to daemon workers, open Bot workers in dedicated child tabs, manage `/bots`, `/inbox`, and `/schedule` panels, and connect web/mobile clients via the embedded `sai-server` remote gateway. |

### 2. Core Editor Capabilities (from Upstream Winc)

| Area | Capabilities |
| --- | --- |
| **Editing & Navigation** | Multiple cursors, find and replace, split panes, smooth scrolling in gigabyte-sized files, native IME support, file tree, quick open, `.gitignore`-aware project search, and Vim mode across editor, previews, file tree, and Git logs |
| **Syntax & Formatting** | Ahead-of-time compiled DFA syntax highlighting, lightweight no-LSP go-to-definition and find usages, LSP client (`winc-lsp`), and external formatting via rustfmt, Prettier, Black, Ruff, gofmt, etc. |
| **Rich Previews** | Markdown (with math and Mermaid), images, SVG, PDF, Word documents, and spreadsheets with smooth zoom/pan and one-click source switching |
| **Git, Terminal & Remote** | Side-by-side word-level diffs, hunk staging, line-level commits, commit graph, and blame; integrated split/tabbed terminal (`winc-pty`) with `.winc/run.json`; SSH remote editing/search/Git/terminal and WSL support on Windows |
| **Interface & Localization** | 16 built-in light and dark themes, custom JSON themes, and full English and Simplified Chinese UI |

## Prebuilt Downloads

`sai-workspace/Winc` publishes cross-platform archives via independent CI/Release workflows (see GitHub Releases):

- **Linux**: `winc-linux-x86_64.tar.gz`, `winc-linux-aarch64.tar.gz`
- **Windows**: `winc-windows-x86_64.zip` (includes `winc.exe`, `winc-pty.exe`, `conpty.dll`, `OpenConsole.exe`)
- **macOS**: `winc-macos-arm64.tar.gz`, `winc-macos-x86_64.tar.gz`

## Command Line

```bash
winc .                      # open the current folder
winc -a .                   # add the current folder to the current window
winc file.rs:12:5           # open a file at a line and column
winc --wait file            # wait until the tab closes (e.g., as the Git editor)
cargo build 2>&1 | winc -   # read standard input
```

## Building from Source

This repository depends on a sibling `sai` checkout (`Cargo.toml` references `../sai/crates/sai-core` and `../sai/crates/sai-server`). `rust-toolchain.toml` pins **Rust 1.99.1** automatically.

```bash
# 1. Clone Winc and sai side by side in the same parent directory
git clone git@github.com:sai-workspace/Winc.git
git clone git@github.com:sai-workspace/sai.git

# 2. Build and run Winc
cd Winc
cargo run --release                 # build and launch
cargo run --release -- <path>       # open a file or folder
```

On Linux (Debian/Ubuntu), install system GUI build dependencies first:

```bash
sudo apt-get install -y build-essential pkg-config \
  libxkbcommon-dev libwayland-dev libx11-dev libxi-dev libxcursor-dev libxrandr-dev
```

## Development & Testing

```bash
# Agent core and desktop snapshot regression suite (matching sai-ci.yml)
cargo clippy -p winc-config -p winc-agent -p winc-app --lib --tests --locked -- -D warnings
cargo test -p winc-agent --locked
cargo test -p winc-app --lib --locked -- snapshot::agent

# Workspace tests and benchmarks (macOS / Linux)
cargo xtask test
cargo xtask test --all
cargo xtask bench
```

On Windows, run `cargo test --workspace --locked --no-fail-fast`.

### Workspace Crates

| Crate | Responsibility |
| --- | --- |
| `winc-agent` | Desktop Agent facade bridging `sai-core`, `sai-server`, and `winc-preview` image decoding |
| `winc-core` | Headless text kernel: coordinates, selection, editing, undo, and cursor movement |
| `winc-syntax` | Syntax highlighting analysis |
| `winc-search` | High-performance local and remote search engine |
| `winc-lsp` | Language Server Protocol client and document sync |
| `winc-editor` | Headless editor logic: documents, tabs, file tree, Git, and formatting |
| `winc-vim` | Headless Vim mode key notation, command table, parsing, and evaluation |
| `winc-backend` / `winc-server` / `winc-watch` | Local/remote filesystem abstraction, SSH remote helper server, and directory watcher |
| `winc-preview` / `winc-typeset` / `winc-emoji` | Image/SVG/Markdown/PDF/document previews, typesetting, and emoji rules |
| `winc-pty` | Terminal VT emulation and PTY helper process |
| `winc-config` / `winc-i18n` / `winc-version` | Configuration files, Fluent localization bundles, and versioning |
| `winc-app` / `winc` / `xtask` | CPUI desktop application, executable entry point, and automation tasks |

## Upstream Attribution & License

- Derived from [DEEIX-AI/Winc](https://github.com/DEEIX-AI/Winc) (Copyright 2026 Chenyme and DEEIX AI) and licensed under **[GPL-3.0-or-later](./LICENSE)**. See [NOTICE](./NOTICE) for CPUI and third-party notices.
- Agent kernel and gateway capabilities are provided by `sai-workspace/sai` (`sai-core` and `sai-server` dual-licensed under `GPL-3.0-or-later OR AGPL-3.0-or-later`).
