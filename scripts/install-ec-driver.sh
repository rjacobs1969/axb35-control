#!/bin/bash
# Installs the board's embedded controller driver (ec_su_axb35, https://github.com/cmetz/ec-su_axb35-linux)
# through DKMS, so it is built for every installed kernel and again for each new one, and loaded at
# every boot.
#
#   sudo scripts/install-ec-driver.sh [SOURCE]   SOURCE: a clone of ec-su_axb35-linux
#                                                (default: ~/ec-su_axb35-linux of the user running sudo)
#   sudo scripts/install-ec-driver.sh remove     take the DKMS module out again
#
# The source is copied to /usr/src/ec_su_axb35-<version> (only Kbuild, Makefile, LICENSE and the C file);
# the clone itself is only read. A copy installed by hand earlier (`make install`, in
# /lib/modules/*/updates/) is removed so the kernel finds only the DKMS one. The driver loaded now is
# left alone: unloading it would put the fans back on the board's control.
set -euo pipefail

name=ec_su_axb35
conf=/etc/modules-load.d/$name.conf

[ "$(id -u)" = 0 ] || { echo "Run it with sudo: sudo $0 ${1:-}"; exit 1; }
command -v dkms >/dev/null || { echo "dkms is not installed (pacman -S dkms)"; exit 1; }

versions() {
  # dkms status lines: "name/version, kernel, arch: installed" or "name/version: added".
  dkms status "$name" 2>/dev/null | sed -n "s|^$name/\([^,:]*\)[,:].*|\1|p" | sort -u
}

hand_installed() {  # KERNEL: copies of the module outside DKMS's folder, as `make install` leaves them
  find "/usr/lib/modules/$1/updates" "/usr/lib/modules/$1/extra" -maxdepth 1 -name "$name.ko*" 2>/dev/null || true
}

if [ "${1:-}" = remove ]; then
  for version in $(versions); do
    dkms remove "$name/$version" --all
    rm -rf "/usr/src/$name-$version"
  done
  echo "Removed the DKMS module. $conf is left as it is: delete it too if the driver should not load at boot."
  exit 0
fi

user_home=$(getent passwd "${SUDO_USER:-root}" | cut -d: -f6)
source=${1:-$user_home/ec-su_axb35-linux}
for file in Kbuild Makefile src/$name.c; do
  [ -f "$source/$file" ] || { echo "$source/$file is missing: give the path of an ec-su_axb35-linux clone"; exit 1; }
done

# The version is the clone's commit (git runs as the clone's owner: root may not use a clone it does not own).
owner=$(stat -c %U "$source")
commit=$(sudo -u "$owner" git -C "$source" log -1 --format=%h 2>/dev/null || true)
if [ -n "$commit" ] && [ -z "$(sudo -u "$owner" git -C "$source" status --porcelain -- Kbuild Makefile src 2>/dev/null)" ]; then
  version=git.$commit
else
  version=local.$(sha256sum "$source/src/$name.c" | cut -c1-10)
fi

# Earlier versions of this module in DKMS go first.
for old in $(versions); do
  [ "$old" = "$version" ] && continue
  echo "Removing the earlier DKMS version $old"
  dkms remove "$name/$old" --all
  rm -rf "/usr/src/$name-$old"
done

dest=/usr/src/$name-$version
if ! dkms status "$name/$version" 2>/dev/null | grep -q .; then
  rm -rf "$dest"
  install -d -m 755 "$dest/src"
  install -m 644 "$source/Kbuild" "$source/Makefile" "$dest/"
  [ -f "$source/LICENSE" ] && install -m 644 "$source/LICENSE" "$dest/"
  install -m 644 "$source/src/$name.c" "$dest/src/"
  cat > "$dest/dkms.conf" <<EOF
PACKAGE_NAME="$name"
PACKAGE_VERSION="$version"
MAKE[0]="make -C \$kernel_source_dir M=\$dkms_tree/\$PACKAGE_NAME/\$PACKAGE_VERSION/build modules"
CLEAN="make -C \$kernel_source_dir M=\$dkms_tree/\$PACKAGE_NAME/\$PACKAGE_VERSION/build clean"
BUILT_MODULE_NAME[0]="$name"
DEST_MODULE_LOCATION[0]="/kernel/drivers/platform/x86"
AUTOINSTALL="yes"
EOF
  dkms add "$name/$version"
fi

# A copy installed by hand would stand beside the DKMS one (and DKMS will not replace a module of the
# same version), so it is moved aside first, and put back if DKMS fails for that kernel.
backup=/var/tmp/$name-installed-by-hand
failed=()
for build in /usr/lib/modules/*/build; do
  kernel=$(basename "$(dirname "$build")")
  [ -f "$build/Makefile" ] || continue
  moved=()
  for file in $(hand_installed "$kernel"); do
    install -d "$backup/$kernel"
    mv "$file" "$backup/$kernel/"
    moved+=("$backup/$kernel/$(basename "$file")")
    echo "Moved the copy installed by hand aside: $file -> $backup/$kernel/"
  done
  [ ${#moved[@]} -gt 0 ] && depmod -a "$kernel"
  echo "Building and installing for $kernel"
  if ! dkms install "$name/$version" -k "$kernel"; then
    failed+=("$kernel")
    for file in "${moved[@]}"; do
      mv "$file" "/usr/lib/modules/$kernel/updates/" && echo "Put back $(basename "$file") for $kernel"
    done
    [ ${#moved[@]} -gt 0 ] && depmod -a "$kernel"
  fi
done

grep -qsx "$name" "$conf" || echo "$name" >> "$conf"

echo
dkms status "$name"
echo "Loaded at boot by $conf."
echo "For the running kernel: $(modinfo -n "$name" 2>/dev/null || echo 'not found')"
if [ ${#failed[@]} -gt 0 ]; then
  echo "Not built for: ${failed[*]} (see the dkms output above)"
  exit 1
fi
