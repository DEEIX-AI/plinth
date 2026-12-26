use super::*;

fn patched(source: &str, name: &str, ty: Kind, input: &str, adding: bool) -> Option<String> {
    let (range, value) = patch(source, name, ty, input, adding)?;
    let mut out = source.to_owned();
    out.replace_range(range, &value);
    Some(out)
}

#[test]
fn reads_obsidian_properties_without_losing_order_or_lists() {
    let source = "---\ncreated: \"2026-11-09\"\nkind: 文章\nauthor:\n  - Dan Abramov\ntags:\n  - 技术\n  - 前端\ncomplex:\n  level: 2\n---\n\n正文\n";
    let Header::Valid { end, fields } = header(source) else {
        panic!("valid YAML");
    };
    assert!(source[end..].ends_with("正文\n"));
    assert_eq!(
        fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["created", "kind", "author", "tags", "complex"]
    );
    assert_eq!(fields[0].kind, Kind::Date);
    assert_eq!(fields[3].input, "[\"技术\", \"前端\"]");
    assert!(!fields[4].editable);
    let doc = super::super::parse(source);
    assert!(
        doc.properties.is_some(),
        "header and rendered block must agree"
    );

    let blank_after_open = "---\n\ntitle: foo\n\n---\n\nbody\n";
    assert!(
        super::super::parse(blank_after_open).properties.is_none(),
        "thematic break followed by blank lines must not activate duplicate properties panel"
    );

    let dots_close = "---\ntitle: foo\n...\n\nbody\n";
    assert!(
        super::super::parse(dots_close).properties.is_some(),
        "valid YAML metadata closed with `...` must still populate properties"
    );
}

#[test]
fn edits_one_field_without_normalizing_the_rest_of_the_header_or_body() {
    let source = "---\n# 顶部注释\nkind: 文章   # 保留\nauthor:\n  - Dan Abramov\nother: {a: 42} # 别动\n---\n\n正文 **原样**\n";
    let changed = patched(source, "kind", Kind::Select, "教程", false).unwrap();
    assert_eq!(changed, source.replace("kind: 文章", "kind: \"教程\""));
    let changed = patched(&changed, "author", Kind::List, "Ada, Lin", false).unwrap();
    assert!(changed.contains("author: [\"Ada\", \"Lin\"]\nother: {a: 42} # 别动"));
    assert!(changed.ends_with("\n---\n\n正文 **原样**\n"));
    assert!(patch(source, "other", Kind::Text, "no", false).is_none());
    assert!(patch(source, "kind", Kind::Text, "duplicate", true).is_none());
    assert!(
        patch(
            "---\na: &anchor core\nb: *anchor\n---\n",
            "a",
            Kind::Text,
            "new",
            false
        )
        .is_none()
    );
}

#[test]
fn key_and_source_patches_preserve_delimiters_and_unrelated_fields() {
    let source = "---\r\n# notes\r\nauthor:\r\n- Ada\r\n- Lin\r\nrating : 5 # keep\r\n...\r\n正文";
    let (key, name) = key_patch(source, "rating", Some("评分")).unwrap();
    let mut renamed = source.to_owned();
    renamed.replace_range(key, &name);
    assert_eq!(renamed, source.replace("rating", "\"评分\""));
    assert!(key_patch(source, "rating", Some("author")).is_none());
    let (field, replacement) = key_patch(&renamed, "author", None).unwrap();
    renamed.replace_range(field, &replacement);
    assert_eq!(
        renamed,
        "---\r\n# notes\r\n\"评分\" : 5 # keep\r\n...\r\n正文"
    );
    assert!(source_patch(source, "author: [").is_none());
    assert!(source_patch(source, "author: Ada\n---\ntitle: Escape").is_none());
    let (span, replacement) = source_patch(source, "author: [Ada]").unwrap();
    let mut raw = source.to_owned();
    raw.replace_range(span, &replacement.replace('\n', "\r\n"));
    assert_eq!(raw, "---\r\nauthor: [Ada]\r\n...\r\n正文");
    assert_eq!(
        source_patch(source, "author: [Ada]\n").unwrap().1,
        "author: [Ada]\n\n",
    );
}

fn apply_path_patch(source: &str, patch: Option<(std::ops::Range<usize>, String)>) -> String {
    let (range, text) = patch.expect("expected path patch");
    let mut out = source.to_owned();
    out.replace_range(range, &text);
    out
}

