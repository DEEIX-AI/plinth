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
