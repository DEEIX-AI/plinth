//! 字体加载的测试：字形表的选择、可变字体的命名实例、斜体候选，以及注释的 ASCII 快速路径。

#[cfg(unix)]
use std::path::Path;
use std::sync::Arc;
#[cfg(unix)]
use std::sync::Weak;

use super::*;
#[cfg(not(unix))]
use crate::text::face::FontData;
#[cfg(unix)]
use crate::text::face::{FontData, LOADED, Source, load};
use crate::text::face::{GLYPH_TABLES, select};
#[cfg(target_os = "macos")]
use crate::text::face::{Instance, has_table, instance_postscript, weight_range};

/// 返回只含表目录的字体文件数据：列出 `tags` 中的表，每个表的内容为空。
pub(crate) fn bare_font(tags: &[&[u8; 4]]) -> Vec<u8> {
    let count = tags.len() as u16;
    let mut data = Vec::new();
    data.extend(0x0001_0000u32.to_be_bytes());
    data.extend(count.to_be_bytes());
    data.extend([0; 6]);
    let end = 12 + 16 * u32::from(count);
    for tag in tags {
        data.extend(*tag);
        data.extend(0u32.to_be_bytes());
        data.extend(end.to_be_bytes());
        data.extend(0u32.to_be_bytes());
    }
    data
}

#[test]
fn only_fonts_with_drawable_glyphs_are_selected() {
    // 有任何一种 `skrifa` + `zeno` 能绘制的字形表即可选用；只有 `hvgl` 表时，macOS 上改由系统提供轮廓，
    // 其他平台上不能选用；一种字形表都没有时不能选用。
    let system = |tags: &[&[u8; 4]]| {
        select(&Arc::new(FontData::Owned(bare_font(tags))), None, None).map(|s| s.system)
    };
    for tag in GLYPH_TABLES {
        assert_eq!(system(&[b"cmap", tag]), Some(false), "{tag:?}");
    }
    let hvgl = system(&[b"cmap", b"hmtx", b"hvgl"]);
    assert_eq!(hvgl, cfg!(target_os = "macos").then_some(true));
    assert_eq!(system(&[b"cmap", b"hmtx"]), None);
}

/// 返回已打开字体的 PostScript 名。
#[cfg(target_os = "macos")]
fn postscript(face: &Face) -> String {
    postscript_name(face.font()).expect("系统字体都有 PostScript 名")
}

#[cfg(target_os = "macos")]
#[test]
fn named_instances_of_variable_fonts_are_selected_by_postscript_name() {
    // macOS 15 起的苹方是可变字体：`PingFangSC-Regular` 只是 `PingFangSC-Medium` 字体
    // 中的一个命名实例，按字体自身的名字找不到，要比对命名实例。
    let file = FontSpec::Name("苹方-简".into())
        .resolve()
        .expect("苹方是 macOS 自带字体");
    let face = Face::open(&file).expect("苹方能用");
    let font = face.font();
    if font.named_instances().is_empty() {
        return; // 旧版 macOS 的苹方不是可变字体，每个字重是单独的字体。
    }
    let names: Vec<_> = font
        .named_instances()
        .iter()
        .filter_map(|i| instance_postscript(font, i.index()))
        .collect();
    assert!(
        names.iter().any(|n| n == "PingFangSC-Semibold"),
        "{names:?}"
    );
    let regular = font
        .named_instances()
        .iter()
        .find(|i| instance_postscript(font, i.index()).as_deref() == Some("PingFangSC-Regular"))
        .expect("命名实例中有常规体");
    assert_eq!(
        face.coords,
        Instance::new(font, regular.index()).unwrap().coords
    );
}

