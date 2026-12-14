#!/bin/bash
# Installs the privileged part of AXB35 Control: the helper and its polkit action.
#   sudo scripts/install-helper.sh            install (builds the helper first, as you, if needed)
#   sudo scripts/install-helper.sh remove     remove both again
# Run it with sudo from the project folder. Nothing else on the system is touched.
set -euo pipefail

here=$(cd "$(dirname "$0")/.." && pwd)
dest=/usr/local/libexec/axb35-control
policy=/usr/share/polkit-1/actions/local.axb35control.policy

[ "$(id -u)" = 0 ] || { echo "Run it with sudo: sudo $0 ${1:-}"; exit 1; }

case "${1:-install}" in
  remove)
    rm -f "$dest/axb35-helper" "$policy"
    rmdir "$dest" 2>/dev/null || true
    echo "Removed the helper and its polkit action."
    ;;
  install)
    binary="$here/helper/target/release/axb35-helper"
    if [ ! -x "$binary" ]; then
      [ -n "${SUDO_USER:-}" ] || { echo "Build it first: (cd helper && cargo build --release)"; exit 1; }
      echo "Building the helper as $SUDO_USER..."
      sudo -u "$SUDO_USER" -H bash -lc "cd '$here/helper' && cargo build --release"
    fi
    "$binary" check limits=55,55,100,70 >/dev/null || { echo "The built helper does not work: $binary"; exit 1; }
    install -d -m 755 -o root -g root "$dest"
    install -m 755 -o root -g root "$binary" "$dest/axb35-helper"
    install -m 644 -o root -g root "$here/packaging/local.axb35control.policy" "$policy"
    echo "Installed $dest/axb35-helper ($("$dest/axb35-helper" version)) and $policy."
    ;;
  *)
    echo "usage: sudo $0 [install|remove]"
    exit 1
    ;;
esac
