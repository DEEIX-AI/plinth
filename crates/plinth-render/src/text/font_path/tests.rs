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

#[test]
fn windows_known_font_aliases_resolve_localized_and_styled_faces() {
    use super::windows_known_font_in;
    let dir = std::env::temp_dir().join(format!("plinth-win-alias-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for file in [
        "msyh.ttc",
        "msyhbd.ttc",
        "simsun.ttc",
        "simhei.ttf",
        "simkai.ttf",
        "simfang.ttf",
        "Deng.ttf",
        "consola.ttf",
        "consolab.ttf",
        "consolai.ttf",
        "times.ttf",
        "timesbi.ttf",
    ] {
        std::fs::write(dir.join(file), b"").unwrap();
    }

    let yahei = windows_known_font_in(&dir, "微软雅黑", false, false).unwrap();
    assert_eq!(yahei.path, dir.join("msyh.ttc"));
    assert_eq!(yahei.index, Some(0));

    let yahei_bold = windows_known_font_in(&dir, "Microsoft YaHei", true, false).unwrap();
    assert_eq!(yahei_bold.path, dir.join("msyhbd.ttc"));

    let simsun = windows_known_font_in(&dir, "宋体", false, false).unwrap();
    assert_eq!(simsun.path, dir.join("simsun.ttc"));
    assert_eq!(simsun.index, Some(0));

    let nsimsun = windows_known_font_in(&dir, "新宋体", false, false).unwrap();
    assert_eq!(nsimsun.path, dir.join("simsun.ttc"));
    assert_eq!(nsimsun.index, Some(1));

    assert_eq!(
        windows_known_font_in(&dir, "黑体", false, false)
            .unwrap()
            .path,
        dir.join("simhei.ttf")
    );
    assert_eq!(
        windows_known_font_in(&dir, "楷体", false, false)
            .unwrap()
            .path,
        dir.join("simkai.ttf")
    );
    assert_eq!(
        windows_known_font_in(&dir, "仿宋", false, false)
            .unwrap()
            .path,
        dir.join("simfang.ttf")
    );
    assert_eq!(
        windows_known_font_in(&dir, "等线", false, false)
            .unwrap()
            .path,
        dir.join("Deng.ttf")
    );

    assert_eq!(
        windows_known_font_in(&dir, "Consolas", true, false)
            .unwrap()
            .path,
        dir.join("consolab.ttf")
    );
    assert_eq!(
        windows_known_font_in(&dir, "Consolas", false, true)
            .unwrap()
            .path,
        dir.join("consolai.ttf")
    );
    assert_eq!(
        windows_known_font_in(&dir, "Times New Roman", true, true)
            .unwrap()
            .path,
        dir.join("timesbi.ttf")
    );
    assert_eq!(
        windows_known_font_in(&dir, "Unknown Font", false, false),
        None
    );

    let _ = std::fs::remove_dir_all(&dir);
}
