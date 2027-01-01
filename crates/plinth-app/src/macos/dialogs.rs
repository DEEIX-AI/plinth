//! 系统的打开、保存面板，提示框和弹出菜单（右键菜单、最近项目菜单）。
//!
//! 面板和提示框以 sheet 形式挂在窗口上，不阻塞事件循环；弹出菜单在关闭后才返回。

use super::app_menu::{DELEGATE, MENU_ACTION, app_delegate};
use super::files::{file_url, ns_string, url_path};
use super::*;

/// 系统的打开、保存面板。
pub enum Panel<'a> {
    /// 打开：`files` / `directories` 控制可选类型，`dir` 为起始目录，`extensions` 限制扩展名。
    Open {
        /// 是否可以选文件。
        files: bool,
        /// 是否可以选目录。
        directories: bool,
        /// 起始目录。
        dir: Option<&'a Path>,
        /// 允许选择的文件扩展名列表；`None` 表示不限。
        extensions: Option<&'a [&'a str]>,
    },
    /// 保存：默认文件名、起始目录和可选说明提示。
    Save {
        /// 默认文件名。
        name: &'a str,
        /// 起始目录。
        dir: Option<&'a Path>,
        /// 显示在保存面板顶部的说明文字（如 PDF 光栅渲染提示）。
        message: Option<&'a str>,
    },
}

/// 在窗口上弹出打开或保存面板（从标题栏滑下的 sheet），选择完成或取消后在主线程上调用 `done`；
/// 取消时参数为 `None`。
///
/// 立即返回，不阻塞事件循环。返回是否弹出了面板：窗口上已挂着 sheet，或无法取得 `NSWindow`
/// 时返回 `false`。
pub fn show_panel(
    window: &Window,
    panel: Panel<'_>,
    done: impl Fn(Option<PathBuf>) + 'static,
) -> bool {
    let Some(ns_window) = ns_window(window) else {
        return false;
    };

    // SAFETY: 都是 NSWindow、NSOpenPanel、NSSavePanel、NSURL 的公开 API，在主线程上调用（winit
    // 只在主线程派发事件），返回值先判空再用。`openPanel` / `savePanel` 返回的是自动释放的对象，
    // 先 retain 一次交给完成回调持有，回调用完连同 block 一起释放。block 的签名和
    // `completionHandler:` 要求的 `void (^)(NSModalResponse)` 一致，NSModalResponse 是 NSInteger。
    unsafe {
        let sheet: *mut AnyObject = msg_send![ns_window, attachedSheet];
        if !sheet.is_null() {
            return false;
        }

        let raw: *mut AnyObject = match panel {
            Panel::Open { .. } => msg_send![class!(NSOpenPanel), openPanel],
            Panel::Save { .. } => msg_send![class!(NSSavePanel), savePanel],
        };
        let Some(object) = Retained::retain(raw) else {
            return false;
        };

        // 程序不是 .app 包时，系统按英文显示按钮，因此显式设置当前界面语言的文字。
        match panel {
            Panel::Open {
                files,
                directories,
                dir,
                extensions,
            } => {
                if let Some(url) = dir.and_then(|dir| file_url(dir, true)) {
                    let () = msg_send![&*object, setDirectoryURL: &*url];
                }
                let () = msg_send![&*object, setCanChooseFiles: files];
                let () = msg_send![&*object, setCanChooseDirectories: directories];
                let () = msg_send![&*object, setAllowsMultipleSelection: false];
                if let Some(exts) = extensions.filter(|exts| !exts.is_empty()) {
                    let strings: Vec<_> = exts.iter().filter_map(|e| ns_string(e)).collect();
                    if !strings.is_empty() {
                        let ptrs: Vec<*const AnyObject> =
                            strings.iter().map(|s| (&**s) as *const AnyObject).collect();
                        let types: *mut AnyObject = msg_send![
                            class!(NSArray),
                            arrayWithObjects: ptrs.as_ptr(),
                            count: ptrs.len()
                        ];
                        if !types.is_null() {
                            let () = msg_send![&*object, setAllowedFileTypes: types];
                        }
                    }
                }
                if let Some(prompt) = ns_string(plinth_i18n::t!("common-open")) {
                    let () = msg_send![&*object, setPrompt: &*prompt];
                }
            }
            Panel::Save { name, dir, message } => {
                if let Some(prompt) = ns_string(plinth_i18n::t!("common-save")) {
                    let () = msg_send![&*object, setPrompt: &*prompt];
                }
                if let Some(label) = ns_string(plinth_i18n::t!("common-save-as-label")) {
                    let () = msg_send![&*object, setNameFieldLabel: &*label];
                }
                if let Some(message) = message.and_then(ns_string) {
                    let () = msg_send![&*object, setMessage: &*message];
                }
                if let Some(name) = ns_string(name) {
                    let () = msg_send![&*object, setNameFieldStringValue: &*name];
                }
                if let Some(url) = dir.and_then(|dir| file_url(dir, true)) {
                    let () = msg_send![&*object, setDirectoryURL: &*url];
                }
            }
        }

        let panel = object.clone();
        let handler = RcBlock::new(move |response: isize| {
            // NSModalResponseOK = 1，NSModalResponseCancel = 0。
            let path = (response == 1).then(|| panel_path(&panel)).flatten();
            done(path);
        });
        let () = msg_send![
            &*object,
            beginSheetModalForWindow: ns_window,
            completionHandler: &*handler
        ];
    }

    true
}

/// 返回面板上选中项（`URL` 属性）的路径；没有选中项时返回 `None`。
///
/// # Safety
///
/// `panel` 必须是有效的 NSSavePanel（或其子类 NSOpenPanel），并在主线程上调用。
unsafe fn panel_path(panel: &AnyObject) -> Option<PathBuf> {
    // SAFETY: 由调用方保证 `panel` 有效；`URL` 可能为空，不空时是 NSURL。
    unsafe {
        let url: *mut AnyObject = msg_send![panel, URL];
        url_path(url.as_ref()?)
    }
}

