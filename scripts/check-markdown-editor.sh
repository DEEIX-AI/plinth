#!/usr/bin/env bash
# Markdown 实时预览与编辑器的本地回归。支持从任意目录调用。
set -euo pipefail
cd "$(dirname "$0")/.."

# libtest 的过滤器过期时，即使一项都没跑，cargo test 也会成功退出。
require_tests() {
    awk '{print} /^running 0 tests$/ {empty=1}
         END {if (empty) {print "No matching tests. Check the test filters." > "/dev/stderr"; exit 1}}'
}

if [[ $# == 1 && $1 == --quick ]]; then
    cargo test --locked --quiet --lib -p plinth-app -p plinth-editor -p plinth-markdown -p plinth-richtext -- \
        preview::interleaving:: preview::replay:: ime_caret_matches_the_settled_frame source_drawer:: combination_matrix:: invariant_16_ \
        markdown_byte_ navigation_window_ image_source_window_ ordinary_typing_without_parse | require_tests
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
