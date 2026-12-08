#!/bin/sh
# Installs Commander for the current user (~/.local) or, with --system, for everyone (/usr/local, run as root).
# --uninstall removes the same files again; settings in ~/.config/commander stay.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
prefix=$HOME/.local
action=install
for a in "$@"; do
  case $a in
    --system) prefix=/usr/local ;;
    --uninstall) action=uninstall ;;
    -h | --help) echo "usage: $0 [--system] [--uninstall]"; exit 0 ;;
    *) echo "unknown option: $a (see --help)" >&2; exit 2 ;;
  esac
done
bin=$prefix/bin/commander
desktop=$prefix/share/applications/commander.desktop
icon=$prefix/share/icons/hicolor/scalable/apps/commander.svg

refresh() {
  if command -v update-desktop-database >/dev/null; then update-desktop-database -q "$prefix/share/applications" || true; fi
  if command -v gtk-update-icon-cache >/dev/null; then gtk-update-icon-cache -qtf "$prefix/share/icons/hicolor" || true; fi
}

if [ "$action" = uninstall ]; then
  rm -f "$bin" "$desktop" "$icon"
  refresh
  echo "Commander removed from $prefix"
  exit 0
fi

install -Dm755 "$here/commander" "$bin"
install -Dm644 "$here/commander.svg" "$icon"
mkdir -p "$(dirname "$desktop")"
# absolute path: the launcher must work even when $prefix/bin is not on the desktop session's PATH
sed "s|^Exec=commander|Exec=$bin|" "$here/commander.desktop" >"$desktop"
chmod 644 "$desktop"
refresh
echo "Installed $("$bin" --version) to $bin"

missing=$(ldd "$bin" | grep 'not found' || true)
if ! ldconfig -p 2>/dev/null | grep -q 'libvulkan\.so\.1'; then missing="$missing
	libvulkan.so.1 (GPU drawing)"; fi
if [ -n "$missing" ]; then
  echo "Missing libraries:$missing"
  echo "  Fedora:        sudo dnf install libxkbcommon-x11 vulkan-loader mesa-vulkan-drivers"
  echo "  Debian/Ubuntu: sudo apt install libxkbcommon-x11-0 libvulkan1 mesa-vulkan-drivers"
fi
case ":$PATH:" in
  *":$prefix/bin:"*) ;;
  *) echo "Note: $prefix/bin is not on PATH, start it from the app menu or add it to PATH." ;;
esac
