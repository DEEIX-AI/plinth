#!/usr/bin/env bash
# Markdown 实时预览与编辑器的本地回归。支持从任意目录调用。
set -euo pipefail
invocation_dir=$PWD
unset PLINTH_MARKDOWN_CASE PLINTH_MARKDOWN_REPLAY
cd "$(dirname "$0")/../.."

show_markdown_help() {
    cat <<'USAGE'
用 cargo xtask markdown 运行完整的编辑器回归。日常改动可以按需缩小范围。

  --quick                快速检查图谱、回放和相邻模块
  --topics               列出交互图谱的主题和用例数
  --check-topics BASE    对照本地提交 BASE，核对图谱原有的主题和测试名，提示文字变化
  --check-cases BASE     对照本地提交 BASE，检查旧样稿的初稿、操作及逐步预期
  --check-regressions [--staged]  在临时副本重现三种历史故障，默认检查 HEAD，--staged 检查暂存区
  --topic HR HRKEY       只运行指定主题中的测试，可换成其他编号
  --case FILE.md         重放文中的 plinth-case，核对原文、选区和指定的画面
  --replay [view|unicode|ime|blocks|notes|edges] SEED INDEX KEYS [COUNT]
                         从第 INDEX 组开始，按种子 SEED 生成操作，编号从 0 开始
                         每组 KEYS 步（1 到 512），默认只跑一组
                         edges 从 Home、End 或按住 Shift 的行首尾选择开始
  --check-groups         检查用例是否仍存在并可运行，不执行测试
  --latency              在优化构建中测量长文编辑
  --standards --help     查看 CommonMark 与 GFM 的语料及差异检查参数

先试 cargo xtask markdown --case docs/zh-CN/markdown-editing-regressions.md
--case 只读指定文件。--quick 另收集 crates/plinth-app/testdata/markdown-cases/ 里的 .md 样稿。
操作说明见 docs/zh-CN/markdown-interactions.md
USAGE
}

# 保留执行时的检查。即使一项都没跑，cargo test 也会成功退出。
require_tests() {
    awk '{print} /^running [0-9]+ tests?$/ {seen=1; if ($2 == 0) empty=1}
         END {if (!seen || empty) {print "No matching tests. Check the test filters." > "/dev/stderr"; exit 1}}'
}

# libtest 对单个被忽略的用例也会成功返回。按实际通过数收尾。
run_one_replay() {
    cargo test --locked --quiet --lib -p plinth-app -- "app::snapshot::preview::replay::$1" \
        --exact --nocapture --test-threads=1 |
        awk '{print} /^test result: ok\. 1 passed; 0 failed; 0 ignored;/ {passed++}
             /^test result: FAILED/ {failed=1}
             END {if (failed) exit 1; if (passed != 1) {print "No matching tests passed. Check the replay name." > "/dev/stderr"; exit 1}}'
}

# --list 也会列出被忽略的用例。两次列举和正式执行使用相同的包、目标与过滤条件。
list_quick_tests() {
    "${quick[@]}" -- --list "$@" "${filters[@]}" | sed -n 's/^\(.*\): test$/::\1/p' | LC_ALL=C sort
}

# 两个入口使用同一份可执行清单，排除已忽略项。
runnable_tests() {
    local listed ignored
    listed=$(list_quick_tests) || return 1
    ignored=$(list_quick_tests --ignored) || return 1
    LC_ALL=C comm -23 <(printf '%s\n' "$listed") <(printf '%s\n' "$ignored")
}

require_quick_groups() {
    local runnable filter missing=0
    runnable=$(runnable_tests)
    for filter in "${groups[@]}"; do
        # libtest 按字面子串匹配，不按正则或通配符匹配。
        if [[ -z "$filter" || "$runnable" != *"$filter"* ]]; then
            printf 'Required Markdown group "%s" has no runnable tests.\n' "$filter" >&2
            missing=1
        fi
    done
    resolve_chart_cases "${required_cases[*]}" 0 <<< "$runnable" || missing=1
    return "$missing"
}

