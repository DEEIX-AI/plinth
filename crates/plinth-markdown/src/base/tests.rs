use super::*;

fn sample_records() -> Vec<NoteRecord> {
    vec![
        NoteRecord::from_source(
            "Books/Rust 程序设计语言.md",
            1200,
            100,
            "2026-10-15 10:00",
            "---\nauthor: Steve Klabnik\ncategory: 编程\nrating: 4.8\nprice: 89\npages: 560\npages_read: 560\ndone: true\ndue: 2026-10-15\ncover: \"[[Assets/cover-rust.svg]]\"\ntags:\n  - book\n  - rust\n---\n# Rust\n",
        ),
        NoteRecord::from_source(
            "Books/数据密集型应用系统设计.md",
            1500,
            200,
            "2026-12-28 11:00",
            "---\nauthor: Martin Kleppmann\ncategory: 架构\nrating: 4.9\nprice: 128\npages: 610\npages_read: 420\ndone: false\ndue: 2026-12-28\ncover: \"[[Assets/cover-systems.svg]]\"\ntags:\n  - book\n  - distributed\n---\n# DDIA\n",
        ),
        NoteRecord::from_source(
            "Books/设计心理学.md",
            980,
            150,
            "2026-11-02 09:00",
            "---\nauthor: Don Norman\ncategory: 产品设计\nrating: 4.6\nprice: 68\npages: 320\npages_read: 320\ndone: true\ndue: 2026-11-02\ncover: \"[[Assets/cover-design.svg]]\"\ntags:\n  - book\n  - ux\n---\n# Design\n",
        ),
        NoteRecord::from_source(
            "Articles/纯 Rust CPU 渲染架构复盘.md",
            2200,
            300,
            "2026-11-20 08:30",
            "---\nstatus: published\npriority: P0\ndone: true\ndue: 2026-11-20\nwords: 4800\nproject: \"[[Plinth 架构打磨]]\"\ntags:\n  - article\n  - engineering\n---\n# Render\n",
        ),
        NoteRecord::from_source(
            "Articles/复制粘贴实战边界清单.md",
            1800,
            320,
            "2026-12-18 14:00",
            "---\nstatus: draft\npriority: P0\ndue: 2026-12-18\nwords: 2100\nproject: \"[[Plinth 架构打磨]]\"\ntags:\n  - article\n  - ux\n---\n# Paste\n",
        ),
    ]
}

const BOOKS_BASE: &str = r#"filters:
  and:
    - file.inFolder("Books")

formulas:
  progress: 'if(pages > 0, ((pages_read / pages) * 100).round(0) + "%", "0%")'
  read_state: 'if(done, "✅ 已读完", "📖 阅读中")'
  cost_per_100p: 'if(pages > 0 && price > 0, ((price / pages) * 100).toFixed(1), "")'

properties:
  file.name:
    displayName: 书名
  rating:
    displayName: 评分
  formula.progress:
    displayName: 阅读进度

views:
  - type: table
    name: 书单总表
    order:
      - file.name
      - author
      - category
      - rating
      - price
      - pages
      - pages_read
      - formula.progress
      - done
      - formula.read_state
      - formula.cost_per_100p
      - due
    sort:
      - property: rating
        direction: DESC
    summaries:
      price: Sum
      rating: Average
      pages: Sum

  - type: cards
    name: 封面画廊
    image: note.cover
    cardSize: 220
    order:
      - file.name
      - author
      - rating
      - formula.progress

  - type: table
    name: 按分类分组
    groupBy:
      property: note.category
      direction: ASC
    order:
      - file.name
      - author
      - rating

  - type: table
    name: 在读书目
    filters:
      and:
        - 'done != true'
    order:
      - file.name
      - category
      - pages_read
      - pages
"#;

