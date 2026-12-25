//! `app_menu` 的测试：向一个公开的 `NSObject` 子类添加方法后只生效一次，并用类型编码调用
//! 验证参数与返回值；文件、目录和网址交给回调时只保留文件路径；应用菜单的项改用显示名。

use super::*;

#[test]
fn opened_urls_reach_the_handler_as_targets() {
    use crate::cli::Target;
    use std::sync::Mutex;
    static OPENED: Mutex<Vec<Target>> = Mutex::new(Vec::new());

    // 测试中没有 `winit` 的委托：只登记回调，方法加在另一个公开的 `NSObject` 子类上。
    on_open_files(|targets| OPENED.lock().unwrap().extend(targets));
    let class = AnyClass::get(c"NSByteCountFormatter").unwrap();
    let selector = sel!(application:openURLs:);
    assert!(class.instance_method(selector).is_none());
    assert!(add_open_urls(class, open_urls));
    assert!(!add_open_urls(class, open_urls));

    // 一个文件、一个带空格的目录、一个 `plinth://` 链接、一个其他网址（跳过）。
    let file = super::super::files::file_url(Path::new("/tmp/a.txt"), false).unwrap();
    let dir = super::super::files::file_url(Path::new("/tmp/b c"), true).unwrap();
    // SAFETY: `class` 的实例已有刚添加的方法，按其类型编码 `v@:@@` 调用，NSApplication 传 nil；
    // 网址和数组由 `URLWithString:`、`arrayWithObjects:count:` 返回自动释放的对象，在本块内
    // 有效；`objects` 的指针和长度描述四个有效的对象。`new` 创建的对象用完后 `release`。
    unsafe {
        let url = |text: &str| -> *mut AnyObject {
            let text = super::super::files::ns_string(text).unwrap();
            msg_send![class!(NSURL), URLWithString: &*text]
        };
        let objects: [*mut AnyObject; 4] = [
            Retained::as_ptr(&file).cast_mut(),
            Retained::as_ptr(&dir).cast_mut(),
            url("plinth://file/tmp/c%20d.rs:3:2"),
            url("https://example.com"),
        ];
        let urls: *mut AnyObject =
            msg_send![class!(NSArray), arrayWithObjects: objects.as_ptr(), count: 4usize];
        let object: *mut AnyObject = msg_send![class, new];
        let null = std::ptr::null_mut::<AnyObject>();
        let () = msg_send![object, application: null, openURLs: urls];
        let () = msg_send![object, release];
    }
    let at = |path: &str, line, col| Target {
        path: PathBuf::from(path),
        line,
        col,
    };
    assert_eq!(
        *OPENED.lock().unwrap(),
        [
            at("/tmp/a.txt", None, None),
            at("/tmp/b c", None, None),
            at("/tmp/c d.rs", Some(2), Some(1)),
        ]
    );
}

#[test]
fn application_item_titles_follow_locale_changes() {
    if std::env::var_os("PLINTH_ISOLATED_MENU_TEST").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("PLINTH_ISOLATED_MENU_TEST", "1")
            .args([
                "--exact",
                "macos::app_menu::tests::application_item_titles_follow_locale_changes",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    use plinth_i18n::Locale;
    let check = |expected_settings,
                 expected_updates,
                 expected_about,
                 expected_quit,
                 expected_keep,
                 expected_hide| {
        assert_eq!(
            application_item_title(Some(sel!(plinthOpenSettings:)), false, "Plinth").as_deref(),
            Some(expected_settings)
        );
        assert_eq!(
            application_item_title(Some(sel!(plinthCheckUpdates:)), false, "Plinth").as_deref(),
            Some(expected_updates)
        );
        assert_eq!(
            application_item_title(Some(sel!(orderFrontStandardAboutPanel:)), false, "Plinth")
                .as_deref(),
            Some(expected_about)
        );
        assert_eq!(
            application_item_title(Some(sel!(hide:)), false, "Plinth").as_deref(),
            Some(expected_hide)
        );
        assert_eq!(
            application_item_title(Some(sel!(terminate:)), false, "Plinth").as_deref(),
            Some(expected_quit)
        );
        assert_eq!(
            application_item_title(Some(sel!(terminate:)), true, "Plinth").as_deref(),
            Some(expected_keep)
        );
    };

    plinth_i18n::set_locale(Locale::EnUs);
    check(
        "Settings…",
        "Check for Updates…",
        "About",
        "Quit Plinth",
        "Quit and Keep Windows",
        "Hide Plinth",
    );

    plinth_i18n::set_locale(Locale::ZhCn);
    check(
        "设置…",
        "检查更新…",
        "关于",
        "退出 Plinth",
        "退出并保留窗口",
        "隐藏 Plinth",
    );

    plinth_i18n::set_external_locale(
        "ja-JP",
        &[(
            "ui.ftl",
            "menu-settings = 設定…\nmenu-check-updates = 更新を確認…\nmenu-app-about = について\nmenu-app-quit = { $app } を終了\nmenu-app-quit-keep-windows = ウィンドウを保持して終了\nmenu-app-hide = { $app } を隠す\n",
        )],
    )
    .unwrap();
    check(
        "設定…",
        "更新を確認…",
        "について",
        "Plinth を終了",
        "ウィンドウを保持して終了",
        "Plinth を隠す",
    );
    plinth_i18n::clear_external_locale();
}
