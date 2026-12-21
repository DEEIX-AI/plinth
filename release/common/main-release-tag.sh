#!/usr/bin/env bash
set -euo pipefail

mode="$1"
tag="$2"
source_sha="$3"
case "$mode" in
  check|create) ;;
  *) echo "unsupported tag operation: $mode" >&2; exit 2 ;;
esac
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]
ref="refs/tags/$tag"
git check-ref-format "$ref"
test "$source_sha" = "$(git rev-parse HEAD)"

# ls-remote exits with status 2 when the tag is absent. Transport errors are
# failures rather than evidence that the version is unused.
if refs=$(git ls-remote --exit-code --tags origin "$ref" "$ref^{}"); then
  if [[ "$mode" == create ]]; then
    tag_sha=$(awk -v peeled="$ref^{}" '
      $2 == peeled { print $1; found = 1; exit }
      NR == 1 { first = $1 }
      END { if (!found) print first }
    ' <<< "$refs")
    if [[ "$tag_sha" == "$source_sha" ]]; then
      echo "$tag already points to $source_sha"
      exit 0
    fi
  fi
  echo "$tag already exists" >&2
  exit 1
else
  status=$?
  if [[ "$status" != 2 ]]; then exit "$status"; fi
fi

if [[ "$mode" == create ]]; then
  git config user.name 'github-actions[bot]'
  git config user.email '41898282+github-actions[bot]@users.noreply.github.com'
  git tag -a "$tag" -m "Release $tag" "$source_sha"
  git push origin "$ref"
fi
