#!/bin/sh
# Starts FlairX and puts it into the menu of applications, so that from then on
# it starts from there. Run it again after moving the folder.
#   GNOME: right-click, Run as a Program    KDE: double-click
#   ./FlairX.sh --remove    takes it out of the menu
dir=$(dirname "$(readlink -f "$0")")
apps=${XDG_DATA_HOME:-$HOME/.local/share}/applications
entry=$apps/flairx-mod-manager.desktop
if [ "$1" = "--remove" ]; then
    rm -f "$entry"
    exit
fi
cd "$dir" || exit 1
# Unpacked on Windows, the files lose this right.
chmod +x FlairX-Mod-Manager Assets/7zip/7zz 2>/dev/null
if [ ! -x FlairX-Mod-Manager ]; then
    echo "This drive does not let programs run. Move the folder to your home folder."
    printf 'Enter closes this. '
    read -r _
    exit 1
fi
# These signs mean something in the lines of the menu.
exec=$(printf '%s' "$dir/FlairX-Mod-Manager" | sed -e 's/[\\"`$]/\\\\&/g' -e 's/%/%%/g')
icon=$(printf '%s' "$dir/Assets/icon.png" | sed 's/\\/\\\\/g')
mkdir -p "$apps" && cat > "$entry" <<END
[Desktop Entry]
Type=Application
Name=FlairX Mod Manager
Comment=Mods for XXMI games
Exec="$exec"
Icon=$icon
Terminal=false
Categories=Game;
END
setsid -f ./FlairX-Mod-Manager "$@" >/dev/null 2>&1
