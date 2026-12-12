//! `dialogs` 的测试：图标像素写入位图后不变形，以及代码发出的每条 `AppKit` 消息都真实存在且
//! 参数编码与传入类型一致。

use super::*;
use crate::macos::tests::method_encoding;

#[test]
fn icon_images_keep_the_pixels_and_the_size() {
    // 2×1 像素当成 1×0.5 点：左边不透明的绿，右边全透明。
    let pixels = Image {
        pixels: vec![0xff2e_9e5b, 0x0000_0000],
        width: 2,
        height: 1,
    };
    let icon = MenuIcon {
        image: &pixels,
        size: (1.0, 0.5),
    };
    let image = icon_image(&icon).unwrap();

    // SAFETY: NSImage、NSBitmapImageRep、NSColor 的公开 API；返回值先判空再使用；四个输出
    // 参数指向存活的局部变量。
    unsafe {
        let size: CGSize = msg_send![&*image, size];
        assert_eq!((size.width, size.height), (1.0, 0.5));

        let reps: *mut AnyObject = msg_send![&*image, representations];
        let rep: *mut AnyObject = msg_send![reps.as_ref().unwrap(), firstObject];
        let rep = rep.as_ref().unwrap();
        let wide: isize = msg_send![rep, pixelsWide];
        assert_eq!(wide, 2);
        let pixel = |x: isize| {
            let color: *mut AnyObject = msg_send![rep, colorAtX: x, y: 0isize];
            let (mut r, mut g, mut b, mut a) = (0f64, 0f64, 0f64, 0f64);
            let () = msg_send![
                color.as_ref().unwrap(),
                getRed: &mut r,
                green: &mut g,
                blue: &mut b,
                alpha: &mut a
            ];
            [r, g, b, a].map(|v| (v * 255.0).round() as u8)
        };
        assert_eq!(pixel(0), [0x2e, 0x9e, 0x5b, 255]);
        assert_eq!(pixel(1)[3], 0);
    }
}

