#!/usr/bin/env bash
# RPM package built from the same Linux binaries as the deb, then installed into a clean Fedora to
# check that its dependencies resolve and the program runs.
set -euo pipefail
target="${1:?a Rust target triple is required}"
if [[ "$target" != x86_64-unknown-linux-gnu ]]; then
  echo "unsupported RPM target: $target" >&2
  exit 1
fi
cd "$(dirname "$0")/../../.."
version="$(node release/common/version.mjs)"
# RPM versions cannot contain `-`; `~` sorts prereleases before the final release, as in the deb.
rpm_version="$(printf '%s' "$version" | tr '-' '~')"
release_dir="target/$target/release"
workdir="$(mktemp -d)"
trap 'rm -rf -- "$workdir"' EXIT
files="$workdir/files"
mkdir -p "$files"
install -m755 "$release_dir/plinth" -t "$files"
install -m644 release/linux/plinth.desktop release/linux/plinth-url-handler.desktop \
  "$release_dir/bundle/icons/plinth.png" LICENSE NOTICE -t "$files"
install -m644 release/linux/file-manager/* -t "$files"
install -m644 release/linux/rpm/plinth.spec -t "$workdir"

# Fedora's base image has no rpmbuild; it is installed in a throwaway container that only packages
# the files above. The build tree stays in the container; only the RPM is handed back, owned by the
# runner's user.
image=fedora:42
package="Plinth-$version-linux-x64.rpm"
docker run --rm --volume "$workdir:/work" "$image" bash -euc '
  dnf -y -q install rpm-build >/dev/null
  rpmbuild -bb --define "_topdir /tmp/rpmbuild" --define "plinth_version $1" \
    --define "plinth_files /work/files" /work/plinth.spec
  built=(/tmp/rpmbuild/RPMS/x86_64/plinth-*.rpm)
  ((${#built[@]} == 1)) || { echo "expected one RPM, found ${#built[@]}" >&2; exit 1; }
  cp "${built[0]}" "/work/$3"
  chown "$2" "/work/$3"
' bash "$rpm_version" "$(id -u):$(id -g)" "$package"

docker run --rm --volume "$workdir:/work:ro" "$image" bash -euc '
  dnf -y -q install "/work/$1" >/dev/null
  test "$(rpm -q --qf "%{VERSION}" plinth)" = "$2"
  test "$(plinth --version)" = "plinth $3"
  test -f /usr/share/kio/servicemenus/plinth-open-folder.desktop
  grep -qx "MimeType=x-scheme-handler/plinth;" /usr/share/applications/plinth-url-handler.desktop
  test -f /usr/share/nemo/actions/plinth-open-current-folder.nemo_action
  test -f /usr/share/licenses/plinth/LICENSE
' bash "$package" "$rpm_version" "$version"

install -Dm644 "$workdir/$package" "$release_dir/bundle/rpm/$package"
