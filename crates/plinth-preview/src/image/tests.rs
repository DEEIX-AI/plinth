//! 图片预览的解码与缩放测试：各格式的解码结果、逐行缩小与整张缩小的等价性，以及异常文件
//! 头不会 panic。

use std::fs;

use super::*;

/// 把 `bytes` 写入临时目录并用 [`load`] 读取，读取后删除临时文件。
fn decoded(name: &str, bytes: &[u8]) -> Result<Picture, String> {
    let dir = std::env::temp_dir().join(format!(
        "plinth-preview-image-{}-{name}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    let result = load(&path);
    let _ = fs::remove_dir_all(&dir);
    result
}

fn png(width: u32, height: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
    out
}

fn raster(picture: &Picture) -> &[u8] {
    match &picture.source {
        Source::Raster(p) => &p.rgba,
        Source::Vector(_) => panic!("不是像素"),
    }
}

#[test]
fn png_jpeg_gif_and_odd_names_decode_to_rgba() {
    // 2×1 的 RGB PNG：没有透明。
    let picture = decoded(
        "a.png",
        &png(2, 1, png::ColorType::Rgb, &[255, 0, 0, 0, 0, 255]),
    )
    .unwrap();
    assert_eq!(
        (picture.width, picture.height, picture.format),
        (2, 1, "PNG")
    );
    assert_eq!(raster(&picture), [255, 0, 0, 255, 0, 0, 255, 255]);
    assert!(!picture.transparent);

    // 灰度加透明。
    let picture = decoded(
        "b.png",
        &png(1, 1, png::ColorType::GrayscaleAlpha, &[100, 50]),
    )
    .unwrap();
    assert_eq!(raster(&picture), [100, 100, 100, 50]);
    assert!(picture.transparent);

    // 扩展名是 `.jpg` 而内容是 PNG：以内容识别的格式为准。
    let picture = decoded("c.jpg", &png(1, 1, png::ColorType::Rgb, &[1, 2, 3])).unwrap();
    assert_eq!(picture.format, "PNG");

    // GIF：第一帧比画布小，画在帧自己的位置上。
    let mut gif = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut gif, 3, 2, &[0, 0, 0, 255, 255, 255]).unwrap();
        let mut frame = gif::Frame::default();
        (frame.left, frame.top, frame.width, frame.height) = (1, 1, 2, 1);
        frame.buffer = std::borrow::Cow::Owned(vec![1, 1]);
        encoder.write_frame(&frame).unwrap();
    }
    let picture = decoded("d.gif", &gif).unwrap();
    assert_eq!((picture.width, picture.height), (3, 2));
    assert_eq!(&raster(&picture)[16..20], [255, 255, 255, 255]);

    // JPEG：8×8 的红色图（由 macOS 的 ImageIO 写出；有损压缩，颜色与纯红略有偏差）。
    let jpeg = include_bytes!("../../testdata/red-8x8.jpg");
    let picture = decoded("f.jpg", jpeg).unwrap();
    assert_eq!(
        (picture.width, picture.height, picture.format),
        (8, 8, "JPEG")
    );
    let [r, g, b, a] = raster(&picture)[..4] else {
        unreachable!()
    };
    assert!(r > 180 && g < 70 && b < 70 && a == 255, "{r} {g} {b} {a}");

    // 损坏的文件：返回错误原因。
    let broken = decoded("e.png", b"\x89PNG\r\n\x1a\nbroken").unwrap_err();
    assert!(broken.contains("无法解码"));
    assert!(!is_image(Path::new("x.svg")) && is_image(Path::new("X.JPEG")));
    assert!(is_svg(Path::new("a/X.SVG")));
}

