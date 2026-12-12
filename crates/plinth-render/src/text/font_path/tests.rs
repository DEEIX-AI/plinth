//! 字体名解析的测试：路径与名字的检查、CoreText 查询，以及系统保留名的处理。

#[cfg(not(target_os = "macos"))]
use super::*;
use crate::text::font_list::{FontError, FontSpec};

#[cfg(not(target_os = "macos"))]
#[test]
fn family_file_names_prefer_regular_to_alphabetically_earlier_weights() {
    let files: Vec<_> = [
        "NotoSans-Black",
        "NotoSans-Bold",
        "NotoSans-Italic",
        "NotoSans-Regular",
    ]
    .map(|name| (normalize(name), PathBuf::from(format!("{name}.ttf"))))
    .into();
    for (name, expected) in [
        ("Noto Sans", "NotoSans-Regular.ttf"),
        ("Noto Sans Regular", "NotoSans-Regular.ttf"),
        ("Noto Sans Bold", "NotoSans-Bold.ttf"),
        ("Noto Sans Italic", "NotoSans-Italic.ttf"),
    ] {
        assert_eq!(
            matching_file_name(name, &files),
            Some(&PathBuf::from(expected))
        );
    }
    assert_eq!(matching_file_name("", &files), None);
    assert_eq!(matching_file_name("unknown", &files), None);

    let files = [
        (normalize("NotoSans-Bold"), PathBuf::from("bold.ttf")),
        (
            normalize("NotoSans[wdth,wght]"),
            PathBuf::from("variable.ttf"),
        ),
    ];
    assert_eq!(
        matching_file_name("Noto Sans", &files),
        Some(&PathBuf::from("variable.ttf"))
    );
}

#[test]
fn check_tells_a_missing_font_from_one_that_cannot_be_drawn() {
    use crate::text::font::tests::bare_font;

    let dir = std::env::temp_dir().join(format!("plinth-font-check-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let hvgl = dir.join("hvgl.ttf");
    std::fs::write(&hvgl, bare_font(&[b"cmap", b"hmtx", b"hvgl"])).unwrap();
    let glyf = dir.join("glyf.ttf");
    std::fs::write(&glyf, bare_font(&[b"cmap", b"glyf"])).unwrap();

    assert_eq!(FontSpec::Path(glyf).check(), Ok(()));
    assert_eq!(FontSpec::Path(hvgl).check(), Err(FontError::Unsupported));
    assert_eq!(
        FontSpec::Path(dir.join("missing.ttf")).check(),
        Err(FontError::NotFound)
    );
    assert_eq!(
        FontSpec::Name("plinth 不存在的字体 42".into()).check(),
        Err(FontError::NotFound)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(target_os = "macos")]
#[test]
fn coretext_finds_the_system_monospace_font() {
    let found = FontSpec::Name("Menlo".into())
        .resolve()
        .expect("Menlo 是 macOS 自带字体");
    assert!(found.path.to_string_lossy().contains("Menlo"));
    // 字族名取常规体；PostScript 名指定的是集合中的哪一个字体。
    assert_eq!(found.postscript.as_deref(), Some("Menlo-Regular"));
    let bold = FontSpec::Name("Menlo-Bold".into()).resolve().unwrap();
    assert_eq!(bold.postscript.as_deref(), Some("Menlo-Bold"));
}

#[cfg(target_os = "macos")]
#[test]
fn coretext_does_not_report_a_substitute_as_a_hit() {
    // 按名字创建字体时，CoreText 对不认识的名字会改用 Helvetica，前缀也会被当成 Helvetica；
    // 这两种结果都不算找到。以 `.` 开头的系统保留名同理。
    for name in ["Plinth 绝不会装的字体", "H", "Helvet", ".SF NS Mono", ""] {
        assert_eq!(FontSpec::Name(name.into()).resolve(), None, "{name:?}");
    }
}

#[cfg(not(target_os = "macos"))]
#[test]
fn linux_and_windows_scan_font_directories() {
    // 只验证调用不会 panic：这两个平台上能否找到字体取决于系统安装了哪些字体。
    let _ = FontSpec::Name("DejaVu Sans Mono".into()).resolve();
}
