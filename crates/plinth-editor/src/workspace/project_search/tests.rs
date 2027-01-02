//! 全局搜索与跨文件替换的测试：忽略规则与 glob、大小写与全词、预览截断、结果上限、按块
//! 读取与大文件、跨行匹配，以及替换后保持编码和换行符。

use std::fs;

use super::*;
use crate::document::encoding::decode;
use crate::looks_binary;
use crate::test_util::scratch;
use plinth_search::for_each_line;

// 仅用于验证编辑器编码往返。产品的磁盘替换需通过应用层写入历史。
fn replace_in_file(
    path: &Path,
    query: &Query,
    replacement: &str,
    matches: &[LineMatch],
) -> Result<usize, String> {
    let mut doc = Document::open(DocumentId(u64::MAX), path.to_path_buf())
        .map_err(|e| Into::<crate::Unsupported>::into(e).to_string())?;
    let count =
        replace_in_document(&mut doc, query, replacement, matches).map_err(str::to_owned)?;

    if count > 0 {
        doc.save().map_err(|e| e.to_string())?;
    }

    Ok(count)
}

fn write(dir: &Path, name: &str, text: &[u8]) {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn query(text: &str) -> Query {
    Query {
        text: text.into(),
        ..Query::default()
    }
}

fn search(dir: &Path, query: &Query) -> ProjectSearch {
    let mut search = ProjectSearch::default();
    search.start(dir, query, Vec::new(), || {});
    search.wait();
    search
}

fn files(search: &ProjectSearch) -> Vec<&str> {
    search.results.iter().map(|f| f.relative.as_str()).collect()
}

#[test]
fn workspace_metadata_stays_out_of_search_refresh_and_cross_file_edits() {
    let root = scratch("metadata");
    for name in [
        ".plinth/config.json",
        "nested/.PLINTH/history/needle.txt",
        ".public/needle.md",
    ] {
        write(&root, name, b"needle");
    }
    let config = root.join(".plinth/config.json");
    let alias = root.join("needle.txt");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&config, &alias).unwrap();
    for include_ignored in [false, true] {
        let mut q = query("needle");
        q.include_ignored = include_ignored;
        let mut hits = search(&root, &q);
        assert_eq!(files(&hits), [".public/needle.md"]);
        let text = Rope::from_str("needle");
        hits.refresh_file(&config, Some(&text));
        hits.refresh_files([(alias.clone(), None), (config.clone(), None)]);
        hits.wait();
        assert_eq!(files(&hits), [".public/needle.md"]);
        q.file_names = true;
        assert_eq!(files(&search(&root, &q)), [".public/needle.md"]);
    }

    let q = query("needle");
    assert!(files(&search(&root.join(".plinth"), &q)).is_empty());
    for path in [
        config,
        root.join("nested/.PLINTH/history/needle.txt"),
        #[cfg(unix)]
        alias,
    ] {
        let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
        let mut tabs = ProjectSearch::default();
        tabs.start_open_documents(
            &q,
            vec![(
                doc.id,
                Some(path),
                "config".into(),
                doc.text().rope().unwrap().clone(),
            )],
            || {},
        );
        tabs.wait();
        assert!(tabs.results.is_empty());
        assert!(replace_in_document(&mut doc, &q, "changed", &[at("needle", 0..6)]).is_err());
        assert_eq!(doc.text().rope().unwrap(), "needle");
        let mut in_file = q.in_file_search("");
        in_file.update(&doc);
        assert_eq!(in_file.matches(), [(0, 6)]);
    }
}