/// 嵌入菜单项内的原生分段选择器（如右上角「⋮」中的「正文宽度：窄 / 标准 / 宽 / 全宽」）。
#[derive(Clone, Copy)]
pub struct MenuSegmented<'a> {
    /// 各分段按顺序显示的短标签。
    pub labels: &'a [&'a str],
    /// 当前选中的分段下标（从 0 起）。
    pub selected: usize,
}

/// 菜单中的一项。
pub struct MenuItem<'a> {
    /// 标题。
    pub title: &'a str,
    /// 同行右侧对齐展示的数值或说明（与标题列按全菜单最大标题宽度对齐）。
    pub detail: Option<&'a str>,
    /// 标题下面一行小字（使用系统的次要文字颜色），例如项目所在的目录。
    pub subtitle: Option<&'a str>,
    /// 鼠标停在该项上时的提示。
    pub tooltip: Option<&'a str>,
    /// 标题左边的图标。
    pub icon: Option<MenuIcon<'a>>,
    /// 标题左边原生 SF Symbol 名称（`icon` 为 `None` 时显示，仅用于高辨识度锚点项）。
    pub sf_symbol: Option<&'static str>,
    /// `NSMenuItem` 的 `keyEquivalent`：显示在菜单项右侧，菜单打开时也可按下。
    pub key: &'a str,
    /// `key` 的修饰键，取 `NSEventModifierFlags` 的位（见 `MOD_*`）。
    pub modifiers: usize,
    /// 是否可用。
    pub enabled: bool,
    /// 是否在左边打勾（多选的菜单，例如保存时跳过哪些语言）。
    pub checked: bool,
    /// 是否为分组小标题（macOS 14+ 使用 `sectionHeaderWithTitle:`，旧版退回禁用项）。
    pub heading: bool,
    /// 是否是前一项的备选项：按住 ⌥ 时代替前一项显示（`setAlternate:`）。
    ///
    /// 前一项不能有快捷键，
    /// 两项的 `keyEquivalent` 相同（都为空）、修饰键不同，系统才认作一对。
    pub alternate: bool,
    /// 菜单项的 `tag`，选中时传给 [`super::on_menu_command`] 注册的回调。
    pub tag: isize,
    /// 嵌入该行的原生分段控件；设置后以自定义 `NSView` 承载标题与 `NSSegmentedControl`，
    /// 点击分段实时回调而不关闭菜单。
    pub segmented: Option<MenuSegmented<'a>>,
    /// 子菜单；不为空时该项本身不是命令，鼠标移上去时展开子菜单。
    pub submenu: Vec<Option<MenuItem<'a>>>,
}

/// 菜单项左侧的图标：已绘制好的像素（预乘过透明度），`size` 是逻辑尺寸。
pub struct MenuIcon<'a> {
    /// 图标的像素。
    pub image: &'a Image,
    /// 图标的逻辑尺寸（宽，高）。
    pub size: (f32, f32),
}

/// `NSEventModifierFlagShift`：Shift 键。
pub const MOD_SHIFT: usize = 1 << 17;
/// `NSEventModifierFlagControl`：Control 键。
pub const MOD_CONTROL: usize = 1 << 18;
/// `NSEventModifierFlagOption`：Option 键。
pub const MOD_OPTION: usize = 1 << 19;
/// `NSEventModifierFlagCommand`：Command 键。
pub const MOD_COMMAND: usize = 1 << 20;

/// 系统菜单弹出的位置和宽度。
pub struct MenuPlace {
    /// 窗口中的位置（`AppKit` 的点，左上角为原点），默认对准菜单的左上角。
    pub at: (f64, f64),
    /// 垂直方向沿用窗口内菜单的定位规则。
    pub anchor: crate::app::MenuAnchor,
    /// `at` 是菜单的右上角，按菜单宽度往左挪。
    pub right_aligned: bool,
    /// 菜单的最小宽度（`AppKit` 的点）；没有要求时为 0。
    pub min_width: f64,
    /// 菜单是否使用深色外观（显式同步 `NSAppearance`，避免 `Auto` + 自定义深色主题时反差刺眼）。
    pub dark: bool,
}

/// 菜单离屏幕可见区域上下边缘预留的安全距离（AppKit 点），避免贴边触发系统折叠滚动。
const MENU_EDGE_MARGIN: f64 = 16.0;

/// 计算菜单在翻转视图坐标系（`+y` 向下）中的顶边 `y`：
/// 下方空间不足以完整放下菜单且上方空间更宽裕时，翻转到触发点上方展开（并限制不超出上方可用空间）。
pub(super) fn flip_popup_y(at_y: f64, menu_height: f64, space_below: f64, space_above: f64) -> f64 {
    if menu_height > space_below && space_above > space_below {
        at_y - menu_height.min(space_above)
    } else {
        at_y
    }
}

/// 菜单内分段控件的动作名，添加在 `winit` 的应用委托上。
const MENU_SEGMENT_ACTION: &CStr = c"plinthMenuSegmentChanged:";
/// 嵌入分段控件的菜单行默认高度（AppKit 点）。
const SEGMENT_ROW_HEIGHT: f64 = 28.0;
/// 嵌入分段控件的菜单行左右内边距（AppKit 点）。
const SEGMENT_HORIZONTAL_INSET: f64 = 14.0;
/// 标题与分段控件之间的最小间距（AppKit 点）。
const SEGMENT_LABEL_GAP: f64 = 12.0;
/// `NSViewMinXMargin`：菜单变宽时保持分段控件贴齐右侧。
const NS_VIEW_MIN_X_MARGIN: usize = 1;
/// `NSViewWidthSizable`：自定义菜单行容器跟随菜单宽度同步拉宽。
const NS_VIEW_WIDTH_SIZABLE: usize = 2;
/// `NSControlSizeSmall`。
const NS_CONTROL_SIZE_SMALL: usize = 1;
/// `NSSegmentSwitchTrackingSelectOne`。
const NS_SEGMENT_TRACKING_SELECT_ONE: usize = 0;
/// `NSSegmentStyleAutomatic`。
const NS_SEGMENT_STYLE_AUTOMATIC: isize = 0;

