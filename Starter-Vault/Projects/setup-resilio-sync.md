---
id: "30000000-0000-4000-8000-000000000004"
title: Set up Resilio Sync
icon: "🔄"
cover: "linear-gradient(135deg, #9a3412 0%, #f59e0b 100%)"
parent_id: null
database_id: "20000000-0000-4000-8000-000000000001"
sort_key: "a3"
tags:
  - sync
  - infra
favorite: false
created_at: 1734700000000
updated_at: 1734700000000
properties:
  status: "In Progress"
  priority: "High"
  due: "2026-12-24"
  area:
    - Engineering
  done: false
  link: "https://www.resilio.com/sync/"
---

# Set up Resilio Sync

Sync the vault across machines without a third-party cloud drive.

## Steps

- [x] Share the vault folder read-write between M1 and the laptop
- [ ] Add `.sync/IgnoreList` entries for `target/`, `node_modules/`, `*.db*`
- [ ] Confirm a conflict copy never overwrites a `.md` file silently

## Risk

Two editors writing the same file at once produce a conflict copy. Keep the ignore rules tight enough that build artifacts never enter the share.
