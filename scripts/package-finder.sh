#!/bin/bash
set -euo pipefail

[[ $(uname -s) == Darwin ]]
out=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/dockyard.XXXXXXXX")
app="$out/Dockyard.app"
exe="$app/Contents/MacOS/Dockyard"
zip="$out/Dockyard-0.1-Apple-Silicon-build5.zip"
mkdir -p "$app/Contents/MacOS"
install -m 755 target/aarch64-apple-darwin/finder/dockyard-desktop "$exe"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en-US</string>
  <key>CFBundleExecutable</key><string>Dockyard</string>
  <key>CFBundleIdentifier</key><string>com.github.thehix.dockyard.finder</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>Dockyard</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundleVersion</key><string>5</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
test "$(lipo -archs "$exe")" = arm64
otool -L "$exe" | tee "$out/libraries"
awk 'NR > 1 && $1 !~ /^\/(System\/Library|usr\/lib)\// {exit 1}' "$out/libraries"
codesign --force --sign - --timestamp=none "$app"
ditto -c -k --norsrc --keepParent "$app" "$zip"
ditto -x -k "$zip" "$out/unpacked"
copy="$out/unpacked/Dockyard.app"
test -x "$copy/Contents/MacOS/Dockyard"
codesign --verify --strict --verbose=2 "$copy"
cmp "$exe" "$copy/Contents/MacOS/Dockyard"
DOCKYARD_BUNDLE="$copy/Contents/MacOS/Dockyard" scripts/openssh.sh --local-check
scripts/openssh.sh --ui-check
shasum -a 256 "$zip"
echo "zip=$zip" >> "$GITHUB_OUTPUT"
