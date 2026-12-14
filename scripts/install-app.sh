#!/bin/bash
# Builds the app and its MCP server and installs them for you alone (no root):
# ~/.local/bin/axb35-control with a menu entry and its icon, and ~/.local/bin/axb35-mcp.
# `scripts/install-app.sh remove` takes them away again.
set -euo pipefail

here=$(cd "$(dirname "$0")/.." && pwd)
bin=~/.local/bin/axb35-control
mcp=~/.local/bin/axb35-mcp
desktop=~/.local/share/applications/axb35-control.desktop
icon=~/.local/share/icons/hicolor/128x128/apps/axb35-control.png

if [ "${1:-install}" = remove ]; then
  rm -f "$bin" "$mcp" "$desktop" "$icon"
  echo "Removed the app (the helper stays: sudo scripts/install-helper.sh remove)."
  exit 0
fi

cd "$here"
bun install --frozen-lockfile
bun run tauri build --no-bundle
(cd mcp && cargo build --release)
install -D -m 755 src-tauri/target/release/axb35-control "$bin"
install -D -m 755 mcp/target/release/axb35-mcp "$mcp"
install -D -m 644 src-tauri/icons/128x128.png "$icon"
install -D -m 644 packaging/axb35-control.desktop "$desktop"
echo "Installed $bin with its menu entry, and $mcp."