#[test]
fn parses_and_evaluates_books_base_views() {
    let spec = BaseSpec::parse(BOOKS_BASE).expect("parse books base");
    assert_eq!(spec.views.len(), 4);
    assert_eq!(spec.views[1].kind, ViewKind::Cards);
    assert_eq!(spec.views[1].card_size, Some(220));
    assert_eq!(spec.views[1].image.as_deref(), Some("note.cover"));

    let records = sample_records();
    let v0 = evaluate_view(&spec, 0, &records, &ViewOverrides::default());
    assert_eq!(v0.total_rows, 3);
    assert_eq!(v0.columns[0].label, "书名");
    assert_eq!(v0.columns[3].label, "评分");
    assert_eq!(v0.columns[7].label, "阅读进度");
    // Sorted by rating DESC: 4.9 -> 4.8 -> 4.6
    let rows = &v0.groups[0].rows;
    assert_eq!(rows[0].name, "数据密集型应用系统设计");
    assert_eq!(rows[0].cells[7].text, "69%");
    assert_eq!(rows[0].cells[9].text, "📖 阅读中");
    assert_eq!(rows[0].cells[10].text, "21.0");
    assert_eq!(rows[1].name, "Rust 程序设计语言");
    assert_eq!(rows[1].cells[7].text, "100%");
    assert_eq!(rows[1].cells[9].text, "✅ 已读完");
    // Summaries: price Sum = 89 + 128 + 68 = 285, pages Sum = 1490
    assert_eq!(v0.summary_values[4].as_deref(), Some("285"));
    assert_eq!(v0.summary_values[5].as_deref(), Some("1490"));

    // Cards view resolves cover SVG wikilink (sorted by file.name ascending by default)
    let v1 = evaluate_view(&spec, 1, &records, &ViewOverrides::default());
    assert_eq!(
        v1.groups[0].rows[0].cover.as_deref(),
        Some("Assets/cover-rust.svg")
    );

    // GroupBy category
    let v2 = evaluate_view(&spec, 2, &records, &ViewOverrides::default());
    assert_eq!(v2.groups.len(), 3);

    // Filtered view: done != true matches false and missing
    let v3 = evaluate_view(&spec, 3, &records, &ViewOverrides::default());
    assert_eq!(v3.total_rows, 1);
    assert_eq!(v3.groups[0].rows[0].name, "数据密集型应用系统设计");
}

#[test]
fn visual_filters_and_patch_base_yaml_round_trip() {
    let original = "# Header comment\nviews:\n  - type: table\n    name: Main\n    filters:\n      and:\n        - file.inFolder(\"Books\")\n        - rating >= 4.5\n        - '(price > 50 || done == true)'\n    order:\n      - file.name\n      - rating\n";
    let spec = BaseSpec::parse(original).unwrap();
    let vf = VisualFilters::from_node(spec.views[0].filters.as_ref());
    assert_eq!(vf.combinator, FilterCombinator::All);
    assert_eq!(vf.items.len(), 3);
    assert!(matches!(
        &vf.items[0],
        FilterItem::Structured {
            property,
            op: FilterOp::InFolder,
            value,
        } if property == "file.folder" && value == "Books"
    ));
    assert!(matches!(
        &vf.items[1],
        FilterItem::Structured {
            property,
            op: FilterOp::Gte,
            value,
        } if property == "rating" && value == "4.5"
    ));
    assert!(matches!(&vf.items[2], FilterItem::Raw(s) if s.contains("price > 50")));

    let rebuilt_node = vf.to_node();
    let mut updated = patch_base_yaml(
        original,
        BasePatchOp::SetViewFilters {
            view_index: 0,
            filters: rebuilt_node,
        },
    )
    .unwrap();
    assert!(updated.starts_with("# Header comment\n"));

    updated = patch_base_yaml(
        &updated,
        BasePatchOp::SetSort {
            view_index: 0,
            sort: vec![SortRule {
                property: "rating".into(),
                direction: SortDir::Desc,
            }],
        },
    )
    .unwrap();
    updated = patch_base_yaml(
        &updated,
        BasePatchOp::SetGroupBy {
            view_index: 0,
            group_by: Some(GroupRule {
                property: "category".into(),
                direction: SortDir::Asc,
            }),
        },
    )
    .unwrap();
    updated = patch_base_yaml(
        &updated,
        BasePatchOp::SetSummary {
            view_index: 0,
            prop_key: "rating".into(),
            op: Some(SummaryOp::Average),
        },
    )
    .unwrap();
    updated = patch_base_yaml(
        &updated,
        BasePatchOp::SetColumnSize {
            view_index: 0,
            prop_key: "file.name".into(),
            width: 210,
        },
    )
    .unwrap();
    updated = patch_base_yaml(
        &updated,
        BasePatchOp::SetOrder {
            view_index: 0,
            order: vec!["file.name".into(), "rating".into(), "price".into()],
        },
    )
    .unwrap();
    updated = patch_base_yaml(
        &updated,
        BasePatchOp::AddView {
            kind: ViewKind::Cards,
            name: "画廊".into(),
            order: vec!["file.name".into()],
        },
    )
    .unwrap();
    updated = patch_base_yaml(
        &updated,
        BasePatchOp::DuplicateView {
            view_index: 1,
            new_name: "画廊副本".into(),
        },
    )
    .unwrap();
    updated = patch_base_yaml(
        &updated,
        BasePatchOp::SetViewKind {
            view_index: 2,
            kind: ViewKind::List,
        },
    )
    .unwrap();
    updated = patch_base_yaml(&updated, BasePatchOp::DeleteView { view_index: 2 }).unwrap();

    let final_spec = BaseSpec::parse(&updated).unwrap();
    assert_eq!(final_spec.views.len(), 2);
    assert_eq!(final_spec.views[0].sort[0].direction, SortDir::Desc);
    assert_eq!(
        final_spec.views[0]
            .group_by
            .as_ref()
            .map(|g| g.property.as_str()),
        Some("category")
    );
    assert_eq!(
        final_spec.views[0].summaries.get("rating"),
        Some(&SummaryOp::Average)
    );
    assert_eq!(
        final_spec.views[0].column_sizes.get("file.name"),
        Some(&210)
    );
    assert_eq!(final_spec.views[0].order.len(), 3);
    assert_eq!(final_spec.views[1].name, "画廊");
    assert_eq!(final_spec.views[1].kind, ViewKind::Cards);
}

