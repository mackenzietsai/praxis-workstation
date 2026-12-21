---
id: "30000000-0000-4000-8000-000000000003"
title: Add KaTeX math blocks
icon: "∑"
cover: "linear-gradient(135deg, #4c1d95 0%, #a855f7 100%)"
parent_id: null
database_id: "20000000-0000-4000-8000-000000000001"
sort_key: "a2"
tags:
  - editor
  - math
favorite: false
created_at: 1734700000000
updated_at: 1734700000000
properties:
  status: "Done"
  priority: "Medium"
  due: "2026-12-18"
  area:
    - Engineering
    - Docs
  done: true
  link: "https://github.com/mackenzietsai/praxis-workstation/blob/main/web/src/lib/katex.ts"
---

# Add KaTeX math blocks

Display `$$...$$` and inline `$...$` math now render through a lazy KaTeX loader.

## Result

- Math CSS and library load on first math block, not on page load
- Render errors keep the raw LaTeX visible instead of blanking the block
- Both display and inline forms are exercised in [[Math & Diagrams]]