#[cfg(target_os = "macos")]
#[test]
fn hvgl_only_fonts_get_outlines_from_the_system() {
    let file = FontSpec::Name("苹方-简".into()).resolve().unwrap();
    let face = Face::open(&file).expect("苹方能用");
    let glyph_c = face.glyph('中');
    if face.system_advance(glyph_c, 1000.0).is_none() {
        // 不只有 `hvgl` 表的苹方由 `skrifa` 读取：旧版 macOS 的有 `glyf` 表，macOS 27 的有 `CFF ` 表。
        let (raw_data, index) = face.raw_data();
        let drawable = GLYPH_TABLES.map(|t| has_table(raw_data, index, t));
        assert!(drawable.contains(&true));
        return;
    }
    // 字宽由 `skrifa` 按命名实例的坐标读取，必须与提供轮廓的 CoreText 字体一致，否则字形与排版
    // 位置对不上。CoreText 的字宽另加了 `trak` 表中按字号给出的字距（每个字形相同），因此比较
    // 两边的差值是否对所有字形都相同：实例不对时拉丁字母的差值与汉字不同。
    let gaps: Vec<f32> = ['中', 'a', '0', '。']
        .into_iter()
        .map(|c| {
            let glyph = face.glyph(c);
            assert_ne!(glyph, 0, "{c}");
            let ours = face.advance(glyph, 1000.0);
            face.system_advance(glyph, 1000.0).unwrap() - ours
        })
        .collect();
    assert!(gaps.iter().all(|g| (g - gaps[0]).abs() < 0.5), "{gaps:?}");
    assert!(gaps[0].abs() < 10.0, "{gaps:?}");
    let path = face.system_outline(glyph_c, 16.0).unwrap();
    assert!(path.verbs.len() > 10, "{path:?}");
    let space = face.system_outline(face.glyph(' '), 16.0).unwrap();
    assert!(space.verbs.is_empty(), "空格没有轮廓");
}

#[test]
#[cfg(target_os = "macos")]
fn italics_are_found_next_to_the_regular_face() {
    // 系统等宽字体：`SFNSMono.ttf` 旁边的 `SFNSMonoItalic.ttf`。
    let sf = FontFile::first("/System/Library/Fonts/SFNSMono.ttf");
    let face = Face::open(&sf).expect("SF Mono 是 macOS 自带字体");
    let found = italic_candidates(&sf, &face);
    assert_eq!(
        found[0].path,
        PathBuf::from("/System/Library/Fonts/SFNSMonoItalic.ttf")
    );

    // 字体集合：同一个文件里的 `Menlo-Italic`。
    let menlo = FontFile::first("/System/Library/Fonts/Menlo.ttc");
    let face = Face::open(&menlo).unwrap();
    let found = italic_candidates(&menlo, &face);
    assert_eq!(found[0].postscript.as_deref(), Some("Menlo-Italic"));
    assert_eq!(postscript(&Face::open(&found[0]).unwrap()), "Menlo-Italic");
}

/// 回归：用户目录里的字体读进内存，使用中被截断时不会让整个程序收到 SIGBUS 退出。
#[cfg(unix)]
#[test]
fn only_files_users_cannot_change_are_mapped() {
    let path = std::env::temp_dir().join(format!("plinth-font-{}.ttf", std::process::id()));
    std::fs::write(&path, b"not really a font").unwrap();
    let data = load(&path).unwrap();
    assert_eq!(&data[..], b"not really a font");
    // 以 root 运行时（例如在容器中运行测试）自己建的文件也属于 root，按系统字体映射，此时
    // 截断会使映射失效，因此不做检查。
    let root = std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(&path).unwrap()) == 0;
    assert_eq!(matches!(*data, FontData::Owned(_)), !root);
    if !root {
        // 截断文件不影响已经读进来的内容。
        std::fs::write(&path, b"").unwrap();
        assert_eq!(&data[..], b"not really a font");
    }
    drop(data);
    std::fs::remove_file(&path).unwrap();
    // 属于 root 的文件仍然映射。
    let system = load(Path::new("/etc/hosts")).unwrap();
    assert!(matches!(*system, FontData::Mapped(_)));
}

