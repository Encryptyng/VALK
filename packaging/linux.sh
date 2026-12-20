#!/usr/bin/env bash
# Run from the repository root with the directory holding both release binaries.
set -euo pipefail
bin=${1:-target/release}
out="$PWD/dist/VALK-Linux-x86_64.AppImage"
mkdir -p dist
work=$(mktemp -d)
app="$work/VALK.AppDir"
mkdir -p "$app/usr/bin" "$app/usr/share/licenses/valk"
install -m 755 "$bin"/valkyria-{launcher,muninn} "$app/usr/bin/"
install -m 644 LICENSE LICENSE.ru.txt "$app/usr/share/licenses/valk/"
install -m 644 crates/valkyria-launcher/ui/app.png "$app/valk.png"
ln -s valk.png "$app/.DirIcon"
# Ship the X11 keyboard bridge, which is absent on some minimal desktops.
# Unpack the packages without installing them so the smoke test exercises the bundle.
mkdir -p "$app/usr/lib" "$work/debs"
(
    cd "$work/debs"
    apt-get download libxkbcommon-x11-0 libxcb-xkb1 libxkbcommon0 libxcb1
    for package in *.deb; do dpkg-deb -x "$package" root; done
    for lib in libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
        cp -L "root/usr/lib/x86_64-linux-gnu/$lib" "$app/usr/lib/"
    done
    for name in libxkbcommon-x11-0 libxcb-xkb1; do
        cp -L "root/usr/share/doc/$name/copyright" "$app/usr/share/licenses/valk/$name.txt"
    done
)
cat > "$app/AppRun" <<'EOF'
#!/bin/sh
set -eu
here="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
export LD_LIBRARY_PATH="${LD_LIBRARY_PATH:+$LD_LIBRARY_PATH:}$here/usr/lib"
exec "$here/usr/bin/valkyria-launcher" "$@"
EOF
chmod +x "$app/AppRun"
cat > "$app/valk.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=VALK
Comment=Launch VALK Muninn
Exec=valkyria-launcher
Icon=valk
Terminal=false
Categories=Game;
EOF

# A type-2 AppImage consists of the ELF runtime followed by the SquashFS.
curl -fLsS --retry 3 https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64 -o "$work/runtime"
echo "617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46  $work/runtime" | sha256sum -c -
mksquashfs "$app" "$work/payload" -root-mode 755 -noappend -all-root -comp gzip -no-progress
cat "$work/runtime" "$work/payload" > "$out"
chmod +x "$out"
export HOME="$work/test home" XDG_DATA_HOME="$work/data with spaces"
mkdir -p "$HOME"
"$out" --appimage-extract-and-run --check-bundle
test -d "$XDG_DATA_HOME/valk/.local"
