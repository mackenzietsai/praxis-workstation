---
id: "10000000-0000-4000-8000-000000000001"
title: Welcome
icon: "👋"
cover: "linear-gradient(135deg, #1e293b 0%, #334155 50%, #475569 100%)"
parent_id: null
tags:
  - start-here
  - guide
favorite: true
created_at: 1734700000000
updated_at: 1734700000000
---

# Welcome to Praxis Workstation

This vault is a **Markdown single source of truth**. Every page you write here lives as a plain `.md` file on disk, with YAML frontmatter holding its identity and metadata. The SQLite index is disposable — delete it and rebuild, the vault is still complete.

## The core loop

- **Read** — open any `.md` file in any editor. No lock-in, no opaque database.
- **Write** — edit here or in the app. Both sides read the same file.
- **Find** — full-text search runs on SQLite FTS5 over the live files.

## Shortcuts

- `Cmd/Ctrl + K` — jump to any page, or create one on the spot.
- `/` — open the slash menu inside the editor for headings, lists, code blocks, math, callouts, and more.

## Databases

A folder containing `_database.yaml` becomes a database. Each `.md` file in that folder is a row, with `database_id`, `sort_key`, and `properties` in its frontmatter. Try the **Projects** database — switch between the table, gallery, board, list, and calendar views.

## Explore

- [[Math & Diagrams]] — KaTeX formulas and a Mermaid diagram.
- [[Projects]] — a live database with typed properties and multiple views.
- [[Architecture]] — how the vault, the index, and the optional vector brain fit together.
