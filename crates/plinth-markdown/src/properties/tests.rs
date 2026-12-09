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
fn validation_and_creation_use_portable_yaml() {
    for (kind, input) in [
        (Kind::Date, "2025-02-29"),
        (Kind::Number, "NaN"),
        (Kind::Checkbox, "yes"),
        (Kind::Url, "javascript:alert(1)"),
        (Kind::List, "[42]"),
    ] {
        assert!(input_value(kind, input).is_none(), "{kind:?}: {input}");
    }
    assert!(input_value(Kind::Date, "2024-02-29").is_some());
    let created = patched("正文\r\n", "评分: 样例", Kind::Number, "4.5", true).unwrap();
    assert!(created.starts_with("---\n\"评分: 样例\": 4.5\n---\n\n"));
    assert!(created.ends_with("正文\r\n"));
    assert!(patch("---\na: [\n---\n", "new", Kind::Text, "value", true).is_none());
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

#[test]
fn converts_moves_and_switches_list_styles_safely() {
    assert_eq!(
        convert_value(Kind::List, Kind::Text, "[\"a\", \"b\"]"),
        Conversion::Reset(String::new())
    );
    assert_eq!(
        convert_value(Kind::Text, Kind::List, "tag1"),
        Conversion::Lossless("[\"tag1\"]".into())
    );
    assert_eq!(
        convert_value(Kind::List, Kind::Select, "[\"a\", \"b\"]"),
        Conversion::Reset(String::new())
    );
    assert_eq!(
        convert_value(Kind::Text, Kind::Number, "not a number"),
        Conversion::Reset(String::new())
    );
    assert_eq!(
        convert_value(Kind::Text, Kind::Number, "42"),
        Conversion::Lossless("42".into())
    );

    let doc = "---\nfirst: one\ntags: [\"alpha\", \"beta\"]\nlast: two\n---\n\nbody\n";
    let (span, rep) = move_patch(doc, 0, 1).unwrap();
    let mut moved = doc.to_owned();
    moved.replace_range(span, &rep);
    assert!(moved.contains("tags: [\"alpha\", \"beta\"]\nfirst: one\nlast: two"));

    assert_eq!(field_list_style(&moved, "tags"), Some(ListStyle::Inline));
    let (span, rep) = list_style_patch(&moved, "tags", ListStyle::Block).unwrap();
    let mut blocked = moved.clone();
    blocked.replace_range(span, &rep);
    assert_eq!(field_list_style(&blocked, "tags"), Some(ListStyle::Block));
    assert!(blocked.contains("tags:\n  - alpha\n  - beta"));

    let (span, rep) = list_style_patch(&blocked, "tags", ListStyle::Inline).unwrap();
    let mut inlined = blocked.clone();
    inlined.replace_range(span, &rep);
    assert_eq!(field_list_style(&inlined, "tags"), Some(ListStyle::Inline));

    assert!(validate_source("key: value").is_ok());
    assert!(validate_source("key: [unclosed").is_err());
    assert!(validate_source("key: val\n---").is_err());
}

#[test]
fn yaml_node_parses_nested_structures_and_round_trips_losslessly() {
    let source = "---\ntoc:\n  levels: [2, 3]\n  numbered: false\npackage:\n  name: \"acme:md\"\n  exports:\n    targets: [\"browser\", \"node\"]\nlinks:\n  - label: GitHub\n    url: https://example.com/repo\n---\n\n正文\n";
    let Header::Valid { fields, .. } = header(source) else {
        panic!("expected valid nested YAML header");
    };
    assert_eq!(fields.len(), 3);
    assert!(!fields[0].editable);
    for f in &fields {
        let encoded = f.value.encode();
        let decoded = YamlNode::decode(&encoded).expect("YamlNode round-trip");
        assert_eq!(decoded, f.value);
    }
    let tricky = YamlNode::map(
        vec![
            (
                "quote: \"k\"".into(),
                YamlNode::Text("line1\nline2 中文".into()),
            ),
            (
                "arr".into(),
                YamlNode::seq(
                    vec![
                        YamlNode::Null,
                        YamlNode::Bool(true),
                        YamlNode::Number("3.14".into()),
                    ],
                    true,
                ),
            ),
        ],
        true,
    );
    assert_eq!(YamlNode::decode(&tricky.encode()), Some(tricky));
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
fn insert_sibling_and_datetime_wikilink_inference() {
    use path::{PathStep, insert_sibling_patch, node_at_path};
    let apply_path_patch = |source: &str, patch: Option<(std::ops::Range<usize>, String)>| {
        let (range, text) = patch.expect("expected valid path patch");
        let mut out = source.to_owned();
        out.replace_range(range, &text);
        out
    };

    // 1. DateTime 与 [[Note]] 双链零配置自动识别。
    let source = "---\ntitle: demo # 注释\nwhen: 2026-12-05 14:30\niso: 2026-12-05T09:15:00Z\nref_note: \"[[Architecture/Plan|Design]]\"\nlinks:\n  - { label: a, url: b }\n---\n\n正文\n";
    let Header::Valid { fields, .. } = header(source) else {
        panic!("valid YAML");
    };
    assert_eq!(fields[1].kind, Kind::Date);
    assert_eq!(fields[2].kind, Kind::Date);
    assert_eq!(fields[3].kind, Kind::Link);
    assert_eq!(
        datetime_parts("2026-12-05 14:30"),
        Some(((2026, 12, 5), " 14:30"))
    );
    assert_eq!(
        datetime_parts("2026-12-05T09:15:00+08:00"),
        Some(((2026, 12, 5), "T09:15:00+08:00"))
    );
    assert_eq!(datetime_parts("2026-12-05 25:00"), None);
    assert_eq!(
        wikilink_target("[[Architecture/Plan|Design]]"),
        Some("Architecture/Plan|Design")
    );
    assert_eq!(wikilink_target("[[]]"), None);

    // 2. 顶层前/后插入不破坏带注释行（after=true 落在行尾 `# 注释\n` 之后）。
    let inserted_below = apply_path_patch(
        source,
        insert_sibling_patch(source, &[PathStep::Key("title".into())], true),
    );
    assert!(inserted_below.contains("title: demo # 注释\nproperty: \"\"\nwhen:"));
    let inserted_above = apply_path_patch(
        &inserted_below,
        insert_sibling_patch(&inserted_below, &[PathStep::Key("title".into())], false),
    );
    assert!(inserted_above.contains("property_2: \"\"\ntitle: demo # 注释\nproperty: \"\"\n"));

    // 3. 嵌套映射与对象数组元素的前/后插入。
    let obj_inserted = apply_path_patch(
        source,
        insert_sibling_patch(
            source,
            &[
                PathStep::Key("links".into()),
                PathStep::Index(0),
                PathStep::Key("label".into()),
            ],
            false,
        ),
    );
    assert_eq!(
        node_at_path(
            &obj_inserted,
            &[
                PathStep::Key("links".into()),
                PathStep::Index(0),
                PathStep::Key("property".into()),
            ],
        ),
        Some(YamlNode::Text(String::new()))
    );

    let seq_inserted = apply_path_patch(
        source,
        insert_sibling_patch(
            source,
            &[PathStep::Key("links".into()), PathStep::Index(0)],
            true,
        ),
    );
    assert_eq!(
        node_at_path(
            &seq_inserted,
            &[
                PathStep::Key("links".into()),
                PathStep::Index(1),
                PathStep::Key("url".into()),
            ],
        ),
        Some(YamlNode::Text(String::new()))
    );
}

#[test]
fn yaml_transfer_updates_only_changed_fields_and_creates_crlf_header() {
    let source = "---\r\nname: 'before' # keep\r\nunrelated: [ A, B ]\n---\r\n\r\n正文 🦀";
    let path = [path::PathStep::Key("name".into())];
    let fence = export_property_to_yaml_fence(source, &path, "\r\n").unwrap();
    assert!(fence.starts_with("\x60\x60\x60yaml\r\n"));
    assert!(fence.contains("name: before\r\n"));
    let plan =
        import_yaml_fence_to_header(source, "name: after\nadded: {key: [1, null]}\n", "\r\n")
            .unwrap();
    let mut result = source.to_owned();
    result.replace_range(plan.replace, &plan.insert);
    assert_eq!(
        result,
        "---\r\nname: after # keep\r\nunrelated: [ A, B ]\nadded: {key: [1, null]}\r\n---\r\n\r\n正文 🦀"
    );

    let untouched = "正文 🦀";
    let patch = import_yaml_fence_to_header(untouched, "key: ok", "\r\n").unwrap();
    assert_eq!(patch.replace, 0..0);
    assert_eq!(patch.insert, "---\r\nkey: ok\r\n---\r\n\r\n");
    assert!(import_yaml_fence_to_header(untouched, "[wrong, root]", "\r\n").is_none());
}

#[test]
fn conversion_probe_and_nested_flow_settlement_preserve_semantics() {
    let probe = |value: &YamlNode, current, target| {
        convertible_targets(value, current)
            .into_iter()
            .find(|option| option.kind == target)
            .unwrap()
    };
    assert!(probe(&YamlNode::Text("[[Note]]".into()), Kind::Text, Kind::Link).lossless);
    assert!(
        !probe(
            &YamlNode::Text("[[Note]] trailing".into()),
            Kind::Text,
            Kind::Link
        )
        .lossless
    );
    let list = YamlNode::seq(
        vec![YamlNode::Text("a".into()), YamlNode::Text("b".into())],
        true,
    );
    assert!(!probe(&list, Kind::List, Kind::Text).lossless);
    let source = "---\nroot: {values: [null, hello]}\nlast: 'untouched' # comment\n---\n";
    let path = [
        path::PathStep::Key("root".into()),
        path::PathStep::Key("values".into()),
    ];
    let (span, text) = path::toggle_collection_flow_patch(source, &path).unwrap();
    let mut expanded = source.to_owned();
    expanded.replace_range(span, &text);
    assert!(expanded.contains("root:\n  values:\n    - null\n    - hello\n"));
    assert!(expanded.contains("last: 'untouched' # comment\n"));
    let (span, text) = path::toggle_collection_flow_patch(&expanded, &path[..1]).unwrap();
    expanded.replace_range(span, &text);
    assert!(expanded.contains("root: {values: [null, hello]}"));
}
