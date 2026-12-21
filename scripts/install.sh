#!/usr/bin/env bash
set -euo pipefail

# Praxis Workstation — One-Liner Installer & Background Service Setup (MIT)
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/mackenzietsai/praxis-workstation/main/scripts/install.sh | bash
# Optional env vars:
#   PRAXIS_VAULT=~/my-notes PRAXIS_PORT=3240 PRAXIS_BIND=127.0.0.1 PRAXIS_BRAIN_URL=

REPO="mackenzietsai/praxis-workstation"
VERSION="${PRAXIS_VERSION:-v0.1.0}"
INSTALL_DIR="${PRAXIS_INSTALL_DIR:-$HOME/.local/bin}"
BIN_PATH="$INSTALL_DIR/praxis-workstation"
VAULT_DIR="${PRAXIS_VAULT:-$HOME/PraxisVault}"
PORT="${PRAXIS_PORT:-3240}"
BIND="${PRAXIS_BIND:-127.0.0.1}"
BRAIN_URL="${PRAXIS_BRAIN_URL:-}"
LOG_DIR="$HOME/.praxis-workstation/logs"

OS="$(uname -s)"
ARCH="$(uname -m)"

mkdir -p "$INSTALL_DIR" "$VAULT_DIR" "$LOG_DIR"

echo "==> Installing Praxis Workstation ($VERSION) for $OS/$ARCH..."
if [ "$OS" = "Darwin" ] && [ "$ARCH" = "arm64" ]; then
  URL="https://github.com/$REPO/releases/download/$VERSION/praxis-workstation-macos-arm64"
  TMP_BIN="$(mktemp)"
  curl -fL "$URL" -o "$TMP_BIN"
  mv -f "$TMP_BIN" "$BIN_PATH"
  chmod +x "$BIN_PATH"
  # Remove macOS browser-download quarantine tag for unsigned open-source binaries.
  xattr -d com.apple.quarantine "$BIN_PATH" 2>/dev/null || true
else
  echo "==> No prebuilt binary for $OS/$ARCH yet; building from source..."
  if ! command -v cargo >/dev/null 2>&1 || ! command -v npm >/dev/null 2>&1; then
    echo "Error: cargo and npm are required to build from source on $OS/$ARCH." >&2
    exit 1
  fi
  SRC_TMP="$(mktemp -d)"
  trap 'rm -rf "$SRC_TMP"' EXIT
  git clone --depth 1 "https://github.com/$REPO.git" "$SRC_TMP/pw"
  (cd "$SRC_TMP/pw" && ./build.sh)
  cp "$SRC_TMP/pw/target/release/praxis-workstation" "$BIN_PATH"
  chmod +x "$BIN_PATH"
fi

# Seed Starter-Vault on first run when the vault folder is empty.
if [ -z "$(ls -A "$VAULT_DIR" 2>/dev/null || true)" ]; then
  echo "==> Seeding Starter-Vault into $VAULT_DIR..."
  STARTER_TMP="$(mktemp -d)"
  curl -fsSL "https://github.com/$REPO/archive/refs/heads/main.tar.gz" | tar -xz -C "$STARTER_TMP"
  cp -R "$STARTER_TMP"/praxis-workstation-main/Starter-Vault/* "$VAULT_DIR/"
  rm -rf "$STARTER_TMP"
fi

if [ "${PRAXIS_INSTALL_DRY_RUN:-0}" = "1" ]; then
  echo "==> Dry run complete: bin=$BIN_PATH vault=$VAULT_DIR http://$BIND:$PORT"
  exit 0
fi

# Register persistent background service (survives closing Terminal).
if [ "$OS" = "Darwin" ]; then
  LABEL="io.praxis.workstation"
  PLIST="$HOME/Library/LaunchAgents/$LABEL.plist"
  mkdir -p "$HOME/Library/LaunchAgents"
  BRAIN_XML=""
  if [ -n "$BRAIN_URL" ]; then
    BRAIN_XML="    <string>--brain-url</string>
    <string>$BRAIN_URL</string>"
  fi
  cat > "$PLIST" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>$LABEL</string>
  <key>ProgramArguments</key>
  <array>
    <string>$BIN_PATH</string>
    <string>--vault</string>
    <string>$VAULT_DIR</string>
    <string>--bind</string>
    <string>$BIND</string>
    <string>--port</string>
    <string>$PORT</string>
$BRAIN_XML
  </array>
  <key>WorkingDirectory</key>
  <string>$VAULT_DIR</string>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>StandardOutPath</key>
  <string>$LOG_DIR/out.log</string>
  <key>StandardErrorPath</key>
  <string>$LOG_DIR/err.log</string>
</dict>
</plist>
EOF
  launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
  launchctl bootstrap "gui/$(id -u)" "$PLIST"
  echo "==> Background service started (launchd: $LABEL)."
  echo "==> Stop anytime: launchctl bootout gui/\$(id -u)/$LABEL"
else
  # Linux fallback: detached background process via nohup.
  nohup "$BIN_PATH" --vault "$VAULT_DIR" --bind "$BIND" --port "$PORT" \
    ${BRAIN_URL:+--brain-url "$BRAIN_URL"} \
    >"$LOG_DIR/out.log" 2>"$LOG_DIR/err.log" </dev/null &
  echo $! > "$LOG_DIR/praxis-workstation.pid"
  echo "==> Background process started (PID $(cat "$LOG_DIR/praxis-workstation.pid"))."
  echo "==> Stop anytime: kill \$(cat $LOG_DIR/praxis-workstation.pid)"
fi

echo "==> Vault: $VAULT_DIR"
echo "==> Logs:  $LOG_DIR"
echo "==> Open:  http://$BIND:$PORT"