#[test]
fn path_encoding_and_nested_mutations_preserve_sibling_comments() {
    use path::{
        PathStep, ValueKind, add_key_patch, append_item_patch, convert_path_type_patch,
        decode_path, encode_path, move_path_patch, node_at_path, remove_path_patch,
        rename_key_patch, set_scalar_patch, toggle_bool_patch, toggle_collection_flow_patch,
    };

    let sample_path = vec![
        PathStep::Key("links".into()),
        PathStep::Index(0),
        PathStep::Key("url".into()),
    ];
    let encoded = encode_path(&sample_path);
    assert_eq!(decode_path(&encoded), Some(sample_path));

    let source = concat!(
        "---\n",
        "# leading comment stays\n",
        "title: Intro\n",
        "toc:\n",
        "  levels: [2, 3]\n",
        "  numbered: false\n",
        "links:\n",
        "  - label: Docs\n",
        "    url: https://example.com/a#frag\n",
        "---\n\n",
        "正文\n",
    );

    // 1. Nested bool toggle touches only `toc` and preserves leading comment & `links`.
    let toggled = apply_path_patch(
        source,
        toggle_bool_patch(
            source,
            &[
                PathStep::Key("toc".into()),
                PathStep::Key("numbered".into()),
            ],
        ),
    );
    assert!(toggled.contains("# leading comment stays\n"));
    assert!(toggled.contains("https://example.com/a#frag"));
    assert_eq!(
        node_at_path(
            &toggled,
            &[
                PathStep::Key("toc".into()),
                PathStep::Key("numbered".into())
            ],
        ),
        Some(YamlNode::Bool(true))
    );

    // 2. Scalar edit inside object-array item & key rename.
    let edited = apply_path_patch(
        source,
        set_scalar_patch(
            source,
            &[
                PathStep::Key("links".into()),
                PathStep::Index(0),
                PathStep::Key("label".into()),
            ],
            "Guide",
            false,
        ),
    );
    assert_eq!(
        node_at_path(
            &edited,
            &[
                PathStep::Key("links".into()),
                PathStep::Index(0),
                PathStep::Key("label".into()),
            ],
        ),
        Some(YamlNode::Text("Guide".into()))
    );
    let renamed = apply_path_patch(
        &edited,
        rename_key_patch(
            &edited,
            &[
                PathStep::Key("links".into()),
                PathStep::Index(0),
                PathStep::Key("label".into()),
            ],
            "name",
        ),
    );
    assert_eq!(
        node_at_path(
            &renamed,
            &[
                PathStep::Key("links".into()),
                PathStep::Index(0),
                PathStep::Key("name".into()),
            ],
        ),
        Some(YamlNode::Text("Guide".into()))
    );

    // 3. Append item to both scalar array (`toc.levels`) and object array (`links`).
    let appended_scalar = apply_path_patch(
        source,
        append_item_patch(
            source,
            &[PathStep::Key("toc".into()), PathStep::Key("levels".into())],
            Some("4"),
        ),
    );
    assert_eq!(
        node_at_path(
            &appended_scalar,
            &[
                PathStep::Key("toc".into()),
                PathStep::Key("levels".into()),
                PathStep::Index(2),
            ],
        ),
        Some(YamlNode::Number("4".into()))
    );
    let appended_obj = apply_path_patch(
        source,
        append_item_patch(source, &[PathStep::Key("links".into())], None),
    );
    assert_eq!(
        node_at_path(
            &appended_obj,
            &[
                PathStep::Key("links".into()),
                PathStep::Index(1),
                PathStep::Key("label".into()),
            ],
        ),
        Some(YamlNode::Text(String::new()))
    );

    // 4. Add key at root and nested map, convert type, toggle flow <-> block, move, remove.
    let added_root = apply_path_patch(
        source,
        add_key_patch(source, &[], "summary", ValueKind::String),
    );
    assert_eq!(
        node_at_path(&added_root, &[PathStep::Key("summary".into())]),
        Some(YamlNode::Text(String::new()))
    );
    let added_nested = apply_path_patch(
        source,
        add_key_patch(
            source,
            &[PathStep::Key("toc".into())],
            "depth",
            ValueKind::Number,
        ),
    );
    assert_eq!(
        node_at_path(
            &added_nested,
            &[PathStep::Key("toc".into()), PathStep::Key("depth".into())],
        ),
        Some(YamlNode::Number("0".into()))
    );
    let converted = apply_path_patch(
        added_nested.as_str(),
        convert_path_type_patch(
            added_nested.as_str(),
            &[PathStep::Key("toc".into()), PathStep::Key("depth".into())],
            ValueKind::Boolean,
        ),
    );
    assert_eq!(
        node_at_path(
            &converted,
            &[PathStep::Key("toc".into()), PathStep::Key("depth".into())],
        ),
        Some(YamlNode::Bool(false))
    );
    let flow_toggled = apply_path_patch(
        source,
        toggle_collection_flow_patch(source, &[PathStep::Key("toc".into())]),
    );
    assert!(matches!(
        node_at_path(&flow_toggled, &[PathStep::Key("toc".into())]),
        Some(YamlNode::Map { flow: true, .. })
    ));
    let moved = apply_path_patch(
        source,
        move_path_patch(source, &[PathStep::Key("toc".into())], -1),
    );
    let Header::Valid { fields, .. } = header(&moved) else {
        panic!("expected valid moved YAML");
    };
    assert_eq!(fields[0].name, "toc");
    let removed = apply_path_patch(
        source,
        remove_path_patch(
            source,
            &[
                PathStep::Key("toc".into()),
                PathStep::Key("levels".into()),
                PathStep::Index(0),
            ],
        ),
    );
    assert_eq!(
        node_at_path(
            &removed,
            &[
                PathStep::Key("toc".into()),
                PathStep::Key("levels".into()),
                PathStep::Index(0),
            ],
        ),
        Some(YamlNode::Number("3".into()))
    );
}

