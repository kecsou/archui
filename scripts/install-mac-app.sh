#!/bin/sh
# Build archui.app and install it. Usage: scripts/install-mac-app.sh [folder, default /Applications]
set -eu
cd "$(dirname "$0")/.."
dest="${1:-/Applications}/archui.app"

cargo build --release -p archui-app

app=target/archui.app
icons=target/archui.iconset
rm -rf "$app" "$icons"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$icons"
cp target/release/archui "$app/Contents/MacOS/archui"

# Render the SVG once at full size, then scale it down to every size macOS wants.
sed 's/width="128" height="128"/width="1024" height="1024"/' crates/archui-app/icon.svg > "$icons/icon.svg"
sips -s format png "$icons/icon.svg" --out "$icons/icon_512x512@2x.png" > /dev/null
rm "$icons/icon.svg"
for size in 16 32 128 256 512; do
  double=$((size * 2))
  sips -z $size $size "$icons/icon_512x512@2x.png" --out "$icons/icon_${size}x${size}.png" > /dev/null
  [ $size = 512 ] || sips -z $double $double "$icons/icon_512x512@2x.png" --out "$icons/icon_${size}x${size}@2x.png" > /dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/archui.icns"

cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>dev.archui.archui</string>
  <key>CFBundleName</key><string>archui</string>
  <key>CFBundleExecutable</key><string>archui</string>
  <key>CFBundleIconFile</key><string>archui</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleDocumentTypes</key><array><dict>
    <key>CFBundleTypeName</key><string>archui diagram</string>
    <key>CFBundleTypeRole</key><string>Editor</string>
    <!-- Alternate: offered under "Open With" without taking over every .json file. -->
    <key>LSHandlerRank</key><string>Alternate</string>
    <key>LSItemContentTypes</key><array><string>public.json</string></array>
  </dict><dict>
    <key>CFBundleTypeName</key><string>archui workspace</string>
    <key>CFBundleTypeRole</key><string>Editor</string>
    <key>CFBundleTypeExtensions</key><array><string>archui-workspace</string></array>
  </dict></array>
</dict></plist>
PLIST

codesign --force --sign - "$app"
# Move rather than copy, so Spotlight and "Open With" only ever see one archui.
rm -rf "$dest" "$icons"
mv "$app" "$dest"
echo "Installed $dest"
