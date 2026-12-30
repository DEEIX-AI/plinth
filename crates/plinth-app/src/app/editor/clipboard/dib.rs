//! Windows 截图有时只提供带透明通道的 32 位 `BI_RGB` 位图。arboard 把它改为
//! `BI_BITFIELDS` 后，解码器可能跳过头后面的 12 字节，导致像素不足。

use super::ClipImage;

#[cfg(all(windows, not(test)))]
pub(super) fn read_screenshot() -> Option<ClipImage> {
    let mut data = Vec::new();
    {
        let _clipboard = clipboard_win::Clipboard::new_attempts(5).ok()?;
        clipboard_win::raw::get_vec(clipboard_win::formats::CF_DIBV5, &mut data).ok()?;
    }
    screenshot(data)
}

fn screenshot(mut data: Vec<u8>) -> Option<ClipImage> {
    const HEADER: usize = 124;
    let header = data.get(..HEADER)?;
    let word = |i: usize| Some(u32::from_le_bytes(header.get(i..i + 4)?.try_into().ok()?));
    // 只处理头后紧接 BGRA 像素的 V5 截图，不猜测调色板、颜色配置或其他掩码。
    if word(0)? != HEADER as u32
        || header[12..16] != [1, 0, 32, 0] // 单平面，每像素 32 位
        || word(16)? != 0
        || word(32)? != 0
        || word(52)? != 0xff000000
        || word(112)? != 0
        || !matches!(
            (word(40)?, word(44)?, word(48)?),
            (0, 0, 0) | (0xff0000, 0xff00, 0xff)
        )
    {
        return None;
    }
    let width = usize::try_from(word(4)? as i32).ok()?;
    let signed_height = word(8)? as i32;
    let height = signed_height.unsigned_abs() as usize;
    let stride = width.checked_mul(4)?;
    let len = stride.checked_mul(height)?;
    if len == 0 || len > data.len() - HEADER {
        return None;
    }
    data.copy_within(HEADER..HEADER + len, 0);
    data.truncate(len);
    if signed_height > 0 {
        let mut rows = data.chunks_exact_mut(stride);
        for _ in 0..height / 2 {
            rows.next()?.swap_with_slice(rows.next_back()?);
        }
    }
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(ClipImage::Rgba {
        width,
        height,
        bytes: data,
    })
}

#[test]
fn screenshot_keeps_alpha_and_reads_rows_immediately_after_v5_header() {
    let mut data = vec![0; 124];
    for (offset, value) in [
        (0, 124u32),
        (4, 1),
        (8, 2),
        (12, 32 << 16 | 1),
        (52, 0xff000000),
    ] {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    data.extend([3, 2, 1, 128, 6, 5, 4, 255]);
    let Some(ClipImage::Rgba {
        width,
        height,
        bytes,
    }) = screenshot(data.clone())
    else {
        panic!()
    };
    assert_eq!((width, height), (1, 2));
    assert_eq!(bytes, [4, 5, 6, 255, 1, 2, 3, 128]);
    data[8..12].copy_from_slice(&(-2i32).to_le_bytes());
    let Some(ClipImage::Rgba { bytes, .. }) = screenshot(data.clone()) else {
        panic!()
    };
    assert_eq!(bytes, [1, 2, 3, 128, 4, 5, 6, 255]);
    data.pop();
    assert!(screenshot(data).is_none());
}