/// 同一个文件的内容只保留一份；文件被替换后重新读取，不再使用时释放。
///
/// 只在 Unix 上运行：Windows 上映射中的文件无法改写。
#[cfg(unix)]
#[test]
fn faces_of_one_file_share_its_content() {
    let path = std::env::temp_dir().join(format!("plinth-shared-{}.ttf", std::process::id()));
    std::fs::write(&path, b"first").unwrap();
    let first = load(&path).unwrap();
    assert!(Arc::ptr_eq(&first, &load(&path).unwrap()));
    // 长度不同的新内容：已经载入的那一份不变，新的载入得到新内容。
    std::fs::write(&path, b"second, longer").unwrap();
    let second = load(&path).unwrap();
    assert_eq!(&second[..], b"second, longer");
    assert!(!Arc::ptr_eq(&first, &second));
    let in_use = || {
        let loaded = LOADED.lock().unwrap();
        let live = |(source, data): &(Source, Weak<FontData>)| {
            source.path == path && data.strong_count() > 0
        };
        loaded.iter().filter(|entry| live(entry)).count()
    };
    drop(first);
    assert_eq!(in_use(), 1);
    drop(second);
    assert_eq!(in_use(), 0);
    std::fs::remove_file(&path).unwrap();
}

/// 回归：旧版 OS/2 表（版本 1）没有 x 字高和大写字高，按 0 处理时界面文字的视觉中心算成
/// 基线，整体偏上。
#[test]
fn fonts_without_stated_heights_measure_their_letters() {
    let fonts = Fonts::load(&[], &[], &[], &[], 400).expect("系统中有等宽字体");
    let face = fonts.primary_face(FontKind::Mono).unwrap();
    let font = face.font();
    let stated = crate::text::glyphs::heights(font, 100.0);

    // 同一字体的副本，OS/2 表的版本改为 1，并清空 MVAR 度量变化记录。
    let (raw_data, index) = face.raw_data();
    let mut data = raw_data.to_vec();
    let offset = if data.starts_with(b"ttcf") {
        let pos = 12 + 4 * index as usize;
        u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize
    } else {
        0
    };
    let count = usize::from(u16::from_be_bytes([data[offset + 4], data[offset + 5]]));
    let record = (0..count)
        .map(|i| offset + 12 + 16 * i)
        .find(|&r| &data[r..r + 4] == b"OS/2")
        .expect("字体有 OS/2 表");
    let table = u32::from_be_bytes(data[record + 8..record + 12].try_into().unwrap()) as usize;
    data[table..table + 2].copy_from_slice(&1u16.to_be_bytes());
    if let Some(mvar_record) = (0..count)
        .map(|i| offset + 12 + 16 * i)
        .find(|&r| &data[r..r + 4] == b"MVAR")
    {
        let mvar = u32::from_be_bytes(data[mvar_record + 8..mvar_record + 12].try_into().unwrap())
            as usize;
        data[mvar + 8..mvar + 10].copy_from_slice(&0u16.to_be_bytes());
    }
    let old = crate::text::face::instance(
        &crate::text::face::open_font(&Arc::new(FontData::Owned(data)), index).unwrap(),
        &face.coords,
    );
    assert!(old.metrics().x_height.is_none_or(|h| h.to_f32() == 0.0));
    assert!(old.metrics().cap_height.is_none_or(|h| h.to_f32() == 0.0));

    let measured = crate::text::glyphs::heights(&old, 100.0);
    // 字母的轮廓含过冲，与字体声明的值相差几个百分点。
    assert!(
        (measured.0 - stated.0).abs() < 4.0,
        "{measured:?} {stated:?}"
    );
    assert!(
        (measured.1 - stated.1).abs() < 4.0,
        "{measured:?} {stated:?}"
    );
    assert!(measured.0 > 30.0 && measured.1 > measured.0, "{measured:?}");
}

#[test]
fn non_regular_weight_ranks_behind_regular_within_family() {
    let inter =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/fonts/Inter-Regular.ttf");
    let data = crate::text::face::load(&inter).unwrap();
    let (_, font) = crate::text::face::fonts(&data).next().unwrap();
    let rank = crate::text::font_list::regular_rank(&font);
    assert_eq!(rank, (false, 0, 0));
}

