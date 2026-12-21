---
id: "10000000-0000-4000-8000-000000000002"
title: "Math & Diagrams"
icon: "∑"
cover: "linear-gradient(135deg, #0f172a 0%, #1d4ed8 100%)"
parent_id: null
tags:
  - reference
  - math
favorite: false
created_at: 1734700000000
updated_at: 1734700000000
---

# Math & Diagrams

Display math renders with KaTeX straight from standard Markdown.

## Present value

Money received later is worth less than money today:

$$
\mathrm{PV} = \sum_{t=1}^{n} \frac{C_t}{(1 + r)^t}
$$

Where $C_t$ is the cash flow at period $t$ and $r$ is the discount rate.

## Bayes' theorem

$$
P(A \mid B) = \frac{P(B \mid A)\,P(A)}{P(B)}
$$

## Inline math

The most famous equation in physics is $E=mc^2$, and it fits inline as well as any other sentence does.

## Mermaid diagram

```mermaid
flowchart LR
    A[Markdown .md] --> B[SQLite FTS5 Index]
    B --> C[Praxis Workstation UI]
    A --> D[praxis-brain-d]
    D --> E[Vector Search]
    E --> C
```