type ErasedSegmentFn = *mut (dyn FnMut(usize) + 'static);

thread_local! {
    /// 当前正在模态跟踪的系统菜单所绑定的分段控件回调；只在主线程上设置和调用。
    static SEGMENT_ACTION: std::cell::Cell<Option<ErasedSegmentFn>> =
        const { std::cell::Cell::new(None) };
}

struct SegmentGuard {
    prev: Option<ErasedSegmentFn>,
}

impl Drop for SegmentGuard {
    fn drop(&mut self) {
        SEGMENT_ACTION.with(|slot| slot.set(self.prev));
    }
}

/// 实现 `- (void)plinthMenuSegmentChanged:(NSSegmentedControl *)sender`：
/// 在系统菜单保持打开期间实时把新选中的分段下标回调给当前弹出菜单。
extern "C-unwind" fn menu_segment_changed(
    _this: *mut AnyObject,
    _cmd: Sel,
    sender: *mut AnyObject,
) {
    // SAFETY: 发送者是 `segmented_menu_view` 创建的 `NSSegmentedControl`，在回调期间由 AppKit 持有；
    // 先判空再读取公开只读属性 `selectedSegment`。
    let selected: Option<usize> = unsafe {
        sender.as_ref().and_then(|control| {
            let idx: isize = msg_send![control, selectedSegment];
            usize::try_from(idx).ok()
        })
    };
    let Some(index) = selected else {
        return;
    };
    let Some(ptr) = SEGMENT_ACTION.with(|slot| slot.take()) else {
        return;
    };
    let _restore = SegmentGuard { prev: Some(ptr) };
    // SAFETY: `SEGMENT_ACTION` 由 `popup_menu` 中的 `SegmentGuard` 保护，回调返回或展开前必然清除；
    // 取出时已清空槽位并在 `_restore` 析构时放回，避免重入产生可变引用别名。
    unsafe {
        (*ptr)(index);
    }
}

/// 构建承载标题与原生 `NSSegmentedControl` 的自定义菜单项视图。
///
/// # Safety
///
/// `target` 必须是有效的应用委托，并在主线程上调用。
unsafe fn segmented_menu_view(
    title: &str,
    spec: MenuSegmented<'_>,
    enabled: bool,
    target: &AnyObject,
    font: Option<&AnyObject>,
) -> Option<Retained<AnyObject>> {
    if spec.labels.is_empty() {
        return None;
    }
    let title_ns = ns_string(title)?;
    let label_strings: Vec<_> = spec
        .labels
        .iter()
        .map(|s| ns_string(s))
        .collect::<Option<Vec<_>>>()?;
    let label_ptrs: Vec<*const AnyObject> = label_strings
        .iter()
        .map(|s| (&**s) as *const AnyObject)
        .collect();

    // SAFETY: NSArray、NSTextField、NSColor、NSSegmentedControl、NSView 均为 AppKit/Foundation
    // 公开 API，在主线程调用。所有返回值均判空；类方法返回的自动释放对象经 `Retained::retain`
    // 持有，`alloc`+`initWithFrame:` 返回的 +1 对象由 `Retained::from_raw` 接管。
    unsafe {
        let labels_array: *mut AnyObject = msg_send![
            class!(NSArray),
            arrayWithObjects: label_ptrs.as_ptr(),
            count: label_ptrs.len()
        ];
        if labels_array.is_null() {
            return None;
        }

        let label: *mut AnyObject = msg_send![class!(NSTextField), labelWithString: &*title_ns];
        let label = Retained::retain(label)?;
        if let Some(font) = font {
            let () = msg_send![&*label, setFont: font];
        }
        let color: *mut AnyObject = if enabled {
            msg_send![class!(NSColor), labelColor]
        } else {
            msg_send![class!(NSColor), disabledControlTextColor]
        };
        if let Some(color) = color.as_ref() {
            let () = msg_send![&*label, setTextColor: color];
        }
        let () = msg_send![&*label, sizeToFit];
        let label_frame: CGRect = msg_send![&*label, frame];

        let seg: *mut AnyObject = msg_send![
            class!(NSSegmentedControl),
            segmentedControlWithLabels: labels_array,
            trackingMode: NS_SEGMENT_TRACKING_SELECT_ONE,
            target: target,
            action: Sel::register(MENU_SEGMENT_ACTION)
        ];
        let seg = Retained::retain(seg)?;
        let () = msg_send![&*seg, setSegmentStyle: NS_SEGMENT_STYLE_AUTOMATIC];
        let () = msg_send![&*seg, setControlSize: NS_CONTROL_SIZE_SMALL];
        let () = msg_send![&*seg, setEnabled: enabled];
        if spec.selected < spec.labels.len()
            && let Ok(idx) = isize::try_from(spec.selected)
        {
            let () = msg_send![&*seg, setSelectedSegment: idx];
        }
        let () = msg_send![&*seg, sizeToFit];
        let seg_frame: CGRect = msg_send![&*seg, frame];

        let row_h = SEGMENT_ROW_HEIGHT.max(seg_frame.size.height + 6.0);
        let total_w = (SEGMENT_HORIZONTAL_INSET
            + label_frame.size.width
            + SEGMENT_LABEL_GAP
            + seg_frame.size.width
            + SEGMENT_HORIZONTAL_INSET)
            .ceil();
        let label_y = ((row_h - label_frame.size.height) * 0.5).round();
        let seg_y = ((row_h - seg_frame.size.height) * 0.5).round();
        let seg_x = total_w - SEGMENT_HORIZONTAL_INSET - seg_frame.size.width;

        let () = msg_send![
            &*label,
            setFrame: CGRect::new(
                CGPoint::new(SEGMENT_HORIZONTAL_INSET, label_y),
                label_frame.size
            )
        ];
        let () = msg_send![
            &*seg,
            setFrame: CGRect::new(CGPoint::new(seg_x, seg_y), seg_frame.size)
        ];
        let () = msg_send![&*seg, setAutoresizingMask: NS_VIEW_MIN_X_MARGIN];

        let view: *mut AnyObject = msg_send![class!(NSView), alloc];
        let view: *mut AnyObject = msg_send![
            view,
            initWithFrame: CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(total_w, row_h))
        ];
        let view = Retained::from_raw(view)?;
        let () = msg_send![&*view, setAutoresizingMask: NS_VIEW_WIDTH_SIZABLE];
        let () = msg_send![&*view, addSubview: &*label];
        let () = msg_send![&*view, addSubview: &*seg];
        Some(view)
    }
}