/// 回归：fontconfig 把不含汉字的字体排在最前时，中文后备槽位继续往后找含汉字的字体。
#[cfg(target_os = "linux")]
#[test]
fn the_cjk_slot_skips_fonts_without_chinese() {
    let query = "sans-serif:lang=zh-cn";
    let covers = |file: &FontFile| Face::open(file).is_some_and(|face| face.glyph('中') != 0);
    let sorted = crate::text::fontconfig::sorted(query);
    let Some(chinese) = sorted.iter().find(|file| covers(file)) else {
        return;
    };
    let latin = sorted
        .iter()
        .find(|file| Face::open(file).is_some() && !covers(file));
    let Some(latin) = latin else {
        return;
    };

    // 不含汉字的字体排在前面，也选用后面含汉字的字体。
    let choices = Choices {
        query: None,
        files: vec![latin.clone(), chinese.clone()],
        probe: Some('中'),
    };
    let (face, _) = choices.open(0).unwrap();
    assert_ne!(face.glyph('中'), 0);

    // 查询结果本身也是如此，无论 fontconfig 把什么字体排在第一个。
    let choices = Choices {
        query: Some(query.to_owned()),
        files: Vec::new(),
        probe: Some('中'),
    };
    assert_ne!(choices.open(0).unwrap().0.glyph('中'), 0);

    // 都不含时仍用第一个能打开的字体。
    let choices = Choices {
        query: None,
        files: vec![latin.clone()],
        probe: Some('中'),
    };
    assert!(choices.open(0).is_some());
}

