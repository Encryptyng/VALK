#!/usr/bin/env bash
# Usage: bash packaging/macos.sh <arm64 directory> <x86_64 directory>
set -euo pipefail
out="$PWD/dist/VALK-macOS-universal.dmg"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' crates/valkyria-launcher/Cargo.toml)
test -n "$version"
work=$(mktemp -d)
root="$work/image"
app="$root/VALK.app"
mac="$app/Contents/MacOS"
res="$app/Contents/Resources"
icons="$work/VALK.iconset"
mkdir -p dist "$mac" "$res" "$icons"
for name in valkyria-launcher valkyria-muninn; do
    lipo -create "$1/$name" "$2/$name" -output "$mac/$name"
    lipo "$mac/$name" -verify_arch arm64 x86_64
    chmod 755 "$mac/$name"
done
cp LICENSE LICENSE.ru.txt "$res/"
for size in 16 32 128 256 512; do
    for scale in 1 2; do
        suffix=""
        if [[ $scale == 2 ]]; then suffix="@2x"; fi
        pixels=$((size * scale))
        sips -z "$pixels" "$pixels" crates/valkyria-launcher/ui/app.png --out "$icons/icon_${size}x${size}${suffix}.png" >/dev/null
    done
done
iconutil -c icns "$icons" -o "$res/VALK.icns"
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>VALK</string>
  <key>CFBundleIdentifier</key><string>com.valkclient.launcher</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>valkyria-launcher</string>
  <key>CFBundleIconFile</key><string>VALK.icns</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
</dict></plist>
EOF
plutil -lint "$app/Contents/Info.plist"
# Local ad-hoc signatures. Distribution with Apple notarization requires Developer ID.
codesign --force --sign - "$mac/valkyria-muninn"
codesign --force --sign - "$app"
codesign --verify --deep --strict --verbose "$app"
ln -s /Applications "$root/Applications"
hdiutil create -quiet -ov -format UDZO -fs HFS+ -volname VALK -srcfolder "$root" "$out"
hdiutil verify "$out"
mount="$work/test volume"
hdiutil attach "$out" -nobrowse -readonly -mountpoint "$mount"
trap 'hdiutil detach "$mount"' EXIT
HOME="$work/home" "$mount/VALK.app/Contents/MacOS/valkyria-launcher" --check-bundle
test -d "$work/home/Library/Application Support/VALK/.local"