/// 构造最小的 BMP：文件头、40 字节的信息头、调色板和像素。
fn bmp(width: i32, height: i32, bits: u16, palette: &[[u8; 4]], pixels: &[u8]) -> Vec<u8> {
    let offset = 14 + 40 + palette.len() * 4;
    let mut out = b"BM".to_vec();
    out.extend_from_slice(&((offset + pixels.len()) as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(offset as u32).to_le_bytes());
    out.extend_from_slice(&dib_header(width, height, bits, palette.len()));
    for c in palette {
        out.extend_from_slice(c);
    }
    out.extend_from_slice(pixels);
    out
}

fn dib_header(width: i32, height: i32, bits: u16, colors: usize) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    // 压缩方式、图像大小、横竖分辨率。
    out.extend_from_slice(&[0; 16]);
    out.extend_from_slice(&(colors as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out
}

#[test]
fn malformed_headers_do_not_panic() {
    // GIF 的第一帧整个在画布右侧之外：什么都不画，且不能越界切片。
    let mut gif = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut gif, 3, 2, &[0, 0, 0, 255, 255, 255]).unwrap();
        let mut frame = gif::Frame::default();
        (frame.left, frame.top, frame.width, frame.height) = (10, 0, 2, 1);
        frame.buffer = std::borrow::Cow::Owned(vec![1, 1]);
        encoder.write_frame(&frame).unwrap();
    }
    let picture = decoded("a.gif", &gif).unwrap();
    assert!(raster(&picture).iter().all(|&b| b == 0));

    // 文件头声明 10000×10000 的画布，只有一个像素的帧：
    // 按缩小后的大小生成，不先分配整张画布（约 400 MB）。
    let mut gif = Vec::new();
    {
        let palette = [0, 0, 0, 255, 255, 255];
        let mut encoder = gif::Encoder::new(&mut gif, 10_000, 10_000, &palette).unwrap();
        let mut frame = gif::Frame::default();
        (frame.left, frame.top, frame.width, frame.height) = (0, 0, 1, 1);
        frame.buffer = std::borrow::Cow::Owned(vec![1]);
        encoder.write_frame(&frame).unwrap();
    }
    assert!(gif.len() < 64);
    let picture = decoded("huge.gif", &gif).unwrap();
    assert_eq!((picture.width, picture.height), (10_000, 10_000));
    assert_eq!(raster(&picture).len(), 2560 * 2560 * 4);

    // 32 位、按掩码取色，掩码宽达 32 位：换算时不能溢出。
    let mut bmp = bmp(1, 1, 32, &[], &[0xFF; 4]);
    bmp[14 + 16..14 + 20].copy_from_slice(&3u32.to_le_bytes());
    let masks: Vec<u8> = [u32::MAX, 0, 0]
        .iter()
        .flat_map(|m| m.to_le_bytes())
        .collect();
    bmp.splice(14 + 40..14 + 40, masks);
    bmp[10..14].copy_from_slice(&(14u32 + 40 + 12).to_le_bytes());
    let picture = decoded("c.bmp", &bmp).unwrap();
    assert_eq!(raster(&picture), [255, 255, 255, 255]);

    // 32 位图标的第四个字节全为 0：未使用透明度，改用后面的遮罩（位为 1 表示透明）。
    let icon = {
        let mut d = dib_header(1, 2, 32, 0);
        d.extend_from_slice(&[10, 20, 30, 0]);
        d.extend_from_slice(&[0x80, 0, 0, 0]);
        d
    };
    let mut ico = vec![0, 0, 1, 0, 1, 0, 1, 1, 0, 0, 1, 0, 32, 0];
    ico.extend_from_slice(&(icon.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(&icon);
    let picture = decoded("c.ico", &ico).unwrap();
    assert_eq!(raster(&picture), [30, 20, 10, 0]);
}

#[test]
fn big_pngs_shrink_row_by_row_like_the_whole_picture() {
    // 长边超过 `KEEP_MAX` 且宽高都不能整除：逐行缩小的结果必须与整张解码后再缩小的结果相同。
    let (width, height) = (KEEP_MAX * 2 + 7, 13);
    let mut seed = 1u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 16) as u8
    };
    let rgba: Vec<u8> = (0..width * height * 4).map(|_| next()).collect();
    let whole = Pixels {
        width,
        height,
        rgba: rgba.clone(),
    };
    let gray: Vec<u8> = rgba.iter().step_by(4).copied().collect();
    let gray_whole = Pixels {
        width,
        height,
        rgba: gray.iter().flat_map(|&g| [g, g, g, 255]).collect(),
    };
    for (color, data, expected) in [
        (png::ColorType::Rgba, &rgba, &whole),
        (png::ColorType::Grayscale, &gray, &gray_whole),
    ] {
        let (pixels, size) = decode_png(&png(width, height, color, data), KEEP_MAX).unwrap();
        assert_eq!(size, (width, height));
        assert_eq!((pixels.width, pixels.height), (KEEP_MAX, 6));
        assert!(pixels == shrink(expected.clone(), KEEP_MAX), "{color:?}");
    }

    // 高图同样如此；数据不足时返回错误，不 panic。
    let tall = Pixels {
        width: 3,
        height: KEEP_MAX + 1,
        rgba: (0..3 * (KEEP_MAX + 1) * 4).map(|_| next()).collect(),
    };
    let bytes = png(tall.width, tall.height, png::ColorType::Rgba, &tall.rgba);
    let (pixels, _) = decode_png(&bytes, KEEP_MAX).unwrap();
    assert!(pixels == shrink(tall, KEEP_MAX));
    assert!(decode_png(&bytes[..bytes.len() / 2], KEEP_MAX).is_err());
}

