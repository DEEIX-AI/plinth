//! 按文件类型获取 macOS 列表图标。查询不碰磁盘上的目标文件，也支持远端路径。

use super::files::ns_string;
use super::*;
use plinth_preview::image::Pixels;

/// 复用系统拖放使用的 `NSWorkspace`，仅传文件类型，不触发文件下载或缩略图生成。
pub(crate) fn file_icon(extension: Option<&str>) -> Option<Pixels> {
    const SIZE: usize = 32;
    const NS_COMPOSITING_OPERATION_COPY: usize = 1;

    let rgb = ns_string("NSDeviceRGBColorSpace")?;
    // SAFETY: 主线程调用 AppKit。类型、图标和上下文在本次自动释放池中有效。
    // NSBitmapImageRep 分配并持有连续的 SIZE × SIZE × 4 字节，拷贝在 rep 释放前完成。
    unsafe {
        let types = AnyClass::get(c"UTType")?;
        let content: *mut AnyObject = match extension {
            Some(ext) if !ext.is_empty() => {
                let ext = ns_string(ext)?;
                msg_send![types, typeWithFilenameExtension: &*ext]
            }
            other => {
                let id = ns_string(if other.is_none() {
                    "public.folder"
                } else {
                    "public.data"
                })?;
                msg_send![types, typeWithIdentifier: &*id]
            }
        };
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let icon: *mut AnyObject =
            msg_send![workspace.as_ref()?, iconForContentType: content.as_ref()?];
        let icon = icon.as_ref()?;
        let rep: *mut AnyObject = msg_send![class!(NSBitmapImageRep), alloc];
        let planes = std::ptr::null_mut::<*mut u8>();
        let rep: *mut AnyObject = msg_send![
            rep,
            initWithBitmapDataPlanes: planes,
            pixelsWide: SIZE as isize,
            pixelsHigh: SIZE as isize,
            bitsPerSample: 8isize,
            samplesPerPixel: 4isize,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: &*rgb,
            bytesPerRow: (SIZE * 4) as isize,
            bitsPerPixel: 32isize
        ];
        let rep = Retained::from_raw(rep)?;

        // 以 16pt 取图，使用 2 倍位图，和 Finder 的列表图标一致。
        let points = CGSize::new(16.0, 16.0);
        let () = msg_send![&*rep, setSize: points];
        let ctx: *mut AnyObject =
            msg_send![class!(NSGraphicsContext), graphicsContextWithBitmapImageRep: &*rep];
        let ctx = ctx.as_ref()?;
        let () = msg_send![class!(NSGraphicsContext), saveGraphicsState];
        let () = msg_send![class!(NSGraphicsContext), setCurrentContext: ctx];
        let dst = CGRect::new(CGPoint::new(0.0, 0.0), points);
        let src = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0));
        let () = msg_send![
            icon,
            drawInRect: dst,
            fromRect: src,
            operation: NS_COMPOSITING_OPERATION_COPY,
            fraction: 1.0f64
        ];
        let () = msg_send![class!(NSGraphicsContext), restoreGraphicsState];

        let data: *const u8 = msg_send![&*rep, bitmapData];
        if data.is_null() {
            return None;
        }
        let len = SIZE * SIZE * 4;
        let bytes = std::slice::from_raw_parts(data, len);
        let mut rgba = bytes.to_vec();
        crate::app::file_icons::unpremultiply(&mut rgba);
        Some(Pixels {
            width: SIZE as u32,
            height: SIZE as u32,
            rgba,
        })
    }
}
