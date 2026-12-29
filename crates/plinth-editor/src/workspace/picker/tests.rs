//! 快速打开的文件索引的测试：排序与按路径定位、模糊匹配的打分与对齐、并行打分与单线程一致、
//! 按层收录与增量更新遵守忽略规则。

use super::*;

/// 按给定顺序放进文件表（不排序）。
fn index(paths: &[&str]) -> FileIndex {
    let mut files = Files::default();
    for path in paths {
        files.push(path);
    }
    FileIndex {
        root: Some(PathBuf::from("/tmp/plinth-test")),
        files: Arc::new(files),
        ..FileIndex::default()
    }
}

fn paths(idx: &FileIndex) -> Vec<&str> {
    (0..idx.len()).map(|i| idx.file(i).unwrap().path).collect()
}

#[test]
fn sorted_case_insensitively_and_found_by_path() {
    let root = crate::test_util::scratch("picker-order");
    std::fs::create_dir_all(root.join("src")).unwrap();
    for name in [
        "b.rs",
        "Cargo.toml",
        "a.txt",
        "src/Z.rs",
        "src/y.rs",
        "README",
    ] {
        std::fs::write(root.join(name), "").unwrap();
    }
    let index = FileIndex::collect_now(&root);
    let paths: Vec<&str> = (0..index.len())
        .map(|i| index.file(i).unwrap().path)
        .collect();
    assert_eq!(
        paths,
        [
            "a.txt",
            "b.rs",
            "Cargo.toml",
            "README",
            "src/y.rs",
            "src/Z.rs"
        ]
    );
    let root = index.root().unwrap().to_path_buf();
    for (i, path) in paths.iter().enumerate() {
        assert_eq!(index.position_of(&root.join(path)), Some(i));
    }
    assert_eq!(index.position_of(&root.join("src/z.rs")), None);
    assert_eq!(index.position_of(Path::new("/elsewhere/a.txt")), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn folding_keeps_one_char_per_char() {
    // `İ` 的标准小写是两个字符，逐字符折叠只取一个，下标不会错位，也不会 panic。
    let mut idx = index(&["İstanbul/notes.md", "src/main.rs"]);
    let hits = idx.search("notes");
    assert_eq!(idx.file(hits[0]).unwrap().path, "İstanbul/notes.md");
    assert_eq!(idx.search("istanbul").len(), 1);

    // 文件名起点不能用「小写路径字节数 − 原文件名字节数」计算：`ẞ` 转小写后字节数变少
    // （3 → 2），减法会得到负数。
    let mut idx = index(&["ẞ.md"]);
    assert_eq!(idx.search("md").len(), 1);
}

/// 回归：版本库根目录之外的 `.gitignore` 曾把版本库里的文件也隐藏掉。
#[test]
fn ignore_rules_above_a_repository_do_not_apply_inside_it() {
    let outer = crate::test_util::scratch("index-repo-boundary");
    std::fs::write(outer.join(".gitignore"), "dist/\n").unwrap();
    write(&outer, "repo/.git/HEAD");
    write(&outer, "repo/.gitignore");
    write(&outer, "repo/dist/core/a.d.ts");
    write(&outer, "repo/target/out.o");
    std::fs::write(outer.join("repo/.gitignore"), "target/\n").unwrap();

    let repo = outer.join("repo");
    let index = FileIndex::collect_now(&repo);
    let listed = paths(&index);
    assert!(listed.contains(&"dist/core/a.d.ts"), "{listed:?}");
    // 版本库自己的规则照常生效。
    assert!(!listed.contains(&"target/out.o"), "{listed:?}");
    // 按目录的变化更新文件表时，用的是同一套规则。
    let cancel = AtomicBool::new(false);
    let dist = repo.join("dist");
    assert!(patch(&repo, &index.files, std::slice::from_ref(&dist), &cancel).is_none());

    // 打开版本库里的子目录：版本库根目录的规则仍然生效。
    write(&outer, "repo/sub/target/b.o");
    write(&outer, "repo/sub/c.rs");
    let index = FileIndex::collect_now(&repo.join("sub"));
    assert_eq!(paths(&index), ["c.rs"]);

    let _ = std::fs::remove_dir_all(&outer);
}

/// 返回表中的文件和遍历过的目录，均已排序。
fn contents(files: &Files) -> (Vec<&str>, Vec<&str>) {
    let dirs: Vec<&str> = files.dirs.iter().collect();
    (
        (0..files.len())
            .map(|i| files.get(i).unwrap().path)
            .collect(),
        dirs,
    )
}

fn write(root: &Path, path: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "x").unwrap();
}

#[test]
fn workspace_metadata_stays_out_of_quick_open_after_incremental_updates() {
    let root = crate::test_util::scratch("picker-metadata");
    write(&root, ".plinth/config.json");
    write(&root, ".public/keep.md");
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join(".plinth/config.json"), root.join("link.md")).unwrap();
    let index = FileIndex::collect_now(&root);
    assert_eq!(paths(&index), [".public/keep.md"]);
    write(&root, "nested/.Plinth/old.md");
    write(&root, "nested/keep.md");
    let changes = [root.join("nested"), root.join(".plinth")];
    let files = patch(&root, &index.files, &changes, &AtomicBool::new(false)).unwrap();
    assert_eq!(contents(&files).0, [".public/keep.md", "nested/keep.md"]);
    assert!(FileIndex::collect_now(&root.join(".plinth")).is_empty());
}

