# Praxis Workstation — Clean-Room Behavioral & Schema Specification

> Status: Living behavioral specification (`v1.0`, 2026-12-20).  
> Purpose: Document the **observed behavior, data contracts, and architectural invariants** of **Praxis Workstation** using zero copied `AGPL-3.0-or-later` source code, so future greenfield Rust/UI components can be implemented independently under a permissive license (`MIT` / `Apache-2.0`).

---

## 1. Licensing Boundary & Scope

| Layer | Current Status | License Status |
|---|---|---|
| `praxis-brain-d/` (`12` `.rs` files, `4,312` LOC) | 100% original Praxis OS code | First-party (`MIT` / proprietary eligible) |
| `src/lib/math/katex.ts` | Minimal clean-room wrapper over `katex` (`MIT`) | First-party (`MIT` eligible) |
| `docs/clean-room-spec.md` | Pure behavioral & schema specification | First-party (`MIT` eligible) |
| Pruned `thought-desk-praxis` fork (`chore/prune-agpl-bloat`) | Unused cloud/sync/cowork/assistant/publish/export modules removed; upstream fork remains private | **`AGPL-3.0-or-later`** (retains upstream lineage until greenfield rewrite) |

**Non-negotiable honesty rule:** Removing dead modules and renaming the application to **Praxis Workstation** does **not** relicense remaining upstream-derived code. A future `MIT`/proprietary release requires reimplementing remaining modules strictly from this behavioral specification without copying upstream source lines.

---

## 2. Canonical Storage Model (Markdown Single Source of Truth)

### 2.1 On-Disk Directory Layout (`The-Praxis-Universe`)

```text
The-Praxis-Universe/
├── Mack-Dashboard/         # Notes, Notion-migrated pages, databases, attachments
├── System/                 # Canonical agent system instructions (SOUL.md, USER.md, The-System.md)
├── Skills/                 # Canonical agent skill tree (SKILL.md + resources)
└── The-Praxis-Workspaces/  # Lightweight pointer/index mirrors to external agent workspaces
```

- External heavy workspace storage (e.g., `/Volumes/TEKQ SSD 1TB/The-Praxis-Workspaces/The-Architect-Workspace/`) stays on external SSD and links into the universe without duplicating gigabytes onto M1 internal storage.
- Multi-device sync uses **Resilio Sync** (Phase 1) with two independent shares (`The-Praxis-Universe` and `The-Praxis-Workspaces`) plus `.sync/IgnoreList` exclusions for build artifacts and caches.

### 2.2 Markdown File & Frontmatter Contract

- **Canonical owner:** The `.md` file on disk is the sole source of truth. The embedded SQLite database is an **ephemeral index and query accelerator** that can be rebuilt from Markdown files.
- **Standard page frontmatter (YAML):**
  - `id`: Stable UUID string (generated on creation; never encoded into filenames of externally managed trees).
  - `title`: Display title string (UTF-8).
  - `icon`: Emoji string or `notion-svg:<name>` reference.
  - `cover`: Relative asset path, `https://` URL, or gradient token; optional `cover_y` float (`0..1`).
  - `parent_id`: Optional parent page/database UUID.
  - `tags`: String array.
  - `favorite`: Boolean or timestamp (`0` = not favorited).
  - `full_width`: Boolean.
  - `created_at` / `updated_at`: Epoch milliseconds (`i64`).
- **Database row frontmatter:** Extends page frontmatter with:
  - `database_id`: Parent database UUID.
  - `properties`: Key-value map matching the parent database schema's property IDs or canonical names.
  - `sort_key`: Lexicographic fractional-index string.

### 2.3 External-Managed Guard Contract (`is_external_managed_rel`)

Trees owned by external agents or tooling (`System/`, `Skills/`, `The-Praxis-Workspaces/`) are **read/index-only for structural rewrites**:

1. Never rename files to append `__<uuid>` suffixes.
2. Never overwrite or strip existing YAML frontmatter keys (e.g., `name`, `description`, `terms`, `version`).
3. Never materialize empty sidecar stub `.md` files inside externally managed directories.
4. File watcher (`notify` crate) reads changes, updates the SQLite FTS/metadata index, and broadcasts `td-md-changed` with `{ pageId }` to connected web clients without rewriting the file back to disk.

---

## 3. Database Engine Behavioral Contract

### 3.1 Schema Entities

- **Database:** `id`, `title`, `description`, `properties[]`, `views[]`, `templates[]`, `automations[]`, `page_layout`.
- **Property Types:** `title`, `text`, `number`, `select`, `multiSelect`, `status`, `date` (start/end/time/timezone), `checkbox`, `url`, `email`, `phone`, `files`, `relation` (single/dual target DB), `rollup`, `formula`, `tags`, `course`, `createdAt`, `updatedAt`.
- **View Types:** `table`, `board`, `gallery` (card preview: cover / first image / files property / none; card size; fit media; card layout), `list`, `calendar`, `timeline`, `chart`, `form` (local-only submission; web publishing removed).
- **Multi-Source Linked Databases:** One inline `databaseBlock` may reference multiple source databases with unified view tabs, per-view filters, sorts, groupings, property visibility (including `title` reorderability), and load limits.

### 3.2 Page & Layout Interactions

- **Customize Layout (`page_layout`):** Configurable property order, per-property visibility (`always_show`, `hide_when_empty`, `always_hide`), section placement (top / side panel / hidden), and compact vs expanded styling.
- **Relation Picker:** Modal/popover querying the target database live, displaying selected pills, supporting instant search, add/remove, and click-through navigation.
- **Deep Links & Path Copy:**
  - Web URL route: `/p/<page_id>` (Tailscale HTTPS origin + `/p/<page_id>`).
  - Local file path copy: returns canonical absolute `.md` path for agent prompts.
- **Templates:** Any row can be marked `template: true` and instantiated into a new row preserving body blocks and default properties.
- **Undo / Redo:** Per-database command stack scoped away from active text inputs (`Ctrl/Cmd+Z`, `Ctrl/Cmd+Y`, `Ctrl/Cmd+Shift+Z`).

---

## 4. Editor & Block Behavioral Contract

### 4.1 Supported Blocks

- Basic: `paragraph`, `heading` (1–4), `bulletList`, `orderedList`, `taskList`, `toggle` (`details`), `blockquote`, `callout`, `codeBlock` (syntax highlighting via `lowlight`), `horizontalRule`.
- Layout: `columns` / `column` (multi-column flex layout with drag handles and gutter hover controls).
- Rich: `table` (header row/col, resize, contextual menu), `image` (local asset serving + remote URLs), `fileBlock`, `mermaid` diagram block, `databaseBlock` (inline linked DB view), `mention` (`page` / `file`).
- Math (`mathBlock` & inline math):
  - Markdown serialization: display `$$...$$` / `\[...\]`, inline `$...$`.
  - Rendering contract (`src/lib/math/katex.ts`, MIT wrapper over `katex`):
    - `loadKatex()` → lazy-imports `katex` + `katex/dist/katex.min.css`.
    - `katexLoaded()` → boolean readiness check.
    - `renderMath(tex, display)` → HTML string (`throwOnError: false`, `strict: 'ignore'`, `trust: false`).
    - `mathError(tex, display)` → error string or `null` (`throwOnError: true`).
    - `mathHTML(tex, display)` → HTML string with error fallback preserving raw LaTeX text.
  - Required for `109` live files inside `Mack-Dashboard/`.

### 4.2 Navigation & Shell

