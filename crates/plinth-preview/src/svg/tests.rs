//! SVG 解析与绘制的测试：属性值、形状、裁剪与蒙版、滤镜、图案、文字排版、资源上限。

use super::*;

/// 按 `w` × `h` 绘制，取坐标 (x, y) 处的像素。
fn pixel(svg: &str, w: u32, h: u32, x: u32, y: u32) -> [u8; 4] {
    let drawing = Drawing::parse(svg, None, Some(Arc::new(BoxGlyphs))).unwrap();
    let pixels = drawing.render(w, h);
    let i = ((y * w + x) * 4) as usize;
    pixels.rgba[i..i + 4].try_into().unwrap()
}

#[test]
fn odd_filter_numbers_do_not_panic_or_hang() {
    let svg = |primitive: &str| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
                <defs><filter id="f">{primitive}</filter></defs>
                <rect width="8" height="8" fill="red" filter="url(#f)"/></svg>"##
        )
    };
    // 偏移极大：`floor() as isize` 再相减会溢出；偏移出画布后什么都不剩。
    assert_eq!(alpha(&svg(r#"<feOffset dx="-1e30"/>"#), 8, 8, 4, 4), 0);
    // `NaN` 不是有效数值，按未写（0）处理。
    assert_eq!(
        pixel(&svg(r#"<feOffset dx="NaN"/>"#), 8, 8, 4, 4),
        [255, 0, 0, 255]
    );
    // 矩阵里的 1e39 在 `f32` 中是无穷大，乘以 0 得 NaN：透明度为 NaN 时按全透明处理。
    let matrix = r#"<feColorMatrix values="1 0 0 0 0  0 1 0 0 0  0 0 1 0 0  0 1e39 0 0 0"/>"#;
    assert_eq!(alpha(&svg(matrix), 8, 8, 4, 4), 0);
    // 半径极大的膨胀：每个像素扫描一遍窗口要执行数十亿次。
    let start = std::time::Instant::now();
    let dilate = r#"<feMorphology operator="dilate" radius="1e9"/>"#;
    assert_eq!(pixel(&svg(dilate), 8, 8, 4, 4), [255, 0, 0, 255]);
    let erode = r#"<feMorphology radius="1e9"/>"#;
    assert_eq!(alpha(&svg(erode), 8, 8, 4, 4), 0);
    assert!(start.elapsed().as_secs() < 5, "腐蚀膨胀画得太慢");
}

#[test]
fn deep_nesting_is_rejected_before_parsing() {
    // 几千层 `<g>` 会让 XML 解析把后台线程（2 MB 栈）的栈用完，整个程序退出。
    let deep = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg">{}{}</svg>"#,
        "<g>".repeat(5000),
        "</g>".repeat(5000)
    );
    let parsed = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || Drawing::parse(&deep, None, None).map(|_| ()))
        .unwrap()
        .join()
        .unwrap();
    assert!(parsed.unwrap_err().contains("嵌套"));

    // 计算嵌套层数时不计入注释、CDATA、DOCTYPE、自闭合标签和属性值中的大于号。
    assert!(!nesting_exceeds(
        r#"<!DOCTYPE svg [<!ENTITY a "<g>">]><svg><!-- <g><g> --><![CDATA[<g>]]><?x <g>?><g a="<>"/><g></g></svg>"#,
        2
    ));
    assert!(nesting_exceeds("<svg><g><g></g></g></svg>", 2));
    assert!(!nesting_exceeds("<svg><g/><g></g><g></g></svg>", 2));
}

#[test]
fn doctype_entities_cannot_nest_deeply_or_blow_up() {
    let parse = |svg: String| {
        std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || Drawing::parse(&svg, None, None).map(|_| ()))
            .unwrap()
            .join()
            .unwrap()
    };
    // 回归：实体中带标签，嵌套层数在展开后相乘，使后台线程栈溢出。
    let mut entities = String::from("<!ENTITY e0 \"\">");
    for i in 1..=8 {
        let g = 1500;
        entities += &format!(
            "<!ENTITY e{i} \"{}&e{};{}\">",
            "<g>".repeat(g),
            i - 1,
            "</g>".repeat(g)
        );
    }
    let svg = |entities: &str, body: &str| {
        format!(
            r#"<!DOCTYPE svg [{entities}]><svg xmlns="http://www.w3.org/2000/svg">{body}</svg>"#
        )
    };
    assert!(parse(svg(&entities, "&e8;")).is_err());
    // 实体引用其他实体：每层放大 100 倍。
    let laughs = format!(
        "<!ENTITY a \"{}\"><!ENTITY b \"{}\"><!ENTITY c \"{}\">",
        "x".repeat(100),
        "&a;".repeat(100),
        "&b;".repeat(100)
    );
    assert!(parse(svg(&laughs, "<text>&c;</text>")).is_err());
    // 纯文本实体被引用多次：展开的总量受上限约束。
    let many = format!("<!ENTITY a \"{}\">", "x".repeat(10_000));
    assert_eq!(
        parse(svg(&many, &format!("<text>{}</text>", "&a;".repeat(1_000)))).unwrap_err(),
        plinth_i18n::t!("preview-svg-entities-too-large")
    );
    assert!(parse(svg(&many, &format!("<text>{}</text>", "&a;".repeat(50)))).is_ok());
}

#[test]
fn use_bombs_and_self_references_stay_bounded() {
    // 每一层引用上一层十次，最内层是空的：展开后有 10 亿个元素，形状数却达不到上限。
    let mut svg = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="red"/><defs><g id="l0"/>"#,
    );
    for i in 1..=9 {
        svg.push_str(&format!(r#"<g id="l{i}">"#));
        for _ in 0..10 {
            svg.push_str(&format!(r##"<use href="#l{}"/>"##, i - 1));
        }
        svg.push_str("</g>");
    }
    svg.push_str(r##"</defs><use href="#l9"/></svg>"##);
    let start = std::time::Instant::now();
    assert_eq!(pixel(&svg, 4, 4, 1, 1), [255, 0, 0, 255]);
    assert!(start.elapsed().as_secs() < 30, "展开得太久");

    // 引用自己所在的组：不绘制，也不会多出一个向右偏移的副本。
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">
            <g id="a"><rect width="2" height="4"/><use href="#a" x="2"/></g></svg>"##;
    assert_eq!((alpha(svg, 4, 4, 1, 1), alpha(svg, 4, 4, 3, 1)), (255, 0));

    // 同一张图被多次引用：只解码一次，各处共用同一份像素。
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><image id="i" width="2" height="2" href="data:image/png;base64,{png}"/><use href="#i" x="2"/></svg>"##
    );
    let drawing = Drawing::parse(&svg, None, None).unwrap();
    let images: Vec<&Arc<Pixels>> = drawing
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Image(image) => Some(&image.pixels),
            _ => None,
        })
        .collect();
    assert_eq!(images.len(), 2);
    assert!(Arc::ptr_eq(images[0], images[1]));
}

#[test]
fn shapes_fill_stroke_and_view_box() {
    // viewBox 缩放：10×10 的坐标画在 20×20 上，红方块占左上角一半。
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <rect width="5" height="5" fill="red"/>
            <circle cx="7.5" cy="7.5" r="2" fill="none" stroke="#00f" stroke-width="1"/>
        </svg>"##;
    let drawing = Drawing::parse(svg, None, None).unwrap();
    assert_eq!((drawing.width, drawing.height), (10.0, 10.0));
    assert!(drawing.missing.is_empty());
    assert_eq!(pixel(svg, 20, 20, 2, 2), [255, 0, 0, 255]);
    assert_eq!(pixel(svg, 20, 20, 12, 2)[3], 0);
    // 圆的描边在半径 2（画布上 4 像素）那一圈，圆心是空的。
    assert_eq!(pixel(svg, 20, 20, 15, 15)[3], 0);
    let ring = pixel(svg, 20, 20, 15, 11);
    assert!(ring[2] > 200 && ring[3] > 200, "{ring:?}");

    // 虚线随 viewBox 一起放大：「1 1」放大十倍后每段 10 像素。
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 1">
            <path d="M0 0.5H10" stroke="black" stroke-dasharray="1 1"/></svg>"#;
    let dashes: Vec<u8> = [5, 15, 25, 35].map(|x| alpha(svg, 100, 10, x, 5)).into();
    assert_eq!(dashes, [255, 0, 255, 0]);

    // 覆盖变换、`<use>` 引用、样式表、继承和 `currentColor`。
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="20" height="20">
            <style>.on { fill: #0f0 } #x { fill: blue }</style>
            <defs><rect id="r" width="4" height="4"/></defs>
            <g fill="red" color="#ff00ff" transform="translate(10 0)">
                <use xlink:href="#r"/>
                <use href="#r" y="10" class="on"/>
                <path d="M0 16h4v4h-4z" fill="currentColor"/>
            </g>
            <rect id="x" class="on" x="0" y="0" width="4" height="4"/>
        </svg>"##;
    assert_eq!(pixel(svg, 20, 20, 11, 1), [255, 0, 0, 255]);
    assert_eq!(pixel(svg, 20, 20, 11, 11), [0, 255, 0, 255]);
    assert_eq!(pixel(svg, 20, 20, 11, 17), [255, 0, 255, 255]);
    // id 选择器优先于类选择器。
    assert_eq!(pixel(svg, 20, 20, 1, 1), [0, 0, 255, 255]);
}

/// 测试用的字形提供者：每个字符是一个宽 0.5 em（粗体 0.6 em）、从基线向上高 0.7 em 的方块。
///
/// 使排版测试不依赖系统字体。
struct BoxGlyphs;

impl Glyphs for BoxGlyphs {
    fn glyph(&self, _: &[String], weight: u16, _: bool, c: char) -> Option<Glyph> {
        let p = |x: f32, y: f32| zeno::Point::new(x, y);
        let w = if weight >= 600 { 0.6 } else { 0.5 };
        let outline = if c == ' ' {
            Vec::new()
        } else {
            vec![
                Command::MoveTo(p(0.0, -0.7)),
                Command::LineTo(p(w, -0.7)),
                Command::LineTo(p(w, 0.0)),
                Command::LineTo(p(0.0, 0.0)),
                Command::Close,
            ]
        };
        Some(Glyph {
            outline: outline.into(),
            advance: w,
        })
    }

    fn metrics(&self, _: &[String], _: u16, _: bool) -> FontMetrics {
        FontMetrics {
            ascent: 0.8,
            descent: 0.2,
            x_height: 0.5,
        }
    }
}

fn alpha(svg: &str, w: u32, h: u32, x: u32, y: u32) -> u8 {
    pixel(svg, w, h, x, y)[3]
}

#[test]
fn svg_image_rejects_file_urls_absolute_paths_and_parent_traversal() {
    let dir = std::env::temp_dir().join(format!("plinth-svg-escape-{}", std::process::id()));
    let inner = dir.join("inner");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&inner).unwrap();

    // 在父目录放一张真实 1x1 PNG；子目录里的 SVG 绝不能通过 ../ 或 file:// 或绝对路径读到它。
    let png = [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8,
        0xcf, 0xc0, 0xf0, 0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let secret = dir.join("secret.png");
    std::fs::write(&secret, png).unwrap();

    let abs = secret.to_string_lossy().replace('\\', "/");
    for href in [
        "../secret.png".to_owned(),
        format!("file://{abs}"),
        format!("file:///{abs}"),
        abs,
        r"\\127.0.0.1\share\secret.png".to_owned(),
    ] {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><image href="{href}" width="10" height="10"/></svg>"#
        );
        let drawing = Drawing::parse(&svg, Some(&inner), None).unwrap();
        assert!(!drawing.missing.is_empty(), "should reject href={href}");
    }

    let _ = std::fs::remove_dir_all(&dir);
}