/// 回归：Linux 上默认字体能绘制中文。字体不在常见位置的发行版靠 fontconfig 找到中文字体；系统里
/// 没有中文字体时不检查。
#[cfg(target_os = "linux")]
#[test]
fn chinese_text_finds_a_font_on_linux() {
    let has_chinese = std::process::Command::new("fc-list")
        .arg(":lang=zh")
        .output()
        .is_ok_and(|output| !output.stdout.is_empty());
    if !has_chinese {
        return;
    }
    let mut fonts = Fonts::load(&[], &[], &[], &[], 400).expect("系统里有等宽字体");
    for kind in [FontKind::Ui, FontKind::Mono] {
        let (_, glyph) = fonts.resolve(kind, '中');
        assert_ne!(glyph, 0, "{kind:?}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn weight_follows_the_axis_and_the_rest_is_emboldened() {
    // 有字重轴：只调整坐标，不加宽笔画。
    let sf = FontFile::first("/System/Library/Fonts/SFNSMono.ttf");
    let regular = Face::open(&sf).expect("SF Mono 是 macOS 自带字体");
    let (_, max) = weight_range(regular.font()).expect("SF Mono 有字重轴");
    let bold = Face::open_at(&sf, 300).unwrap();
    assert_ne!(bold.coords, regular.coords);
    assert_eq!((regular.embolden, bold.embolden), (0.0, 0.0));
    assert_eq!(Face::open_at(&sf, 0).unwrap().coords, regular.coords);
    // 超出轴的范围：不足的部分加宽笔画。
    let past = Face::open_at(&sf, (max - REGULAR) as i16 + 150).unwrap();
    assert!((past.embolden - crate::BOLD_RATIO / 2.0).abs() < 1e-6);

    // Menlo 没有字重轴，同一文件中有粗体（700）：加 300 换用粗体；加 200 仍用常规体，加 450
    // 用粗体，差额都加宽笔画。
    let menlo = FontFile::first("/System/Library/Fonts/Menlo.ttc");
    let bold = Face::open_at(&menlo, 300).unwrap();
    assert_eq!(
        (postscript(&bold).as_str(), bold.embolden),
        ("Menlo-Bold", 0.0)
    );
    let medium = Face::open_at(&menlo, 200).unwrap();
    assert_eq!(postscript(&medium), "Menlo-Regular");
    assert!((medium.embolden - crate::BOLD_RATIO * 2.0 / 3.0).abs() < 1e-6);
    let black = Face::open_at(&menlo, 450).unwrap();
    assert_eq!(postscript(&black), "Menlo-Bold");
    assert!((black.embolden - crate::BOLD_RATIO / 2.0).abs() < 1e-6);
    // 斜体只在斜体中找。
    let italic = FontFile {
        postscript: Some("Menlo-Italic".to_owned()),
        ..menlo.clone()
    };
    assert_eq!(
        postscript(&Face::open_at(&italic, 300).unwrap()),
        "Menlo-BoldItalic"
    );
    // 调细时换用同族中更细的字体。
    let heavy = FontFile {
        postscript: Some("Menlo-Bold".to_owned()),
        ..menlo
    };
    assert_eq!(
        postscript(&Face::open_at(&heavy, -300).unwrap()),
        "Menlo-Regular"
    );

    // Monaco 没有同族的其他字体：调粗靠加宽笔画，调细不处理。
    let monaco = FontFile::first("/System/Library/Fonts/Monaco.ttf");
    assert_eq!(
        Face::open_at(&monaco, 300).unwrap().embolden,
        crate::BOLD_RATIO
    );
    assert_eq!(Face::open_at(&monaco, -100).unwrap().embolden, 0.0);
}

/// 字体列表：第一个字体缺的字依次用列表中后面的字体，排在界面字体和平台后备字体之前；打不开的
/// 字体略过。界面字体缺的字同样先用等宽字体的列表。
#[cfg(target_os = "macos")]
#[test]
fn font_lists_fall_back_in_order() {
    let path = |p: &str| FontSpec::Path(p.into());
    let mono = [
        path("/System/Library/Fonts/Monaco.ttf"),
        path("/nonexistent/font.ttf"),
        path("/System/Library/Fonts/Hiragino Sans GB.ttc"),
    ];
    let mut fonts = Fonts::load(&mono, &[], &[], &[], 400).expect("Monaco 是 macOS 自带字体");
    assert_eq!(fonts.resolve(FontKind::Mono, 'a').0, MONO);
    let (slot, glyph) = fonts.resolve(FontKind::Mono, '中');
    assert!(fonts.listed[0].contains(&slot), "{slot} {:?}", fonts.listed);
    assert_ne!(glyph, 0);
    assert!(fonts.listed[0].start >= fonts.fallbacks.end);
    assert_eq!(fonts.resolve(FontKind::MonoItalic, '中').0, slot);
    assert_eq!(fonts.resolve(FontKind::Terminal, '中').0, slot);
    assert_eq!(fonts.resolve(FontKind::Ui, '中').0, slot);

    // 第一个字体打不开时，第一个能打开的字体成为主字体。
    let mut fonts = Fonts::load(&mono[1..], &[], &[], &[], 400).expect("冬青黑体是 macOS 自带字体");
    assert_eq!(fonts.resolve(FontKind::Mono, '中').0, MONO);
}

#[test]
fn emoji_use_the_color_font_before_symbol_fonts() {
    let mut fonts = Fonts::load(&[], &[], &[], &[], 400).expect("系统里有等宽字体");
    let Some(emoji) = fonts.emoji else {
        return;
    };
    assert!(fonts.fallbacks.contains(&emoji));
    fonts.ensure_loaded(emoji);
    // 系统中没有彩色 emoji 字体时不做比较。
    let Some(face) = fonts.face(emoji) else {
        return;
    };
    let covered: Vec<(char, u16)> = ['😀', '⭐', '✅', '❌', '⚡', '☕', '✔', 'a']
        .into_iter()
        .map(|c| (c, face.glyph(c)))
        .filter(|&(_, glyph)| glyph != 0)
        .collect();
    for (c, glyph) in covered {
        for kind in [FontKind::Mono, FontKind::Ui, FontKind::Terminal] {
            let found = fonts.resolve(kind, c);
            if plinth_emoji::presentation(c) {
                // 排在前面的符号字体、中文字体也有该字符时仍然用彩色字体。
                assert_eq!(found, (emoji, glyph), "{c}");
            } else if c == 'a' {
                assert_ne!(found.0, emoji);
            }
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn real_bold_weight_resolves_for_latin_and_cjk_and_falls_back_when_missing() {
    let mut fonts = Fonts::load(&[], &[], &[], &[], 400).expect("系统里有字体");
    // 1. 系统 UI 字体（SFNS.ttf 可变字体）应走真实粗体 `wght` 轴，不启用模拟描边。
    let (reg_slot, _) = fonts.resolve(FontKind::Ui, 'A');
    let (bold_slot, bold_glyph, faux_bold) = fonts.resolve_bold(FontKind::Ui, 'A');
    assert_ne!(bold_glyph, 0);
    assert_ne!(bold_slot, reg_slot, "SFNS 应解析到独立真粗体槽位");
    assert!(!faux_bold, "真粗体不应启用 faux_bold");
    assert_eq!(fonts.face(bold_slot).unwrap().embolden, 0.0);

    // 2. 系统中文后备字体（苹方 PingFangSC-Semibold）应走真实粗体实例，不启用模拟描边。
    let (cjk_reg, _) = fonts.resolve(FontKind::Ui, '中');
    let (cjk_bold, cjk_glyph, cjk_faux) = fonts.resolve_bold(FontKind::Ui, '中');
    assert_ne!(cjk_glyph, 0);
    assert_ne!(cjk_bold, cjk_reg, "苹方应解析到真实粗体槽位");
    assert!(!cjk_faux, "苹方真粗体不应启用 faux_bold");
    assert_eq!(fonts.face(cjk_bold).unwrap().embolden, 0.0);

    // 3. 无粗体变体的静态单文件字体（Monaco.ttf）应优雅回退到模拟加粗。
    let monaco = FontSpec::Path("/System/Library/Fonts/Monaco.ttf".into());
    let mut mono_only =
        Fonts::load(&[monaco], &[], &[], &[], 400).expect("Monaco 是 macOS 自带字体");
    let (m_reg, _) = mono_only.resolve(FontKind::Mono, 'a');
    let (m_bold, m_glyph, m_faux) = mono_only.resolve_bold(FontKind::Mono, 'a');
    assert_ne!(m_glyph, 0);
    assert_eq!(m_bold, m_reg);
    assert!(m_faux, "无真粗体时必须回退到模拟加粗");
}

#[test]
fn theme_font_slots_load_local_files_and_fall_back() {
    let family = "Example emphasis".to_owned();
    let font =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/fonts/Inter-Regular.ttf");
    let theme = plinth_theme::ThemeFonts {
        assets: vec![plinth_theme::FontAsset {
            family: family.clone(),
            path: font,
            weight: 400,
            italic: false,
        }],
        ..plinth_theme::ThemeFonts::default()
    };
    let emphasis = crate::theme_font_specs(&theme, &[family], true);
    let mut fonts = Fonts::load_set(
        crate::FontSet {
            emphasis: &emphasis,
            ..crate::FontSet::default()
        },
        400,
    )
    .unwrap();
    assert!(matches!(fonts.slots[EMPHASIS as usize], Slot::Pending(_)));
    let (slot, glyph) = fonts.resolve(FontKind::BodyEmphasis, 'a');
    assert_eq!(slot, EMPHASIS);
    assert_ne!(glyph, 0);
    assert!(!fonts.needs_oblique(FontKind::BodyEmphasis, slot, false));
    assert_eq!(
        fonts.resolve(FontKind::Heading, 'a'),
        fonts.resolve(FontKind::Body, 'a')
    );
    let (fallback, _) = fonts.resolve(FontKind::BodyEmphasis, '中');
    assert_ne!(fallback, EMPHASIS);
    assert!(fonts.needs_oblique(FontKind::BodyEmphasis, fallback, false));
}

#[test]
fn cjk_script_routing_prefers_cjk_slots_without_displacing_latin() {
    let latin = FontSpec::Name("Helvetica Neue".into());
    let Some(cjk_name) = crate::installed_fonts()
        .iter()
        .find(|f| {
            matches!(
                f.name.as_str(),
                "PingFang SC" | "Songti SC" | "Hiragino Sans GB"
            )
        })
        .map(|f| f.name.clone())
    else {
        return;
    };
    let cjk = FontSpec::Name(cjk_name);
    let mut fonts = Fonts::load_set(
        crate::FontSet {
            body: std::slice::from_ref(&latin),
            body_cjk: std::slice::from_ref(&cjk),
            ..crate::FontSet::default()
        },
        400,
    )
    .unwrap();
    let (latin_slot, _) = fonts.resolve(FontKind::Body, 'A');
    assert_eq!(latin_slot, BODY);
    let (cjk_slot, cjk_glyph) = fonts.resolve(FontKind::Body, '中');
    assert_ne!(cjk_slot, BODY);
    assert!(fonts.cjk_listed[0].contains(&cjk_slot));
    assert_ne!(cjk_glyph, 0);
}

#[test]
fn ui_script_overrides_do_not_change_document_fallbacks() {
    let Some(family) = crate::installed_fonts()
        .iter()
        .find(|f| f.covers('A') && f.covers('中'))
        .map(|f| f.name.clone())
    else {
        return;
    };
    let both = [FontSpec::Name(family)];
    let mut fonts = Fonts::load_set(
        crate::FontSet {
            ui_latin: &both,
            ui_cjk: &both,
            ..Default::default()
        },
        400,
    )
    .unwrap();
    let latin = fonts.ui_latin.unwrap();
    let cjk = fonts.cjk_listed[3].clone();
    assert_eq!(fonts.resolve(FontKind::Ui, 'A').0, latin);
    assert!(cjk.contains(&fonts.resolve(FontKind::Ui, '中').0));
    for kind in [FontKind::Body, FontKind::Heading, FontKind::Mono] {
        for ch in ['A', '中'] {
            let (slot, _) = fonts.resolve(kind, ch);
            assert_ne!(slot, latin);
            assert!(!cjk.contains(&slot));
        }
    }
}

#[test]
fn system_fallback_negative_cache_throttles_misses_and_dedups_files() {
    let mut fonts = Fonts::load(&[], &[], &[], &[], 400).unwrap();
    let missing_a = '\u{E000}';
    let missing_b = '\u{E001}';
    let missing_c = '\u{E002}';
    let missing_d = '\u{E003}';
    let other_block = '\u{E100}';
    let unopenable = FontFile::first("/no/such/plinth-nonexistent-font.ttf");

    let mut queries = 0usize;
    let first = fonts.system_fallback_with(missing_a, |_| {
        queries += 1;
        vec![unopenable.clone()]
    });
    assert!(first.is_none());
    assert_eq!(queries, 1);
    assert!(fonts.fallback_unopenable_files.contains(&unopenable));

    // Repeat query for the exact same missing codepoint hits `fallback_misses`.
    let second = fonts.system_fallback_with(missing_a, |_| {
        queries += 1;
        vec![unopenable.clone()]
    });
    assert!(second.is_none());
    assert_eq!(queries, 1);

    // Next two misses in the same 256-codepoint block run the query, hitting the block limit of 3.
    assert!(
        fonts
            .system_fallback_with(missing_b, |_| {
                queries += 1;
                vec![unopenable.clone()]
            })
            .is_none()
    );
    assert!(
        fonts
            .system_fallback_with(missing_c, |_| {
                queries += 1;
                Vec::new()
            })
            .is_none()
    );
    assert_eq!(queries, 3);

    // Fourth codepoint in the same block is throttled before invoking `query`.
    assert!(
        fonts
            .system_fallback_with(missing_d, |_| {
                queries += 1;
                Vec::new()
            })
            .is_none()
    );
    assert_eq!(queries, 3);

    // Another 256-codepoint block is still allowed to query.
    assert!(
        fonts
            .system_fallback_with(other_block, |_| {
                queries += 1;
                Vec::new()
            })
            .is_none()
    );
    assert_eq!(queries, 4);

    // Cross-FontKind resolution populates the shared negative cache for an unmapped PUA codepoint.
    let pua_probe = '\u{F8FF}';
    fonts.fallback_misses.clear();
    fonts.fallback_miss_blocks.clear();
    let mono_res = fonts.resolve(FontKind::Mono, pua_probe);
    let ui_res = fonts.resolve(FontKind::Ui, pua_probe);
    assert_eq!(mono_res.1 == 0, ui_res.1 == 0);
    if mono_res.1 == 0 {
        assert!(fonts.fallback_misses.contains(&(pua_probe as u32)));
    }

    // Loading a real font via `system_fallback_with` caches both its slot and `FontFile`.
    let mut fresh_fonts = Fonts::load(&[], &[], &[], &[], 400).unwrap();
    let valid_file = FontFile::first(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/fonts/Inter-Regular.ttf"),
    );
    let loaded =
        fresh_fonts.system_fallback_with('A', |_| vec![unopenable.clone(), valid_file.clone()]);
    assert!(loaded.is_some());
    assert_eq!(fresh_fonts.system_fallbacks.len(), 1);
    assert!(fresh_fonts.fallback_loaded_files.contains(&valid_file));
}

#[test]
fn weighted_headings_map_each_character_in_the_selected_face() {
    let heading = [FontSpec::Name("Helvetica Neue".into())];
    let mut fonts = Fonts::load_set(
        crate::FontSet {
            heading: &heading,
            ..crate::FontSet::default()
        },
        400,
    )
    .unwrap();
    for ch in "· Field Notes".chars() {
        let (slot, glyph) = fonts.resolve_weight(FontKind::Heading, ch, 600);
        assert_eq!(fonts.face(slot).unwrap().glyph(ch), glyph, "{ch}");
    }
}

#[test]
fn resolve_styled_uses_true_italic_for_proportional_body_when_available() {
    let candidates = [
        FontSpec::Name("Georgia".into()),
        FontSpec::Name("Times New Roman".into()),
        FontSpec::Name("DejaVu Serif".into()),
    ];
    let Some(family) = candidates.into_iter().find(|s| s.resolve().is_some()) else {
        return;
    };
    let body = [family];
    let mut fonts = Fonts::load_set(
        crate::FontSet {
            body: &body,
            ..crate::FontSet::default()
        },
        400,
    )
    .unwrap();
    let (upright_slot, _) = fonts.resolve(FontKind::Body, 'a');
    let italic = crate::Faux {
        italic: true,
        ..Default::default()
    };
    let (italic_slot, italic_glyph, faux_bold) = fonts.resolve_styled(FontKind::Body, italic, 'a');
    assert_ne!(italic_glyph, 0);
    assert!(!faux_bold);
    assert_ne!(italic_slot, upright_slot);
    assert!(fonts.is_italic_slot(italic_slot));
    assert!(!fonts.needs_oblique(FontKind::Body, italic_slot, true));
}

#[test]
fn resolve_styled_falls_back_to_oblique_for_cjk_without_italic() {
    let mut fonts = Fonts::load(&[], &[], &[], &[], 400).unwrap();
    let italic = crate::Faux {
        italic: true,
        ..Default::default()
    };
    let (slot, glyph, _) = fonts.resolve_styled(FontKind::Body, italic, '中');
    assert_ne!(glyph, 0);
    if !fonts.is_italic_slot(slot) {
        assert!(fonts.needs_oblique(FontKind::Body, slot, true));
    }
}

#[test]
fn resolve_styled_handles_bold_italic() {
    let candidates = [
        FontSpec::Name("Georgia".into()),
        FontSpec::Name("Helvetica Neue".into()),
        FontSpec::Name("DejaVu Sans".into()),
    ];
    let Some(family) = candidates.into_iter().find(|s| s.resolve().is_some()) else {
        return;
    };
    let body = [family];
    let mut fonts = Fonts::load_set(
        crate::FontSet {
            body: &body,
            ..crate::FontSet::default()
        },
        400,
    )
    .unwrap();
    let bold_italic = crate::Faux {
        bold: true,
        italic: true,
        weight: None,
    };
    let (slot, glyph, _) = fonts.resolve_styled(FontKind::Body, bold_italic, 'A');
    assert_ne!(glyph, 0);
    assert!(fonts.is_italic_slot(slot));
    assert!(!fonts.needs_oblique(FontKind::Body, slot, true));
}

#[test]
fn missing_emoji_slot_does_not_overflow_or_collide_with_emphasis() {
    assert_eq!(resolve_emoji_slot(None), None);
    assert_eq!(resolve_emoji_slot(Some(usize::MAX)), None);
    assert_eq!(resolve_emoji_slot(Some(3)), Some(FALLBACK + 3));

    let mut fonts = Fonts::load_set(crate::FontSet::default(), 400).unwrap();
    fonts.emoji = None;
    for slot in 0..FALLBACK {
        assert!(!fonts.is_emoji_slot(slot));
    }
    assert!(fonts.emoji_face().is_none());
    let (slot, glyph) = fonts.resolve(FontKind::Body, '😀');
    assert_eq!(fonts.emoji, None);
    assert!(!fonts.is_emoji_slot(slot));
    let _ = glyph;
}
