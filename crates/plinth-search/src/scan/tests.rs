//! 按块读文件的测试：每块只有 [`CHUNK`]（7）字节，`\r\n`、多字节字符、BOM 和超长行都落在块的
//! 边界上，搜出的与整个文件一次解码、逐行匹配的结果相同。

use std::sync::atomic::AtomicBool;

use super::*;
use crate::matcher::Options;

#[test]
fn mixed_script_word_across_read_boundaries() {
    let path = std::env::temp_dir().join(format!("plinth-words-{}.md", std::process::id()));
    let text = format!(
        "{}\r\n用Plinth写作，也用Plinth2",
        "a".repeat(BINARY_SNIFF - 2)
    );
    std::fs::write(&path, text).unwrap();
    let matcher = Matcher::new(
        "Plinth",
        Options {
            whole_word: true,
            ..Options::default()
        },
    )
    .unwrap();
    let (hits, _) = search_file(
        &matcher,
        &mut Vec::new(),
        &path,
        10,
        &AtomicBool::new(false),
    )
    .unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].cols, 1..7);
    assert_eq!(&hits[0].preview[hits[0].highlight.clone()], "Plinth");
}

#[test]
fn properties_hits_keep_literal_escapes_across_read_boundaries() {
    let path =
        std::env::temp_dir().join(format!("plinth-search-{}.properties", std::process::id()));
    // 第一块在 CR 和 LF 之间结束，后续两个 7 字节块分别切开转义和多字节字符。
    let line = r"key=\u4E2Dxx文 END";
    let text = format!("{}\r\n{line}", "a".repeat(BINARY_SNIFF - 1));
    std::fs::write(&path, text).unwrap();
    let matcher = Matcher::new("END", Options::default()).unwrap();
    let (hits, lossy) =
        search_file(&matcher, &mut Vec::new(), &path, 1, &AtomicBool::new(false)).unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!lossy);
    assert_eq!(hits.len(), 1);
    let hit = &hits[0];
    assert_eq!((hit.line, hit.cols.clone()), (1, 14..17));
    assert_eq!(hit.preview, line);
    assert_eq!(&hit.preview[hit.highlight.clone()], "END");
}

#[test]
fn large_legacy_match_limit_cannot_hide_a_damaged_tail() {
    let path =
        std::env::temp_dir().join(format!("plinth-search-bad-tail-{}.txt", std::process::id()));
    let mut bytes = encoding_rs::GB18030
        .encode("模型表文件😀中文名称\nEND\n")
        .0
        .into_owned();
    bytes.resize(LARGE_FILE as usize, b' ');
    // 到达命中上限后才有非法字节。打开时整份文件会回退到有损 UTF-8。
    bytes.push(0xff);
    std::fs::write(&path, bytes).unwrap();
    let matcher = Matcher::new(
        "中文名称|END",
        Options {
            regex: true,
            ..Options::default()
        },
    )
    .unwrap();
    for search in [search_local_file, search_file] {
        let (hits, lossy) =
            search(&matcher, &mut Vec::new(), &path, 1, &AtomicBool::new(false)).unwrap();
        assert!(lossy);
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].line, hits[0].cols.clone()), (1, 0..3));
        assert_eq!(hits[0].preview, "END");
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn large_gb18030_search_uses_decoded_columns_after_an_ascii_header() {
    let path =
        std::env::temp_dir().join(format!("plinth-search-gb18030-{}.tab", std::process::id()));
    // ASCII 行长于识别样本，编码线索都在其后。匹配前的 emoji 在原文件中占四字节。
    let mut bytes = vec![b'a'; 128 << 10];
    bytes.push(b'\n');
    let text = "模型表文件😀中文名称\r\n";
    let (encoded, _, _) = encoding_rs::GB18030.encode(text);
    bytes.extend_from_slice(&encoded);
    bytes.extend_from_slice(b"END\n");
    bytes.resize(LARGE_FILE as usize + 1, b' ');
    std::fs::write(&path, bytes).unwrap();
    let matcher = Matcher::new(
        "中文名称|END",
        Options {
            case_sensitive: true,
            whole_word: false,
            regex: true,
        },
    )
    .unwrap();
    let (matches, lossy) =
        search_file(&matcher, &mut Vec::new(), &path, 1, &AtomicBool::new(false)).unwrap();
    assert!(!lossy);
    assert_eq!(matches.len(), 1);
    assert_eq!((matches[0].line, matches[0].cols.clone()), (1, 6..10));
    std::fs::remove_file(path).unwrap();
}