/// 将宽度小于最终菜单宽度的自定义 `NSMenuItem.view` 同步拉宽至 `width`，确保右对齐子控件
/// 始终贴齐菜单右边缘。
///
/// # Safety
///
/// `menu` 必须指向有效的 `NSMenu`，并在主线程上调用。
unsafe fn stretch_custom_menu_views(menu: &AnyObject, width: f64) {
    // SAFETY: 由调用方保证 `menu` 为有效 `NSMenu` 且在主线程调用；`numberOfItems`、`itemAtIndex:`、
    // `view`、`frame` 与 `setFrameSize:` 均为 AppKit 公开 API，返回值判空后再解引用。
    unsafe {
        let count: isize = msg_send![menu, numberOfItems];
        for i in 0..count {
            let item: *mut AnyObject = msg_send![menu, itemAtIndex: i];
            let Some(item) = item.as_ref() else {
                continue;
            };
            let view: *mut AnyObject = msg_send![item, view];
            let Some(view) = view.as_ref() else {
                continue;
            };
            let frame: CGRect = msg_send![view, frame];
            if frame.size.width < width {
                let () = msg_send![view, setFrameSize: CGSize::new(width, frame.size.height)];
            }
        }
    }
}

/// 在窗口上按 `place` 弹出系统菜单，`items` 中的 `None` 表示分隔线。
///
/// 菜单关闭后才返回，选中的项通过 [`super::on_menu_command`] 注册的回调送出；菜单内的分段控件
/// 变动时在菜单保持打开期间实时调用 `on_segment`。返回是否选中了菜单项。
/// 可以在 `winit` 的事件回调中调用（菜单跟踪期间它把事件排队，回调返回后再派发）。
pub fn popup_menu(
    window: &Window,
    items: &[Option<MenuItem<'_>>],
    place: MenuPlace,
    mut on_segment: impl FnMut(usize),
) -> bool {
    let Some(delegate_cls) = AnyClass::get(DELEGATE) else {
        return false;
    };
    super::app_menu::add_method(delegate_cls, MENU_SEGMENT_ACTION, menu_segment_changed);
    let Some(target) = app_delegate() else {
        return false;
    };
    let Some(menu) = new_menu() else {
        return false;
    };
    let raw_cb: *mut (dyn FnMut(usize) + '_) = &mut on_segment;
    // SAFETY: `raw_cb` 仅在下方 `SegmentGuard` 存活期间存入当前线程槽位；守卫在 `popup_menu`
    // 返回或 unwind 前必然恢复旧值，因此槽位中指针不会悬空超过 `on_segment` 的借用期。
    let erased_cb: ErasedSegmentFn =
        unsafe { std::mem::transmute::<*mut (dyn FnMut(usize) + '_), ErasedSegmentFn>(raw_cb) };
    let prev = SEGMENT_ACTION.with(|slot| slot.replace(Some(erased_cb)));
    let _guard = SegmentGuard { prev };
    // SAFETY: `menu` 是刚创建的有效 NSMenu，`fill_menu` 返回的打勾项由它持有；调用方在主线程
    // 上调用（winit 只在主线程派发事件）。
    unsafe {
        if let Some(cls) = AnyClass::get(c"NSAppearance") {
            let can: bool = msg_send![&*menu, respondsToSelector: sel!(setAppearance:)];
            if can {
                let name = if place.dark {
                    "NSAppearanceNameDarkAqua"
                } else {
                    "NSAppearanceNameAqua"
                };
                if let Some(ns_name) = ns_string(name) {
                    let appearance: *mut AnyObject = msg_send![cls, appearanceNamed: &*ns_name];
                    if !appearance.is_null() {
                        let () = msg_send![&*menu, setAppearance: appearance];
                    }
                }
            }
        }
        let checked = fill_menu(&menu, items, &target);
        let positioning = checked
            .as_deref()
            .filter(|_| place.anchor == crate::app::MenuAnchor::Checked);
        let mut at = place.at;
        let () = msg_send![&*menu, setMinimumWidth: place.min_width];
        let size: CGSize = msg_send![&*menu, size];
        stretch_custom_menu_views(&menu, size.width);
        if place.right_aligned {
            at.0 -= size.width;
        }
        if place.anchor == crate::app::MenuAnchor::Above {
            at.1 -= size.height;
        } else if positioning.is_none()
            && let Some((space_below, space_above)) = popup_vertical_space(window, at)
        {
            at.1 = flip_popup_y(at.1, size.height, space_below, space_above);
        }
        pop_up(window, &menu, positioning, at)
    }
}

/// 把 `items` 加进 `menu`，选中时的动作发给 `target`；返回第一个打勾的项。
///
/// # Safety
///
/// `menu` 必须指向有效的 `NSMenu`，`target` 必须是应用委托，并在主线程上调用。
unsafe fn fill_menu(
    menu: &AnyObject,
    items: &[Option<MenuItem<'_>>],
    target: &AnyObject,
) -> Option<Retained<AnyObject>> {
    let action = Sel::register(MENU_ACTION);
    // `setSubtitle:` 从 macOS 14.4 起才有；更早的系统把小字接在标题后面。
    // SAFETY: `instancesRespondToSelector:` 是公开的类方法，只读查询，参数是有效的 selector。
    let subtitles: bool =
        unsafe { msg_send![class!(NSMenuItem), instancesRespondToSelector: sel!(setSubtitle:)] };
    // `sectionHeaderWithTitle:` 从 macOS 14.0 起才有；更早的系统退回普通禁用项。
    // SAFETY: `respondsToSelector:` 为 NSObject 公开类方法，只读查询。
    let section_headers: bool =
        unsafe { msg_send![class!(NSMenuItem), respondsToSelector: sel!(sectionHeaderWithTitle:)] };
    // SAFETY: 在主线程查询当前菜单使用的系统字体与最大标题宽度，用于给带 `detail` 的选项
    // 设置对齐制表位。
    let menu_font = unsafe { menu_font() };
    let detail_tab_x = menu_font.as_deref().and_then(|font| {
        // SAFETY: `font` 为有效的 `NSFont`，且由调用方保证在主线程调用。
        unsafe { detail_tab_location(items, font) }
    });
    let mut checked = None;

    let align_sf_sections = items.iter().flatten().any(|item| item.sf_symbol.is_some())
        && !items.iter().flatten().any(|item| item.icon.is_some());
    let spacer = if align_sf_sections {
        // SAFETY: `spacer_image` 仅构建 14×14 空白模板 NSImage，由调用方保证在主线程调用。
        unsafe { super::desktop_menu::spacer_image() }
    } else {
        None
    };

    // SAFETY: NSMenuItem、NSMenu 的公开 API，由调用方保证 `menu`、`target` 有效且在主线程调用；
    // 菜单项、子菜单加进去以后由菜单持有。
    unsafe {
        for (section_index, section) in items.split(Option::is_none).enumerate() {
            if section_index > 0 {
                add_separator(menu);
            }
            let section_needs_spacer = align_sf_sections
                && !section
                    .iter()
                    .flatten()
                    .any(|item| item.sf_symbol.is_some());
            for item in section.iter().flatten() {
                if item.heading
                    && section_headers
                    && let Some(ns_title) = ns_string(item.title)
                {
                    let header: *mut AnyObject =
                        msg_send![class!(NSMenuItem), sectionHeaderWithTitle: &*ns_title];
                    if let Some(header) = header.as_ref() {
                        let () = msg_send![menu, addItem: header];
                        continue;
                    }
                }
                if let Some(seg_spec) = item.segmented {
                    let Some(entry) = menu_item(item.title, None, "") else {
                        continue;
                    };
                    if let Some(view) = segmented_menu_view(
                        item.title,
                        seg_spec,
                        item.enabled,
                        target,
                        menu_font.as_deref(),
                    ) {
                        let () = msg_send![&*entry, setView: &*view];
                    }
                    let () = msg_send![&*entry, setEnabled: item.enabled];
                    let () = msg_send![menu, addItem: &*entry];
                    continue;
                }
                let parent = !item.submenu.is_empty();
                let detail = item.detail.filter(|_| !parent && item.subtitle.is_none());
                let title = match item.subtitle {
                    Some(subtitle) if !subtitles => format!("{} — {subtitle}", item.title),
                    None => match detail {
                        Some(detail) => format!("{} ({detail})", item.title),
                        None => item.title.to_owned(),
                    },
                    _ => item.title.to_owned(),
                };
                let Some(entry) = menu_item(&title, (!parent).then_some(action), item.key) else {
                    continue;
                };
                if let (Some(detail), Some(font), Some(tab_x)) =
                    (detail, menu_font.as_deref(), detail_tab_x)
                    && let Some(attr) = aligned_attributed_title(item.title, detail, font, tab_x)
                {
                    let () = msg_send![&*entry, setAttributedTitle: &*attr];
                }
                if subtitles && let Some(subtitle) = item.subtitle.and_then(ns_string) {
                    let () = msg_send![&*entry, setSubtitle: &*subtitle];
                }
                if let Some(image) = item.icon.as_ref().and_then(icon_image) {
                    let () = msg_send![&*entry, setImage: &*image];
                } else if let Some(symbol) = item.sf_symbol {
                    if let Some(image) = super::desktop_menu::sf_symbol_image(symbol) {
                        let () = msg_send![&*entry, setImage: &*image];
                    }
                } else if section_needs_spacer && let Some(spacer) = spacer.as_deref() {
                    let () = msg_send![&*entry, setImage: spacer];
                }
                if let Some(tooltip) = item.tooltip.and_then(ns_string) {
                    let () = msg_send![&*entry, setToolTip: &*tooltip];
                }
                let modifiers = if item.alternate {
                    MOD_OPTION
                } else {
                    item.modifiers
                };
                let () = msg_send![&*entry, setKeyEquivalentModifierMask: modifiers];
                if item.alternate {
                    let () = msg_send![&*entry, setAlternate: true];
                }
                let () = msg_send![&*entry, setTag: item.tag];
                let () = msg_send![&*entry, setEnabled: item.enabled];
                // NSControlStateValueOn = 1。
                let () = msg_send![&*entry, setState: isize::from(item.checked)];
                if parent {
                    if let Some(submenu) = new_menu() {
                        fill_menu(&submenu, &item.submenu, target);
                        let () = msg_send![&*entry, setSubmenu: &*submenu];
                    }
                } else {
                    let () = msg_send![&*entry, setTarget: target];
                }
                let () = msg_send![menu, addItem: &*entry];
                if item.checked && checked.is_none() {
                    checked = Some(entry);
                }
            }
        }
    }
    checked
}

/// 把图标转成 NSImage：像素拷贝进一张 sRGB 位图，图片的大小取逻辑尺寸，Retina 屏上按位图的
/// 像素绘制。
///
/// 像素数与宽高不符，或创建失败时返回 `None`。
pub(super) fn icon_image(icon: &MenuIcon<'_>) -> Option<Retained<AnyObject>> {
    let (w, h) = (icon.image.width as usize, icon.image.height as usize);
    if icon.image.pixels.len() != w * h {
        return None;
    }
    let rgb = ns_string("NSDeviceRGBColorSpace")?;

    // SAFETY: NSBitmapImageRep、NSColorSpace、NSImage 的公开 API，返回值先判空再使用。
    // `planes` 为空时位图自己分配 `bytesPerRow × pixelsHigh` 字节，`bitmapData` 指向它，长度
    // 正好是 `w * h * 4`，拷贝完成之前位图一直由 `rep` 持有。`alloc` 加 `init…` 返回 +1 的对象，
    // 交给 `Retained` 管理；换了色彩空间的那张由自动释放池管理，`retain` 一次。
    unsafe {
        let rep: *mut AnyObject = msg_send![class!(NSBitmapImageRep), alloc];
        let planes = std::ptr::null_mut::<*mut u8>();
        let rep: *mut AnyObject = msg_send![
            rep,
            initWithBitmapDataPlanes: planes,
            pixelsWide: w as isize,
            pixelsHigh: h as isize,
            bitsPerSample: 8isize,
            samplesPerPixel: 4isize,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: &*rgb,
            bytesPerRow: (w * 4) as isize,
            bitsPerPixel: 32isize
        ];
        let rep = Retained::from_raw(rep)?;
        let data: *mut u8 = msg_send![&*rep, bitmapData];
        if data.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts_mut(data, w * h * 4);
        for (out, &px) in bytes
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(&icon.image.pixels)
        {
            out.copy_from_slice(&[
                (px >> 16) as u8,
                (px >> 8) as u8,
                px as u8,
                (px >> 24) as u8,
            ]);
        }
        // 图标颜色是 sRGB 的，标注色彩空间后，系统会按显示器换算。
        let srgb: *mut AnyObject = msg_send![class!(NSColorSpace), sRGBColorSpace];
        let rep: *mut AnyObject =
            msg_send![&*rep, bitmapImageRepByRetaggingWithColorSpace: srgb.as_ref()?];
        let rep = Retained::retain(rep)?;

        let (width, height) = icon.size;
        let image: *mut AnyObject = msg_send![class!(NSImage), alloc];
        let image: *mut AnyObject = msg_send![
            image,
            initWithSize: CGSize::new(f64::from(width), f64::from(height))
        ];
        let image = Retained::from_raw(image)?;
        let () = msg_send![&*image, addRepresentation: &*rep];
        Some(image)
    }
}

/// 创建一个空菜单；菜单项是否可用由调用方决定，不让 `AppKit` 沿响应链推断。
///
/// 须在主线程上调用。
pub(super) fn new_menu() -> Option<Retained<AnyObject>> {
    // SAFETY: NSMenu 的公开 API；`alloc` 加 `init` 返回 +1 的对象，交给 `Retained` 管理。
    unsafe {
        let menu: *mut AnyObject = msg_send![class!(NSMenu), alloc];
        let menu: *mut AnyObject = msg_send![menu, init];
        let menu = Retained::from_raw(menu)?;
        let () = msg_send![&*menu, setAutoenablesItems: false];
        Some(menu)
    }
}

/// 创建一个菜单项；`action` 为 `None` 时选中该项不发送任何动作（说明文字、带子菜单的项）。
///
/// `title` 或 `key` 无法转成 `NSString` 时返回 `None`。
pub(super) fn menu_item(
    title: &str,
    action: Option<Sel>,
    key: &str,
) -> Option<Retained<AnyObject>> {
    let (title, key) = (ns_string(title)?, ns_string(key)?);
    // SAFETY: NSMenuItem 的公开 API；`alloc` 加 `init…` 返回 +1 的对象，交给 `Retained` 管理；
    // `title`、`key` 是有效的 NSString，在调用期间存活；动作可以为空（空 selector）。
    unsafe {
        let item: *mut AnyObject = msg_send![class!(NSMenuItem), alloc];
        let item: *mut AnyObject = msg_send![
            item,
            initWithTitle: &*title,
            action: action,
            keyEquivalent: &*key
        ];
        Retained::from_raw(item)
    }
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSFontAttributeName: &'static AnyObject;
    static NSParagraphStyleAttributeName: &'static AnyObject;
}

/// 同一菜单中两栏文字之间保留的最小间距（AppKit 点）。
const DETAIL_TAB_GAP: f64 = 16.0;

/// 返回当前系统菜单默认字号对应的 `NSFont`。
///
/// # Safety
///
/// 须在主线程调用。
unsafe fn menu_font() -> Option<Retained<AnyObject>> {
    // SAFETY: `NSFont menuFontOfSize:` 为 AppKit 公开 API，传入 `0.0` 返回系统默认菜单字体。
    unsafe {
        let font: *mut AnyObject = msg_send![class!(NSFont), menuFontOfSize: 0.0_f64];
        Retained::retain(font)
    }
}

/// 用系统菜单字体测量 `text` 的绘制宽度（AppKit 点）。
///
/// # Safety
///
/// `attrs` 必须是有效的 `NSDictionary`，并在主线程上调用。
unsafe fn measure_menu_title(text: &str, attrs: &AnyObject) -> f64 {
    let Some(title) = ns_string(text) else {
        return 0.0;
    };
    // SAFETY: `sizeWithAttributes:` 为 AppKit NSString 分类公开方法，`attrs` 有效。
    unsafe {
        let size: CGSize = msg_send![&*title, sizeWithAttributes: attrs];
        size.width
    }
}

/// 扫描带 `detail` 的菜单项，返回使第二栏左对齐的制表位 `x` 位置（AppKit 点）。
///
/// # Safety
///
/// `font` 必须是有效的 `NSFont`，并在主线程上调用。
unsafe fn detail_tab_location(items: &[Option<MenuItem<'_>>], font: &AnyObject) -> Option<f64> {
    let has_detail = items
        .iter()
        .flatten()
        .any(|item| item.detail.is_some() && item.subtitle.is_none() && item.submenu.is_empty());
    if !has_detail {
        return None;
    }
    // SAFETY: `dictionaryWithObject:forKey:` 与 `measure_menu_title` 在主线程执行且参数有效；
    // 不设置前景色以保留系统浅/深色与选中高亮白色文字。
    unsafe {
        let attrs: *mut AnyObject = msg_send![
            class!(NSDictionary),
            dictionaryWithObject: font,
            forKey: NSFontAttributeName
        ];
        let attrs = attrs.as_ref()?;
        let mut max_w = 0.0_f64;
        for item in items.iter().flatten() {
            if item.detail.is_some() && item.subtitle.is_none() && item.submenu.is_empty() {
                max_w = max_w.max(measure_menu_title(item.title, attrs));
            }
        }
        Some(max_w.ceil() + DETAIL_TAB_GAP)
    }
}

/// 生成 `{title}\t{detail}` 的 `NSAttributedString`，将第一处制表位设为 `tab_x`。
///
/// # Safety
///
/// `font` 必须是有效的 `NSFont`，并在主线程上调用。
unsafe fn aligned_attributed_title(
    title: &str,
    detail: &str,
    font: &AnyObject,
    tab_x: f64,
) -> Option<Retained<AnyObject>> {
    let combined = format!("{title}\t{detail}");
    let text = ns_string(&combined)?;
    // SAFETY: NSTextTab、NSMutableParagraphStyle、NSArray、NSMutableDictionary、NSAttributedString
    // 均为 Foundation/AppKit 公开 API；不指定前景色以便系统自动处理普通态与高亮态配色。
    unsafe {
        let empty_opts: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
        let tab: *mut AnyObject = msg_send![class!(NSTextTab), alloc];
        let tab: *mut AnyObject = msg_send![
            tab,
            initWithTextAlignment: 0_isize,
            location: tab_x,
            options: empty_opts
        ];
        let tab = Retained::from_raw(tab)?;

        let tabs: *mut AnyObject = msg_send![class!(NSArray), arrayWithObject: &*tab];
        let style: *mut AnyObject = msg_send![class!(NSMutableParagraphStyle), alloc];
        let style: *mut AnyObject = msg_send![style, init];
        let style = Retained::from_raw(style)?;
        let () = msg_send![&*style, setTabStops: tabs];

        let attrs: *mut AnyObject = msg_send![class!(NSMutableDictionary), dictionary];
        let attrs = attrs.as_ref()?;
        let () = msg_send![attrs, setObject: font, forKey: NSFontAttributeName];
        let () = msg_send![attrs, setObject: &*style, forKey: NSParagraphStyleAttributeName];

        let attr: *mut AnyObject = msg_send![class!(NSAttributedString), alloc];
        let attr: *mut AnyObject = msg_send![attr, initWithString: &*text, attributes: attrs];
        Retained::from_raw(attr)
    }
}

/// 在菜单末尾加一条分隔线。
///
/// # Safety
///
/// `menu` 必须指向有效的 NSMenu，并在主线程上调用。
pub(super) unsafe fn add_separator(menu: &AnyObject) {
    // SAFETY: 由调用方保证 `menu` 是 NSMenu；`separatorItem` 返回自动释放的对象，加进菜单后由
    // 菜单持有。
    unsafe {
        let separator: *mut AnyObject = msg_send![class!(NSMenuItem), separatorItem];
        if let Some(separator) = separator.as_ref() {
            let () = msg_send![menu, addItem: separator];
        }
    }
}

/// 计算菜单触发点 `at`（翻转视图逻辑坐标）相对所在屏幕可见区域底部与顶部的可用空间。
///
/// # Safety
///
/// 必须在主线程调用。`window` 须仍有效；内部使用的 `NSView`/`NSWindow`/`NSScreen` 选择子均为只读查询。
unsafe fn popup_vertical_space(window: &Window, at: (f64, f64)) -> Option<(f64, f64)> {
    let view = ns_view(window)?;
    // SAFETY: `view` 来自仍然存活的窗口；`window`/`screen`/`mainScreen`/`visibleFrame` 与坐标转换
    // 选择子均由 `AppKit` 在主线程安全执行，且空指针在解引用前已检查。
    unsafe {
        let ns_window: *mut AnyObject = msg_send![view, window];
        let ns_win = ns_window.as_ref()?;
        let mut screen: *mut AnyObject = msg_send![ns_win, screen];
        if screen.is_null() {
            screen = msg_send![class!(NSScreen), mainScreen];
        }
        let screen_ref = screen.as_ref()?;
        let in_win: CGPoint = msg_send![
            view,
            convertPoint: CGPoint::new(at.0, at.1),
            toView: std::ptr::null::<AnyObject>()
        ];
        let on_screen: CGPoint = msg_send![ns_win, convertPointToScreen: in_win];
        let visible: CGRect = msg_send![screen_ref, visibleFrame];
        let space_below = (on_screen.y - visible.origin.y - MENU_EDGE_MARGIN).max(0.0);
        let space_above =
            (visible.origin.y + visible.size.height - on_screen.y - MENU_EDGE_MARGIN).max(0.0);
        Some((space_below, space_above))
    }
}

/// 在窗口的 `at`（逻辑坐标，左上角为原点）处弹出菜单：`positioning` 项的左上角对准 `at`，
/// 为 `None` 时对准菜单的左上角；菜单关闭后才返回。
///
/// 返回是否弹出了菜单；无法取得窗口句柄时返回 `false`。
///
/// # Safety
///
/// `menu` 必须指向有效的 `NSMenu`，`positioning` 必须是其中的一项（或 `None`），并在主线程上调用。
pub(super) unsafe fn pop_up(
    window: &Window,
    menu: &AnyObject,
    positioning: Option<&AnyObject>,
    (x, y): (f64, f64),
) -> bool {
    let Some(view) = ns_view(window) else {
        return false;
    };

    // SAFETY: 由调用方保证 `menu` 和 `positioning` 有效（`positioning` 为菜单中的一项或空）；
    // 视图来自仍然存活的 winit 窗口，该视图是翻转的（左上角为原点），逻辑坐标可以直接使用；
    // 本函数只在主线程调用，满足 AppKit 的线程要求。
    unsafe {
        msg_send![
            menu,
            popUpMenuPositioningItem: positioning,
            atLocation: CGPoint::new(x, y),
            inView: view
        ]
    }
}

/// 提示框上的一个按钮。
pub struct AlertButton<'a> {
    /// 按钮标题。
    pub title: &'a str,
    /// 快捷键及其修饰键（`NSEventModifierFlags`）；`None` 表示使用系统默认：第一个按钮是 ↩。
    pub key: Option<(&'a str, usize)>,
    /// 是否为危险操作；是时系统画成红字（macOS 11 起）。
    pub destructive: bool,
}

/// 在窗口上弹出提示框（sheet）。
///
/// `message` 是粗体的主句，`detail` 是下方的小字（空串不显示），按钮从右向左排列（第一个是默认
/// 按钮，按 ↩ 触发）。`suppression` 是按钮上方勾选框的文字（例如「不再询问」）和一开始是否勾上，
/// 为 `None` 时没有勾选框。立即返回；点击按钮后以按钮序号（从 0 起）和勾选框是否勾选调用 `done`。
/// 窗口上已挂着面板或提示框时不弹出，返回 `false`。
pub fn alert(
    window: &Window,
    message: &str,
    detail: &str,
    buttons: &[AlertButton<'_>],
    suppression: Option<(&str, bool)>,
    done: impl Fn(usize, bool) + 'static,
) -> bool {
    let Some(ns_window) = ns_window(window) else {
        return false;
    };

    // SAFETY: NSAlert、NSButton 的公开 API，在主线程上调用。`alloc` + `init` 返回 +1 的 NSAlert，
    // 交给完成回调持有，回调用完连同 block 一起释放。`setHasDestructiveAction:` 是 macOS 11
    // 才存在的，先检查再发送。block 签名与 `void (^)(NSModalResponse)` 一致。
    unsafe {
        let sheet: *mut AnyObject = msg_send![ns_window, attachedSheet];
        if !sheet.is_null() {
            return false;
        }

        let alert: *mut AnyObject = msg_send![class!(NSAlert), alloc];
        let alert: *mut AnyObject = msg_send![alert, init];
        let Some(alert) = Retained::from_raw(alert) else {
            return false;
        };

        if let Some(text) = ns_string(message) {
            let () = msg_send![&*alert, setMessageText: &*text];
        }
        if let Some(text) = ns_string(detail) {
            let () = msg_send![&*alert, setInformativeText: &*text];
        }
        // 程序不是 .app 包时，系统按英文显示勾选框，因此显式设置当前界面语言的文字。
        if let Some((text, checked)) = suppression
            && let Some(text) = ns_string(text)
        {
            let () = msg_send![&*alert, setShowsSuppressionButton: true];
            let checkbox: *mut AnyObject = msg_send![&*alert, suppressionButton];
            if let Some(checkbox) = checkbox.as_ref() {
                let () = msg_send![checkbox, setTitle: &*text];
                // NSControlStateValueOn = 1。
                let () = msg_send![checkbox, setState: isize::from(checked)];
            }
        }

        for spec in buttons {
            let Some(title) = ns_string(spec.title) else {
                continue;
            };
            let button: *mut AnyObject = msg_send![&*alert, addButtonWithTitle: &*title];
            let Some(button) = button.as_ref() else {
                continue;
            };

            if spec.destructive {
                let destructive = sel!(setHasDestructiveAction:);
                let can: bool = msg_send![button, respondsToSelector: destructive];
                if can {
                    let () = msg_send![button, setHasDestructiveAction: true];
                }
            }
            if let Some((key, modifiers)) = spec.key
                && let Some(key) = ns_string(key)
            {
                let () = msg_send![button, setKeyEquivalent: &*key];
                let () = msg_send![button, setKeyEquivalentModifierMask: modifiers];
            }
        }

        let keep = alert.clone();
        let handler = RcBlock::new(move |response: isize| {
            // 没有勾选框时 `suppressionButton` 仍然存在，只是不显示，读出的状态总是未勾选。
            // NSControlStateValueOn = 1。
            let checkbox: *mut AnyObject = msg_send![&*keep, suppressionButton];
            let checked = checkbox.as_ref().is_some_and(|checkbox| {
                let state: isize = msg_send![checkbox, state];
                state == 1
            });
            // NSAlertFirstButtonReturn = 1000，后续按钮依次加 1。
            if let Ok(index) = usize::try_from(response - 1000) {
                done(index, checked);
            }
        });
        let () = msg_send![
            &*alert,
            beginSheetModalForWindow: ns_window,
            completionHandler: &*handler
        ];
    }

    true
}

/// 把 `stroke` 转成菜单项的快捷键：AppKit 的键字符和修饰键位。
///
/// 无法表示的键（如小键盘键）返回 `None`。
pub fn key_equivalent(stroke: crate::keymap::Stroke) -> Option<(String, usize)> {
    use crate::keymap::{KeyCode, Mods};

    // 功能键使用 AppKit 定义在 Unicode 私有区的字符（如 `NSUpArrowFunctionKey` 为 U+F700）。
    let key: char = match stroke.key {
        KeyCode::Char(c) => c,
        KeyCode::Numpad(_) | KeyCode::Tap => return None,
        KeyCode::F(n) => char::from_u32(0xF704 + u32::from(n) - 1)?,
        KeyCode::Enter => '\r',
        KeyCode::Backspace => '\u{8}',
        KeyCode::Delete => '\u{F728}',
        KeyCode::Tab => '\t',
        KeyCode::Space => ' ',
        KeyCode::Escape => '\u{1b}',
        KeyCode::Up => '\u{F700}',
        KeyCode::Down => '\u{F701}',
        KeyCode::Left => '\u{F702}',
        KeyCode::Right => '\u{F703}',
        KeyCode::PageUp => '\u{F72C}',
        KeyCode::PageDown => '\u{F72D}',
        KeyCode::Home => '\u{F729}',
        KeyCode::End => '\u{F72B}',
        KeyCode::Insert => '\u{F727}',
    };
    let mut mods = 0;
    for (bit, mask) in [
        (Mods::CTRL, MOD_CONTROL),
        (Mods::SHIFT, MOD_SHIFT),
        (Mods::ALT, MOD_OPTION),
        (Mods::META, MOD_COMMAND),
    ] {
        if stroke.mods.has(bit) {
            mods |= mask;
        }
    }
    Some((key.to_string(), mods))
}

#[cfg(test)]
mod tests;
