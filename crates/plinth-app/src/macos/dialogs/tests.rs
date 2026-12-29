//! `dialogs` 的测试：代码发出的每条 `AppKit` 消息都真实存在且参数编码与传入类型一致。

use objc2::{Encode, runtime::Bool};

use super::*;
use crate::macos::tests::method_encoding;

#[test]
fn panel_messages_match_appkit_signatures() {
    // 面板不能在测试中弹出（会显示在屏幕上，且必须在主线程），因此只核对发出的每条消息在
    // AppKit 中确实存在，且参数类型与传入的一致。
    let encoding = method_encoding;

    // 与 msg_send! 一样按目标架构编码 BOOL，Apple 芯片上是 B，Intel 上是 c。
    let objc_bool = Bool::ENCODING;
    let bool_setter = format!("v@:{objc_bool}");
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
        format!("@@:@{objc_bool}")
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
        format!("{objc_bool}@:@{{CGPoint=dd}}@")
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
    for name in [sel!(setEnabled:), sel!(setAlternate:)] {
        assert_eq!(encoding(c"NSMenuItem", name, true), bool_setter);
    }
    assert_eq!(
        encoding(c"NSMenuItem", sel!(isAlternate), true),
        format!("{objc_bool}@:")
    );
    assert_eq!(encoding(c"NSMenuItem", sel!(setTarget:), true), "v@:@");
    assert_eq!(encoding(c"NSMenuItem", sel!(setView:), true), "v@:@");
    assert_eq!(encoding(c"NSMenuItem", sel!(separatorItem), false), "@@:");

    // 内嵌分段选择器自定义视图。
    assert_eq!(
        encoding(c"NSView", sel!(initWithFrame:), true),
        "@@:{CGRect={CGPoint=dd}{CGSize=dd}}"
    );
    assert_eq!(encoding(c"NSView", sel!(addSubview:), true), "v@:@");
    assert_eq!(
        encoding(c"NSView", sel!(setAutoresizingMask:), true),
        "v@:Q"
    );
    assert_eq!(
        encoding(c"NSView", sel!(frame), true),
        "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
    );
    assert_eq!(
        encoding(c"NSView", sel!(setFrame:), true),
        "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
    );
    assert_eq!(
        encoding(c"NSTextField", sel!(labelWithString:), false),
        "@@:@"
    );
    assert_eq!(encoding(c"NSTextField", sel!(setFont:), true), "v@:@");
    assert_eq!(encoding(c"NSTextField", sel!(setTextColor:), true), "v@:@");
    assert_eq!(encoding(c"NSColor", sel!(labelColor), false), "@@:");
    assert_eq!(encoding(c"NSControl", sel!(sizeToFit), true), "v@:");
    assert_eq!(encoding(c"NSControl", sel!(setControlSize:), true), "v@:Q");
    assert_eq!(
        encoding(
            c"NSSegmentedControl",
            sel!(segmentedControlWithLabels:trackingMode:target:action:),
            false
        ),
        "@@:@Q@:"
    );
    assert_eq!(
        encoding(c"NSSegmentedControl", sel!(setSelectedSegment:), true),
        "v@:q"
    );
    assert_eq!(
        encoding(c"NSSegmentedControl", sel!(selectedSegment), true),
        "q@:"
    );
    assert_eq!(
        encoding(c"NSSegmentedControl", sel!(setSegmentStyle:), true),
        "v@:q"
    );
    assert_eq!(encoding(c"NSMenu", sel!(numberOfItems), true), "q@:");
    assert_eq!(encoding(c"NSMenu", sel!(itemAtIndex:), true), "@@:q");
    assert_eq!(encoding(c"NSMenuItem", sel!(view), true), "@@:");
    assert_eq!(
        encoding(c"NSView", sel!(setFrameSize:), true),
        "v@:{CGSize=dd}"
    );
    assert_eq!(
        encoding(c"NSColor", sel!(disabledControlTextColor), false),
        "@@:"
    );
    assert_eq!(encoding(c"NSControl", sel!(setEnabled:), true), bool_setter);

    // 最近项目菜单：小字、图标、悬停提示、分栏对齐属性串。
    // 与 fill_menu 一致，macOS 14.4 之前没有 setSubtitle:。
    if class!(NSMenuItem)
        .instance_method(sel!(setSubtitle:))
        .is_some()
    {
        assert_eq!(encoding(c"NSMenuItem", sel!(setSubtitle:), true), "v@:@");
    }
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
        format!("@@:^*qqqq{objc_bool}{objc_bool}@qq")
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
    if class!(NSButton)
        .instance_method(sel!(setHasDestructiveAction:))
        .is_some()
    {
        assert_eq!(
            encoding(c"NSButton", sel!(setHasDestructiveAction:), true),
            bool_setter
        );
    }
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
        format!("{objc_bool}@:@^@^@")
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
