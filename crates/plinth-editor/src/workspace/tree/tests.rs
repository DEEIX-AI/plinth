//! 文件树 [`Workspace`] 的测试：按变化只重读受影响的目录、改名与移动保持展开、复制不覆盖、
//! 选中跟随行变化、自然排序与按需展开的缓存，以及连续单子目录的合并显示和递归展开。

use std::fs;

use super::*;

#[test]
fn hidden_entries_only_change_tree_rows_and_survive_background_refresh() {
    let dir = crate::test_util::scratch("tree-hidden");
    for folder in [".git/objects", ".idea", "__pycache__", ".notes"] {
        fs::create_dir_all(dir.join(folder)).unwrap();
    }
    for file in [
        ".env",
        ".DS_Store",
        "note.md",
        ".git/objects/entry",
        ".notes/note.md",
    ] {
        fs::write(dir.join(file), "").unwrap();
    }
    let mut ws = Workspace::open(&dir).unwrap();
    let root = ws.root.clone();
    let has = |ws: &Workspace, name: &str| ws.row_of(&root.join(name)).is_some();
    ws.set_hidden_entries(HiddenEntries::Hide);
    assert_eq!(ws.rows().len(), 1);
    let listing = ws.scan(None).run();
    ws.set_hidden_entries(HiddenEntries::DotFiles);
    assert!(has(&ws, ".env") && has(&ws, ".notes"));
    assert!(!has(&ws, ".git") && !has(&ws, "__pycache__"));

    ws.set_hidden_entries(HiddenEntries::All);
    ws.apply_scan(listing);
    for name in [
        ".git",
        ".idea",
        ".DS_Store",
        "__pycache__",
        ".notes",
        ".env",
        "note.md",
    ] {
        assert!(has(&ws, name), "{name}");
    }
    ws.expand_all();
    assert!(has(&ws, ".git/objects/entry"));
    ws.refresh();
    assert!(has(&ws, ".git/objects/entry"));
    // 普通目录列表与搜索用的遍历器保持原有系统项过滤。
    assert!(!list_dir(&root).unwrap().iter().any(|e| e.name == ".git"));
    #[cfg(not(target_arch = "wasm32"))]
    assert!(
        !walker(&root)
            .build()
            .flatten()
            .any(|e| e.path().starts_with(root.join(".git")))
    );

    ws.set_hidden_entries(HiddenEntries::Hide);
    assert_eq!(ws.rows().len(), 1);
    assert!(has(&ws, "note.md"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn outside_changes_reread_only_the_folders_they_touch() {
    let root = crate::test_util::scratch("ws-outside");
    fs::create_dir_all(root.join("src/deep")).unwrap();
    fs::create_dir_all(root.join("closed")).unwrap();
    fs::write(root.join("src/deep/x.py"), "").unwrap();
    fs::write(root.join("src/a.rs"), "").unwrap();
    let mut ws = Workspace::open(&root).unwrap();
    let root = ws.root.clone();
    ws.reveal(&root.join("src/a.rs"));
    let names =
        |ws: &Workspace| -> Vec<String> { ws.rows().iter().map(|e| e.name.clone()).collect() };
    assert_eq!(names(&ws), ["closed", "src", "deep", "a.rs"]);

    // 只修改文件内容、在从未展开过的目录里新增文件：文件树不变。
    fs::write(root.join("src/a.rs"), "changed").unwrap();
    fs::write(root.join("closed/new.txt"), "").unwrap();
    assert!(!ws.refresh_paths(&[root.join("src/a.rs"), root.join("closed/new.txt")]));

    // 新建文件：只重新读取 src，选中项不变。
    fs::write(root.join("src/b.rs"), "").unwrap();
    assert!(ws.refresh_paths(&[root.join("src/b.rs")]));
    assert_eq!(names(&ws), ["closed", "src", "deep", "a.rs", "b.rs"]);
    assert_eq!(ws.selected_entry().unwrap().path, root.join("src/a.rs"));

    // 已展开的目录被删除：它从树中消失，重新创建同名目录后不会自动展开。
    ws.reveal(&root.join("src/deep/x.py"));
    fs::remove_dir_all(root.join("src/deep")).unwrap();
    assert!(ws.refresh_paths(&[root.join("src/deep"), root.join("src/deep/x.py")]));
    assert_eq!(names(&ws), ["closed", "src", "a.rs", "b.rs"]);
    fs::create_dir_all(root.join("src/deep")).unwrap();
    assert!(ws.refresh_paths(&[root.join("src/deep")]));
    let deep = ws.rows().iter().find(|e| e.name == "deep").unwrap();
    assert!(!deep.expanded);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rename_keeps_expansion_and_rejects_bad_names() {
    let root = crate::test_util::scratch("ws-rename");
    fs::create_dir_all(root.join("src/deep")).unwrap();
    fs::write(root.join("src/deep/x.py"), "").unwrap();
    fs::write(root.join("readme.md"), "").unwrap();
    fs::write(root.join("other.md"), "").unwrap();
    let mut ws = Workspace::open(&root).unwrap();
    ws.set_compact(false);
    let root = ws.root.clone();
    ws.reveal(&root.join("src/deep/x.py"));

    // 目录改名：已展开的子目录仍然展开，并选中新名字所在的行。
    let lib = ws.rename(&root.join("src"), "lib").unwrap();
    assert_eq!(lib, root.join("lib"));
    assert!(root.join("lib/deep/x.py").is_file());
    let names: Vec<_> = ws.rows().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["lib", "deep", "x.py", "other.md", "readme.md"]);
    assert_eq!(ws.selected_entry().unwrap().path, lib);

    // 只改大小写。
    let upper = ws.rename(&root.join("readme.md"), "README.md").unwrap();
    assert!(ws.rows().iter().any(|e| e.name == "README.md"));
    assert_eq!(upper, root.join("README.md"));

    // 重名、空名字、含斜杠、根目录本身都被拒绝，原文件保持不变。
    for bad in ["other.md", "", "  ", "a/b", "..", "."] {
        assert!(ws.rename(&upper, bad).is_err(), "{bad:?}");
    }
    assert!(ws.rename(&root, "x").is_err());
    assert!(upper.is_file());

    // 同名：什么都不做。
    assert_eq!(ws.rename(&upper, "README.md").unwrap(), upper);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn move_into_keeps_expansion_and_refuses_what_cannot_be_moved() {
    let root = crate::test_util::scratch("ws-move");
    fs::create_dir_all(root.join("src/deep")).unwrap();
    fs::create_dir_all(root.join("lib")).unwrap();
    fs::write(root.join("src/deep/x.py"), "").unwrap();
    fs::write(root.join("readme.md"), "a").unwrap();
    fs::write(root.join("lib/readme.md"), "b").unwrap();
    let mut ws = Workspace::open(&root).unwrap();
    ws.set_compact(false);
    let root = ws.root.clone();
    ws.reveal(&root.join("src/deep/x.py"));

    // 目录移入另一个目录：其中已展开的子目录仍然展开，树展开到新位置并选中它。
    let moved = ws.move_into(&root.join("src"), &root.join("lib")).unwrap();
    assert_eq!(moved, root.join("lib/src"));
    assert!(root.join("lib/src/deep/x.py").is_file());
    let names: Vec<_> = ws.rows().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        ["lib", "src", "deep", "x.py", "readme.md", "readme.md"]
    );
    assert_eq!(ws.selected_entry().unwrap().path, moved);

    // 移回根目录。已在目标目录中时什么都不做。
    let back = ws.move_into(&moved, &root).unwrap();
    assert_eq!(back, root.join("src"));
    assert_eq!(ws.move_into(&back, &root).unwrap(), back);

    // 不能移入自身及其子目录，根目录本身不能移动，同名项不被覆盖。
    assert!(ws.move_into(&back, &back).is_err());
    assert!(ws.move_into(&back, &back.join("deep")).is_err());
    assert!(ws.move_into(&root, &back).is_err());
    let clash = ws.move_into(&root.join("readme.md"), &root.join("lib"));
    assert_eq!(clash.unwrap_err().to_string(), "「lib」中已有同名项");
    assert_eq!(fs::read_to_string(root.join("lib/readme.md")).unwrap(), "b");
    assert!(root.join("readme.md").is_file());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn copy_into_copies_folders_and_never_overwrites() {
    let base = crate::test_util::scratch("ws-copy");
    let (root, outside) = (base.join("project"), base.join("outside"));
    fs::create_dir_all(root.join("lib")).unwrap();
    fs::create_dir_all(outside.join("assets/icons")).unwrap();
    fs::write(root.join("lib/readme.md"), "old").unwrap();
    fs::write(outside.join("readme.md"), "new").unwrap();
    fs::write(outside.join("assets/icons/a.svg"), "<svg/>").unwrap();
    let mut ws = Workspace::open(&root).unwrap();
    let root = ws.root.clone();

    // 复制文件：原文件还在，树展开到副本并选中它。
    let copied = ws.copy_into(&outside.join("readme.md"), &root).unwrap();
    assert_eq!(copied, root.join("readme.md"));
    assert_eq!(fs::read_to_string(&copied).unwrap(), "new");
    assert!(outside.join("readme.md").is_file());
    assert_eq!(ws.selected_entry().unwrap().path, copied);

    // 同名项不被覆盖，副本依次改名。
    let second = ws
        .copy_into(&outside.join("readme.md"), &root.join("lib"))
        .unwrap();
    assert_eq!(second, root.join("lib/readme 2.md"));
    assert_eq!(
        fs::read_to_string(root.join("lib/readme.md")).unwrap(),
        "old"
    );
    let third = ws
        .copy_into(&outside.join("readme.md"), &root.join("lib"))
        .unwrap();
    assert_eq!(third, root.join("lib/readme 3.md"));

    // 复制目录：连同其中的内容；不能复制进自身内部，也不能复制到工作区外。
    let assets = ws
        .copy_into(&outside.join("assets"), &root.join("lib"))
        .unwrap();
    assert!(assets.join("icons/a.svg").is_file());
    let lib = root.join("lib");
    assert!(ws.copy_into(&lib, &lib.join("assets")).is_err());
    assert!(ws.copy_into(&root.join("readme.md"), &outside).is_err());

    let _ = fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn renaming_onto_a_different_file_that_differs_only_in_case_is_refused() {
    let root = crate::test_util::scratch("ws-case");
    fs::write(root.join("makefile"), "lower").unwrap();
    // 在不区分大小写的文件系统上，这里写入的是同一个文件，无法覆盖被测情形。
    if fs::write(root.join("Makefile"), "upper").is_ok()
        && fs::read_to_string(root.join("makefile")).unwrap() == "lower"
    {
        let mut ws = Workspace::open(&root).unwrap();
        let root = ws.root.clone();
        assert!(ws.rename(&root.join("makefile"), "Makefile").is_err());
        assert_eq!(fs::read_to_string(root.join("Makefile")).unwrap(), "upper");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn lazy_expand_cache_and_reveal() {
    let root = crate::test_util::scratch("ws");
    fs::create_dir_all(root.join("src/deep")).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(root.join("README.md"), "").unwrap();
    fs::write(root.join("src/main.py"), "").unwrap();
    fs::write(root.join("src/deep/x.py"), "").unwrap();

    let mut ws = Workspace::open(&root).unwrap();
    let names: Vec<_> = ws.rows().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["src", "README.md"]);

    ws.toggle(0);
    let names: Vec<_> = ws
        .rows()
        .iter()
        .map(|e| (e.name.as_str(), e.depth))
        .collect();
    assert_eq!(
        names,
        vec![("src", 0), ("deep", 1), ("main.py", 1), ("README.md", 0)]
    );

    // 缓存生效：磁盘上新增的文件在 `refresh` 之前看不到。
    fs::write(root.join("src/new.py"), "").unwrap();
    ws.toggle(0);
    ws.toggle(0);
    assert_eq!(ws.rows().len(), 4);
    ws.refresh();
    assert_eq!(ws.rows().len(), 5);

    let target = plinth_config::files::canonicalize(root.join("src/deep/x.py")).unwrap();
    ws.reveal(&target);
    assert_eq!(
        ws.selected.map(|i| ws.rows()[i].name.as_str()),
        Some("x.py")
    );
    // 每一行记着上级和子孙的范围，应与按缩进推算的结果一致。
    let rows = ws.rows();
    for (i, e) in rows.iter().enumerate() {
        let parent = rows[..i].iter().rposition(|p| p.depth < e.depth);
        assert_eq!(e.parent, parent.filter(|_| e.depth > 0), "{}", e.name);
        let end = i
            + 1
            + rows[i + 1..]
                .iter()
                .take_while(|c| c.depth > e.depth)
                .count();
        assert_eq!(e.end, end, "{}", e.name);
    }

    // 新建：选中文件时建在它旁边，可以带多级目录，已存在时不覆盖。
    let dir = ws.target_dir();
    assert_eq!(dir, ws.root.join("src/deep"));
    let made = ws.create(&dir, "a/b.py", EntryKind::File).unwrap();
    assert_eq!(made, ws.root.join("src/deep/a/b.py"));
    assert_eq!(ws.selected_entry().map(|e| e.name.as_str()), Some("b.py"));
    assert!(ws.create(&dir, "a/b.py", EntryKind::File).is_err());
    assert!(ws.create(&dir, "../x", EntryKind::Dir).is_err());
    ws.create(&ws.root.clone(), "docs", EntryKind::Dir).unwrap();
    assert!(ws.root.join("docs").is_dir());

    // 全部折叠后选中最外层的目录。
    ws.reveal(&made);
    ws.collapse_all();
    let names: Vec<_> = ws.rows().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["docs", "src", "README.md"]);
    assert_eq!(ws.selected_entry().map(|e| e.name.as_str()), Some("src"));

    // 全部展开后恢复各级子目录。
    assert!(!ws.expand_all());
    assert!(ws.has_expanded_subfolders());
    assert!(ws.row_of(&made).is_some());

    fs::remove_dir_all(&root).unwrap();
}

/// 返回各行显示的名字和缩进层级。
#[cfg(unix)]
fn labels(ws: &Workspace) -> Vec<(String, usize)> {
    ws.rows()
        .iter()
        .map(|e| (e.label().into_owned(), e.depth))
        .collect()
}

#[cfg(unix)]
#[test]
fn a_symlink_cycle_does_not_expand_forever() {
    let root = crate::test_util::scratch("ws-compact-link");
    fs::create_dir_all(root.join("a")).unwrap();
    std::os::unix::fs::symlink(root.join("a"), root.join("a/again")).unwrap();
    let mut ws = Workspace::open(&root).unwrap();
    ws.toggle(0);
    assert_eq!(labels(&ws), [("a".to_owned(), 0), ("again".to_owned(), 1)]);
}

#[test]
fn visibility_rules_filter_categories_whitelist_custom_and_gitignore() {
    use crate::workspace::visibility::{FileFormatCategory, VisibilityRules, classify_file};

    assert_eq!(
        classify_file(Path::new("note.md")),
        FileFormatCategory::Notes
    );
    assert_eq!(
        classify_file(Path::new("config.json")),
        FileFormatCategory::Config
    );
    assert_eq!(
        classify_file(Path::new("photo.png")),
        FileFormatCategory::Attachments
    );
    assert_eq!(
        classify_file(Path::new("main.rs")),
        FileFormatCategory::Code
    );
    assert_eq!(
        classify_file(Path::new("diagram.excalidraw")),
        FileFormatCategory::Other
    );

    let root = crate::test_util::scratch("ws-visibility-rules");
    fs::create_dir_all(root.join(".obsidian")).unwrap();
    fs::create_dir_all(root.join("ignored_dir")).unwrap();
    fs::write(root.join(".gitignore"), "ignored_dir/\n*.bak\n").unwrap();
    fs::write(root.join(".obsidian/workspace.json"), "{}").unwrap();
    fs::write(root.join("ignored_dir/secret.md"), "hi").unwrap();
    fs::write(root.join("draft.bak"), "old").unwrap();
    fs::write(root.join("note.md"), "# Note").unwrap();
    fs::write(root.join("main.rs"), "fn main() {}").unwrap();
    fs::write(root.join("config.json"), "{}").unwrap();
    fs::write(root.join("board.excalidraw"), "{}").unwrap();

    let mut ws = Workspace::open(&root).unwrap();
    let row_names =
        |ws: &Workspace| -> Vec<String> { ws.rows().iter().map(|r| r.name.clone()).collect() };

    // 默认不启用 gitignore 联动，仍可见 ignored_dir 与 draft.bak。
    assert!(row_names(&ws).iter().any(|n| n == "ignored_dir"));
    assert!(row_names(&ws).iter().any(|n| n == "draft.bak"));

    // 开启 respect_gitignore + 隐藏代码/配置 + 隐藏自定义扩展名。
    let mut rules = VisibilityRules {
        hidden_entries: HiddenEntries::Hide,
        respect_gitignore: true,
        show_code: false,
        show_config: false,
        custom_extensions: vec![".EXCALIDRAW".into()],
        ..Default::default()
    };
    ws.set_visibility_rules(rules.clone());
    assert_eq!(row_names(&ws), vec!["note.md"]);

    // 切换为白名单模式：仅显示笔记 + 自定义 excalidraw。
    rules.whitelist_mode = true;
    rules.show_attachments = false;
    ws.set_visibility_rules(rules);
    let shown = row_names(&ws);
    assert!(shown.contains(&"note.md".to_owned()));
    assert!(shown.contains(&"board.excalidraw".to_owned()));
    assert!(!shown.contains(&"main.rs".to_owned()));
    assert!(!shown.contains(&"config.json".to_owned()));

    // FileIndex 同步过滤点目录和格式类别。
    let mut index = crate::FileIndex::collect_now(&root);
    let mut bl_rules = VisibilityRules {
        hidden_entries: HiddenEntries::Hide,
        show_code: false,
        show_config: false,
        ..Default::default()
    };
    index.set_visibility_rules(bl_rules.clone());
    let listed: Vec<_> = index
        .search("")
        .into_iter()
        .filter_map(|i| index.file(i).map(|f| f.path.to_owned()))
        .collect();
    assert!(listed.contains(&"note.md".to_owned()));
    assert!(!listed.iter().any(|p| p.starts_with(".obsidian")));
    assert!(!listed.contains(&"main.rs".to_owned()));
    assert!(!listed.contains(&"config.json".to_owned()));

    bl_rules.hidden_entries = HiddenEntries::DotFiles;
    bl_rules.show_code = true;
    bl_rules.show_config = true;
    index.set_visibility_rules(bl_rules);
    let restored: Vec<_> = index
        .search("")
        .into_iter()
        .filter_map(|i| index.file(i).map(|f| f.path.to_owned()))
        .collect();
    assert!(restored.contains(&"main.rs".to_owned()));
    assert!(restored.contains(&"config.json".to_owned()));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn restore_compact_chain_skips_stale_and_unrelated_paths() {
    let root = crate::test_util::scratch("tree-restore-chain");
    fs::create_dir_all(root.join("a/b")).unwrap();
    fs::write(root.join("a/b/note.md"), "").unwrap();
    let mut ws = Workspace::open(&root).unwrap();
    ws.set_compact(true);
    ws.toggle(0);
    let chain = ws.expanded_folders();
    assert_eq!(chain, [ws.root.join("a"), ws.root.join("a/b")]);
    ws.collapse_all();
    ws.restore_expanded_folders(&[
        ws.root.join("removed"),
        ws.root.join("../outside"),
        ws.root.with_file_name("unrelated"),
    ]);
    assert!(!ws.has_expanded_subfolders());
    ws.restore_expanded_folders(&chain);
    assert_eq!(ws.rows()[1].name, "note.md");
    assert_eq!(ws.expanded_folders(), chain);
    let _ = fs::remove_dir_all(root);
}