#[test]
fn quick_search_aliases_are_bounded_nonempty_text_only() {
    let aliases = |data: &str| search_aliases(&format!("---\naliases: {data}\n---\nBody"));
    assert_eq!(
        aliases("['  苹果 ', '', '苹果', 24, true, {key: value}, 'A B']"),
        "苹果\nA B"
    );
    assert_eq!(aliases("Orchard"), "Orchard");
    assert_eq!(aliases("[invalid"), "");
    assert_eq!(aliases(&"长".repeat(512)), "");
    let names = (0..40)
        .map(|n| format!("name{n}"))
        .collect::<Vec<_>>()
        .join(", ");
    assert_eq!(aliases(&format!("[{names}]")).lines().count(), 16);
    assert_eq!(search_aliases("No front matter\naliases: 苹果"), "");
}

#[test]
fn template_placeholders_infer_as_text_instead_of_date_or_link() {
    let source = "---\ndate: \"{{date}}\"\ncreated: \"{{date:YYYY-MM-DD}}\"\ntitle: \"{{title}}\"\nreal_date: \"2026-12-25\"\n---\n";
    let Header::Valid { fields, .. } = header(source) else {
        panic!("expected valid front matter");
    };
    assert_eq!(fields[0].kind, Kind::Text);
    assert_eq!(fields[1].kind, Kind::Text);
    assert_eq!(fields[2].kind, Kind::Text);
    assert_eq!(fields[3].kind, Kind::Date);
}

