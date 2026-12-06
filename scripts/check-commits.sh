#!/usr/bin/env bash
set -euo pipefail

if (( $# < 2 || $# > 3 )); then
    echo 'Usage: bash scripts/check-commits.sh BASE HEAD [PR_TITLE]' >&2
    exit 2
fi

# The character classes below match printable ASCII in the C locale.
export LC_ALL=C
pattern='^(build|chore|ci|docs|feat|fix|perf|refactor|revert|style|test): [[:graph:]][[:print:]]*$'
exempt='^(Revert "|fixup! |squash! |amend! )'
hint='Use "type: subject" in printable ASCII. See Commit Messages in .github/CONTRIBUTING.md.'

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

range=("$base..$head")
# v0.0.5 shipped a snapshot containing this dev tip without merging its history.
# The first same-repository dev promotion can connect that already released
# history. Every subject added after the pinned tip still needs to pass.
legacy_dev=17b57ddd46803398640b79aa795e2e6463ef4ae9
if [[ "${GITHUB_BASE_REF:-}" == main && "${PLINTH_DEV_PROMOTION:-}" == true ]] \
    && git merge-base --is-ancestor "$legacy_dev" "$head" 2>/dev/null; then
    range+=("^$legacy_dev")
fi

commits=$(git log --no-merges --format='%H %s' "${range[@]}")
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
