#!/usr/bin/env bash
# Native Rust packages: an AppImage with bundled libraries, and a system-managed deb.
set -euo pipefail
target="${1:?a Rust target triple is required}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
# shellcheck source=release/linux/target.sh
source release/linux/target.sh
# shellcheck source=release/linux/baseline.env
source release/linux/baseline.env
version="$(node release/common/version.mjs)"
release="$root/target/$target/release"
bundle="$release/bundle"
tools="$root/target/release-tools"
stem="Plinth-$version-$platform"
workdir="$(mktemp -d)"
trap 'rm -rf "$workdir"' EXIT
appdir="$workdir/plinth.AppDir"
mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" "$appdir/usr/share/icons/hicolor/256x256/apps"
install -m755 "$release/plinth" "$release/plinth-pty" "$appdir/usr/bin/"
install -m644 "$bundle/icons/plinth.png" "$appdir/usr/share/icons/hicolor/256x256/apps/plinth.png"
install -m644 release/linux/plinth.desktop "$appdir/usr/share/applications/plinth.desktop"
desktop-file-validate "$appdir/usr/share/applications/plinth.desktop"

mkdir -p "$bundle/appimage"
if [[ "${PLINTH_BUILD_DEB:-true}" != false ]]; then
  # Keep the deb independent of AppImage's patched RPATHs and bundled libraries.
  deb_version="$(printf '%s' "$version" | tr '-' '~')"
  deb="$workdir/deb"
  mkdir -p "$deb/DEBIAN" "$deb/usr/share/doc/plinth" "$bundle/deb"
  cp -a "$appdir/usr" "$deb/"
  # Only installed packages include the optional menu templates and plinth:// link handler.
  install -m644 release/linux/plinth-url-handler.desktop "$deb/usr/share/applications/"
  desktop-file-validate "$deb/usr/share/applications/plinth-url-handler.desktop"
  install -Dm755 release/linux/file-manager/configure release/linux/file-manager/plinth-open-*.desktop -t "$deb/usr/share/plinth/file-manager"
  install -Dm644 release/linux/file-manager/plinth-open-*.nemo_action -t "$deb/usr/share/plinth/file-manager"
  bash release/linux/verify-file-manager.sh "$deb"
  install -m644 LICENSE NOTICE "$deb/usr/share/doc/plinth/"
  cat > "$deb/DEBIAN/control" <<EOF
Package: plinth
Version: $deb_version
Section: editors
Priority: optional
Architecture: $deb_arch
Maintainer: Plinth Contributors <https://github.com/DEEIX-AI/plinth>
Homepage: https://github.com/DEEIX-AI/plinth
Depends: libc6 (>= $GLIBC_FLOOR), libgcc-s1, fontconfig, fonts-dejavu-core, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxrandr2, libwayland-client0
Description: A local-first Markdown writing app
 A native Rust workspace for writing, searching, and previewing local files.
EOF
  node release/common/check-plugin-payload.mjs "$deb"
  dpkg-deb --root-owner-group --build "$deb" "$bundle/deb/$stem.deb"
fi

APPIMAGE_EXTRACT_AND_RUN=1 "$tools/linuxdeploy.AppImage" --appimage-extract-and-run \
  --appdir "$appdir" --executable "$appdir/usr/bin/plinth" --executable "$appdir/usr/bin/plinth-pty" \
  --desktop-file "$appdir/usr/share/applications/plinth.desktop" \
  --icon-file "$appdir/usr/share/icons/hicolor/256x256/apps/plinth.png" \
  --exclude-library 'libwayland-*' 2>&1 | tee "${LINUXDEPLOY_DEBUG_LOG:-$workdir/linuxdeploy.log}"
install -Dm644 LICENSE NOTICE -t "$appdir/usr/share/doc/plinth"
rm -f "$appdir/AppRun"
install -m755 release/linux/AppRun "$appdir/AppRun"
node release/common/check-plugin-payload.mjs "$appdir"
ARCH="$machine" APPIMAGE_EXTRACT_AND_RUN=1 "$tools/appimagetool.AppImage" --appimage-extract-and-run \
  --runtime-file "$tools/runtime" "$appdir" "$bundle/appimage/$stem.AppImage"