#[test]
fn finds_matches_and_respects_ignore_rules() {
    let dir = scratch("ignore");
    write(&dir, ".gitignore", b"target/\n*.log\n!keep.log\n");
    write(
        &dir,
        "src/main.rs",
        b"fn main() {\n    let needle = 1;\n}\n",
    );
    write(&dir, "src/lib.rs", b"// needle needle\n");
    write(&dir, "src/10.rs", b"needle\n");
    write(&dir, "src/9.rs", b"needle\n");
    write(&dir, "target/out.rs", b"needle\n");
    write(&dir, "debug.log", b"needle\n");
    write(&dir, "keep.log", b"needle\n");
    write(&dir, ".github/ci.yml", b"needle\n");
    write(&dir, ".git/config", b"needle\n");
    write(&dir, "__pycache__/x.py", b"needle\n");
    write(&dir, "data.bin", b"needle\0\0");

    let found = search(&dir, &query("needle"));
    // 隐藏目录会搜索；版本库目录、被忽略的文件和二进制文件不搜；结果按路径自然排序。
    assert_eq!(
        files(&found),
        [
            ".github/ci.yml",
            "keep.log",
            "src/9.rs",
            "src/10.rs",
            "src/lib.rs",
            "src/main.rs"
        ]
    );
    assert_eq!(found.total(), 7);
    assert!(!found.is_running() && !found.is_truncated());

    let main = found
        .results
        .iter()
        .find(|f| f.relative == "src/main.rs")
        .unwrap();
    assert_eq!(main.matches[0].line, 1);
    assert_eq!(main.matches[0].cols, 8..14);
    assert_eq!(main.matches[0].preview, "let needle = 1;");
    assert_eq!(
        &main.matches[0].preview[main.matches[0].highlight.clone()],
        "needle"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unsaved_documents_are_searched_in_memory_and_results_are_capped() {
    let dir = scratch("dirty");
    write(&dir, "a.rs", b"old\n");
    write(&dir, "many.txt", "hit ".repeat(MAX_RESULTS + 50).as_bytes());

    // 有未保存修改的文档按内存中的内容搜索：磁盘上是 `old`，内存中第二行是 `new hit`。
    let mut found = ProjectSearch::default();
    let dirty = vec![(dir.join("a.rs"), Rope::from_str("first\nnew hit\n"))];
    found.start(&dir, &query("new"), dirty, || {});
    found.wait();
    assert_eq!(files(&found), ["a.rs"]);
    assert_eq!(found.results[0].matches[0].line, 1);
    assert!(search(&dir, &query("old")).results.len() == 1);

    // 结果达到上限即停止，并标记结果不全。
    let found = search(&dir, &query("hit"));
    assert_eq!(found.total(), MAX_RESULTS);
    assert!(found.is_truncated());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn replace_in_files_keeps_encoding_and_line_endings() {
    let dir = scratch("replace");
    write(&dir, "a.txt", b"\xEF\xBB\xBFfoo1 foo2\r\nbar foo3\r\n");
    write(&dir, "gbk.txt", b"foo \xC4\xE3\n");

    let q = Query {
        regex: true,
        ..query(r"foo(\d)")
    };
    let a = &search(&dir, &q).results[0];
    assert!(a.path.ends_with("a.txt"));
    assert_eq!(replace_in_file(&a.path, &q, "baz$1", &a.matches), Ok(3));
    assert_eq!(
        fs::read(dir.join("a.txt")).unwrap(),
        b"\xEF\xBB\xBFbaz1 baz2\r\nbar baz3\r\n"
    );

    // 其他编码的文件按原编码写回，未修改的字节保持不变。
    let plain = query("foo");
    let gbk = search(&dir, &plain)
        .results
        .into_iter()
        .find(|file| file.path.ends_with("gbk.txt"))
        .unwrap();
    assert_eq!(replace_in_file(&gbk.path, &plain, "x", &gbk.matches), Ok(1));
    assert_eq!(fs::read(dir.join("gbk.txt")).unwrap(), b"x \xC4\xE3\n");

    // 无法解码的文件（UTF-8 中有非法字节）不修改，保持原样。
    let mut damaged = "中文中文中文中文中文".as_bytes().to_vec();
    damaged.splice(0..0, b"foo ".iter().copied());
    damaged.push(0xFF);
    write(&dir, "bad.txt", &damaged);
    let bad = search(&dir, &plain)
        .results
        .into_iter()
        .find(|file| file.path.ends_with("bad.txt"))
        .unwrap();
    assert!(replace_in_file(&bad.path, &plain, "x", &bad.matches).is_err());
    assert_eq!(fs::read(dir.join("bad.txt")).unwrap(), damaged);

    // 已打开的文档：作为一次可撤销的修改，不写盘。
    let mut doc = Document::from_text(DocumentId(1), "foo foo\n");
    let both = [at("foo foo", 0..3), at("foo foo", 4..7)];
    assert_eq!(replace_in_document(&mut doc, &plain, "x", &both), Ok(2));
    assert_eq!(doc.text().substring(0, doc.text().end_pos()), "x x\n");
    doc.execute(crate::Command::Undo, 10, 4);
    assert_eq!(doc.text().substring(0, doc.text().end_pos()), "foo foo\n");

    let _ = fs::remove_dir_all(&dir);
}

fn at(line: &str, cols: Range<usize>) -> LineMatch {
    LineMatch {
        line: 0,
        highlight: cols.clone(),
        multiline_digest: None,
        cols,
        preview: line.into(),
    }
}

#[test]
fn reads_files_exactly_like_opening_them() {
    // 全局搜索读到的文本（去 BOM、解码、分行）与打开后文档中的相同，被当作二进制而跳过的
    // 文件也相同。
    let dir = scratch("same-as-open");
    let mut near_end = vec![b'a'; 8191];
    near_end.push(0);
    let mut past_end = vec![b'a'; 8192];
    past_end.extend_from_slice(b"\0x\n");
    let samples: [(&str, Vec<u8>); 9] = [
        ("plain", b"one\ntwo\n".to_vec()),
        ("utf16-no-bom", b"o\0n\0e\0\n\0t\0w\0o\0\n\0".to_vec()),
        ("bom-crlf", b"\xEF\xBB\xBFone\r\ntwo\r\n".to_vec()),
        ("lone-cr", b"one\rtwo\rthree".to_vec()),
        ("lossy", b"caf\xE9\nok\n".to_vec()),
        ("lossy-bom", b"\xEF\xBB\xBFcaf\xE9\n".to_vec()),
        ("empty", Vec::new()),
        ("nul-near-end", near_end),
        ("nul-past-sniff", past_end),
    ];

    for (name, bytes) in samples {
        let path = dir.join(name);
        fs::write(&path, &bytes).unwrap();

        let opened = Document::open(DocumentId(1), path.clone());
        assert_eq!(looks_binary(&bytes), opened.is_err(), "{name}");
        let Ok(doc) = opened else {
            continue;
        };

        let decoded = decode(&bytes);
        let mut lines = Vec::new();
        let _ = for_each_line(&decoded.text, 0, true, |_, line| {
            lines.push(line.to_owned());
            ControlFlow::Continue(())
        });
        let text = doc.text();
        let opened: Vec<String> = (0..text.line_count())
            .map(|i| text.line_content(i).slice().to_string())
            .collect();
        assert_eq!(lines, opened, "{name}");
        assert_eq!(decoded.encoding, doc.encoding, "{name}");
        let scanned = plinth_search::text::decode(&bytes);
        assert_eq!(scanned.text, decoded.text, "{name}");
        assert_eq!(scanned.lossy(), decoded.lossy(), "{name}");
    }

    let _ = fs::remove_dir_all(&dir);
}

const CHUNK_PATTERNS: &[&str] = &[
    "z$|中",
    "中.z",
    "^中",
    "^$",
    "中$",
    r"\bb\b",
    "c.d",
    "(?i)D中$",
    r"\A中|x",
    r"(?<=中)b",
    r"(?<!\s)中$",
    r"(中)\1",
    r"\bz(?=中)",
    r"(?i)(?<![a-z])D",
    r"\s*中",
    r"[^a]z",
];

fn assert_chunk_search(dir_name: &str, sample_name: &str, bytes: &[u8], patterns: &[&str]) {
    let dir = scratch(dir_name);
    let options = Options {
        case_sensitive: true,
        whole_word: false,
        regex: true,
    };
    let path = dir.join(sample_name);
    fs::write(&path, bytes).unwrap();
    let doc = Document::open(DocumentId(1), path.clone()).unwrap();
    let text = doc.text();

    for pattern in patterns {
        let matcher = Matcher::new(pattern, options).unwrap();
        let (found, lossy) = search_local_file(
            &matcher,
            &mut Vec::new(),
            &path,
            usize::MAX,
            &AtomicBool::new(false),
        )
        .unwrap();
        let expected = search_lines(&matcher, text, usize::MAX);
        assert_eq!(found, expected, "{sample_name} {pattern}");
        assert_eq!(
            lossy,
            doc.encoding == crate::Encoding::Lossy,
            "{sample_name}"
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reading_in_chunks_finds_what_the_opened_file_shows() {
    // 让 CRLF 和多字节字符分别跨过实际的 256 KiB 读块边界。
    let samples: Vec<(&str, Vec<u8>)> = vec![
        (
            "split-crlf",
            format!("{}\r\n中", "a".repeat((256 << 10) - 1)).into_bytes(),
        ),
        (
            "split-utf8",
            format!("{}中\nz", "a".repeat((256 << 10) - 1)).into_bytes(),
        ),
        ("empty", Vec::new()),
        ("mixed", "中a\nb中\r\n中\rd中\n\n中中中中中中\r".into()),
        ("bom", "\u{feff}中x\r\n\r\n末尾中".into()),
        (
            "gbk-late",
            [&"中文\n".repeat(3000).into_bytes()[..], b"\xD6\xD0\n"].concat(),
        ),
        (
            "utf16",
            [
                &[0xFF, 0xFE][..],
                &"中\n中"
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<u8>>(),
            ]
            .concat(),
        ),
        (
            "long-line",
            format!("{}中\n中", "a".repeat(5000)).into_bytes(),
        ),
        ("crlf-z", "a\r\nz\r\nxz\r\nb\rz\nyz中\r\n\r\nz".into()),
    ];

    for (name, bytes) in samples {
        assert_chunk_search("chunks", name, &bytes, CHUNK_PATTERNS);
    }
}

#[test]
fn legacy_text_after_a_long_ascii_prefix_has_the_same_search_columns_as_opening() {
    let dir = scratch("legacy-prefix");
    let path = dir.join("long.txt");
    // 64 KiB 的样本不能全被行首的 ASCII 占满。表情在 GB18030 中占四字节、在文档中占一列。
    let prefix = format!("{}模型表文件😀中文名称 ", "a".repeat(70_000));
    let text = format!("{prefix}END");
    let (bytes, _, damaged) = encoding_rs::GB18030.encode(&text);
    assert!(!damaged);
    fs::write(&path, bytes).unwrap();
    let doc = Document::open(DocumentId(1), path).unwrap();
    let found = search(&dir, &query("END"));
    assert_eq!(found.total(), 1);
    let hit = &found.results[0].matches[0];
    let start = prefix.chars().count();
    assert_eq!(hit.cols, start..start + 3);
    assert_eq!(doc.encoding, crate::Encoding::Legacy(encoding_rs::GB18030));
    assert_eq!(doc.text().substring(hit.cols.start, hit.cols.end), "END");
}

#[test]
fn anchored_lookaround_finds_interior_lines_on_disk_and_in_memory() {
    let dir = scratch("search-anchors");
    let path = dir.join("record.txt");
    let text = "first\r\n中文\r\nlast";
    write(&dir, "record.txt", text.as_bytes());
    let q = Query {
        regex: true,
        ..query(r"\A(?=中)中文\z")
    };
    for dirty in [vec![], vec![(path, Rope::from_str(text))]] {
        let mut found = ProjectSearch::default();
        found.start(&dir, &q, dirty, || {});
        found.wait();
        assert_eq!(found.error(), None);
        assert_eq!(found.total(), 1);
        let hit = &found.results[0].matches[0];
        assert_eq!((hit.line, hit.cols.clone()), (1, 0..2));
        assert_eq!(&hit.preview[hit.highlight.clone()], "中文");
    }
}

#[test]
fn mixed_script_word_search_agrees_in_document_and_workspace() {
    let dir = scratch("mixed-script-word");
    let path = dir.join("note.md");
    let text = "我在用Plinth写作，也用Plinth阅读。Plinth2 _Plinth Plinth_var";
    write(&dir, "note.md", text.as_bytes());
    let q = Query {
        whole_word: true,
        ..query("Plinth")
    };
    let doc = Document::open(DocumentId(1), path.clone()).unwrap();
    let mut in_file = q.in_file_search("");
    in_file.update(&doc);
    assert_eq!(in_file.matches(), [(3, 9), (14, 20)]);
    for dirty in [vec![], vec![(path, Rope::from_str(text))]] {
        let mut found = ProjectSearch::default();
        found.start(&dir, &q, dirty, || {});
        found.wait();
        assert_eq!(found.error(), None);
        assert_eq!(found.total(), 2);
        let hits = &found.results[0].matches;
        for (hit, expected) in hits.iter().zip([3..9, 14..20]) {
            assert_eq!(hit.cols, expected);
            assert_eq!(&hit.preview[hit.highlight.clone()], "Plinth");
        }
    }
}

#[test]
fn empty_regex_hits_are_only_in_the_document_without_whole_word() {
    let dir = scratch("search-empty");
    write(&dir, "a.txt", b"abc");
    let doc = Document::open(DocumentId(1), dir.join("a.txt")).unwrap();
    let q = Query {
        regex: true,
        ..query("^")
    };
    let mut in_file = q.in_file_search("");
    in_file.update(&doc);
    assert_eq!(in_file.matches(), [(0, 0)]);
    in_file.toggle_whole_word();
    in_file.update(&doc);
    assert!(in_file.matches().is_empty());
    assert_eq!(search(&dir, &q).total(), 0);
}

#[test]
fn replace_preview_and_document_agree_on_literal_backslashes_and_groups() {
    for pattern in [r"(foo)", r"(?=foo)(foo)"] {
        let q = Query {
            regex: true,
            ..query(pattern)
        };
        let template = r"\1-$1-\t";
        let expected = "\\1-foo-\t";
        let preview = ReplacePreview::new(&q, template);
        assert_eq!(preview.apply("foo", 0..3), expected);
        let mut doc = Document::from_text(DocumentId(1), "foo");
        assert_eq!(
            replace_in_document(&mut doc, &q, template, &[at("foo", 0..3)]),
            Ok(1)
        );
        assert_eq!(doc.text().rope().unwrap().to_string(), expected);
    }
}

#[test]
fn regexes_with_newlines_match_across_lines_in_every_file() {
    let dir = scratch("multiline");
    write(&dir, "crlf.txt", b"x\r\nfn a()\r\n{\r\n}");
    write(&dir, "cr.txt", "中fn b()\r{".as_bytes());
    write(&dir, "gbk.txt", b"\xD6\xD0fn c()\n{");
    write(&dir, "open.txt", b"fn d()\n{");
    let mut query = query("fn \\w+\\(\\)\\n\\{");
    query.regex = true;

    // 有未保存修改的文档按内存中的内容搜索。
    let dirty = vec![(dir.join("open.txt"), Rope::from_str("// 改过\nfn e()\r\n{"))];
    let mut found = ProjectSearch::default();
    found.start(&dir, &query, dirty, || {});
    found.wait();
    let got: Vec<(&str, usize, Range<usize>, &str)> = found
        .results
        .iter()
        .flat_map(|f| {
            f.matches.iter().map(|m| {
                let text = &m.preview[m.highlight.clone()];
                (f.relative.as_str(), m.line, m.cols.clone(), text)
            })
        })
        .collect();
    // 列的结尾按文件中的位置计算：`\r\n` 是两个字符。预览取起始行。
    assert_eq!(
        got,
        [
            ("cr.txt", 0, 1..9, "fn b()"),
            ("crlf.txt", 1, 0..9, "fn a()"),
            ("gbk.txt", 0, 1..9, "fn c()"),
            ("open.txt", 1, 0..9, "fn e()"),
        ]
    );

    // 替换：只替换找到的匹配，换行符保持文件原有的写法。
    let file = &found.results[1];
    let count = replace_in_file(&file.path, &query, "fn z() {", &file.matches).unwrap();
    assert_eq!(count, 1);
    assert_eq!(fs::read(&file.path).unwrap(), b"x\r\nfn z() {\r\n}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn multiline_replace_rejects_same_length_changes_after_the_first_line() {
    let dir = scratch("multiline-stale-preview");
    let q = Query {
        regex: true,
        ..query(r"标题\n编号：([0-9]+)")
    };
    let path = dir.join("note.md");
    let old = "标题\r\n编号：123\r\n标题\r\n编号：789\r\n";
    let changed = old.replace("123", "456");
    fs::write(&path, old).unwrap();
    let result = search(&dir, &q);
    let matches = &result.results[0].matches;
    assert_eq!(matches.len(), 2);
    fs::write(&path, &changed).unwrap();
    assert_eq!(replace_in_file(&path, &q, "ID=$1", matches), Ok(0));
    assert_eq!(fs::read_to_string(&path).unwrap(), changed);
    fs::write(&path, old).unwrap();
    assert_eq!(replace_in_file(&path, &q, "ID=$1", matches), Ok(2));
    assert_eq!(fs::read_to_string(&path).unwrap(), "ID=123\r\nID=789\r\n");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn remote_multiline_matches_guard_open_documents_and_preserve_single_line_hits() {
    use plinth_search::host::{Record, read_record, write_record};

    let q = Query {
        regex: true,
        ..query(r"foo\n([0-9]+)|bar")
    };
    let matcher = Matcher::new(&q.text, q.options()).unwrap();
    for newline in ["\n", "\r", "\r\n"] {
        let old = format!("foo{newline}123{newline}bar");
        let matches = search_lines(&matcher, &Rope::from_str(&old), 10);
        assert_eq!(matches.len(), 2);
        assert!(matches[0].multiline_digest.is_some());
        assert!(matches[1].multiline_digest.is_none());
        let record = Record::File {
            path: b"file.md".to_vec(),
            matches,
            lossy: false,
        };
        let mut stream = Vec::new();
        write_record(&mut stream, &record).unwrap();
        let decoded = read_record(&mut stream.as_slice()).unwrap().unwrap();
        assert_eq!(record, decoded);
        let Record::File { mut matches, .. } = decoded else {
            unreachable!()
        };
        let changed = old.replace("123", "456");
        let mut doc = Document::from_text(DocumentId(1), &changed);
        assert_eq!(replace_in_document(&mut doc, &q, "x", &matches), Ok(0));
        assert_eq!(doc.text().rope().unwrap().to_string(), changed);

        let mut doc = Document::from_text(DocumentId(2), &old);
        assert_eq!(replace_in_document(&mut doc, &q, "x", &matches), Ok(2));
        assert_eq!(
            doc.text().rope().unwrap().to_string(),
            format!("x{newline}x")
        );

        // 旧版远端没有跨行摘要，仍能显示和替换独立的单行匹配。
        matches[0].multiline_digest = None;
        let mut doc = Document::from_text(DocumentId(3), &old);
        assert_eq!(replace_in_document(&mut doc, &q, "x", &matches), Ok(0));
        assert_eq!(replace_in_document(&mut doc, &q, "x", &matches[1..]), Ok(1));
    }
}

#[cfg(unix)]
#[test]
fn searches_links_to_files_but_does_not_enter_links_to_directories() {
    use std::os::unix::fs::symlink;

    let dir = scratch("links");
    write(&dir, "lib/a.rs", b"needle\n");
    symlink(dir.join("lib/a.rs"), dir.join("link.rs")).unwrap();
    symlink(dir.join("lib"), dir.join("lib-link")).unwrap();
    symlink(dir.join("missing.rs"), dir.join("broken.rs")).unwrap();

    let found = search(&dir, &query("needle"));
    assert_eq!(files(&found), ["lib/a.rs", "link.rs"]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn replace_preview_revalidates_regex_groups_before_writing() {
    let dir = scratch("changed-preview");
    let q = Query {
        regex: true,
        ..query("foo([0-9])")
    };
    write(&dir, "a.txt", b"foo1\nfoo2\n");
    let file = &search(&dir, &q).results[0];
    write(&dir, "a.txt", b"foo3\nfoo2\n");
    assert_eq!(
        replace_in_file(&file.path, &q, "bar$1", &file.matches),
        Ok(0)
    );
    assert_eq!(fs::read(&file.path).unwrap(), b"foo3\nfoo2\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn incomplete_search_distinguishes_binary_files_and_missing_roots() {
    let dir = scratch("partial-search");
    write(&dir, "binary", b"\x00\x01\x02\x03\x00\x04\x05\x00");
    write(&dir, "found.md", b"abc");
    let mut engine = search(&dir, &query("abc"));
    assert!(!engine.incomplete());
    engine.refresh_file(&dir.join("deleted.md"), None);
    engine.refresh_file(&dir, None);
    engine.refresh_file(&dir.join("binary"), None);
    assert!(!engine.incomplete());
    assert_eq!(engine.total(), 1);
    engine.set_extra_folders(vec![dir.join("missing")]);
    engine.start(&dir, &query("abc"), Vec::new(), || {});
    engine.wait();
    assert!(engine.incomplete());
    assert_eq!(engine.total(), 1);
    engine.set_extra_folders(Vec::new());
    engine.start(&dir, &query("abc"), Vec::new(), || {});
    engine.wait();
    assert!(!engine.incomplete());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn search_limit_counts_overflow_across_full_and_incremental_scans() {
    let dir = scratch("exact-limit");
    write(&dir, "a.txt", "hit ".repeat(MAX_RESULTS).as_bytes());
    let mut engine = search(&dir, &query("hit"));
    assert_eq!(engine.total(), MAX_RESULTS);
    assert!(!engine.is_truncated());
    write(&dir, "b.txt", b"hit");
    engine.refresh_file(&dir.join("b.txt"), None);
    assert_eq!(engine.total(), MAX_RESULTS);
    assert!(engine.is_truncated());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn search_limit_on_open_tabs_requires_an_actual_extra_match() {
    let mut engine = ProjectSearch::default();
    for count in [MAX_RESULTS, MAX_RESULTS + 1] {
        let body = Rope::from_str(&"hit ".repeat(count));
        engine.start_open_documents(
            &query("hit"),
            vec![(DocumentId(1), None, "draft".into(), body)],
            || {},
        );
        engine.wait();
        assert_eq!(engine.total(), MAX_RESULTS);
        assert_eq!(engine.is_truncated(), count > MAX_RESULTS);
    }
}