#[test]
fn panel_messages_match_appkit_signatures() {
    // 面板不能在测试中弹出（会显示在屏幕上，且必须在主线程），因此只核对发出的每条消息在
    // AppKit 中确实存在，且参数类型与传入的一致。
    let encoding = method_encoding;

    let bool_setter = "v@:B";
    for name in [
        sel!(setCanChooseFiles:),
        sel!(setCanChooseDirectories:),
        sel!(setAllowsMultipleSelection:),
    ] {
        assert_eq!(encoding(c"NSOpenPanel", name, true), bool_setter);
    }
    for name in [
        sel!(setPrompt:),
        sel!(setNameFieldLabel:),
        sel!(setNameFieldStringValue:),
        sel!(setDirectoryURL:),
    ] {
        assert_eq!(encoding(c"NSSavePanel", name, true), "v@:@");
    }
    assert_eq!(encoding(c"NSSavePanel", sel!(URL), true), "@@:");
    assert_eq!(
        encoding(
            c"NSSavePanel",
            sel!(beginSheetModalForWindow:completionHandler:),
            true
        ),
        "v@:@@?"
    );
    assert_eq!(encoding(c"NSOpenPanel", sel!(openPanel), false), "@@:");
    assert_eq!(encoding(c"NSSavePanel", sel!(savePanel), false), "@@:");
    assert_eq!(encoding(c"NSWindow", sel!(attachedSheet), true), "@@:");
    assert_eq!(
        encoding(c"NSURL", sel!(fileURLWithPath:isDirectory:), false),
        "@@:@B"
    );
    assert!(encoding(c"NSURL", sel!(fileSystemRepresentation), true).ends_with("*@:"));

    // 右键菜单。
    assert_eq!(
        encoding(c"NSMenu", sel!(setAutoenablesItems:), true),
        bool_setter
    );
    assert_eq!(encoding(c"NSMenu", sel!(addItem:), true), "v@:@");
    assert_eq!(encoding(c"NSMenu", sel!(setMinimumWidth:), true), "v@:d");
    assert_eq!(encoding(c"NSMenu", sel!(size), true), "{CGSize=dd}@:");
    assert_eq!(encoding(c"NSView", sel!(window), true), "@@:");
    assert_eq!(
        encoding(c"NSView", sel!(convertPoint:toView:), true),
        "{CGPoint=dd}@:{CGPoint=dd}@"
    );
    assert_eq!(
        encoding(c"NSWindow", sel!(convertPointToScreen:), true),
        "{CGPoint=dd}@:{CGPoint=dd}"
    );
    assert_eq!(encoding(c"NSWindow", sel!(screen), true), "@@:");
    assert_eq!(encoding(c"NSScreen", sel!(mainScreen), false), "@@:");
    assert_eq!(
        encoding(c"NSScreen", sel!(visibleFrame), true),
        "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
    );
    assert_eq!(
        encoding(
            c"NSMenu",
            sel!(popUpMenuPositioningItem:atLocation:inView:),
            true
        ),
        "B@:@{CGPoint=dd}@"
    );
    assert_eq!(
        encoding(
            c"NSMenuItem",
            sel!(initWithTitle:action:keyEquivalent:),
            true
        ),
        "@@:@:@"
    );
    assert_eq!(
        encoding(c"NSMenuItem", sel!(setKeyEquivalentModifierMask:), true),
        "v@:Q"
    );
    assert_eq!(encoding(c"NSMenuItem", sel!(setTag:), true), "v@:q");
    assert_eq!(encoding(c"NSMenuItem", sel!(setState:), true), "v@:q");
    assert_eq!(encoding(c"NSMenuItem", sel!(tag), true), "q@:");
    assert_eq!(
        encoding(c"NSMenuItem", sel!(setEnabled:), true),
        bool_setter
    );
    assert_eq!(encoding(c"NSMenuItem", sel!(setTarget:), true), "v@:@");
    assert_eq!(encoding(c"NSMenuItem", sel!(separatorItem), false), "@@:");

    // 最近项目菜单：小字、图标、悬停提示、分栏对齐属性串。
    assert_eq!(encoding(c"NSMenuItem", sel!(setSubtitle:), true), "v@:@");
    assert_eq!(
        encoding(c"NSMenuItem", sel!(setAttributedTitle:), true),
        "v@:@"
    );
    assert_eq!(encoding(c"NSMenuItem", sel!(setImage:), true), "v@:@");
    assert_eq!(encoding(c"NSMenuItem", sel!(setToolTip:), true), "v@:@");
    assert_eq!(encoding(c"NSFont", sel!(menuFontOfSize:), false), "@@:d");
    assert_eq!(
        encoding(c"NSString", sel!(sizeWithAttributes:), true),
        "{CGSize=dd}@:@"
    );
    assert_eq!(
        encoding(
            c"NSTextTab",
            sel!(initWithTextAlignment:location:options:),
            true
        ),
        "@@:qd@"
    );
    assert_eq!(
        encoding(c"NSMutableParagraphStyle", sel!(setTabStops:), true),
        "v@:@"
    );
    // SAFETY: `NSAttributedString` 为类簇，通过 `alloc` 返回的占位类验证 `initWithString:attributes:` 签名。
    let placeholder_name = unsafe {
        let alloced: *mut AnyObject = msg_send![class!(NSAttributedString), alloc];
        let cls: &AnyClass = msg_send![alloced, class];
        cls.name()
    };
    assert_eq!(
        encoding(placeholder_name, sel!(initWithString:attributes:), true),
        "@@:@@"
    );
    assert_eq!(
        encoding(
            c"NSBitmapImageRep",
            sel!(initWithBitmapDataPlanes:pixelsWide:pixelsHigh:bitsPerSample:samplesPerPixel:hasAlpha:isPlanar:colorSpaceName:bytesPerRow:bitsPerPixel:),
            true
        ),
        "@@:^*qqqqBB@qq"
    );
    assert_eq!(encoding(c"NSBitmapImageRep", sel!(bitmapData), true), "*@:");
    assert_eq!(
        encoding(
            c"NSBitmapImageRep",
            sel!(bitmapImageRepByRetaggingWithColorSpace:),
            true
        ),
        "@@:@"
    );
    assert_eq!(
        encoding(c"NSColorSpace", sel!(sRGBColorSpace), false),
        "@@:"
    );
    assert_eq!(
        encoding(c"NSImage", sel!(initWithSize:), true),
        "@@:{CGSize=dd}"
    );
    assert_eq!(encoding(c"NSImage", sel!(addRepresentation:), true), "v@:@");

    // 确认框。
    for name in [sel!(setMessageText:), sel!(setInformativeText:)] {
        assert_eq!(encoding(c"NSAlert", name, true), "v@:@");
    }
    assert_eq!(
        encoding(c"NSAlert", sel!(addButtonWithTitle:), true),
        "@@:@"
    );
    assert_eq!(
        encoding(
            c"NSAlert",
            sel!(beginSheetModalForWindow:completionHandler:),
            true
        ),
        "v@:@@?"
    );
    assert_eq!(encoding(c"NSButton", sel!(setKeyEquivalent:), true), "v@:@");
    assert_eq!(
        encoding(c"NSAlert", sel!(setShowsSuppressionButton:), true),
        bool_setter
    );
    assert_eq!(encoding(c"NSAlert", sel!(suppressionButton), true), "@@:");
    assert_eq!(encoding(c"NSButton", sel!(setTitle:), true), "v@:@");
    assert_eq!(encoding(c"NSButton", sel!(state), true), "q@:");
    assert_eq!(
        encoding(c"NSButton", sel!(setKeyEquivalentModifierMask:), true),
        "v@:Q"
    );

    // 废纸篓。
    assert_eq!(encoding(c"NSURL", sel!(fileURLWithPath:), false), "@@:@");
    assert_eq!(
        encoding(
            c"NSFileManager",
            sel!(trashItemAtURL:resultingItemURL:error:),
            true
        ),
        "B@:@^@^@"
    );
    assert_eq!(
        encoding(c"NSError", sel!(localizedDescription), true),
        "@@:"
    );

    // 直接绘制 32×32 系统应用图标。
    assert_eq!(encoding(c"NSWorkspace", sel!(iconForFile:), true), "@@:@");
    assert_eq!(
        encoding(
            c"NSGraphicsContext",
            sel!(graphicsContextWithBitmapImageRep:),
            false
        ),
        "@@:@"
    );
    assert_eq!(
        encoding(c"NSGraphicsContext", sel!(saveGraphicsState), false),
        "v@:"
    );
    assert_eq!(
        encoding(c"NSGraphicsContext", sel!(restoreGraphicsState), false),
        "v@:"
    );
    assert_eq!(
        encoding(c"NSGraphicsContext", sel!(setCurrentContext:), false),
        "v@:@"
    );
    assert_eq!(
        encoding(
            c"NSImage",
            sel!(drawInRect:fromRect:operation:fraction:),
            true
        ),
        "v@:{CGRect={CGPoint=dd}{CGSize=dd}}{CGRect={CGPoint=dd}{CGSize=dd}}Qd"
    );
}

