---
id: "10000000-0000-4000-8000-000000000003"
title: Architecture
icon: "🏗️"
cover: "linear-gradient(135deg, #134e4a 0%, #0f172a 100%)"
parent_id: null
tags:
  - reference
  - architecture
favorite: false
created_at: 1734700000000
updated_at: 1734700000000
---

# Architecture

Four layers, each one replaceable without touching the others.

## 1. Markdown SSOT

Every page is a `.md` file plus YAML frontmatter. The file is the truth. The app never becomes the only place your notes exist, and any file you add by hand shows up on the next scan.

## 2. SQLite FTS5 index

The index is derived, local, and rebuildable. It holds page metadata, links, and a full-text search table so search is instant even across thousands of files.

## 3. External-managed directory protection

Folders owned by external tooling are indexed but never structurally rewritten. The app will not rename files, strip unknown frontmatter keys, or drop sidecar stubs into them. Protected prefixes include `The-Praxis-Workspaces/`, `System/`, and `Skills/`.

## 4. Optional praxis-brain-d vector search

When a vector brain is running, pages are embedded and semantically searchable alongside keyword search. It is optional: with the brain offline, the vault still opens, edits, and searches normally.
