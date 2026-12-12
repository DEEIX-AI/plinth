use super::*;
use crate::properties::{self, Kind};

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
fn rejects_bare_list_filters_like_obsidian() {
    let bad = "views:\n  - type: table\n    name: Bad\n    filters:\n      - 'done != true'\n";
    let err = BaseSpec::parse(bad).unwrap_err();
    assert!(err.message.contains("and"));
}

#[test]
fn evaluates_tags_links_not_or_and_new_note_defaults() {
    let yaml = r#"filters:
  and:
    - file.inFolder("Articles")
    - or:
        - file.hasTag("engineering")
        - file.hasLink("Plinth 架构打磨")
    - not:
        - 'done == true'

views:
  - type: list
    name: Todo
    order:
      - file.name
      - status
      - priority
"#;
    let spec = BaseSpec::parse(yaml).unwrap();
    let records = sample_records();
    let res = evaluate_view(&spec, 0, &records, &ViewOverrides::default());
    assert_eq!(res.total_rows, 1);
    assert_eq!(res.groups[0].rows[0].name, "复制粘贴实战边界清单");

    let defaults = infer_new_note_defaults(&spec, &spec.views[0]);
    assert_eq!(defaults.folder, "Articles");
    assert!(defaults.properties.iter().any(|(k, _)| k == "status"));
}

#[test]
fn upsert_patch_updates_inserts_and_creates_frontmatter() {
    let existing = "---\n# keep comment\ntitle: Hello\ndone: false\n---\n\nBody\n";
    let (span, rep) = properties::upsert_patch(existing, "done", Kind::Checkbox, "true").unwrap();
    let mut updated = existing.to_owned();
    updated.replace_range(span, &rep);
    assert!(updated.contains("# keep comment"));
    assert!(updated.contains("done: true"));

    let (span, rep) = properties::upsert_patch(&updated, "rating", Kind::Number, "4.5").unwrap();
    updated.replace_range(span, &rep);
    let rec = NoteRecord::from_source("test.md", 0, 0, "", &updated);
    assert_eq!(rec.note_value("rating"), CellValue::Number(4.5));
    assert_eq!(rec.note_value("done"), CellValue::Bool(true));

    let bare = "# Just a heading\n";
    let (span, rep) = properties::upsert_patch(bare, "status", Kind::Text, "draft").unwrap();
    let mut with_fm = bare.to_owned();
    with_fm.replace_range(span, &rep);
    let rec2 = NoteRecord::from_source("bare.md", 0, 0, "", &with_fm);
    assert_eq!(rec2.note_value("status"), CellValue::Text("draft".into()));
    assert!(with_fm.ends_with("# Just a heading\n"));
}

#[test]
fn parses_column_size_view_lookup_and_embed_urls() {
    let yaml = r#"views:
  - type: table
    name: All Books
    columnSize:
      file.name: 240
      note.rating: 90
  - type: cards
    name: Gallery View
"#;
    let spec = BaseSpec::parse(yaml).unwrap();
    assert_eq!(spec.views[0].column_sizes.get("file.name"), Some(&240));
    assert_eq!(spec.views[0].column_sizes.get("rating"), Some(&90));
    assert_eq!(spec.resolve_view_index(Some("gallery view")), 1);
    assert_eq!(spec.resolve_view_index(Some("missing")), 0);
    assert_eq!(spec.resolve_view_index(None), 0);

    assert_eq!(
        parse_base_embed_url("阅读与书单.base"),
        Some(("阅读与书单.base".into(), None))
    );
    assert_eq!(
        parse_base_embed_url("\u{0}wiki:Projects/写作与任务排期.base#按状态分组"),
        Some((
            "Projects/写作与任务排期.base".into(),
            Some("按状态分组".into())
        ))
    );
    assert_eq!(
        parse_base_embed_url("My%20Bases/Books.base#Card%20View"),
        Some(("My Bases/Books.base".into(), Some("Card View".into())))
    );
    assert_eq!(parse_base_embed_url("Books/Rust.md"), None);
}

#[test]
fn evaluates_this_context_in_embedded_base() {
    let mut records = sample_records();
    records.push(NoteRecord::from_source(
        "Projects/Plinth 架构打磨.md",
        600,
        400,
        "2026-12-01 12:00",
        "---\nstatus: active\nowner: Kai\ntags:\n  - project\n---\n# Plinth 架构打磨\n\n[[Rust 程序设计语言]]\n",
    ));
    let this_rec = records.last().unwrap().clone();

    let yaml = r#"filters:
  and:
    - 'file.inFolder("Articles")'
    - 'project == this.file.name'

views:
  - type: table
    name: Project Articles
    order:
      - file.name
      - status
      - priority
"#;
    let spec = BaseSpec::parse(yaml).unwrap();
    let res = evaluate_view_with_this(
        &spec,
        0,
        &records,
        &ViewOverrides::default(),
        Some(&this_rec),
    );
    assert_eq!(res.total_rows, 2);
    assert_eq!(res.groups[0].rows[0].name, "复制粘贴实战边界清单");
    assert_eq!(res.groups[0].rows[1].name, "纯 Rust CPU 渲染架构复盘");

    let link_yaml = r#"filters:
  and:
    - 'file.hasLink(this.file)'
    - 'this.file.hasTag("project")'
    - 'this.status == "active"'
    - 'this.note.owner == "Kai"'

views:
  - type: list
    name: Linked
    order:
      - file.name
"#;
    let link_spec = BaseSpec::parse(link_yaml).unwrap();
    let linked = evaluate_view_with_this(
        &link_spec,
        0,
        &records,
        &ViewOverrides::default(),
        Some(&this_rec),
    );
    assert_eq!(linked.total_rows, 2);

    // Reverse link lookup via this.file.hasLink(file.name) + file.asLink()
    let rev_yaml = r#"formulas:
  self_link: 'file.asLink()'
filters:
  and:
    - 'this.file.hasLink(file.name)'
views:
  - type: list
    name: Outgoing
    order:
      - formula.self_link
"#;
    let rev_spec = BaseSpec::parse(rev_yaml).unwrap();
    let out = evaluate_view_with_this(
        &rev_spec,
        0,
        &records,
        &ViewOverrides::default(),
        Some(&this_rec),
    );
    assert_eq!(out.total_rows, 1);
    assert_eq!(out.groups[0].rows[0].name, "Rust 程序设计语言");
    assert_eq!(
        out.groups[0].rows[0].cells[0].value,
        CellValue::Link("Rust 程序设计语言".into())
    );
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