#[test]
fn cell_value_cmp_sort_is_total_with_nan_and_infinities() {
    let mut cells: Vec<CellValue> = (0..32)
        .map(|i| match i % 7 {
            0 => CellValue::Number(f64::NAN),
            1 => CellValue::Number(f64::INFINITY),
            2 => CellValue::Number(f64::NEG_INFINITY),
            3 => CellValue::Number(-0.0),
            4 => CellValue::Number(0.0),
            5 => CellValue::Number(i as f64),
            _ => CellValue::Null,
        })
        .collect();
    cells.sort_by(|a, b| a.cmp_sort(b, SortDir::Asc));
    assert!(matches!(cells.last(), Some(CellValue::Null)));
    cells.sort_by(|a, b| a.cmp_sort(b, SortDir::Desc));
    assert!(matches!(cells.last(), Some(CellValue::Null)));

    let vals = [
        CellValue::Number(f64::NAN),
        CellValue::Number(3.0),
        CellValue::Number(1.0),
        CellValue::Number(2.0),
    ];
    let refs: Vec<&CellValue> = vals.iter().collect();
    let summary = format_summary_value(SummaryOp::Median, &refs);
    assert_eq!(summary, "2");
}

fn resize_yaml(input: &str, view_index: usize, key: &str, width: u32) -> Result<String, BaseError> {
    patch_base_yaml(
        input,
        BasePatchOp::SetColumnSize {
            view_index,
            prop_key: key.to_owned(),
            width,
        },
    )
}

#[test]
fn resize_only_changes_the_selected_width_and_keeps_the_source() {
    let input = concat!(
        "# notes\r\nviews:\r\n",
        "- type: table\n  columnSize:\r\n    status: 130 # first\r\n",
        "- type: table # second\r\n  custom: '##' # unknown\r\n",
        "  columnSize: # sizes\r\n    'note.status':  140  # keep\r\n",
        "    file.name: 90 # other",
    );
    let output = resize_yaml(input, 1, "status", 700).unwrap();
    assert_eq!(output, input.replace("140", "480"));
    assert_eq!(resize_yaml(&output, 1, "note.status", 480).unwrap(), output);
}

#[test]
fn resize_adds_to_existing_mapping_without_rewriting_comments() {
    let input = "views:\n  - type: table\n    columnSize:\n      file.name: 90 # old\n    name: 书 # keep\n";
    let output = resize_yaml(input, 0, "rating", 0).unwrap();
    assert_eq!(
        output,
        input.replace("    name:", "      rating: 54\n    name:")
    );
}

#[test]
fn resize_preserves_other_views_comments_and_final_newline_style() {
    let input =
        "views:\r\n  - type: table # first\r\n    name: Books # keep-me\r\n  - type: list # second";
    let output = resize_yaml(input, 0, "file.name", 178).unwrap();
    assert_eq!(
        output,
        input.replace(
            "  - type: list",
            "    columnSize:\r\n      file.name: 178\r\n  - type: list"
        )
    );
}

#[test]
fn resize_does_not_replace_malformed_or_shared_widths() {
    for yaml in [
        "views:\n- type: table\n  columnSize: wrong # keep\n",
        "views:\n- type: table\n  columnSize: &shared\n    file.name: 80\n- type: table\n  columnSize: *shared\n",
    ] {
        assert!(resize_yaml(yaml, 0, "file.name", 178).is_err());
    }
}

#[test]
fn resize_materializes_an_implicit_table_without_rewriting_filters() {
    for input in ["", "filters: 'done' # keep\r\n"] {
        let changed = resize_yaml(input, 0, "file.name", 178).unwrap();
        assert!(changed.starts_with(input));
        let spec = BaseSpec::parse(&changed).unwrap();
        assert_eq!(spec.views[0].column_sizes["file.name"], 178);
    }
}