#[test]
fn merge_template_front_matter_merges_existing_prepends_missing_and_skips_invalid() {
    // Case A: doc has existing valid front matter -> merge tags without dupes, keep non-empty scalars, fill empty/missing
    let doc = "---\ntitle: My Note\nauthor: \"\"\ntags:\n  - work\n---\n\nExisting body.\n";
    let tpl = "---\ntitle: Template Title\nauthor: Alice\ndate: \"2026-12-25\"\ntags:\n  - work\n  - meeting\n---\n\n## Agenda\n";
    let merged = merge_template_front_matter(doc, tpl).expect("expected merge");
    assert_eq!(merged.body, "## Agenda\n");
    assert_eq!(&tpl[merged.body_start_in_template..], "## Agenda\n");
    let mut out = doc.to_owned();
    out.replace_range(merged.front_matter_range, &merged.front_matter_text);
    let Header::Valid { fields, .. } = header(&out) else {
        panic!("merged front matter must stay valid: {out}");
    };
    let get = |k: &str| fields.iter().find(|f| f.name == k).unwrap();
    assert_eq!(get("title").input, "My Note");
    assert_eq!(get("author").input, "Alice");
    assert_eq!(get("date").input, "2026-12-25");
    assert_eq!(get("tags").input, "[\"work\", \"meeting\"]");
    assert!(out.ends_with("\n\nExisting body.\n"));

    // Case B: doc has no front matter -> prepend template front matter with blank line
    let doc_plain = "Hello world\n";
    let merged = merge_template_front_matter(doc_plain, tpl).expect("expected prepend");
    assert_eq!(merged.front_matter_range, 0..0);
    assert!(merged.front_matter_text.ends_with("---\n\n"));
    let mut out_plain = doc_plain.to_owned();
    out_plain.replace_range(merged.front_matter_range, &merged.front_matter_text);
    assert!(out_plain.ends_with("\n\nHello world\n"));

    // Case B2: empty doc + template with body -> prepend with separating blank line
    let merged_empty = merge_template_front_matter("", tpl).expect("expected prepend");
    assert_eq!(merged_empty.front_matter_range, 0..0);
    assert!(merged_empty.front_matter_text.ends_with("---\n\n"));

    // Case B3: empty doc + front-matter-only template -> no extra blank line
    let fm_only = "---\ndate: \"2026-12-25\"\n---\n";
    let merged_fm_only = merge_template_front_matter("", fm_only).expect("expected prepend");
    assert!(merged_fm_only.front_matter_text.ends_with("---\n"));
    assert!(!merged_fm_only.front_matter_text.ends_with("---\n\n"));

    // Case C: doc has malformed YAML -> return None so user content is never corrupted
    let bad_doc = "---\ntitle: [unclosed\n---\n\nBody\n";
    assert!(merge_template_front_matter(bad_doc, tpl).is_none());

    // Template without front matter -> return None
    assert!(merge_template_front_matter(doc, "Plain snippet\n").is_none());

    // CRLF preservation
    let doc_crlf = "---\r\ntitle: Note\r\n---\r\n\r\nBody\r\n";
    let tpl_crlf = "---\r\ndate: \"2026-12-25\"\r\n---\r\n\r\nLine\r\n";
    let merged_crlf = merge_template_front_matter(doc_crlf, tpl_crlf).expect("expected crlf merge");
    assert!(merged_crlf.front_matter_text.contains("\r\n"));
    assert!(
        !merged_crlf
            .front_matter_text
            .replace("\r\n", "")
            .contains('\n')
    );
    assert_eq!(merged_crlf.body, "Line\r\n");

    // UTF-8 BOM preservation in both Case A (existing front matter) and Case B (absent).
    let bom_doc = "\u{feff}---\ntitle: BOM Note\n---\n\nBody\n";
    let merged_bom_a = merge_template_front_matter(bom_doc, tpl).expect("expected bom merge");
    let mut out_bom_a = bom_doc.to_owned();
    out_bom_a.replace_range(
        merged_bom_a.front_matter_range,
        &merged_bom_a.front_matter_text,
    );
    assert!(out_bom_a.starts_with("\u{feff}---\n"), "got: {out_bom_a:?}");

    let bom_plain = "\u{feff}Plain body\n";
    let merged_bom_b = merge_template_front_matter(bom_plain, tpl).expect("expected bom prepend");
    let mut out_bom_b = bom_plain.to_owned();
    out_bom_b.replace_range(
        merged_bom_b.front_matter_range,
        &merged_bom_b.front_matter_text,
    );
    assert!(out_bom_b.starts_with("\u{feff}---\n"), "got: {out_bom_b:?}");
    assert!(out_bom_b.ends_with("\n\nPlain body\n"));
}

#[test]
fn template_merge_preserves_yaml_comments_spelling_and_delimiters() {
    for eol in ["\n", "\r\n"] {
        let note = "\u{feff}---\n# Keep\ntitle: 'Plan'  # name\nowner: '' # who\ntags: ['a'] # tags\n...\n\nBody".replace('\n', eol);
        let merge = |tpl: &str| {
            let plan = merge_template_front_matter(&note, tpl).unwrap();
            let mut result = note.clone();
            result.replace_range(plan.front_matter_range, &plan.front_matter_text);
            result
        };
        assert_eq!(merge("---\ntitle: Default\ntags: [a]\n---\n"), note);
        let changed = merge("---\nowner: Bob\ntags: [a, b]\ndate: 2026-01-01\n---\n");
        assert_eq!(
            changed,
            note.replace("owner: ''", "owner: Bob")
                .replace("['a']", "['a', b]")
                .replace("...", &format!("date: 2026-01-01{eol}..."))
        );
    }
}

#[test]
fn template_merge_appends_block_items_without_rewriting_commented_items() {
    let note = "---\ntags: # list\n  - 'work' # keep\nnext: true\n---\n";
    let plan = merge_template_front_matter(note, "---\ntags: [work, new, new]\n---\n").unwrap();
    assert_eq!(
        plan.front_matter_text,
        note.replace("next:", "  - new\nnext:")
    );
}

