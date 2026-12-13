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
