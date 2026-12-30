"""Exercise the Markdown check with real Cargo and libtest in a tiny workspace."""
import os
import re
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from markdown_regressions import run as run_regressions, verify


SCRIPT = Path(__file__).with_name("check-markdown-editor.sh")
CHART = Path("docs/zh-CN/markdown-interactions.md")
LIBS = {
    "plinth-app": """
        mod app { mod snapshot { mod preview {
            mod interleaving {
                #[test] fn edit() { std::fs::File::create_new("ran-edit").unwrap(); }
                #[test] fn cross_container_replace_paste() {}
            }
            mod line_boundaries {
                #[test] fn hard_break() { std::fs::File::create_new("ran-boundary").unwrap(); }
            }
            mod replay {
                mod examples {
                    #[test] fn writing_examples_match_every_step() {
                        if let Some(path) = std::env::var_os("PLINTH_MARKDOWN_CASE") {
                            std::fs::write("ran-case", std::fs::read(path).unwrap()).unwrap();
                        }
                    }
                }
                mod paths {
                    #[test] fn generated_view_and_unicode_paths() {}
                    #[test] fn generated_composition_paths() {}
                    #[test] fn generated_list_block_paths() {}
                    #[test] fn generated_definition_paths() {}
                    #[test] fn generated_line_edge_paths() {}
                    #[test] fn generated_edit_paths() {
                        if let Ok(spec) = std::env::var("PLINTH_MARKDOWN_REPLAY") {
                            std::fs::write("ran-path", spec).unwrap();
                        }
                    }
                }
                mod containers {
                    #[test] fn deleting_task_separator_keeps_the_outer_bullet() {}
                    #[test] fn typed_item_paragraphs_keep_siblings_and_pasted_structure() {}
                    #[test] fn existing_item_paragraphs_keep_the_parent_content_column() {}
                    #[test] fn quote_depth_and_siblings_survive_replacing_an_empty_item() {}
                    #[test] fn hard_break_keeps_both_pasted_items_inside_the_quote() {}
                    #[test] fn saved_quote_retains_two_ordered_items_and_their_original_children() {}
                }
                #[test] fn replay_one() {}
                mod headings {
                    mod lists {
                        #[test] fn list_heading_draft_keeps_the_item_row_through_ime_and_undo() {}
                        #[test] fn list_heading_keeps_following_paragraphs_until_empty_enter() {}
                        #[test] fn nested_heading_opens_a_child_peer_without_renumbering_the_next_parent() {}
                    }
                    mod quoted {
                        #[test] fn arrows_confirm_the_quoted_heading_before_composing_in_another_leaf() {}
                        #[test] fn empty_quote_exits_one_level_and_keeps_handwritten_gaps() {}
                        #[test] fn quote_backspace_only_retracts_the_typed_separator() {}
                        #[test] fn quoted_heading_burst_and_composition_preserve_siblings() {}
                        #[test] fn quoted_heading_waits_for_enter_and_leaves_no_trailing_quote() {}
                    }
                    mod transitions {
                        #[test] fn backspacing_a_saved_literal_to_bare_marks_keeps_the_row() {}
                        #[test] fn crossing_matches_reopened_heading_and_body_on_the_first_frame() {}
                        #[test] fn hashes_after_prose_keep_the_body_row_until_confirmation() {}
                        #[test] fn leaving_a_filled_heading_confirms_before_the_next_keystroke() {}
                        #[test] fn leaving_and_returning_between_frames_does_not_reopen_the_draft() {}
                    }
                    #[test] fn saving_keeps_the_draft_but_reopening_shows_a_heading() {}
                    #[test] fn hand_typed_heading_stays_at_body_size_through_composition() {}
                    #[test] fn split_and_undo_restore_both_draft_and_caret() {}
                }
                mod inline {
                    mod visual {
                        #[test] fn heading_list_and_tab_inside_a_pasted_fence_are_code() {}
                        #[test] fn inline_code_expands_on_click_without_changing_the_hit() {}
                        #[test] fn inline_style_stays_inside_delimiters_when_reentering() {}
                        #[test] fn marker_retraction_and_decimal_to_list_leave_normal_prose() {}
                        #[test] fn rule_preview_tracks_typing_without_jumping() {}
                        #[test] fn saved_draft_confirms_and_supports_reentry_from_the_next_line() {}
                        #[test] fn select_all_after_typing_expands_from_block_to_document() {}
                        #[test] fn typed_prefixes_keep_tags_breaks_and_reversible_indents() {}
                    }
                    #[test] fn typed_delimiters_close_once_and_reenter_at_the_inner_edge() {}
                    #[test] fn pasted_code_and_typed_pairs_keep_following_text_outside() {}
                    #[test] fn tab_exits_the_entire_link_before_typing() {}
                }
                mod markers {
                    #[test] fn clicking_an_existing_rule_keeps_following_prose_in_place() {}
                    #[test] fn rule_fourth_dash_and_backspace_keep_the_same_row() {}
                    mod fences {
                        #[test] fn leaving_a_partial_or_paired_fence_keeps_the_following_paragraph() {}
                        #[test] fn paired_paste_in_the_middle_undoes_in_one_step() {}
                        #[test] fn paste_leaves_existing_fences_tables_and_literal_text_alone() {}
                        #[test] fn paste_then_click_away_keeps_following_text_outside_code() {}
                        #[test] fn pasted_opener_then_enter_closes_before_existing_prose() {}
                        #[test] fn source_mode_pastes_an_opener_literally() {}
                    }
                    mod line_end {
                        #[test] fn click_at_right_edge_of_inactive_row_reaches_its_trailing_space() {}
                        #[test] fn newly_opened_trailing_space_precedes_typed_bold_and_pasted_code() {}
                    }
                    #[test] fn task_pasted_brackets_need_a_separator_before_conversion() {}
                    #[test] fn task_typing_and_backspace_edit_literal_brackets() {}
                    #[test] fn task_fullwidth_pair_waits_for_the_outer_space_and_respects_settings() {}
                    #[test] fn task_history_branch_at_the_same_position_cannot_reuse_confirmation() {}
                    #[test] fn list_enter_preserves_previous_body_and_resets_separator() {}
                    #[test] fn first_character_in_an_empty_note_survives_a_slow_initial_parse() {}
                }
                mod tabs {
                    mod lists {
                        #[test] fn outdenting_an_empty_child_keeps_following_siblings_with_their_parent() {}
                        #[test] fn selected_item_paragraphs_indent_only_prose_and_preserve_blank_quote_lines() {}
                        #[test] fn tab_across_a_list_and_its_fence_or_table_moves_the_same_subtree_both_ways() {}
                        #[test] fn tab_in_a_list_continuation_preserves_the_owner_during_late_parsing() {}
                    }
                    #[test] fn outdent_reverses_only_the_separator_added_by_tab() {}
                    #[test] fn code_tabs_follow_document_stops_without_expanding_source() {}
                    #[test] fn seeded_indent_edits_preserve_neighbors_and_caret() {}
                    #[test] fn typed_indent_survives_focus_changes_and_reopen() {}
                }
            }
            mod writing_latency {
                #[test] fn ime_caret_matches_the_settled_frame() {}
                #[test] #[ignore] fn long_document_ime_latency() {
                    assert!(!cfg!(debug_assertions));
                    std::fs::write("ran-latency", "").unwrap();
                }
            }
            mod source_drawer { #[test] fn open() {} }
            #[test] fn invariant_16_undo() {}
            #[test] fn unrelated() { panic!("outside the quick check"); }
        }}}
    """,
    "plinth-core": "#[test] fn typing_merges_and_seals_after_save() {}",
    "plinth-editor": "#[test] fn markdown_byte_steps() {}",
    "plinth-typeset": """
        #[test] fn markdown_interaction_diagrams_render_at_two_widths() {}
        mod code { mod tests {
            #[test] fn inline_code_only_takes_space_for_visible_delimiters() {}
        }}
    """,
    "plinth-markdown": """
        #[test] fn list_indent_uses_the_nearest_owner_and_excludes_extra_spaces() {}
        #[test] fn bare_heading_marks_keep_source_positions_while_composing() {}
        #[test] fn image_source_window_wiki() {}
        #[test] fn body_rules_after_front_matter_survive_incremental_edits() {}
        #[test] fn body_rules_inside_and_outside_quotes_are_never_metadata() {}
        #[test] fn body_rules_keep_search_hits_at_source_lines() {}
    """,
    "plinth-preview": """
        #[test] fn body_rules_after_a_header_are_exported_as_markdown_content() {}
        #[test] fn body_rules_opened_with_a_blank_line_keep_fields_in_the_body() {
            std::fs::File::create_new("ran-export").unwrap();
        }
    """,
    "plinth-richtext": """
        #[test] fn list_indent_keeps_its_owner_between_large_unselected_rows() {}
        #[test] fn list_indent_stale_table_does_not_capture_prose_above_its_header() {}
        #[test] fn list_indent_stale_table_outside_the_window_does_not_become_prose() {}
        #[test] fn list_indent_truncated_window_protects_code_and_unseen_owners() {}
        #[test] fn navigation_window_tracks_edits() {}
        #[test] fn navigation_window_clears_position_bound_state_but_keeps_table_edits() {}
        #[test] fn pending_marks_expire_on_document_revision_or_selection_changes() {}
        #[test] fn inline_pair_supports_underscore_with_word_guard_and_backspace_pair_delete() {}
        #[test] fn inline_tab_target_uses_only_the_current_link_span() {}
        #[test] fn ordinary_typing_without_parse_skips_scans() {}
    """,
}


class MarkdownCheckTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        root = Path(tmp.name) / "source"
        cls.app = root / "plinth-app"
        cls.script = root / "xtask/scripts" / SCRIPT.name
        cls.script.parent.mkdir(parents=True)
        cls.script.write_bytes(SCRIPT.read_bytes())
        for name in ("markdown-interactions.awk", "markdown_cases.py"):
            cls.script.with_name(name).write_bytes(SCRIPT.with_name(name).read_bytes())
        cls.chart = root / CHART
        cls.chart.parent.mkdir(parents=True)
        cls.editor = root / "plinth-editor"
        cls.probe = cls.editor / "ran-chart"
        fixtures = []

        def mock_case(match):
            name = f"chart_case_{len(fixtures)}"
            body = '' if fixtures else 'std::fs::File::create_new("ran-chart").unwrap();'
            fixtures.append(f"#[test] fn {name}() {{ {body} }}")
            return f"| `{name}` |"

        guide = (SCRIPT.parents[2] / CHART).read_text(encoding="utf-8")
        cls.guide = re.sub(r"\| `[a-zA-Z_][a-zA-Z0-9_:]*` \|$", mock_case, guide, flags=re.M)
        cls.chart.write_text(cls.guide, encoding="utf-8")
        cls.editor_source = LIBS["plinth-editor"] + "\n" + "\n".join(fixtures)
        target = str(root / "target")
        cls.env = dict(os.environ, CARGO_TARGET_DIR=target, CARGO_BUILD_BUILD_DIR=target, CARGO_NET_OFFLINE="true")
        (root / "Cargo.toml").write_text('[workspace]\nmembers = ["plinth-*"]\nresolver = "2"\n')
        for name, source in LIBS.items():
            package = root / name
            (package / "src").mkdir(parents=True)
            (package / "Cargo.toml").write_text(
                f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n'
            )
            if package == cls.editor:
                source = cls.editor_source
            (package / "src/lib.rs").write_text(source)
        subprocess.run(["cargo", "generate-lockfile"], cwd=root, env=cls.env, check=True)

    def check_script(self, source, mode="--quick", *args):
        self.probe.unlink(missing_ok=True)
        (self.app / "src/lib.rs").write_text(source)
        (self.app.parent / "plinth-preview/ran-export").unlink(missing_ok=True)
        for marker in ("ran-edit", "ran-boundary", "ran-latency", "ran-new", "ran-path", "ran-case"):
            (self.app / marker).unlink(missing_ok=True)
        return subprocess.run(
            ["bash", str(self.script), mode, *args], cwd=self.app, env=self.env,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
        )

    def test_fault_checks_leave_shared_cargo_directories_untouched(self):
        repo = self.app.parent
        shared = repo.parent / "shared"
        with patch.dict(os.environ, CARGO_TARGET_DIR=str(shared / "target"),
                        CARGO_BUILD_BUILD_DIR=str(shared / "build")):
            run_regressions(repo, {"navigation_window_tracks_edits": ""}, False)
        self.assertFalse(shared.exists())

    def test_guide_rejects_missing_sections_diagrams_rows_and_non_names(self):
        self.addCleanup(self.chart.write_text, self.guide, encoding="utf-8")
        for change, message in [
            (self.guide.replace("## HR ", "## OTHER ", 1), "Missing interaction section"),
            (self.guide.replace("```mermaid", "```text", 1), "Expected one Mermaid"),
            (re.sub(r"^.*`chart_case_0`.*\n", "", self.guide, flags=re.M), "Missing interaction cases"),
            (self.guide.replace("`chart_case_0`", "`--ignored`"), "Invalid interaction row"),
        ]:
            with self.subTest(expected=message):
                self.chart.write_text(change, encoding="utf-8")
                result = self.check_script(LIBS["plinth-app"], "--check-groups")
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(message, result.stdout)
                self.assertFalse(self.probe.exists())

    def test_guide_requires_one_exact_runnable_name_even_outside_replay(self):
        lib = self.editor / "src/lib.rs"
        self.addCleanup(lib.write_text, self.editor_source)
        source = self.editor_source.replace("fn chart_case_0()", "#[ignore] fn chart_case_0()")
        lib.write_text(source + """
            #[test] fn chart_case_0_extra() {}
            mod elsewhere { #[test] fn chart_case_1() {} }
        """)
        result = self.check_script(LIBS["plinth-app"])
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn('"chart_case_0" is missing or ignored', result.stdout)
        self.assertIn('"chart_case_1" is ambiguous', result.stdout)
        self.assertFalse((self.app / "ran-edit").exists())

    def test_guide_qualified_path_and_crlf(self):
        self.addCleanup(self.chart.write_text, self.guide, encoding="utf-8")
        guide = self.guide.replace("`chart_case_1`", "`here::chart_case_1`")
        self.chart.write_bytes(guide.replace("\n", "\r\n").encode())
        lib = self.editor / "src/lib.rs"
        self.addCleanup(lib.write_text, self.editor_source)
        lib.write_text(self.editor_source + "mod here { #[test] fn chart_case_1() {} }")
        result = self.check_script(LIBS["plinth-app"])
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertTrue(self.probe.exists())

    def test_missing_group_fails_before_other_tests_run(self):
        result = self.check_script(LIBS["plinth-app"].replace("mod replay", "mod renamed"))
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("preview::replay::", result.stdout)
        self.assertFalse((self.app / "ran-edit").exists())

    def test_missing_replay_subgroup_fails_even_with_other_replays(self):
        result = self.check_script(LIBS["plinth-app"].replace("mod tabs", "mod renamed"))
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("preview::replay::tabs::", result.stdout)
        self.assertFalse((self.app / "ran-edit").exists())

    def test_ci_reports_missing_visual_quote_and_fence_checks_together(self):
        cases = (
            "clicking_an_existing_rule_keeps_following_prose_in_place",
            "rule_fourth_dash_and_backspace_keep_the_same_row",
            "rule_preview_tracks_typing_without_jumping",
            "typed_indent_survives_focus_changes_and_reopen",
            "inline_style_stays_inside_delimiters_when_reentering",
            "inline_code_expands_on_click_without_changing_the_hit",
            "backspacing_a_saved_literal_to_bare_marks_keeps_the_row",
            "crossing_matches_reopened_heading_and_body_on_the_first_frame",
            "hashes_after_prose_keep_the_body_row_until_confirmation",
            "leaving_a_filled_heading_confirms_before_the_next_keystroke",
            "list_heading_draft_keeps_the_item_row_through_ime_and_undo",
            "list_heading_keeps_following_paragraphs_until_empty_enter",
            "nested_heading_opens_a_child_peer_without_renumbering_the_next_parent",
            "outdenting_an_empty_child_keeps_following_siblings_with_their_parent",
            "selected_item_paragraphs_indent_only_prose_and_preserve_blank_quote_lines",
            "tab_across_a_list_and_its_fence_or_table_moves_the_same_subtree_both_ways",
            "tab_in_a_list_continuation_preserves_the_owner_during_late_parsing",
            "quoted_heading_waits_for_enter_and_leaves_no_trailing_quote",
            "paste_then_click_away_keeps_following_text_outside_code",
        )
        source = LIBS["plinth-app"]
        for case in cases:
            source = source.replace(f"fn {case}", f"#[ignore] fn {case}")
        result = self.check_script(source, "--check-groups")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        for case in cases:
            self.assertIn(case, result.stdout)

    def test_ignored_list_indent_cases_fail_even_when_the_group_still_runs(self):
        cases = {
            "plinth-markdown": "list_indent_uses_the_nearest_owner_and_excludes_extra_spaces",
            "plinth-richtext": "list_indent_stale_table_does_not_capture_prose_above_its_header",
        }
        for package, name in cases.items():
            lib = self.app.parent / package / "src/lib.rs"
            self.addCleanup(lib.write_text, LIBS[package])
            lib.write_text(LIBS[package].replace(f"fn {name}", f"#[ignore] fn {name}"))
        result = self.check_script(LIBS["plinth-app"], "--check-groups")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        for name in cases.values():
            self.assertIn(name, result.stdout)

    def test_missing_export_case_fails_even_with_other_body_rules(self):
        lib = self.app.parent / "plinth-preview/src/lib.rs"
        self.addCleanup(lib.write_text, LIBS["plinth-preview"])
        name = "body_rules_opened_with_a_blank_line_keep_fields_in_the_body"
        lib.write_text(LIBS["plinth-preview"].replace(name, f"{name}_extra"))
        result = self.check_script(LIBS["plinth-app"])
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(name, result.stdout)
        self.assertFalse((self.app / "ran-edit").exists())

    def test_reports_all_misspelled_filters(self):
        original = self.script.read_bytes()
        self.addCleanup(self.script.write_bytes, original)
        broken = original.replace(b"preview::replay::", b"preview::replaay::")
        self.script.write_bytes(broken.replace(b"navigation_window_", b"navigation_wndow_"))
        result = self.check_script(LIBS["plinth-app"])
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("preview::replaay::", result.stdout)
        self.assertIn("navigation_wndow_", result.stdout)
        self.assertFalse((self.app / "ran-edit").exists())

    def test_ci_lists_without_running_tests(self):
        result = self.check_script(LIBS["plinth-app"], "--check-groups")
        self.assertFalse(self.probe.exists())
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertFalse((self.app / "ran-edit").exists())
        self.assertFalse((self.app.parent / "plinth-preview/ran-export").exists())

    def test_ignored_required_case_does_not_count(self):
        name = "quote_depth_and_siblings_survive_replacing_an_empty_item"
        source = LIBS["plinth-app"].replace(f"fn {name}", f"#[ignore] fn {name}")
        result = self.check_script(source, "--check-groups")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(name, result.stdout)
        self.assertFalse((self.app / "ran-edit").exists())

    def test_new_tests_run_alongside_ignored_tests(self):
        source = LIBS["plinth-app"].replace(
            "fn replay_one() {}",
            '#[ignore] fn replay_one() { panic!() } '
            '#[test] fn newly_added() { std::fs::write("ran-new", "").unwrap(); }',
        )
        result = self.check_script(source)
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertTrue((self.app / "ran-new").exists())
        self.assertTrue(self.probe.exists())
        self.assertTrue((self.app.parent / "plinth-preview/ran-export").exists())
        self.assertTrue((self.app / "ran-edit").exists())
        self.assertTrue((self.app / "ran-boundary").exists())
        self.assertFalse((self.app / "ran-latency").exists())

    def test_actual_failure_is_not_masked(self):
        source = LIBS["plinth-app"].replace("fn replay_one() {}", "fn replay_one() { panic!() }")
        result = self.check_script(source)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("replay_one", result.stdout)

    def test_help_includes_the_replay_profiles_and_examples_without_building(self):
        result = self.check_script(LIBS["plinth-app"], "--help")
        self.assertEqual(result.returncode, 0, result.stdout)
        for arg in ("--case", "--topics", "--check-topics", "--check-cases", "--check-regressions",
                    "--quick", "--latency", "--standards", "--replay"):
            self.assertIn(arg, result.stdout)
        self.assertIn("view|unicode|ime|blocks|notes|edges", result.stdout)
        self.assertFalse(self.probe.exists())
        self.assertFalse((self.app / "ran-edit").exists())

    def test_expected_failure_on_a_diagram_must_fail_for_the_right_reason(self):
        lib = self.editor / "src/lib.rs"
        self.addCleanup(lib.write_text, self.editor_source)
        code = self.editor_source.replace(
            "fn chart_case_1() {",
            '#[should_panic(expected="first frame")] fn chart_case_1() { panic!("first frame");',
        )
        self.assertNotEqual(code, self.editor_source)
        lib.write_text(code)
        result = self.check_script(LIBS["plinth-app"], "--topic", "HR")
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn("chart_case_1", result.stdout)
        lib.write_text(code.replace('panic!("first frame")', 'panic!("wrong reason")'))
        result = self.check_script(LIBS["plinth-app"], "--topic", "HR")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("wrong reason", result.stdout)

    def test_line_edge_paths_still_have_to_run_on_the_quick_path(self):
        source = LIBS["plinth-app"].replace("fn generated_line_edge_paths", "#[ignore] fn generated_line_edge_paths")
        result = self.check_script(source, "--check-groups")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("generated_line_edge_paths", result.stdout)

    def test_note_paths_remain_required_when_the_diagram_cases_change(self):
        source = LIBS["plinth-app"].replace("fn generated_definition_paths", "#[ignore] fn generated_definition_paths")
        result = self.check_script(source, "--check-groups")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("generated_definition_paths", result.stdout)

    def comparison_repo(self, flag):
        root = self.app.parent
        isolated = {k: v for k, v in self.env.items() if not k.startswith("GIT_")}
        isolated.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
                        GIT_DIR=str(root / ("repo" + flag)), GIT_WORK_TREE=str(root))

        def git(*args):
            return subprocess.check_output(
                ["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                 *args], cwd=root, env=isolated, text=True,
            ).strip()

        def compare(base):
            return subprocess.run(
                ["bash", str(self.script), flag, base], cwd=self.app, env=isolated,
                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
            )

        git("init", "-q", "--template=")
        return git, compare

    def test_check_topics_compares_committed_bindings_even_with_the_same_count(self):
        self.addCleanup(self.chart.write_text, self.guide, encoding="utf-8")
        git, compare = self.comparison_repo("--check-topics")
        # Temporary Git data, no refs or configured hooks. The old guide has
        # fewer rows than today's minimum and may have different line endings.
        empty = git("commit-tree", git("write-tree"), "-m", "No guide")
        older = re.sub(r"^.*`chart_case_2`.*\n", "", self.guide, flags=re.M)
        self.chart.write_bytes(older.replace("\n", "\r\n").encode())
        git("add", "--", str(CHART))
        base = git("commit-tree", git("write-tree"), "-m", "Earlier guide")
        self.chart.write_text(self.guide, encoding="utf-8")
        git("add", "--", str(CHART))
        latest = git("commit-tree", git("write-tree"), "-m", "Current guide")
        result = compare(base)
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn("1 added", result.stdout)
        self.assertIn("0 updated", result.stdout)

        # Renaming, replacing or moving one case must identify its old topic.
        other = re.search(r"^## HRKEY .*?`(chart_case_\d+)`", self.guide, re.M | re.S)[1]
        swapped = self.guide.replace("`chart_case_0`", "`moved`").replace(
            f"`{other}`", "`chart_case_0`").replace("`moved`", f"`{other}`")
        for edited in [swapped, self.guide.replace("`chart_case_0`", "`new_test`")]:
            self.chart.write_text(edited, encoding="utf-8")
            result = compare(latest)
            self.assertNotEqual(result.returncode, 0, result.stdout)
            self.assertIn("Missing binding: HR chart_case_0", result.stdout)

        self.chart.write_text(self.guide.replace(" | `chart_case_0`", " 复核 | `chart_case_0`"),
                              encoding="utf-8")
        result = compare(latest)
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn("Updated row: HR chart_case_0", result.stdout)
        self.assertIn("1 updated", result.stdout)
        self.chart.write_text(older, encoding="utf-8")
        self.assertIn("Missing interaction cases", compare(base).stdout)
        self.chart.write_text(self.guide, encoding="utf-8")
        for invalid in (empty, "", "--help", "not-a-revision"):
            self.assertNotEqual(compare(invalid).returncode, 0)
        self.assertFalse(self.probe.exists())

    def test_check_cases_finds_the_first_changed_step_without_printing_notes(self):
        git, compare = self.comparison_repo("--check-cases")
        root = self.app.parent
        guide = root / "docs/zh-CN/markdown-editing-regressions.md"
        directory = root / "crates/plinth-app/testdata/markdown-cases"
        directory.mkdir(parents=True)
        other = directory / "extra.md"
        one = """```plinth-case
{"title":"茶","initial":"叶│","steps":[
{"key":"7","expect":"叶7│"},
{"key":"Undo","expect":"叶│","view":{"caret":"hit"}}]}
```
"""
        two = one.replace("茶", "杯")
        empty = git("commit-tree", git("write-tree"), "-m", "No cases")
        guide.write_bytes(one.replace("\n", "\r\n").encode())
        other.write_text(two, encoding="utf-8")
        git("add", "--", str(guide.relative_to(root)), str(other.relative_to(root)))
        base = git("commit-tree", git("write-tree"), "-m", "Writing samples")
        # Moving between files, rewrapping and appending checks preserve the old steps.
        guide.write_text(two.replace(',"initial"', ',\n"initial"'), encoding="utf-8")
        for candidate in (one, one + one.replace("茶", "壶"),
                          one.replace(']}', ',{"key":"7","expect":"叶7│"}]}')):
            other.write_text(candidate, encoding="utf-8")
            result = compare(base)
            self.assertEqual(result.returncode, 0, result.stdout)
            self.assertIn("Verified 2 previous cases", result.stdout)
        for reason, candidate in (
            ("Missing case", one.replace("茶", "壶")),
            ("Initial", one.replace("叶│", "新│", 1)),
            ("step 1", one.replace('"key":"7"', '"key":"8"')),
            ("step 2", one.replace('"expect":"叶│"', '"expect":"叶子│"')),
            ("step 2", one.replace(',"view":{"caret":"hit"}', "")),
            ("step 2", one.replace(',\n{"key":"Undo","expect":"叶│","view":{"caret":"hit"}}', "")),
            ("Duplicate", two),
        ):
            with self.subTest(reason=reason):
                other.write_text(candidate, encoding="utf-8")
                result = compare(base)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(reason, result.stdout)
                self.assertNotIn("叶", result.stdout)
        for reason, broken in (
            ("Invalid case", one.replace('"title"', '"other"')),
            ("Unclosed case", one[:-4]),
            ("64 KiB", one + " " * 65536),
        ):
            with self.subTest(reason=reason):
                other.write_text(broken, encoding="utf-8")
                result = compare(base)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(reason, result.stdout)
                self.assertNotIn("叶", result.stdout)
        other.write_text(one, encoding="utf-8")
        self.assertNotEqual(compare(empty).returncode, 0)
        self.assertNotEqual(compare("--help").returncode, 0)
        other.unlink()
        self.assertNotEqual(compare(base).returncode, 0)

    def test_topics_list_is_derived_from_the_guide_and_needs_no_build(self):
        result = self.check_script("compile_error!(\"unexpected build\");", "--topics")
        self.assertEqual(result.returncode, 0, result.stdout)
        topics = re.findall(r"^## ([A-Z][A-Z0-9_]*) ", self.guide, re.M)
        self.assertEqual([line.split()[0] for line in result.stdout.splitlines() if line.strip()], topics)
        self.assertFalse(self.probe.exists())

    def test_topic_runs_exactly_the_cases_on_the_selected_diagrams(self):
        lib = self.editor / "src/lib.rs"
        self.addCleanup(lib.write_text, self.editor_source)
        lib.write_text(self.editor_source + "\n#[test] fn chart_case_0_other() { panic!() }")
        result = self.check_script(LIBS["plinth-app"], "--topic", "HR", "head", "HR")
        self.assertEqual(result.returncode, 0, result.stdout)
        expected = []
        for section in re.split(r"^## ", self.guide, flags=re.M)[1:]:
            if section.split()[0] in {"HR", "HEAD"}:
                expected.extend(re.findall(r"`(chart_case_\d+)`", section))
        actual = re.findall(r"^test (chart_case_\d+) \.\.\. ok$", result.stdout, re.M)
        self.assertCountEqual(expected, actual)
        self.assertTrue(self.probe.exists())
        self.assertFalse((self.app / "ran-edit").exists())
        self.assertFalse((self.app.parent / "plinth-preview/ran-export").exists())

    def test_topic_rejects_unknown_names_and_does_not_fall_back_to_all(self):
        for args in [(), ("?",), ("HR", "MISSING"), ("--ignored",), ("",)]:
            with self.subTest(args=args):
                result = self.check_script(LIBS["plinth-app"], "--topic", *args)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertFalse(self.probe.exists())
                self.assertFalse((self.app / "ran-edit").exists())

    def test_topic_rejects_ignored_or_ambiguous_cases_before_running(self):
        lib = self.editor / "src/lib.rs"
        self.addCleanup(lib.write_text, self.editor_source)
        source = self.editor_source.replace("fn chart_case_1()", "#[ignore] fn chart_case_1()")
        lib.write_text(source + "\nmod another { #[test] fn chart_case_2() {} }")
        result = self.check_script(LIBS["plinth-app"], "--topic", "HR")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn('"chart_case_1" is missing or ignored', result.stdout)
        self.assertIn('"chart_case_2" is ambiguous', result.stdout)
        self.assertFalse(self.probe.exists())

    def test_topic_failure_is_not_masked_by_another_success(self):
        lib = self.editor / "src/lib.rs"
        self.addCleanup(lib.write_text, self.editor_source)
        mutated = self.editor_source.replace("fn chart_case_1() {", "fn chart_case_1() { panic!();")
        self.assertNotEqual(mutated, self.editor_source)
        lib.write_text(mutated)
        result = self.check_script(LIBS["plinth-app"], "--topic", "HR")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("chart_case_1", result.stdout)
        self.assertIn("FAILED", result.stdout)

    def test_case_reads_only_the_explicit_file_and_uses_the_invocation_directory(self):
        source = LIBS["plinth-app"].replace(
            "fn writing_examples_match_every_step()",
            "fn writing_examples_match_every_step_extra() { panic!() } "
            "#[test] fn writing_examples_match_every_step()",
        )
        name = "操作例 $(touch should-not-run).md"
        fixture = self.app / name
        fixture.write_text("嵌套和粘贴", encoding="utf-8")
        for path in (name, str(fixture)):
            result = self.check_script(source, "--case", path)
            self.assertEqual(result.returncode, 0, result.stdout)
            self.assertEqual((self.app / "ran-case").read_bytes(), fixture.read_bytes())
            self.assertFalse((self.app / "ran-edit").exists())
            self.assertFalse((self.app / "should-not-run").exists())
            self.assertFalse((self.app.parent / "should-not-run").exists())

    def test_case_cannot_fall_back_to_builtin_examples(self):
        source = LIBS["plinth-app"]
        for args in [(), ("missing.md",), (".",), ("",), ("Cargo.toml", "other.md")]:
            result = self.check_script(source, "--case", *args)
            self.assertEqual(result.returncode, 2, result.stdout)
            self.assertFalse((self.app / "ran-case").exists())
        ignored = source.replace("fn writing_examples_match_every_step()", "#[ignore] fn writing_examples_match_every_step()")
        result = self.check_script(ignored, "--case", "Cargo.toml")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("No matching tests", result.stdout)
        source = source.replace("fn writing_examples_match_every_step()", "fn renamed()")
        result = self.check_script(source, "--case", "Cargo.toml")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("No matching tests", result.stdout)

    def test_replay_targets_one_test_and_passes_the_exact_case(self):
        source = LIBS["plinth-app"].replace(
            "fn generated_edit_paths()",
            "fn generated_edit_paths_extra() { panic!() } #[test] fn generated_edit_paths()",
        )
        for args, count in [((), 1), (("12",), 12)]:
            result = self.check_script(source, "--replay", "233729", "20", "16", *args)
            self.assertEqual(result.returncode, 0, result.stdout)
            self.assertEqual((self.app / "ran-path").read_text(), f"233729 20 16 {count}")
            self.assertFalse((self.app / "ran-edit").exists())

        result = self.check_script(source, "--replay", "notes", "0", "0", "512")
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertEqual((self.app / "ran-path").read_text(), "0 0 512 1 notes")

        for profile in ["view", "unicode", "ime", "blocks", "notes", "edges"]:
            for args, count in [((), 1), (("7",), 7)]:
                result = self.check_script(source, "--replay", profile, "233729", "20", "16", *args)
                self.assertEqual(result.returncode, 0, result.stdout)
                self.assertEqual((self.app / "ran-path").read_text(), f"233729 20 16 {count} {profile}")
                self.assertFalse((self.app / "ran-edit").exists())

    def test_replay_rejects_invalid_arguments_or_a_missing_test(self):
        source = LIBS["plinth-app"]
        for args in [(), ("view",), ("ime", "0", "0", "0"), ("notes", "1", "0", "513"), ("nowhere", "1", "0", "4"), ("unicode", "0", "0", "2", "0"),
                     ("view", "1", "0", "2", "3", "4"), ("0",), ("x", "0", "5"), ("1", "-1", "5"), ("1", "0", "0"),
                     ("1", "0", "4", "0"), ("1", "0", "4", "2", "3")]:
            result = self.check_script(source, "--replay", *args)
            self.assertEqual(result.returncode, 2, result.stdout)
            self.assertFalse((self.app / "ran-path").exists())
        source = source.replace("fn generated_edit_paths()", "fn generated_edit_paths_extra()")
        result = self.check_script(source, "--replay", "1", "0", "4")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("No matching tests", result.stdout)

    def test_latency_only_runs_the_exact_ignored_test_in_release(self):
        source = LIBS["plinth-app"].replace(
            "fn long_document_ime_latency()",
            "fn long_document_ime_latency_extra() { panic!() } "
            "#[test] #[ignore] fn long_document_ime_latency()",
        )
        result = self.check_script(source, "--latency")
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertTrue((self.app / "ran-latency").exists())
        self.assertFalse((self.app / "ran-edit").exists())

    def test_latency_rejects_a_missing_exact_match(self):
        source = LIBS["plinth-app"].replace("long_document_ime_latency", "long_document_ime_latency_extra")
        result = self.check_script(source, "--latency")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("No matching tests", result.stdout)


class RegressionChecks(unittest.TestCase):
    def test_clean_run_requires_each_test_once(self):
        cases = {"caret": "wrong row"}
        line = "test caret ... ok\n"
        verify(subprocess.CompletedProcess([], 0, line), cases, False)
        for output in ("", line * 2, "test caret ... ignored\n", "test caret_extra ... ok\n"):
            with self.subTest(output=output), self.assertRaises(ValueError):
                verify(subprocess.CompletedProcess([], 0, output), cases, False)

    def test_injection_requires_the_right_failure_in_each_test(self):
        cases = {"caret": "wrong row", "undo": "wrong text"}
        output = "".join(
            f"test {name} ... FAILED\n---- {name} stdout ----\n"
            f"thread '{name}' panicked at test.rs\n{signal}\n"
            for name, signal in cases.items()
        )
        verify(subprocess.CompletedProcess([], 101, output), cases, True)
        for code, text in [(0, output), (101, "could not compile"),
                           (101, output.replace("wrong row", "unrelated panic")),
                           (101, output.replace("FAILED", "ok", 1))]:
            with self.subTest(code=code, output=text), self.assertRaises(ValueError):
                verify(subprocess.CompletedProcess([], code, text), cases, True)


if __name__ == "__main__":
    unittest.main()
