# Contributing to Praxis Workstation

Thanks for helping build Praxis Workstation. The project is MIT-licensed and maintained as a **clean-room** codebase. These rules keep that boundary intact.

## Clean-room rules

1. **No copyleft code.** Do not copy, paste, translate, or paraphrase code from AGPL, GPL, LGPL, or any other copyleft source. This includes "small" snippets, generated ports, and renamed/refactored derivatives.
2. **Implement from the specification.** New features must be written from the behavioral specification in [`docs/clean-room-spec.md`](docs/clean-room-spec.md) and the public documentation of permissive dependencies. Do not read or mirror copyleft implementations while writing code.
3. **Do not introduce copyleft or license-unknown dependencies.** Allowed licenses are **MIT, Apache-2.0, BSD (2-Clause / 3-Clause), ISC, and public domain**. Anything else (AGPL, GPL, LGPL, SSPL, BUSL, or an unclear license) is rejected.
4. **No proprietary cloud SDKs in the web bundle.** Do not add `@clerk/*`, `@supabase/*`, or `@anthropic-ai/*` packages, and do not embed vendor billing or account gates in the workstation binary.
5. **Keep Markdown as the source of truth.** Any change to storage, indexing, or sync must preserve the invariant that `.md` files with YAML frontmatter are canonical and the SQLite FTS5 index is ephemeral and rebuildable.
6. **Respect external-managed trees.** `System/`, `Skills/`, and `The-Praxis-Workspaces/` are read/index-only. Never rewrite filenames, strip or overwrite frontmatter keys, or create stub files inside them.
7. **State provenance in the pull request.** For any new dependency, link the crate/npm page and its license in the PR description.

## Development workflow

```bash
# Build the web UI and the Rust binary
./build.sh

# Run locally (http://127.0.0.1:3240, Starter-Vault auto-seeded)
./run.sh
```

## Checks before opening a pull request

Run the same checks CI runs:

```bash
# Rust
cargo test
cargo build --release

# Web
cd web && npm ci && npm run build

# License and dependency guard
bash scripts/check-licenses.sh
```

`scripts/check-licenses.sh` verifies that `Cargo.toml` and `web/package.json` declare the MIT license and that no forbidden cloud/copyleft dependencies appear in `web/package.json`. CI runs these steps in `.github/workflows/ci.yml`.

## Pull request expectations

- Keep changes scoped and describe the user-visible behavior change.
- Include a test for new backend logic where practical.
- Do not commit vault data, build artifacts (`target/`, `web/dist/`, `web/node_modules/`), SQLite databases (`*.db*`), or secrets.
- By contributing, you agree that your contributions are licensed under the MIT License.
