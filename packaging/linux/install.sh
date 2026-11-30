#!/bin/sh
# Installs Tabby for you alone (no root): the program in ~/.local/bin, its
# desktop entry and icon, and the tab file types it opens (Guitar Pro,
# Power Tab, MusicXML), so they open in Tabby from the file manager.
#   ./install.sh               install, or update
#   ./install.sh --uninstall   remove it all again
set -eu

here=$(cd "$(dirname "$0")" && pwd)
bin="$HOME/.local/bin"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
apps="$data/applications"
icons="$data/icons/hicolor/scalable"
# Each type's icon is named "tabby-" and the type (tabby-application-x-tef).
types=$(sed -n 's/.*<mime-type type="\([^"]*\)".*/\1/p' "$here/tabby.xml" | tr / -)

refresh() {
    if command -v update-mime-database >/dev/null; then update-mime-database "$data/mime"; fi
    if command -v update-desktop-database >/dev/null; then update-desktop-database -q "$apps"; fi
    touch "$data/icons/hicolor" 2>/dev/null || true
    for k in kbuildsycoca6 kbuildsycoca5; do
        if command -v "$k" >/dev/null; then "$k" >/dev/null 2>&1 || true; break; fi
    done
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$bin/tabby" "$apps/tabby.desktop" "$icons/apps/tabby.svg" "$data/mime/packages/tabby.xml"
    for t in $types; do rm -f "$icons/mimetypes/tabby-$t.svg" "$icons/mimetypes/$t.svg"; done
    refresh
    echo "Tabby is uninstalled (your settings are left in ~/.config/tabby)."
    exit 0
fi

mkdir -p "$bin" "$apps" "$icons/apps" "$icons/mimetypes" "$data/mime/packages"
install -m 755 "$here/tabby" "$bin/tabby"
install -m 644 "$here/tabby-icon.svg" "$icons/apps/tabby.svg"
install -m 644 "$here/tabby.xml" "$data/mime/packages/tabby.xml"
for t in $types; do
    # Icons named after the bare type, from before they had the prefix.
    rm -f "$icons/mimetypes/$t.svg"
    if [ -f "$here/mimetypes/tabby-$t.svg" ]; then
        install -m 644 "$here/mimetypes/tabby-$t.svg" "$icons/mimetypes/tabby-$t.svg"
    fi
done
# The entry runs the program by its full path: ~/.local/bin is not on every
# desktop session's PATH.
sed "s|^Exec=tabby|Exec=$bin/tabby|" "$here/tabby.desktop" > "$apps/tabby.desktop"
refresh
echo "Tabby is installed: $bin/tabby, in your app menu, and opening tab files."
