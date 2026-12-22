#!/bin/sh
# Installs OpenCut for the current user (no administrator rights), with a
# menu entry and .opencut projects opening in it.
#   ./install.sh              install or update
#   ./install.sh --uninstall  remove (projects and settings stay)
set -eu

here=$(cd "$(dirname "$0")" && pwd)
data="${XDG_DATA_HOME:-$HOME/.local/share}"
app="$data/opencut-app"
entry="$data/applications/app.opencut.OpenCut.desktop"
mime="$data/mime/packages/opencut.xml"

refresh() {
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$data/applications" || true
  command -v update-mime-database >/dev/null 2>&1 && update-mime-database "$data/mime" >/dev/null 2>&1 || true
}

if [ "${1:-}" = "--uninstall" ]; then
  rm -rf "$app"
  rm -f "$entry" "$mime"
  refresh
  echo "OpenCut was removed."
  exit 0
fi

if [ "$here" = "$app" ]; then
  echo "Run install.sh from the folder you unpacked." >&2
  exit 1
fi

mkdir -p "$data/applications" "$data/mime/packages"
rm -rf "$app.new"
cp -R "$here" "$app.new"
rm -rf "$app"
mv "$app.new" "$app"
sed "s|@DIR@|$app|g" "$here/app.opencut.OpenCut.desktop" > "$entry"
cp "$here/opencut.xml" "$mime"
refresh
echo "OpenCut is installed: look for it in the applications menu."
