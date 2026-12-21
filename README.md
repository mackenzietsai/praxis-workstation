# Praxis Workstation

A fast, local-first, Markdown-SSOT Notion-style workspace in a single Rust binary with an embedded Svelte 5 UI.

Praxis Workstation edits plain `.md` files with YAML frontmatter directly on disk. The embedded SQLite database is an ephemeral, rebuildable search index (FTS5), not a second source of truth. Your notes stay readable, diffable, and portable.

## Features

- **Markdown single source of truth** — every page is a `.md` file with YAML frontmatter on disk. SQLite FTS5 is an ephemeral index that can be deleted and rebuilt at any time.
- **External-managed directory protection** — trees such as `System/`, `Skills/`, and `The-Praxis-Workspaces/` are indexed and watchable but never structurally rewritten: no filename UUID suffixes, no frontmatter stripping, no stub files.
- **Database views** — Table, Gallery, Board, List, and Calendar views over rows stored as Markdown files.
- **Rich editor** — TipTap editor with slash commands, headings, task lists, toggles, callouts, code blocks, tables, columns, and mentions.
- **KaTeX math** — inline `$...$` and display `$$...$$` math blocks.
- **Mermaid diagrams** — fenced `mermaid` blocks render as diagrams.
- **Tabs & split view** — browser-style tabs with per-tab back/forward history and persistent restoration.
- **Emoji icons & gradient covers** — emoji icon picker and gradient cover presets with reposition support.
- **Collapsible backlinks** — compact backlinks panel beneath the page header.
- **Copy link & copy local path** — copy the `/p/:id` web link, or copy the absolute local `.md` path for agent prompts.
- **Optional semantic search** — optional integration with `praxis-brain-d` for vector-based semantic search across the vault.

## Quickstart

### One-liner install (runs in the background, survives closing Terminal)

```bash
curl -fsSL https://raw.githubusercontent.com/mackenzietsai/praxis-workstation/main/scripts/install.sh | bash
```

This downloads the binary to `~/.local/bin/praxis-workstation`, removes the macOS browser-download flag (because the open-source binary isn't Apple-notarized), seeds `~/PraxisVault` with `Starter-Vault` if empty, starts a persistent background service (`launchd` on macOS, `nohup` on Linux), and serves **http://127.0.0.1:3240**. Closing Terminal will **not** stop it.

Customize with env vars:

```bash
PRAXIS_VAULT=~/my-notes PRAXIS_PORT=3240 curl -fsSL https://raw.githubusercontent.com/mackenzietsai/praxis-workstation/main/scripts/install.sh | bash
```

Stop anytime (macOS): `launchctl bootout gui/$(id -u)/io.praxis.workstation`

### Option A — Download a binary manually

Download the latest `praxis-workstation` release binary for your platform, make it executable, and run it against a vault directory:

```bash
chmod +x praxis-workstation
xattr -d com.apple.quarantine praxis-workstation 2>/dev/null || true   # macOS only
nohup ./praxis-workstation --vault ./Starter-Vault >/tmp/praxis-workstation.log 2>&1 </dev/null &
```

### Option B — Build from source

Requires Rust (stable) and Node.js 20+.

```bash
./build.sh && ./run.sh
```

`build.sh` builds the Svelte 5 UI in `web/` and then compiles the Rust binary. `run.sh` starts the server at **http://127.0.0.1:3240** with a `Starter-Vault` auto-seeded on first launch.

### CLI flags

| Flag | Default | Description |
| --- | --- | --- |
| `--vault <PATH>` | `./Starter-Vault` | Vault root directory. Created and seeded on first run if missing. |
| `--port <PORT>` | `3240` | HTTP port to listen on. |
| `--bind <ADDR>` | `127.0.0.1` | Bind address. Use `0.0.0.0` or a Tailscale address to expose over a private network. |
| `--brain-url <URL>` | unset | Optional `praxis-brain-d` endpoint for semantic vector search. |

`run.sh` also reads `PRAXIS_VAULT`, `PRAXIS_PORT`, and `PRAXIS_BIND` from the environment.

## 繁體中文快速開始

Praxis Workstation 是一個以 Markdown 為唯一真實來源（SSOT）的本地優先 Notion 風格工作區：單一 Rust 執行檔內嵌 Svelte 5 前端，直接編輯磁碟上的 `.md` 加 YAML frontmatter，SQLite FTS5 只是可隨時重建的暫時索引。

```bash
# 一行安裝＋背景常駐（關掉 Terminal 也不會停）
curl -fsSL https://raw.githubusercontent.com/mackenzietsai/praxis-workstation/main/scripts/install.sh | bash

# 停止背景服務（macOS）
launchctl bootout gui/$(id -u)/io.praxis.workstation

# 從原始碼建置（需要 Rust stable 與 Node.js 20+）
./build.sh && ./run.sh
```

預設開啟 **http://127.0.0.1:3240**，首次啟動會自動產生 `Starter-Vault`。

常用參數：

- `--vault <PATH>`：vault 根目錄（預設 `./Starter-Vault`）
- `--port <PORT>`：連接埠（預設 `3240`）
- `--bind <ADDR>`：綁定位址（預設 `127.0.0.1`）
- `--brain-url <URL>`：選填，連接 `praxis-brain-d` 以啟用語意向量搜尋

`System/`、`Skills/`、`The-Praxis-Workspaces/` 屬於外部管理目錄：系統只索引與監看，不會改寫檔名、frontmatter 或建立空 stub 檔。

## Repository layout

```text
praxis-workstation/
├── src/              Rust server (axum + SQLite FTS5 index)
├── web/              Svelte 5 UI (built and embedded into the binary)
├── praxis-brain-d/   Optional semantic vector search service
├── scripts/          Repository checks (license guard, etc.)
├── docs/             Behavioral and schema specifications
├── Starter-Vault/    Auto-seeded starter vault
├── build.sh          Build web UI + Rust binary
└── run.sh            Run the binary with local defaults
```

## License

MIT License. See [LICENSE](LICENSE).
