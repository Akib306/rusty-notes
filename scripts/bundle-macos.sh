#!/bin/sh
# Build a locally runnable .app with the tools shipped with macOS.
set -eu
cd "$(dirname "$0")/.."

cargo build --locked --release
release="${CARGO_TARGET_DIR:-target}/release"
bundle="$release/Rusty Notes.app"
contents="$bundle/Contents"
icons="$release/RustyNotes.iconset"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)

mkdir -p "$contents/MacOS" "$contents/Resources" "$icons"
install -m 755 "$release/rusty-notes" "$contents/MacOS/rusty-notes"
install -m 644 assets/licenses/latex-rust.txt "$contents/Resources/latex-rust.txt"
install -m 644 assets/fonts/OFL.txt "$contents/Resources/Inter-OFL.txt"
for size in 16 32 128 256 512; do
    sips --resampleWidth "$size" assets/icon-1024.png --out "$icons/icon_${size}x${size}.png" >/dev/null
    sips --resampleWidth "$((size * 2))" assets/icon-1024.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil --convert icns --output "$contents/Resources/RustyNotes.icns" "$icons"

cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Rusty Notes</string>
    <key>CFBundleExecutable</key><string>rusty-notes</string>
    <key>CFBundleIconFile</key><string>RustyNotes.icns</string>
    <key>CFBundleIdentifier</key><string>local.rusty-notes.desktop</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$contents/Info.plist"
codesign --force --sign - --timestamp=none "$bundle"
codesign --verify --strict "$bundle"
printf 'Built %s\n' "$bundle"
