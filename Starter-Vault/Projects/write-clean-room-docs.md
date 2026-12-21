---
id: "30000000-0000-4000-8000-000000000002"
title: Write clean-room docs
icon: "📚"
cover: "linear-gradient(135deg, #0f766e 0%, #14b8a6 100%)"
parent_id: null
database_id: "20000000-0000-4000-8000-000000000001"
sort_key: "a1"
tags:
  - docs
  - spec
favorite: false
created_at: 1734700000000
updated_at: 1734700000000
properties:
  status: "Backlog"
  priority: "Medium"
  due: "2026-12-20"
  area:
    - Docs
  done: false
  link: "https://github.com/mackenzietsai/praxis-workstation/tree/main/docs"
---

# Write clean-room docs

Document the behavioral contract from the spec, not from any upstream source.

## Scope

- Storage model: `.md` files, frontmatter fields, database schema files
- Index: rebuild path, FTS5 tables, what is derived and what is canonical
- External-managed guard: which folders are read-only and why

## Ground rule

Every sentence must be written from observed behavior. If a behavior cannot be observed, it does not go in the doc yet.
