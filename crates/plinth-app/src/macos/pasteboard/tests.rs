//! `pasteboard` 的测试：独立的剪贴板中，只有 TIFF 时能转换成 PNG、已有 PNG 时原样取出，以及
//! 代码发出的每条 `AppKit` 消息都存在且参数编码一致。

use super::*;
use std::sync::{MutexGuard, PoisonError};

struct PrivateBoard {
    board: Retained<AnyObject>,
    _access: MutexGuard<'static, ()>,
}

impl Drop for PrivateBoard {
    fn drop(&mut self) {
        // SAFETY: 只释放本次测试创建并持有的私有剪贴板。
        unsafe {
            let _: () = msg_send![&*self.board, releaseGlobally];
        }
    }
}

fn private_board() -> PrivateBoard {
    // 并发调用 pasteboardWithUniqueName 时，粘贴链接的测试曾读到另一个测试的代码块。
    // 只串行化私有板从创建到释放的过程，编辑操作仍可并行。
    static ACCESS: Mutex<()> = Mutex::new(());
    let access = ACCESS.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: `pasteboardWithUniqueName` 是公开的类方法，返回自动释放的对象，
    // `Retained::retain` 持有时取得所有权。
    let board = unsafe {
        let board: *mut AnyObject = msg_send![class!(NSPasteboard), pasteboardWithUniqueName];
        Retained::retain(board)
            .expect("NSPasteboard.pasteboardWithUniqueName 返回 nil，需要可用的 macOS 剪贴板服务")
    };
    PrivateBoard {
        board,
        _access: access,
    }
}

/// 把 `bytes` 以类型 `kind` 放到独立剪贴板或本地剪贴板项中。
fn put(board: &AnyObject, kind: &str, bytes: &[u8]) {
    let kind = ns_string(kind).unwrap();
    // SAFETY: `dataWithBytes:length:`、`setData:forType:` 是公开 API；
    // `bytes` 在调用期间有效，NSData 会复制一次。
    unsafe {
        let data: *mut AnyObject = msg_send![
            class!(NSData),
            dataWithBytes: bytes.as_ptr().cast::<std::ffi::c_void>(),
            length: bytes.len()
        ];
        let ok: bool = msg_send![board, setData: data, forType: &*kind];
        assert!(ok);
    }
}

/// 返回一张 2×2 的 TIFF 图片。
fn tiff() -> Vec<u8> {
    let space = ns_string("NSDeviceRGBColorSpace").unwrap();
    // SAFETY: `initWithBitmapDataPlanes:...` 在数据平面为空时自行分配像素，返回 +1 的对象，
    // 交给 `Retained` 管理；`TIFFRepresentation` 返回自动释放的 NSData，本块内拷贝。
    unsafe {
        let rep: *mut AnyObject = msg_send![class!(NSBitmapImageRep), alloc];
        let rep: *mut AnyObject = msg_send![
            rep,
            initWithBitmapDataPlanes: std::ptr::null_mut::<*mut u8>(),
            pixelsWide: 2isize,
            pixelsHigh: 2isize,
            bitsPerSample: 8isize,
            samplesPerPixel: 4isize,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: &*space,
            bytesPerRow: 0isize,
            bitsPerPixel: 0isize
        ];
        let rep = Retained::from_raw(rep).unwrap();
        let data: *mut AnyObject = msg_send![&*rep, TIFFRepresentation];
        data_bytes(data.as_ref().unwrap())
    }
}

/// 在进程内的 `AppKit` 对象上验证同一套读取逻辑，不向系统剪贴板服务注册或写入内容。
#[test]
fn detached_item_converts_tiff_and_prefers_original_png() {
    // SAFETY: NSPasteboardItem 提供 types、dataForType: 和 setData:forType:。
    // 整个测试持有独立对象，未交给任何剪贴板。
    unsafe {
        let item: Retained<AnyObject> = msg_send![class!(NSPasteboardItem), new];
        assert!(!has_image_on(&item));
        assert_eq!(png_on(&item), None);
        put(&item, TIFF, &tiff());
        assert!(has_image_on(&item));
        let png = png_on(&item).expect("TIFF 转换成 PNG");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

        // 两种类型同时存在时，PNG 字节应原样保留，即使它不能被重新解码。
        let original = b"\x89PNG\r\n\x1a\noriginal";
        put(&item, PNG, original);
        assert_eq!(png_on(&item).as_deref(), Some(original.as_slice()));
    }
}

/// 测试进程没有运行 `NSApplication`，第一次连接剪贴板服务和生成 TIFF 要十几秒；读取和转换
/// 本身约 1 ms。
///
/// 用独立的剪贴板，不动用户的系统剪贴板。
#[test]
fn images_are_read_as_png_and_tiff_is_converted() {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    let private = private_board();
    let board = &*private.board;

    // SAFETY: `board` 由 `Retained` 持有，在本测试中一直有效。
    unsafe {
        // 空剪贴板：没有图片。
        let _: isize = msg_send![board, clearContents];
        assert!(!has_image_on(board));
        assert_eq!(png_on(board), None);

        // 只有 TIFF：转换成 PNG。
        put(board, TIFF, &tiff());
        assert!(has_image_on(board));
        let png = png_on(board).expect("TIFF 转换成 PNG");
        assert!(png.starts_with(SIGNATURE), "{:?}", &png[..8.min(png.len())]);

        // 有 PNG：原样取出，不重新编码。
        let _: isize = msg_send![board, clearContents];
        put(board, PNG, &png);
        assert_eq!(png_on(board).as_deref(), Some(png.as_slice()));
    }
}

/// 在唯一命名的 `AppKit` 剪贴板上往返测试数据，不访问 `generalPasteboard`。
pub(crate) fn private_round_trip(kind: &str, bytes: &[u8]) -> Vec<u8> {
    let private = private_board();
    let board = &*private.board;
    put(board, kind, bytes);
    let ty = ns_string(kind).unwrap();
    // SAFETY: 私有板由本函数持有，释放之前复制 NSData 的内容。
    unsafe {
        let result = if kind == PNG {
            png_on(board)
        } else {
            let data: *mut AnyObject = msg_send![board,dataForType:&*ty];
            data.as_ref().map(|data| data_bytes(data))
        };
        result.unwrap()
    }
}