#[test]
fn application_icon_pixels_renders_32px_rgba_and_caches_by_path() {
    let path = Path::new("/Applications");
    let first = application_icon_pixels(path).expect("应能渲染系统目录图标");
    assert_eq!((first.width, first.height), (32, 32));
    assert_eq!(first.rgba.len(), 32 * 32 * 4);
    assert!(
        first.rgba.iter().any(|&b| b != 0),
        "渲染出的 32×32 图标不应全空"
    );
    let second = application_icon_pixels(path).expect("缓存命中应返回同一份图标");
    assert!(
        std::sync::Arc::ptr_eq(&first, &second),
        "同一路径第二次查询应直接复用进程内缓存"
    );
}

#[test]
fn popup_menu_flips_above_when_bottom_space_is_tight() {
    // Fits comfortably below cursor: keep top at trigger y.
    assert_eq!(flip_popup_y(200.0, 180.0, 300.0, 200.0), 200.0);
    // Tight below, roomy above: flip upward by full menu height.
    assert_eq!(flip_popup_y(600.0, 240.0, 90.0, 500.0), 360.0);
    // Tight below, menu taller than space_above: clamp upward shift to space_above.
    assert_eq!(flip_popup_y(300.0, 400.0, 80.0, 260.0), 40.0);
    // Tight on both sides, but bottom still has more room: stay below.
    assert_eq!(flip_popup_y(100.0, 240.0, 180.0, 90.0), 100.0);
}

