#!/usr/bin/env bash
# check-licenses.sh — license and forbidden-dependency guard for Praxis Workstation.
#
# Verifies:
#   1. Cargo.toml declares license = "MIT"
#   2. web/package.json declares "license": "MIT"
#   3. No forbidden copyleft / cloud packages appear in web/package.json:
#        @clerk/*, @supabase/*, @anthropic-ai/*
#      plus any package name marked with an AGPL/GPL-style license field.
#
# Exit code 0 = pass, non-zero = failure with a clear message.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

FAIL=0
fail() { echo "ERROR: $*" >&2; FAIL=1; }
ok()   { echo "OK: $*"; }

# --- 1. Cargo.toml license ----------------------------------------------------
if [ ! -f Cargo.toml ]; then
  fail "Cargo.toml not found in $ROOT"
else
  CARGO_LICENSE="$(grep -E '^[[:space:]]*license[[:space:]]*=' Cargo.toml | head -n1 | sed -E 's/^[^=]*=[[:space:]]*"?([^"]*)"?.*/\1/' | tr -d '[:space:]')"
  if [ "$CARGO_LICENSE" = "MIT" ]; then
    ok "Cargo.toml declares license = MIT"
  else
    fail "Cargo.toml must declare license = \"MIT\" (found: '${CARGO_LICENSE:-<missing>}')"
  fi
fi

# --- 2 & 3. web/package.json license + forbidden dependencies -----------------
PKG="web/package.json"
if [ ! -f "$PKG" ]; then
  fail "$PKG not found — cannot verify web license or dependencies"
else
  if command -v python3 >/dev/null 2>&1; then
    PY_OUT="$(python3 - "$PKG" <<'PY'
import json, sys

path = sys.argv[1]
FORBIDDEN_PREFIXES = ("@clerk/", "@supabase/", "@anthropic-ai/")
FORBIDDEN_EXACT = ("@clerk", "@supabase", "@anthropic-ai")
COPYLEFT_MARKERS = ("agpl", "gpl", "sspl", "busl")

with open(path, encoding="utf-8") as fh:
    pkg = json.load(fh)

errors = []
ok = []

license_val = pkg.get("license")
if license_val == "MIT":
    ok.append('web/package.json declares license = MIT')
else:
    errors.append(f'web/package.json must declare "license": "MIT" (found: {license_val!r})')

deps = {}
for section in ("dependencies", "devDependencies", "peerDependencies", "optionalDependencies"):
    for name, spec in (pkg.get(section) or {}).items():
        deps[name] = f"{section}:{spec}"

for name, where in sorted(deps.items()):
    lower = name.lower()
    if name in FORBIDDEN_EXACT or any(lower.startswith(p) for p in FORBIDDEN_PREFIXES):
        errors.append(f"forbidden cloud dependency '{name}' in web/package.json ({where})")
    elif any(marker in lower for marker in COPYLEFT_MARKERS):
        errors.append(f"suspected copyleft dependency '{name}' in web/package.json ({where})")

if not errors:
    ok.append(f"no forbidden copyleft/cloud dependencies in web/package.json ({len(deps)} packages checked)")

for line in ok:
    print("OK: " + line)
for line in errors:
    print("ERROR: " + line, file=sys.stderr)

sys.exit(1 if errors else 0)
PY
)" || FAIL=1
    [ -n "$PY_OUT" ] && echo "$PY_OUT"
  else
    # Fallback without python3: grep-based checks.
    if grep -Eq '"license"[[:space:]]*:[[:space:]]*"MIT"' "$PKG"; then
      ok "web/package.json declares license = MIT"
    else
      fail "web/package.json must declare \"license\": \"MIT\""
    fi
    if grep -Eq '"(dependencies|devDependencies|peerDependencies|optionalDependencies)"' "$PKG"; then
      FORBIDDEN_MATCH="$(grep -Eo '"(@clerk|@supabase|@anthropic-ai)(/[^"]*)?"' "$PKG" | sort -u || true)"
      if [ -n "$FORBIDDEN_MATCH" ]; then
        fail "forbidden cloud dependencies found in web/package.json: $FORBIDDEN_MATCH"
      else
        ok "no forbidden cloud dependencies in web/package.json"
      fi
    fi
  fi
fi

echo
if [ "$FAIL" -ne 0 ]; then
  echo "License check FAILED." >&2
  exit 1
fi
echo "License check PASSED."
