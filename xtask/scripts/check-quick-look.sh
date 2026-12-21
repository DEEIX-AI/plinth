#!/usr/bin/env bash
# Compile the same Swift controller and FFI as the app, without registering a Finder extension.
set -euo pipefail
cd "$(dirname "$0")/../.."
arch="${1:-$(uname -m)}"
case "$arch" in
  arm64) target=aarch64-apple-darwin ;;
  x86_64) target=x86_64-apple-darwin ;;
  *) echo "unsupported architecture: $arch" >&2; exit 2 ;;
esac
library="${2:-}"
if [[ -z "$library" ]]; then
  cargo build --locked -p plinth-quicklook --target "$target"
  library="target/$target/debug/libplinth_quicklook.a"
fi
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
src=crates/plinth-quicklook
# A raw executable can pass while WebKit fails to start in Finder's sandbox.
app="$work/PlinthPreviewTest.app"
mkdir -p "$app/Contents/MacOS"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>io.github.loosand.plinth.preview-test</string>
<key>CFBundleExecutable</key><string>test-controller</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSUIElement</key><true/>
</dict></plist>
PLIST
xcrun swiftc -swift-version 5 -target "$arch-apple-macosx11.0" -parse-as-library \
  -import-objc-header "$src/Bridge.h" "$src/PreviewViewController.swift" "$src/tests/Controller.swift" \
  "$library" -Xlinker -dead_strip -o "$app/Contents/MacOS/test-controller"
codesign --force --sign - --entitlements "$src/QuickLook.entitlements" "$app"
"$app/Contents/MacOS/test-controller"