#[test]
fn menu_detail_tab_stop_aligns_to_widest_title() {
    let narrow = MenuItem {
        title: "窄",
        detail: Some("640 px"),
        subtitle: None,
        tooltip: None,
        icon: None,
        sf_symbol: None,
        key: "",
        modifiers: 0,
        enabled: true,
        checked: false,
        alternate: false,
        tag: 1,
        submenu: Vec::new(),
    };
    let wide = MenuItem {
        title: "超宽",
        detail: Some("1280 px"),
        subtitle: None,
        tooltip: None,
        icon: None,
        sf_symbol: None,
        key: "",
        modifiers: 0,
        enabled: true,
        checked: false,
        alternate: false,
        tag: 2,
        submenu: Vec::new(),
    };
    let items = [Some(narrow), Some(wide)];
    // SAFETY: 测试中在线程上查询 AppKit 字体宽度并构建只读 NSAttributedString。
    unsafe {
        let font = menu_font().expect("should fetch system menu font");
        let attrs: *mut AnyObject = msg_send![
            class!(NSDictionary),
            dictionaryWithObject: &*font,
            forKey: NSFontAttributeName
        ];
        let wide_w = measure_menu_title("超宽", attrs.as_ref().unwrap());
        let tab_x = detail_tab_location(&items, &font).expect("detail items need tab location");
        assert!(
            tab_x >= wide_w + DETAIL_TAB_GAP - 0.01,
            "tab_x={tab_x} should leave gap after widest title ({wide_w})"
        );

        let attr_narrow = aligned_attributed_title("窄", "640 px", &font, tab_x)
            .expect("should build attributed title for short tier");
        let size_narrow: CGSize = msg_send![&*attr_narrow, size];
        assert!(
            size_narrow.width > tab_x,
            "attributed narrow option width {} should clear tab stop {tab_x}",
            size_narrow.width
        );
    }
}

#[test]
fn fill_menu_aligns_iconless_sections_only_when_sf_symbols_are_present() {
    fn plain_item<'a>(title: &'a str, sf_symbol: Option<&'static str>, tag: isize) -> MenuItem<'a> {
        MenuItem {
            title,
            detail: None,
            subtitle: None,
            tooltip: None,
            icon: None,
            sf_symbol,
            key: "",
            modifiers: 0,
            enabled: true,
            checked: false,
            alternate: false,
            tag,
            submenu: Vec::new(),
        }
    }

    // SAFETY: 测试中创建独立 NSMenu 与 DummyTarget，仅用于验证 `fill_menu` 为无图标分组填充 spacer，
    // 为同组已含 SF Symbol 的无图标行与纯文字菜单留空 `image`。
    unsafe {
        let menu = new_menu().expect("should create NSMenu");
        let target: *mut AnyObject = msg_send![class!(NSObject), new];
        let target = Retained::from_raw(target).expect("should create NSObject");
        let items = [
            Some(plain_item("New", Some("plus"), 1)),
            Some(plain_item("Rename", None, 2)),
            None,
            Some(plain_item("Copy Path", None, 3)),
            Some(plain_item("Reveal", None, 4)),
        ];
        fill_menu(&menu, &items, &target);

        let image_at = |idx: isize| -> *mut AnyObject {
            let item: *mut AnyObject = msg_send![&*menu, itemAtIndex: idx];
            assert!(!item.is_null());
            msg_send![item, image]
        };
        assert!(
            !image_at(0).is_null(),
            "anchored item should have SF Symbol"
        );
        assert!(
            image_at(1).is_null(),
            "unanchored item in an anchored section relies on system section rail"
        );
        let sep: *mut AnyObject = msg_send![&*menu, itemAtIndex: 2isize];
        let is_sep: objc2::runtime::Bool = msg_send![sep, isSeparatorItem];
        assert!(is_sep.as_bool(), "index 2 should be separator");
        assert!(
            !image_at(3).is_null(),
            "first item of iconless section should carry spacer"
        );
        assert!(
            !image_at(4).is_null(),
            "every item of iconless section must carry spacer on Tahoe"
        );

        let text_only = new_menu().expect("should create text-only NSMenu");
        let text_items = [
            Some(plain_item("Option A", None, 1)),
            None,
            Some(plain_item("Option B", None, 2)),
        ];
        fill_menu(&text_only, &text_items, &target);
        for idx in [0isize, 2isize] {
            let item: *mut AnyObject = msg_send![&*text_only, itemAtIndex: idx];
            let image: *mut AnyObject = msg_send![item, image];
            assert!(
                image.is_null(),
                "pure-text menu must not receive spacer images"
            );
        }
    }
}