#[test]
fn tall_png_regions_match_the_original_at_every_zoom() {
    let (width, height) = (17, KEEP_MAX * 3 + 13);
    let rgba: Vec<_> = (0..width * height * 4)
        .map(|n| (n * 71 + n / 13) as u8)
        .collect();
    let bytes = png(width, height, png::ColorType::Rgba, &rgba);
    let pic = load_bytes(&bytes).unwrap();
    // 高频变色的长图不保留色段，仍要能按需逐行读取。
    assert!(matches!(pic.original, Some(Original::Embedded(_))));
    let original = Pixels {
        width,
        height,
        rgba,
    };
    assert!(!pic.needs_detail((5, KEEP_MAX)));
    for size in [(11, 4099), (width, height), (31, 14017)] {
        assert!(pic.needs_detail(size));
        let all = resize(&original, size.0, size.1);
        for y in [0, 117, size.1 - 91] {
            let part = pic.render_region(size, [2, y, 7, 91]);
            let expected: Vec<_> = all
                .rgba
                .chunks_exact(size.0 as usize * 4)
                .skip(y as usize)
                .take(91)
                .flat_map(|r| &r[8..36])
                .copied()
                .collect();
            assert_eq!((part.width, part.height), (7, 91));
            assert_eq!(part.rgba, expected);
        }
    }
}

#[test]
fn missing_original_preserves_the_cached_preview_and_viewport_size() {
    let rgba = [10, 20, 30, 255].repeat(3 * 4000);
    let picture = decoded(
        "missing-source.png",
        &png(4000, 3, png::ColorType::Rgba, &rgba),
    )
    .unwrap();
    assert!(matches!(picture.original, Some(Original::File(..))));
    let tile = picture.render_region((8000, 6), [7700, 1, 200, 4]);
    assert_eq!((tile.width, tile.height), (200, 4));
    assert_eq!(tile.rgba, [10, 20, 30, 255].repeat(4 * 200));
}

#[test]
fn indexed_screenshot_rows_match_streaming_even_at_the_bottom() {
    let (w, h) = (73, KEEP_MAX * 2 + 5);
    let data: Vec<_> = (0..w * h)
        .flat_map(|i| {
            [
                (i % w / 13) as u8,
                (i / w) as u8,
                93,
                if i % w < 10 { 57 } else { 255 },
            ]
        })
        .collect();
    let bytes = png(w, h, png::ColorType::Rgba, &data);
    let pic = load_bytes(&bytes).unwrap();
    assert!(matches!(pic.original, Some(Original::Rows(_))));
    for size in [(49, 3400), (w, h), (159, 10245)] {
        for y in [0, 135, size.1 - 73] {
            let region = [5, y, 39, 73];
            let expected = crate::raster::decode_region("PNG", &bytes, size, region).unwrap();
            assert!(pic.render_region(size, region) == expected);
        }
    }
}

#[test]
fn fractional_screenshot_strokes() {
    let samples: Vec<u8> = (0..80 * 16)
        .map(|i| if i % 5 == 2 { 0 } else { 255 })
        .collect();
    let picture = decoded(
        "lines.png",
        &png(80, 16, png::ColorType::Grayscale, &samples),
    )
    .unwrap();
    for (w, h) in [(100, 20), (120, 24)] {
        let frame = picture.render(w, h);
        assert!(picture.render_region((w, h), [0, 0, w, h]) == frame);
        assert!(
            frame
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[0] > 0 && px[0] < 255)
        );
    }
}
