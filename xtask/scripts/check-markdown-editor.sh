#!/usr/bin/env bash
# Markdown 实时预览与编辑器的本地回归。支持从任意目录调用。
set -euo pipefail
cd "$(dirname "$0")/../.."

# 保留执行时的检查。即使一项都没跑，cargo test 也会成功退出。
require_tests() {
    awk '{print} /^running [0-9]+ tests?$/ {seen=1; if ($2 == 0) empty=1}
         END {if (!seen || empty) {print "No matching tests. Check the test filters." > "/dev/stderr"; exit 1}}'
}

# --list 也会列出被忽略的用例。两次列举和正式执行使用相同的包、目标与过滤条件。
list_quick_tests() {
    "${quick[@]}" -- --list "$@" "${filters[@]}" | sed -n 's/: test$//p' | LC_ALL=C sort
}

require_quick_groups() {
    local listed ignored runnable filter missing=0
    listed=$(list_quick_tests)
    ignored=$(list_quick_tests --ignored)
    runnable=$(LC_ALL=C comm -23 <(printf '%s\n' "$listed") <(printf '%s\n' "$ignored"))
    for filter in "${filters[@]}"; do
        # libtest 按字面子串匹配，不按正则或通配符匹配。
        if [[ -z "$filter" || "$runnable" != *"$filter"* ]]; then
            printf 'Required Markdown group "%s" has no runnable tests.\n' "$filter" >&2
            missing=1
        fi
    done
    return "$missing"
}

if [[ $# == 1 && $1 == --quick ]]; then
    quick=(cargo test --locked --quiet --lib -p plinth-app -p plinth-editor -p plinth-markdown -p plinth-richtext)
    filters=(
        preview::interleaving:: preview::line_boundaries:: preview::replay:: ime_caret_matches_the_settled_frame
        source_drawer:: cross_container_replace_ invariant_16_ markdown_byte_
        navigation_window_ image_source_window_ ordinary_typing_without_parse
    )
    require_quick_groups
    "${quick[@]}" -- "${filters[@]}" | require_tests
elif [[ $# == 1 && $1 == --latency ]]; then
    cargo test --locked --quiet --release --lib -p plinth-app -- \
        app::snapshot::preview::writing_latency::long_document_ime_latency \
        --exact --ignored --nocapture --test-threads=1 | require_tests
elif [[ $# == 0 ]]; then
    packages=(-p plinth-core -p plinth-editor -p plinth-markdown -p plinth-richtext -p plinth-typeset -p plinth-app)
    cargo fmt --check "${packages[@]}"
    cargo test --locked --quiet --no-fail-fast "${packages[@]}"
    cargo clippy --locked --quiet --all-targets "${packages[@]}" -- -D warnings
else
    echo "Usage: $0 [--quick|--latency]" >&2
    exit 2
fi
