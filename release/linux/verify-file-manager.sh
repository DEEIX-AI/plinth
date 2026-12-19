#!/usr/bin/env bash
# Run against an extracted package tree or an installed package in the release test container.
set -euo pipefail
share="${1%/}/usr/share"
templates="$share/plinth/file-manager"
configure="$templates/configure"
test -x "$configure"
grep -q 'text/markdown;' "$share/applications/plinth.desktop"
grep -qx 'MimeType=x-scheme-handler/plinth;' "$share/applications/plinth-url-handler.desktop"
for path in "$share/kio/servicemenus"/plinth-open-* "$share/nemo/actions"/plinth-open-*; do
  [[ ! -e "$path" && ! -L "$path" ]]
done
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export XDG_DATA_HOME="$work/local data"
for manager in dolphin nemo; do
  if [[ $manager = dolphin ]]; then
    dir="$XDG_DATA_HOME/kio/servicemenus"
    ext=desktop
  else
    dir="$XDG_DATA_HOME/nemo/actions"
    ext=nemo_action
  fi
  file="$dir/plinth-open-file.$ext"
  folder="$dir/plinth-open-folder.$ext"
  background="$dir/plinth-open-current-folder.$ext"
  "$configure" enable "$manager" files
  "$configure" enable "$manager" files
  [[ -L "$file" && -f "$file" && ! -e "$folder" && ! -e "$background" ]]
  "$configure" enable "$manager" folders
  [[ -L "$folder" && -f "$folder" ]]
  if [[ $manager = nemo ]]; then
    [[ -L "$background" && -f "$background" ]]
  else
    [[ -x "$file" && -x "$folder" ]]
    if grep -q 'X-KDE-Priority=TopLevel' "$file" "$folder"; then exit 1; fi
  fi
  "$configure" disable "$manager" files
  [[ ! -L "$file" && -L "$folder" ]]
  "$configure" disable "$manager" all
  [[ ! -L "$folder" && ! -L "$background" ]]
  echo custom >"$folder"
  if "$configure" enable "$manager" all 2>/dev/null; then exit 1; fi
  [[ ! -L "$file" ]]
  "$configure" disable "$manager" all
  grep -qx custom "$folder"
done