resolve_chart_cases() {
    # macOS 的 Bash 3.2 对整份名单逐个替换换行会耗时数秒。按字节流转换一次。
    local guide_names
    guide_names=$(printf '%s' "$chart_cases" | LC_ALL=C tr '\n' ' ') || return 1
    # 一次统计模块路径后缀。同前缀变体不能代替原用例，重名的图谱项要补模块路径。
    LC_ALL=C awk -v required="$1" -v emit="$2" -v guide="$guide_names" '
        {
            # --list 输出的每行已补 :: 前缀。跳过它再按模块逐层缩短。
            sub(/^::/, "")
            full = $0
            do { count[$0]++; path[$0] = full } while (sub(/^[^:]+::/, ""))
        }
        END {
            n = split(required, cases, " ")
            for (i = 1; i <= n; ++i) if (!count[cases[i]]) {
                printf "Required Markdown test \"%s\" is missing or ignored.\n", cases[i] > "/dev/stderr"
                failed = 1
            }
            n = split(guide, cases, " ")
            for (i = 1; i <= n; ++i) if (count[cases[i]] != 1) {
                reason = count[cases[i]] ? "ambiguous. Include its module path" : "missing or ignored"
                printf "Interaction test \"%s\" is %s.\n", cases[i], reason > "/dev/stderr"
                failed = 1
            }
            if (failed) exit 1
            if (emit) for (i = 1; i <= n; i++) {
                name = path[cases[i]]
                if (!printed[name]++) print name
            }
        }'
}

quick=(cargo test --locked --quiet --lib -p plinth-core -p plinth-app -p plinth-editor -p plinth-markdown -p plinth-preview -p plinth-richtext -p plinth-typeset)

guide=docs/zh-CN/markdown-interactions.md
chart() {
    LC_ALL=C awk "$@" -f xtask/scripts/markdown-interactions.awk "$guide"
}

# 主题可以只覆盖一个包。按完整测试名逐个核对结果，不要求无关包也有命中。
run_topics() {
    local topic runnable selected name
    for topic in "$@"; do
        if ! [[ $topic =~ ^[a-zA-Z][a-zA-Z0-9_]*$ ]]; then
            printf 'Invalid interaction topic "%s". Use --topics.\n' "$topic" >&2
            return 2
        fi
    done
    chart_cases=$(chart -v topics="$*")
    [[ -n "$chart_cases" ]] || return 1
    filters=()
    while IFS= read -r name; do filters+=("$name"); done <<< "$chart_cases"
    runnable=$(runnable_tests)
    selected=$(resolve_chart_cases "" 1 <<< "$runnable")
    [[ -n "$selected" ]] || return 1
    filters=()
    while IFS= read -r name; do filters+=("$name"); done <<< "$selected"
    "${quick[@]}" -- --exact --format pretty --color never "${filters[@]}" |
        LC_ALL=C awk -v selected="${filters[*]}" '
            BEGIN { n = split(selected, cases, " ") }
            # 预期失败的反例也要等 libtest 确认失败原因正确，才会得到 ok。
            /^test [a-zA-Z0-9_:]+( - should panic)? \.\.\. ok$/ { passed[$2]++ }
            /^running 0 tests$/ || /^test result: ok\. 0 passed/ || /^$/ { next }
            { print }
            END {
                for (i = 1; i <= n; i++) if (passed[cases[i]] != 1) {
                    printf "Expected one passing test for %s.\n", cases[i] > "/dev/stderr"
                    failed = 1
                }
                if (failed) exit 1
            }'
    printf 'Verified %d interaction tests.\n' "${#filters[@]}"
}