- Browser-style tabs (`TabStrip`) with independent back/forward history per tab and persistent tab restoration.
- Split view (`SplitPane`) with resizable divider.
- Center peek modal for database rows and linked pages.
- Backlinks rendered in a compact collapsible button beneath the page icon/header (matching Notion placement).
- Cover photo controls: Add Cover, Change Cover, Reposition (`cover_y`), Remove Cover (no image-gen LLM button wired).
- Icon picker: unified list combining Emoji and Notion-style SVG icons with transparent background and scale-to-fit sizing.
- No desktop window control buttons (`WindowControls`) rendered in WebUI mode.
- Branding: user-facing app title and header read **`Praxis Workstation`**; runtime compatibility IDs (`thought-desk`, `ai.praxis.thought-desk-web`, ports `:3230` and `:8465`) remain stable.

---

## 5. Pruned Modules & Future Clean-Room Replacement Specs

Removed from this branch (`chore/prune-agpl-bloat`):

- Cloud backends & marketing: `server/`, `server-rust/`, `supabase/`, `site/`, `marketing/`, `bench/`.
- Built-in sync/cloud: `src-tauri/src/sync*`, `src/lib/sync/`, `src/lib/cloud/`, `Sync*` UI components.
- Built-in AI assistant & billing: `src-tauri/src/chats.rs`, `src-tauri/src/memory.rs`, `src/lib/assistant/`, `AssistantView`, `ProSheet`.
- Built-in cowork/friends/account: `src-tauri/src/cowork.rs`, `src/lib/cowork.svelte.ts`, `src/lib/friends.svelte.ts`, `src/lib/account.svelte.ts`, `FriendsView`, `LiveSheet`, `InviteSheet`, `AccountSheet`.
- Web publish / reminders / legacy exports: `publish*`, `forms-web*`, `reminders*`, `pdf.rs`, `stress.rs`, `docx.ts`, `omml.ts`, `WindowControls.svelte`.

### 5.1 Future Teamspace / Shared Page Spec (Clean-Room Design)

- **State layer:** CRDT document engine using permissive libraries (`yjs` MIT or `automerge` MIT) decoupled from the local `.md` writer.
- **Transport:** Lightweight Rust WebSocket relay (`axum` + `tokio-tungstenite`, MIT/Apache-2.0) running over **Tailscale** (zero third-party cloud relay).
- **Access control:** Explicit per-page / per-folder ACL manifest signed by owner Tailscale identity.
- **Persistence:** Periodic CRDT snapshot checkpoint flushed cleanly into canonical Markdown + YAML frontmatter on idle.

### 5.2 Future Custom AI Adapter Spec (Clean-Room Design)

- **Integration:** Direct **MCP** / HTTP bridge to **Hermes**, **Antigravity**, and **`praxis-brain-d`** (`:8495` over Tailscale).
- **Capabilities:** Semantic vector search across `The-Praxis-Universe`, hierarchy-aware skill loading, cited page editing directly on `.md` files (never creating shadow DB copies).
- **Zero vendor billing:** No embedded third-party API keys, Polar checkout, or Pro subscription gates inside the workstation binary.

---

## 6. Permitted Dependency Allowlist (Greenfield Rewrite Target)

| Area | Allowed Permissive Dependencies | License |
|---|---|---|
| Backend HTTP / WS / Async | `axum`, `tokio`, `tower-http`, `serde`, `serde_yaml`, `notify`, `rusqlite` | MIT / Apache-2.0 |
| Vector & Search Index | `praxis-brain-d` (SQLite + FTS5 + HNSW/vector embeddings) | First-party |
| Frontend Framework | `svelte`, `vite`, `typescript` | MIT / Apache-2.0 |
| Editor Core | `@tiptap/*`, `prosemirror-*`, `lowlight`, `marked`, `mermaid` | MIT |
| Math Rendering | `katex` | MIT |
| Graph Layout | `d3-force` | ISC |
| Future CRDT Collaboration | `yjs` or `automerge` | MIT |

**Rejected from future greenfield core:** `AGPL-*`, `GPL-*`, proprietary cloud SDKs (`@clerk/*`, `@supabase/*`), and unused Word/PDF generators.