#[test]
fn patching_with_the_changed_paths_matches_walking_again() {
    let root = crate::test_util::scratch("index-patch");
    for path in [
        "src/a.rs",
        "src/deep/b.rs",
        "docs/x.md",
        "target/junk.rs",
        "x",
        "sub/keep.rs",
        "sub/drop.tmp",
    ] {
        write(&root, path);
    }
    std::fs::write(root.join(".gitignore"), "target/\n*.log\n").unwrap();
    let cancel = AtomicBool::new(false);
    let base = collect(&root, MAX_FILES, &cancel);

    // 只修改了内容：文件表不需要变。
    std::fs::write(root.join("src/a.rs"), "changed").unwrap();
    assert!(patch(&root, &base, &[root.join("src/a.rs")], &cancel).is_none());
    // 被忽略的目录里的变化与文件表无关。
    write(&root, "target/new.rs");
    write(&root, "notes.log");
    let ignored = [root.join("target/new.rs"), root.join("notes.log")];
    assert!(patch(&root, &base, &ignored, &cancel).is_none());

    // 依次覆盖：新建、删除、目录改名、新建多层目录、文件换成同名目录、子目录里新增忽略规则。
    write(&root, "src/b.rs");
    std::fs::remove_file(root.join("docs/x.md")).unwrap();
    std::fs::rename(root.join("src"), root.join("source")).unwrap();
    write(&root, "lib/nested/c.rs");
    std::fs::remove_file(root.join("x")).unwrap();
    write(&root, "x/inside.rs");
    std::fs::write(root.join("sub/.gitignore"), "*.tmp\n").unwrap();
    // 通知送来的路径：改名对应新旧两个路径，新建的目录和里面的文件各一个路径。
    let changed: Vec<PathBuf> = [
        "src/b.rs",
        "docs/x.md",
        "src",
        "source",
        "lib",
        "lib/nested",
        "lib/nested/c.rs",
        "x",
        "x/inside.rs",
        "sub/.gitignore",
        "target/new.rs",
    ]
    .iter()
    .map(|p| root.join(p))
    .collect();

    let patched = patch(&root, &base, &changed, &cancel).unwrap();
    let walked = collect(&root, MAX_FILES, &cancel);
    assert_eq!(contents(&patched), contents(&walked));
    assert!(contents(&patched).0.contains(&"source/b.rs"));
    assert!(!contents(&patched).0.contains(&"sub/drop.tmp"));

    // 通知中路径的顺序不同、同一路径出现两次，结果相同。
    let mut shuffled: Vec<PathBuf> = changed.iter().rev().cloned().collect();
    shuffled.extend(changed.iter().take(3).cloned());
    let again = patch(&root, &base, &shuffled, &cancel).unwrap();
    assert_eq!(contents(&again), contents(&walked));

    // 修改根目录的忽略规则：整个重新遍历。
    std::fs::write(root.join(".gitignore"), "target/\n*.log\nlib/\n").unwrap();
    let rules = patch(&root, &walked, &[root.join(".gitignore")], &cancel).unwrap();
    assert!(!contents(&rules).0.iter().any(|p| p.starts_with("lib/")));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn changes_wait_for_the_running_job_and_are_applied_after_it() {
    let root = crate::test_util::scratch("index-apply");
    write(&root, "a.rs");

    let (sender, woken) = mpsc::channel();
    let mut index = FileIndex::spawn(&root, move || {
        let _ = sender.send(());
    });
    // 第一次建表的结果还没送回时收到变化：先暂存，建好之后再处理。
    write(&root, "b.rs");
    index.apply(Changes {
        paths: vec![root.join("b.rs")],
        rescan: false,
    });
    // 建表时可能已经看到了 `b.rs`，暂存的变化仍会被处理。
    let mut paths = Vec::new();
    while paths != ["a.rs", "b.rs"] || !index.is_ready() {
        woken
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("后台没做完");
        index.poll();
        paths = (0..index.len())
            .map(|i| index.file(i).unwrap().path.to_owned())
            .collect();
    }

    // 只修改了内容：后台检查后文件表不变。
    index.apply(Changes {
        paths: vec![root.join("a.rs")],
        rescan: false,
    });
    woken
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    assert!(!index.poll());
    assert!(index.is_ready());

    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn links_to_files_are_listed_and_links_to_directories_are_not_entered() {
    use std::os::unix::fs::symlink;

    let dir = crate::test_util::scratch("index-links");
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(dir.join("lib/a.rs"), "x").unwrap();
    symlink(dir.join("lib/a.rs"), dir.join("link.rs")).unwrap();
    symlink(dir.join("lib"), dir.join("lib-link")).unwrap();
    symlink(dir.join("missing.rs"), dir.join("broken.rs")).unwrap();

    let idx = FileIndex::collect_now(&dir);
    assert_eq!(paths(&idx), ["lib/a.rs", "link.rs"]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quick_search_pinyin_is_not_gated_by_path_hits_and_marks_original_characters() {
    let mut idx = index(&[
        "文/会议纪要.md",
        "项目开发计划.md",
        "history/year/july.md",
        "重庆银行.md",
        "年度总结.md",
        "项目计划.md",
    ]);
    for (query, expected) in [
        ("hyjy", 0),
        ("HuiYiJiYao", 0),
        ("xmkfjh", 1),
        ("项目kf", 1),
        ("xm 计划", 5),
        ("xmkai fa", 1),
        ("cqyh", 3),
        ("ndzj", 4),
        ("xmjh", 5),
    ] {
        let hits = idx.search(query);
        assert_eq!(hits.first(), Some(&expected), "{query} {hits:?}");
    }
    assert_eq!(idx.matched("hyjy", 0), [2, 3, 4, 5]);
    assert_eq!(idx.matched("项目kf", 1), [0, 1, 2, 3]);
    assert_eq!(idx.matched("xm 计划", 1), [0, 1, 4, 5]);
    assert!(idx.search("hyjy").iter().all(|&i| i != 2));
}

#[test]
fn quick_search_rejects_scattered_characters_and_orders_titles_before_paths() {
    let mut idx = index(&[
        "每周计划/差旅报销.md",
        "周末去看报纸.md",
        "每周报表.md",
        "周报存档.md",
        "深/层/目录/周报.md",
        "周报/其他.md",
        "工程项目合作协议.md",
        "VisualStudioCode.rs",
        "very-slow-compiler.txt",
        "version_control.rs",
    ]);
    assert_eq!(idx.search("周报"), [4, 3, 2, 5]);
    assert!(idx.search("工作").is_empty());
    assert_eq!(idx.search("zb").first(), Some(&4));
    assert_eq!(idx.search("周报\\其他"), [5]);
    assert_eq!(idx.ranked(&QuickQuery::new("周报"), true, None).len(), 3);
    assert_eq!(idx.search("vsc").len(), 2);
    assert!(idx.search("vsc").contains(&7));
    assert_eq!(idx.matched("vsc", 7), [0, 6, 12]);
}

#[test]
fn quick_search_allows_one_edit_only_for_long_queries_without_prefix_pruning() {
    let mut idx = index(&[
        "Plinth.md",
        "会议纪要.md",
        "会议摘要.md",
        "项目计划.md",
        "人事计划.md",
    ]);
    for text in ["plinht", "plinth", "plint", "plinnth", "plimth", "plnth"] {
        assert_eq!(idx.search(text), [0], "{text}");
    }
    assert_eq!(idx.search("会议记要"), [1, 2]);
    assert_eq!(idx.search("项木计划"), [3]);
    assert!(idx.search("汇议").is_empty());
    assert!(idx.search("plimt").is_empty());
    assert!(idx.search("项木").is_empty());
    assert_eq!(idx.search("项木计划"), [3]);
}

#[test]
fn scope_is_applied_before_top_k_and_parallel_matches_keep_their_order() {
    let paths: Vec<_> = (0..FILES_PER_WORKER * 3)
        .map(|i| format!("folder{i}/会议纪要.md"))
        .collect();
    let mut idx = index(&paths.iter().map(String::as_str).collect::<Vec<_>>());
    let hits = idx.ranked(&QuickQuery::new("hyjy"), false, Some("folder1001"));
    assert_eq!(hits.iter().map(|(_, i)| *i).collect::<Vec<_>>(), [1001]);
    assert_eq!(idx.matches(), Some(1));
    assert_eq!(idx.search("hyjy").len(), MAX_RESULTS);
    assert_eq!(idx.matches(), Some(FILES_PER_WORKER * 3));
}

#[test]
fn ranked_partitions_stop_checking_each_group_as_soon_as_it_is_full() {
    let paths: Vec<_> = (0..MAX_RESULTS * 4)
        .flat_map(|i| [format!("report-{i:04}.md"), format!("report-{i:04}.pdf")])
        .collect();
    let mut idx = index(&paths.iter().map(String::as_str).collect::<Vec<_>>());
    let mut checks = [0; 2];
    let (notes, attachments) = idx.ranked_partitions_matching(
        &QuickQuery::new("report"),
        true,
        None,
        &[],
        |_, file| Some(file.name.ends_with(".pdf")),
        Some(|_: &FileIndex, id: usize| {
            checks[id % 2] += 1;
            id.is_multiple_of(2) || id / 2 > MAX_RESULTS
        }),
    );
    assert_eq!(checks, [MAX_RESULTS, 2 * MAX_RESULTS + 1]);
    assert_eq!(notes.len(), MAX_RESULTS);
    assert_eq!(attachments.len(), MAX_RESULTS);
    for (i, ((_, note), (_, attachment))) in notes.iter().zip(&attachments).enumerate() {
        assert_eq!(*note, 2 * i);
        assert_eq!(*attachment, 2 * (i + MAX_RESULTS + 1) + 1);
    }
}

#[test]
fn quick_search_highlights_words_in_dated_and_mixed_titles() {
    let mut idx = index(&[
        "2026-12-20 产品会议纪要.md",
        "笔记/测试 Plinth guide.md",
        "会议摘要.md",
        "正文.md",
        "模板.md",
    ]);
    assert_eq!(idx.search("会议记要"), [0, 2]);
    assert_eq!(idx.matched("会议记要", 0), [13, 14, 15, 16]);
    assert_eq!(idx.search("plinht"), [1]);
    assert_eq!(idx.matched("plinht", 1), [6, 7, 8, 9, 10, 11]);
    assert_eq!(idx.search("huiyijiy"), [0]);
    assert!(idx.search("hyja").is_empty());
}

#[test]
fn file_extensions_do_not_disable_typo_or_acronym_matching() {
    let mut idx = index(&[
        "会议纪要.md",
        "会议纪要.txt",
        "Plinth.md",
        "VisualStudioCode.rs",
        ".env",
        "archive.tar.gz",
    ]);
    for (query, i) in [
        ("会议记要.md", 0),
        ("hyjy.MD", 0),
        ("plinht.md", 2),
        ("vsc.rs", 3),
        (".env", 4),
        ("archive.tar", 5),
    ] {
        assert_eq!(idx.search(query), [i], "{query}");
    }
    assert_eq!(idx.matched("会议记要.md", 0), [0, 1, 2, 3, 4, 5, 6]);
    assert_eq!(idx.matched("vsc.rs", 3), [0, 6, 12, 16, 17, 18]);
    assert!(idx.search("会议记要.pdf").is_empty());
    assert_eq!(
        idx.ranked(&QuickQuery::new("plinht.md"), true, None)[0].1,
        2
    );
}

#[test]
fn path_terms_combine_directories_and_file_names_without_joining_scattered_characters() {
    let mut idx = index(&[
        "归档/会议纪要.md",
        "归档/项目/会议纪要.md",
        "项目/会议纪要.md",
        "归档/会议纪要.txt",
        "周末/报销.md",
    ]);
    for query in [
        "归档 hyjy.md",
        "hyjy 归档",
        "gd hyjy",
        "归档 会议记要.md",
        "归档/hyjy.md",
        "gd\\会议记要.md",
        "归档/项目/hyjy.md",
    ] {
        let hits = idx.search(query);
        assert!(!hits.is_empty(), "{query}");
        assert!(
            hits.iter()
                .all(|&i| i != 2 && (i != 3 || !query.ends_with(".md"))),
            "{query}: {hits:?}"
        );
    }
    assert_eq!(idx.search("归档 hyjy.md"), [0, 1]);
    assert_eq!(idx.search("归档/hyjy.md"), [0]);
    assert_eq!(idx.search("归档/项目/hyjy.md"), [1]);
    assert_eq!(idx.matched("归档 hyjy", 0), [0, 1, 3, 4, 5, 6]);
    assert_eq!(idx.matched("归档/hyjy.md", 0), [0, 1, 3, 4, 5, 6, 7, 8, 9]);
    assert!(
        idx.ranked(&QuickQuery::new("归档 hyjy"), true, None)
            .is_empty()
    );
    assert!(idx.search("周报").is_empty());
    assert!(!idx.search("zb").contains(&4));
}

#[test]
fn character_index_keeps_all_brute_force_matches_including_typos_and_polyphones() {
    let sample = [
        "年度/重庆银行.md",
        "日记/会议纪要.md",
        "Æ/项目计划.md",
        "src/VisualStudioCode.rs",
        "src/Plinth.md",
        "归档/测试.md",
        "xyz/女儿.md",
        "图文/Meeting Notes.md",
        "z/README",
        "归档/ＩＣＯＮ 设计.md",
        "归档/Wi-Fi 设置.md",
        "归档/It’s hard.md",
    ];
    let files: Vec<_> = sample.into_iter().cycle().take(137).collect();
    let mut idx = index(&files);
    for query in [
        "cqyh",
        "zqyh",
        "chongqing",
        "xmjh",
        "hyjy",
        "vsc",
        "plimth",
        "plinht",
        "plinnth",
        "plnth",
        "会议记要",
        "项木计划",
        "归档",
        "nver",
        "md",
        "src",
        "meetingnotes",
        "icon",
        "ＩＣＯ",
        "wifi",
        "it's hard",
        "归档 cs",
        "hyjy.md",
        "plinth.md",
        "nohit",
    ] {
        let mut q = QuickQuery::new(query);
        let slow: Vec<_> = (0..idx.len())
            .filter(|&i| q.score_file(idx.file(i).unwrap(), false).is_some())
            .collect();
        let mut fast = idx.search(query);
        fast.sort_unstable();
        assert_eq!(fast, slow, "{query}");
    }
}

#[test]
fn label_filter_preserves_fuzzy_pinyin_and_typo_matches() {
    for (query, label) in [
        ("tb", "Tahoe 的图标令人难评"),
        ("tubiao", "图标设计"),
        ("Orchrad", "Orchard"),
        ("applex", "apple"),
        ("pgcdsj", "苹果菜单设计"),
        ("Vue.js", "Vue.js"),
        ("菜单 Tahoe", "Tahoe 菜单"),
        ("icon", "界面 ＩＣＯＮ"),
        ("ＩＣＯ", "Application icons"),
        ("It’s", "It's hard"),
        ("wifi", "关于 Wi-Fi 设置"),
    ] {
        let mut q = QuickQuery::new(query);
        assert!(q.score(label).is_some(), "{query}");
        assert!(q.may_match(QuickLetters::new(label)), "{query}");
        let mut other = q.fork();
        assert_eq!(other.score(label), q.score(label));
        assert_eq!(other.positions(), q.positions());
    }
    assert!(!QuickQuery::new("tb").may_match(QuickLetters::new("苹果")));
}

// Keep the library independent of H1, aliases and body ranking.
#[test]
fn quick_search_recovers_names_from_remembered_words() {
    let mut files = index(&[
        "It's hard to justify Tahoe icons.md",
        "Apple Silicon.md",
        "Silicon Valley.md",
        "Lexicon.md",
        "Emoticons.md",
        "Icon notes.md",
        "Application icons.md",
        "Tahoe 的图标令人难评.md",
        "Wi-Fi 设置.md",
        "Vue.js.md",
        "v1.2 记录.md",
        "Orchard.md",
    ]);
    let cases = [
        ("icon", "Tahoe icons", 0, 3),
        ("ico", "Tahoe icons", 0, 3),
        ("ＩＣＯ", "Tahoe icons", 0, 3),
        ("It’s hard", "It's hard", 0, 1),
        ("wifi", "Wi-Fi", 8, 1),
        ("tb", "图标", 7, 1),
        ("tubiao", "图标", 7, 1),
        ("Orchrad", "Orchard", 11, 1),
        ("Tahoe 图标", "图标令人", 7, 1),
        ("Vue.js", "Vue.js", 9, 1),
        ("v1.2", "v1.2 记录", 10, 1),
        ("silicon", "Silicon Valley", 2, 1),
        ("lexic", "Lexicon", 3, 1),
        ("EMOTICONS", "Emoticons", 4, 1),
        ("icon notes", "Icon notes", 5, 1),
        ("icons", "Application icons", 6, 3),
    ];
    let mut failures = Vec::new();
    for (text, control, target, limit) in cases {
        let hits = files.search(control);
        assert_eq!(hits.first(), Some(&target), "control: {control}");
        let hits = files.search(text);
        if !hits.iter().take(limit).any(|&i| i == target) {
            failures.push((text, hits.iter().position(|&i| i == target).map(|i| i + 1)));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn quick_search_prefers_word_starts_without_losing_infix_matches() {
    let mut files = index(&[
        "Lexicon.md",
        "icon.md",
        "Icon notes.md",
        "Lexicon icons.md",
        "icons/very_long-title-icon.md",
        "Apple Silicon.md",
    ]);
    assert_eq!(files.search("icon"), [1, 2, 3, 4, 0, 5]);
    assert_eq!(files.matched("icon", 3), [8, 9, 10, 11]);
    assert_eq!(files.matched("ic", 3), [3, 4]);
    let mut paths: Vec<_> = (0..=MAX_RESULTS)
        .map(|i| format!("Lexicon {i}.md"))
        .collect();
    paths.push("A long title with icons.md".to_owned());
    let mut many = index(&paths.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(many.search("icon")[0], MAX_RESULTS + 1);
}

#[test]
fn quick_search_preserves_original_offsets_and_literal_punctuation() {
    let mut files = index(&[
        "归档/ＩＣＯＮ 笔记.md",
        "归档/It’s hard.md",
        "归档/Wi-Fi 设置.md",
        "WiFi setup.md",
        "C.md",
        "C#.md",
        "C++.md",
        "Vuejs.md",
        "Vue.js.md",
        "v12.md",
        "v1.2.md",
        "archive/Wi-Fiction.md",
        "about Wi--Fi.md",
        "wireless Wi.Fi.md",
    ]);
    assert_eq!(files.search("icon"), [0]);
    assert_eq!(files.matched("icon", 0), [3, 4, 5, 6]);
    assert_eq!(files.matched("it's", 1), [3, 4, 5, 6]);
    assert_eq!(files.search("wifi"), [3, 2]);
    assert_eq!(files.matched("wifi", 2), [3, 4, 6, 7]);
    assert_eq!(files.matched("Wi-Fi", 2), [3, 4, 5, 6, 7]);
    for (text, expected) in [("C#", 5), ("C++", 6), ("Vue.js", 8), ("v1.2", 10)] {
        assert_eq!(files.search(text), [expected], "{text}");
    }
}

#[test]
fn quick_search_garden_holdouts() {
    for (query, names, k) in [
        (
            "port",
            &[
                "A guide to Port forwarding.md",
                "Airport.md",
                "Teleport.md",
                "Report.md",
            ][..],
            1,
        ),
        (
            "ＭＡＣ",
            &["Mac tips.md", "Machine.md", "Macaron.md", "Emacs.md"],
            3,
        ),
        (
            "We’re",
            &["We're writing.md", "Werewolves.md", "Where.md"],
            1,
        ),
        ("email", &["E-mail 写作.md", "mail.md", "emulate.md"], 1),
        (
            "zsk",
            &["知识库.md", "知识.md", "资料库.md", "知识卡片.md"],
            3,
        ),
        (
            "v2.0",
            &["API v2.0.md", "API v20.md", "API v2.md", "API v1.0.md"],
            1,
        ),
    ] {
        let mut files = index(names);
        assert_eq!(
            files.search(names[0].trim_end_matches(".md")).first(),
            Some(&0)
        );
        assert!(
            files.search(query).iter().take(k).any(|&i| i == 0),
            "{query}"
        );
    }
}