if [[ $# == 1 && ( $1 == --help || $1 == -h ) ]]; then
    show_markdown_help
elif [[ $# == 1 && $1 == --topics ]]; then
    chart -v list=1
elif [[ $# == 2 && $1 == --check-topics && -n $2 ]]; then
    export GIT_NO_LAZY_FETCH=1
    base=$(git rev-parse --verify --end-of-options "$2^{commit}")
    if ! git cat-file -e "$base:$guide" 2>/dev/null; then
        printf 'No interaction guide at %s. Choose a local commit containing %s.\n' "$base" "$guide" >&2
        exit 1
    fi
    git cat-file blob "$base:$guide" | LC_ALL=C awk -v compare=1 -f xtask/scripts/markdown-interactions.awk - "$guide"
elif [[ $# == 2 && $1 == --check-cases && -n $2 ]]; then
    export GIT_NO_LAZY_FETCH=1
    base=$(git rev-parse --verify --end-of-options "$2^{commit}")
    python3 -B xtask/scripts/markdown_cases.py "$base"
elif [[ ${1-} == --check-regressions ]]; then
    shift
    python3 -B xtask/scripts/markdown_regressions.py "$@"
elif [[ $# -ge 2 && $1 == --topic ]]; then
    shift
    run_topics "$@"
elif [[ $# == 0 || ( $# == 1 && ( $1 == --quick || $1 == --check-groups ) ) ]]; then
    # 按组运行全部新回放，同时保护容易漏掉的单项。libtest 对过滤词取并集。
    required_cases=(
        markdown_interaction_diagrams_render_at_two_widths
        preview::replay::examples::writing_examples_match_every_step
        preview::replay::paths::generated_edit_paths
        preview::replay::paths::generated_view_and_unicode_paths
        preview::replay::paths::generated_composition_paths
        preview::replay::paths::generated_list_block_paths
        preview::replay::paths::generated_definition_paths
        preview::replay::paths::generated_line_edge_paths
        bare_heading_marks_keep_source_positions_while_composing
        body_rules_after_a_header_are_exported_as_markdown_content
        body_rules_after_front_matter_survive_incremental_edits
        body_rules_inside_and_outside_quotes_are_never_metadata
        body_rules_keep_search_hits_at_source_lines
        body_rules_opened_with_a_blank_line_keep_fields_in_the_body
        code::tests::inline_code_only_takes_space_for_visible_delimiters
        inline_tab_target_uses_only_the_current_link_span
        list_indent_keeps_its_owner_between_large_unselected_rows
        list_indent_stale_table_does_not_capture_prose_above_its_header
        list_indent_stale_table_outside_the_window_does_not_become_prose
        list_indent_truncated_window_protects_code_and_unseen_owners
        list_indent_uses_the_nearest_owner_and_excludes_extra_spaces
        navigation_window_clears_position_bound_state_but_keeps_table_edits
        pending_marks_expire_on_document_revision_or_selection_changes
        preview::replay::containers::deleting_task_separator_keeps_the_outer_bullet
        preview::replay::containers::existing_item_paragraphs_keep_the_parent_content_column
        preview::replay::containers::hard_break_keeps_both_pasted_items_inside_the_quote
        preview::replay::containers::quote_depth_and_siblings_survive_replacing_an_empty_item
        preview::replay::containers::saved_quote_retains_two_ordered_items_and_their_original_children
        preview::replay::containers::typed_item_paragraphs_keep_siblings_and_pasted_structure
        preview::replay::headings::hand_typed_heading_stays_at_body_size_through_composition
        preview::replay::headings::lists::list_heading_draft_keeps_the_item_row_through_ime_and_undo
        preview::replay::headings::lists::list_heading_keeps_following_paragraphs_until_empty_enter
        preview::replay::headings::lists::nested_heading_opens_a_child_peer_without_renumbering_the_next_parent
        preview::replay::headings::quoted::arrows_confirm_the_quoted_heading_before_composing_in_another_leaf
        preview::replay::headings::quoted::empty_quote_exits_one_level_and_keeps_handwritten_gaps
        preview::replay::headings::quoted::quote_backspace_only_retracts_the_typed_separator
        preview::replay::headings::quoted::quoted_heading_burst_and_composition_preserve_siblings
        preview::replay::headings::quoted::quoted_heading_waits_for_enter_and_leaves_no_trailing_quote
        preview::replay::headings::saving_keeps_the_draft_but_reopening_shows_a_heading
        preview::replay::headings::split_and_undo_restore_both_draft_and_caret
        preview::replay::headings::transitions::backspacing_a_saved_literal_to_bare_marks_keeps_the_row
        preview::replay::headings::transitions::crossing_matches_reopened_heading_and_body_on_the_first_frame
        preview::replay::headings::transitions::hashes_after_prose_keep_the_body_row_until_confirmation
        preview::replay::headings::transitions::leaving_a_filled_heading_confirms_before_the_next_keystroke
        preview::replay::headings::transitions::leaving_and_returning_between_frames_does_not_reopen_the_draft
        preview::replay::inline::pasted_code_and_typed_pairs_keep_following_text_outside
        preview::replay::inline::tab_exits_the_entire_link_before_typing
        preview::replay::inline::typed_delimiters_close_once_and_reenter_at_the_inner_edge
        preview::replay::inline::visual::heading_list_and_tab_inside_a_pasted_fence_are_code
        preview::replay::inline::visual::inline_code_expands_on_click_without_changing_the_hit
        preview::replay::inline::visual::inline_style_stays_inside_delimiters_when_reentering
        preview::replay::inline::visual::marker_retraction_and_decimal_to_list_leave_normal_prose
        preview::replay::inline::visual::rule_preview_tracks_typing_without_jumping
        preview::replay::inline::visual::saved_draft_confirms_and_supports_reentry_from_the_next_line
        preview::replay::inline::visual::select_all_after_typing_expands_from_block_to_document
        preview::replay::inline::visual::typed_prefixes_keep_tags_breaks_and_reversible_indents
        preview::replay::markers::clicking_an_existing_rule_keeps_following_prose_in_place
        preview::replay::markers::fences::leaving_a_partial_or_paired_fence_keeps_the_following_paragraph
        preview::replay::markers::fences::paired_paste_in_the_middle_undoes_in_one_step
        preview::replay::markers::fences::paste_leaves_existing_fences_tables_and_literal_text_alone
        preview::replay::markers::fences::paste_then_click_away_keeps_following_text_outside_code
        preview::replay::markers::fences::pasted_opener_then_enter_closes_before_existing_prose
        preview::replay::markers::fences::source_mode_pastes_an_opener_literally
        preview::replay::markers::first_character_in_an_empty_note_survives_a_slow_initial_parse
        preview::replay::markers::line_end::click_at_right_edge_of_inactive_row_reaches_its_trailing_space
        preview::replay::markers::line_end::newly_opened_trailing_space_precedes_typed_bold_and_pasted_code
        preview::replay::markers::list_enter_preserves_previous_body_and_resets_separator
        preview::replay::markers::rule_fourth_dash_and_backspace_keep_the_same_row
        preview::replay::markers::task_fullwidth_pair_waits_for_the_outer_space_and_respects_settings
        preview::replay::markers::task_history_branch_at_the_same_position_cannot_reuse_confirmation
        preview::replay::markers::task_pasted_brackets_need_a_separator_before_conversion
        preview::replay::markers::task_typing_and_backspace_edit_literal_brackets
        preview::replay::tabs::code_tabs_follow_document_stops_without_expanding_source
        preview::replay::tabs::lists::outdenting_an_empty_child_keeps_following_siblings_with_their_parent
        preview::replay::tabs::lists::selected_item_paragraphs_indent_only_prose_and_preserve_blank_quote_lines
        preview::replay::tabs::lists::tab_across_a_list_and_its_fence_or_table_moves_the_same_subtree_both_ways
        preview::replay::tabs::lists::tab_in_a_list_continuation_preserves_the_owner_during_late_parsing
        preview::replay::tabs::outdent_reverses_only_the_separator_added_by_tab
        preview::replay::tabs::seeded_indent_edits_preserve_neighbors_and_caret
        preview::replay::tabs::typed_indent_survives_focus_changes_and_reopen
    )
    groups=(
        markdown_interaction_diagrams_render_at_two_widths
        preview::interleaving:: preview::line_boundaries:: preview::replay:: ime_caret_matches_the_settled_frame
        source_drawer:: cross_container_replace_ invariant_16_ markdown_byte_ typing_merges_
        list_indent_ navigation_window_ image_source_window_ ordinary_typing_without_parse
        bare_heading_marks_ body_rules_ inline_code_ inline_tab_target_ inline_pair_ pending_marks_
    )
    chart_cases=$(chart)
    filters=("${groups[@]}")
    while IFS= read -r name; do
        filters+=("$name")
    done <<< "$chart_cases"
    require_quick_groups
    if [[ $# == 0 ]]; then
        packages=(-p plinth-core -p plinth-editor -p plinth-markdown -p plinth-preview -p plinth-richtext -p plinth-typeset -p plinth-app)
        cargo fmt --check "${packages[@]}"
        cargo test --locked --quiet --no-fail-fast "${packages[@]}"
        cargo clippy --locked --quiet --all-targets "${packages[@]}" -- -D warnings
    elif [[ $1 == --quick ]]; then
        "${quick[@]}" -- "${filters[@]}" | require_tests
    fi
elif [[ $# == 2 && $1 == --case ]]; then
    input=$2
    if [[ $input != /* ]]; then input="$invocation_dir/$input"; fi
    if [[ ! -f "$input" ]]; then
        echo "Expected --case FILE.md with an existing file." >&2
        exit 2
    fi
    PLINTH_MARKDOWN_CASE="$input" run_one_replay examples::writing_examples_match_every_step
elif [[ $# -gt 0 && $1 == --replay ]]; then
    profile=
    if [[ ${2-} == view || ${2-} == unicode || ${2-} == ime || ${2-} == blocks || ${2-} == notes || ${2-} == edges ]]; then
        profile=" $2"
        shift
    fi
    count=${5-1}
    if [[ $# != 4 && $# != 5 ]] || ! [[ $2 =~ ^[0-9]+$ && $3 =~ ^[0-9]+$ &&
        $4 =~ ^[1-9][0-9]{0,2}$ && $4 -le 512 && $count =~ ^[1-9][0-9]*$ ]]; then
        echo "Expected --replay [view|unicode|ime|blocks|notes|edges] SEED INDEX KEYS [COUNT] (decimal numbers, KEYS 1..512, COUNT > 0)" >&2
        exit 2
    fi
    PLINTH_MARKDOWN_REPLAY="$2 $3 $4 $count$profile" run_one_replay paths::generated_edit_paths
elif [[ $# == 1 && $1 == --latency ]]; then
    cargo test --locked --quiet --release --lib -p plinth-app -- \
        app::snapshot::preview::writing_latency::long_document_ime_latency \
        --exact --ignored --nocapture --test-threads=1 | require_tests
else
    show_markdown_help >&2
    exit 2
fi