#[test]
fn template_sequences_preserve_string_items_and_fence_import_still_overwrites() {
    let original = "---\ntags: [] # keep\ntitle: Note\n---\n";
    let template = "---\ntags: ['one, two', 'three']\ntitle: Template\n---\n";
    let merged = merge_template_front_matter(original, template).unwrap();
    let map = mapping(&merged.front_matter_text[source_range(&merged.front_matter_text).unwrap()])
        .unwrap();
    assert_eq!(
        map["tags"],
        Value::Sequence(vec!["one, two".into(), "three".into()])
    );
    assert_eq!(map["title"], "Note");
    let mut updated = merged.front_matter_text;
    let edit = import_yaml_fence_to_header(&updated, "tags: [a]\ntitle: Changed\n", "\n").unwrap();
    updated.replace_range(edit.replace, &edit.insert);
    assert_eq!(updated, "---\ntags: [a] # keep\ntitle: Changed\n---\n");
    assert!(import_yaml_fence_to_header(&updated, "title: Changed", "\n").is_none());
}

#[test]
fn template_header_without_a_target_header_keeps_the_original_yaml() {
    let template = "---\n# typed\ntitle: 'A' # comment\n...\n\nNote";
    let plan = merge_template_front_matter("Body\r\n", template).unwrap();
    assert_eq!(
        plan.front_matter_text,
        "---\r\n# typed\r\ntitle: 'A' # comment\r\n...\r\n\r\n"
    );
}

#[test]
fn template_replaces_only_the_empty_mapping_marker_and_preserves_comments() {
    for eol in ["\n", "\r\n"] {
        let original = "\u{feff}---\n# keep {}\n{ } # still here\n...\nBody".replace('\n', eol);
        let template = "---\nowner: Bob\npriority: 3\n---\nNew";
        let plan = merge_template_front_matter(&original, template).unwrap();
        let mut updated = original;
        updated.replace_range(plan.front_matter_range, &plan.front_matter_text);
        assert_eq!(
            updated,
            "\u{feff}---\n# keep {}\n # still here\nowner: Bob\npriority: 3\n...\nBody"
                .replace('\n', eol)
        );
        assert_eq!(plan.body, "New");
    }
}

#[test]
fn yaml_fence_import_can_fill_an_explicit_empty_mapping() {
    let mut note = "---\n{}\n---\nKeep".to_owned();
    let plan = import_yaml_fence_to_header(&note, "date: today", "\n").unwrap();
    note.replace_range(plan.replace, &plan.insert);
    assert_eq!(note, "---\ndate: today\n---\nKeep");
}

#[test]
fn template_insertion_recognizes_markdown_on_either_side_of_a_merge() {
    let template = "---\nowner: Bob\n---\nNew";
    for content in [
        "Foo\n",
        "",
        "- one\n- two\n",
        "**Notes**\n",
        "> Quote\n",
        "[Link](https://example.org)\n",
        "![Image](pic.jpg)\n",
        "```text\nexample\n```\n",
    ] {
        let markdown = format!("---\n{content}---\nKeep");
        assert!(
            matches!(
                plan_template_insertion(template, &markdown),
                TemplateInsertion::Plain
            ),
            "{content:?}"
        );
        let plan = merge_template_front_matter(&markdown, template)
            .unwrap_or_else(|| panic!("could not prepend to {content:?}"));
        assert_eq!(plan.front_matter_range, 0..0, "{content:?}");
        assert_eq!(plan.front_matter_text, "---\nowner: Bob\n---\n\n");
        assert_eq!(plan.body, "New");
    }
}

#[test]
fn template_insertion_rejects_unsafe_yaml_on_either_side_of_a_merge() {
    let template = "---\nowner: Bob\n---\nNew";
    for raw in [
        "tags: [broken".to_owned(),
        "    tags: [broken".to_owned(),
        "# comment\ntags: [broken\n**Notes**".to_owned(),
        "title: **invalid**".to_owned(),
        "title: A\ntitle: B".to_owned(),
        "1: unsupported".to_owned(),
        "!custom {title: test}".to_owned(),
        format!("title: {}", "a".repeat(LIMIT)),
    ] {
        let invalid = format!("---\n{raw}\n---\nKeep");
        assert!(matches!(
            plan_template_insertion(template, &invalid),
            TemplateInsertion::Unsafe
        ));
        assert!(matches!(
            plan_template_insertion(&invalid, template),
            TemplateInsertion::Unsafe
        ));
    }
}

#[test]
fn template_keeps_a_comment_only_note_header_editable() {
    let note = "---\n# keep me\n---\nBody";
    let plan = merge_template_front_matter(note, "---\nowner: Bob\n---\nNew").unwrap();
    assert_eq!(plan.front_matter_text, "---\n# keep me\nowner: Bob\n---\n");
    assert_eq!(&note[plan.front_matter_range.end..], "Body");
}
