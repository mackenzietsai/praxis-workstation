---
id: "30000000-0000-4000-8000-000000000005"
title: Connect vector brain
icon: "🧠"
cover: "linear-gradient(135deg, #312e81 0%, #6366f1 100%)"
parent_id: null
database_id: "20000000-0000-4000-8000-000000000001"
sort_key: "a4"
tags:
  - brain
  - search
favorite: false
created_at: 1734700000000
updated_at: 1734700000000
properties:
  status: "Backlog"
  priority: "Low"
  due: "2026-12-28"
  area:
    - Research
    - Engineering
  done: false
  link: "https://github.com/mackenzietsai/praxis-workstation"
---

# Connect vector brain

Wire `praxis-brain-d` in as an optional semantic search layer beside FTS5.

## Design constraints

- The brain is optional. Vault opens, edits, and searches with it offline.
- Keyword search stays authoritative for exact matches.
- Embedding state is derived data and can be rebuilt from the `.md` files.

## Open question

What chunk size keeps a whole note retrievable without turning each row into a paragraph fragment?
