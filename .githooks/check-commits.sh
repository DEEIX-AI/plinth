#!/usr/bin/env bash
set -euo pipefail

if (( $# < 2 || $# > 3 )); then
    echo 'Usage: bash .githooks/check-commits.sh BASE HEAD [PR_TITLE]' >&2
    exit 2
fi

# The character classes below match printable ASCII in the C locale.
export LC_ALL=C
types='build|chore|ci|docs|feat|fix|perf|refactor|revert|style|test'
scope='[a-z0-9]+(-[a-z0-9]+)*'
pattern="^($types)(\\($scope(,$scope)*\\))?: [[:graph:]][[:print:]]*$"
exempt='^(Revert "|fixup! |squash! |amend! )'
hint='Use "type: subject" or "type(scope): subject" in printable ASCII. See .github/CONTRIBUTING.md.'

base=$(git rev-parse --verify --end-of-options "$1^{commit}")
head=$(git rev-parse --verify --end-of-options "$2^{commit}")

if (( $# == 3 )); then
    title=$3
    # The title of a promotion PR may describe the merge into main.
    if [[ ! "$title" =~ $pattern && ! "$title" =~ $exempt ]] \
        && [[ "${GITHUB_BASE_REF:-}" != main || "$title" != Merge\ * ]]; then
        printf 'Invalid pull request title: %q\n%s\n' "$title" "$hint" >&2
        exit 1
    fi
fi

commits=$(git log --no-merges --format='%H %s' "$base..$head")
status=0
while IFS= read -r line; do
    [[ -n "$line" ]] || continue
    sha="${line%% *}"
    subject="${line#* }"
    if [[ ! "$subject" =~ $pattern && ! "$subject" =~ $exempt ]]; then
        printf 'Invalid commit subject: %.12s %s\n' "$sha" "$subject" >&2
        status=1
    fi
done <<< "$commits"

if (( status != 0 )); then
    printf '%s\n' "$hint" >&2
fi
exit "$status"
