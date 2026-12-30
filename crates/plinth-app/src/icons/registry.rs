//! 图标来源与扩展可用的稳定名称。所有内置字形均使用 CPUI 的原生几何。

use std::cell::Cell;

use cpui_icons::IconName;
use plinth_render::{Color, Frame, Rect};

use super::{STROKE, native};

thread_local! {
    static EMPHASIZED: Cell<bool> = const { Cell::new(false) };
}

/// Selected actions retain the same silhouette at a slightly heavier stroke.
pub fn with_emphasized<R>(emphasized: bool, f: impl FnOnce() -> R) -> R {
    EMPHASIZED.with(|cell| {
        let prev = cell.replace(emphasized);
        let result = f();
        cell.set(prev);
        result
    })
}

macro_rules! icon_table {
    ($( $variant:ident => $slug:literal = $native:ident ),* $(,)?) => {
        #[allow(dead_code, reason = "retained for cross-platform or future callers")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum UiIcon { $( $variant, )* }

        impl UiIcon {
            #[cfg(test)]
            const ALL: &'static [Self] = &[ $(Self::$variant),* ];

            #[cfg_attr(
                target_arch = "wasm32",
                allow(dead_code, reason = "used by desktop extension panel groups")
            )]
            pub fn from_slug(slug: &str) -> Option<Self> {
                match slug {
                    $( $slug => Some(Self::$variant), )*
                    _ => None,
                }
            }

            fn slug(self) -> &'static str {
                match self {
                    $( Self::$variant => $slug, )*
                }
            }

            fn glyph(self) -> IconName {
                match self {
                    $( Self::$variant => IconName::$native, )*
                }
            }
        }
    };
}

icon_table! {
    AlignLeft => "align-left" = AlignLeft,
    ArrowDown => "arrow-down" = ArrowDown,
    ArrowDownLeft => "arrow-down-left" = ArrowDownLeft,
    ArrowLeft => "arrow-left" = ArrowLeft,
    ArrowLeftRight => "arrow-left-right" = ArrowLeftRight,
    ArrowRight => "arrow-right" = ArrowRight,
    ArrowUp => "arrow-up" = ArrowUp,
    ArrowUpRight => "arrow-up-right" = ArrowUpRight,
    ArrowUpNarrowWide => "arrow-up-narrow-wide" = Sort,
    Binary => "binary" = FileBinary,
    Bold => "bold" = Bold,
    Bookmark => "bookmark" = Bookmark,
    Box => "box" = Package,
    Braces => "braces" = Braces,
    Brackets => "brackets" = Brackets,
    Callout => "callout" = Callout,
    Calendar => "calendar" = Calendar,
    Certificate => "certificate" = Award,
    CheckCircle => "check-circle" = Success,
    ChevronsDownUp => "chevrons-down-up" = CollapseAll,
    ChevronsUpDown => "chevrons-up-down" = ExpandAll,
    Clipboard => "clipboard" = Clipboard,
    CloseCircle => "close-circle" = Error,
    Cloud => "cloud" = Cloud,
    Code => "code" = AngleBrackets,
    CodeXml => "code-xml" = Code,
    CollapseRows => "collapse-rows" = CollapseAll,
    Columns2 => "columns-2" = SplitView,
    Command => "command" = Prompt,
    ComposeNew => "compose-new" = Edit,
    Contrast => "contrast" = Contrast,
    Copy => "copy" = Copy,
    CornerDownLeft => "corner-down-left" = ReturnKey,
    Crosshair => "crosshair" = Locate,
    Cube => "cube" = Cube,
    Database => "database" = Database,
    Divider => "divider" = Divider,
    Download => "download" = Download,
    Ellipsis => "ellipsis" = More,
    Eraser => "eraser" = Eraser,
    ExpandRows => "expand-rows" = ExpandAll,
    ExternalLink => "external-link" = ExternalLink,
    Eye => "eye" = Eye,
    FileCode => "file-code" = FileCode,
    FileMusic => "file-music" = FileAudio,
    FilePlus => "file-plus" = FilePlus,
    FileSliders => "file-sliders" = FileConfig,
    FileSpreadsheet => "file-spreadsheet" = Table,
    FileText => "file-text" = FileText,
    FileVideo => "file-video" = FileVideo,
    FileX => "file-x" = IgnoredFiles,
    FileZip => "file-zip" = FileArchive,
    Files => "files" = Files,
    FlatList => "flat-list" = Files,
    Folder => "folder" = Folder,
    FolderOpen => "folder-open" = FolderOpen,
    FolderPlus => "folder-plus" = FolderPlus,
    FolderTree => "folder-tree" = ListTree,
    Folders => "folders" = Folders,
    Font => "font" = Font,
    Fullscreen => "fullscreen" = Expand,
    FullscreenExit => "fullscreen-exit" = Shrink,
    Funnel => "funnel" = Filter,
    GitBranch => "git-branch" = GitBranch,
    Globe => "globe" = Globe,
    GripVertical => "grip-vertical" = GripVertical,
    Hash => "hash" = Hash,
    Heading1 => "heading-1" = Heading1,
    Heading2 => "heading-2" = Heading2,
    Heading3 => "heading-3" = Heading3,
    Highlighter => "highlighter" = Highlight,
    History => "history" = History,
    Home => "home" = Home,
    Image => "image" = Image,
    Info => "info" = Info,
    Italic => "italic" = Italic,
    Key => "key" = Key,
    Keyboard => "keyboard" = Keyboard,
    LayoutBottom => "layout-bottom" = PanelBottom,
    LayoutList => "layout-list" = TableOfContents,
    LayoutRight => "layout-right" = PanelRight,
    LayoutTop => "layout-top" = PanelBottom,
    Link => "link" = Link,
    List => "list" = List,
    ListFilter => "list-filter" = Settings,
    ListOrdered => "list-ordered" = ListOrdered,
    ListTree => "list-tree" = ListTree,
    ListX => "list-x" = ClearResults,
    Lock => "lock" = Lock,
    LockOpen => "lock-open" = Unlock,
    Markdown => "markdown" = FileText,
    Menu => "menu" = Menu,
    Minus => "minus" = Minus,
    NestedList => "nested-list" = ListTree,
    Notebook => "notebook" = Folders,
    Outline => "outline" = TableOfContents,
    Package => "package" = Package,
    Palette => "palette" = Palette,
    PanelLeft => "panel-left" = Sidebar,
    Paperclip => "paperclip" = Paperclip,
    Pencil => "pencil" = Edit,
    Pin => "pin" = Pin,
    Plus => "plus" = Plus,
    Printer => "printer" = Printer,
    Puzzle => "puzzle" = Modules,
    Quote => "quote" = Quote,
    Radiobox => "radiobox" = Circle,
    Redo2 => "redo-2" = Redo,
    RefreshCw => "refresh-cw" = Refresh,
    Regex => "regex" = Regex,
    Related => "related" = Link,
    Replace => "replace" = Replace,
    ReplaceAll => "replace-all" = ReplaceAll,
    Rows2 => "rows-2" = SplitView,
    Save => "save" = Save,
    Scissors => "scissors" = Scissors,
    Search => "search" = Search,
    Settings => "settings" = Gear,
    ShareExport => "share-export" = Share,
    SidebarRightClose => "sidebar-right-close" = PanelRight,
    SidebarRightOpen => "sidebar-right-open" = PanelRightCollapsed,
    SingleColumn => "single-column" = SingleColumn,
    ChevronUpDown => "chevron-up-down" = ChevronUpDown,
    SidebarClose => "sidebar-close" = Sidebar,
    SidebarOpen => "sidebar-open" = SidebarCollapsed,
    Sigma => "sigma" = Sigma,
    Sliders => "sliders" = Settings,
    SortLines => "sort-lines" = Sort,
    SquareCheck => "square-check" = SquareCheck,
    SquareChevronRight => "square-chevron-right" = Details,
    SquareTerminal => "square-terminal" = Terminal,
    Strikethrough => "strikethrough" = Strikethrough,
    Table => "table" = Table,
    TableProperties => "table-properties" = KeyValue,
    Tags => "tags" = Tag,
    Teacup => "teacup" = Coffee,
    Terminal => "terminal" = Terminal,
    Trash2 => "trash-2" = Trash,
    Underline => "underline" = Underline,
    Undo2 => "undo-2" = Undo,
    Upload => "upload" = Upload,
    Warning => "warning" = Warning,
    Workflow => "workflow" = Diagram,
    WorkspaceGrid => "workspace-grid" = Modules,
    WorkspacePlus => "workspace-plus" = FolderPlus,
    X => "x" = Close,
    ZoomIn => "zoom-in" = ZoomIn,
    ZoomOut => "zoom-out" = ZoomOut,
}

/// Draw with the surrounding control’s emphasis.
pub fn draw(
    frame: &mut Frame<'_>,
    icon: UiIcon,
    center: (f32, f32),
    size: f32,
    color: Color,
    clip: Rect,
) {
    draw_variant(
        frame,
        icon,
        center,
        size,
        EMPHASIZED.with(Cell::get),
        color,
        clip,
    );
}

pub fn draw_variant(
    frame: &mut Frame<'_>,
    icon: UiIcon,
    center: (f32, f32),
    size: f32,
    emphasized: bool,
    color: Color,
    clip: Rect,
) {
    if super::theme::draw(frame, icon.slug(), center, size, color, clip) {
        return;
    }
    let width = STROKE + if emphasized { 0.15 } else { 0.0 };
    if matches!(
        icon,
        UiIcon::ChevronsDownUp | UiIcon::CollapseRows | UiIcon::ChevronsUpDown | UiIcon::ExpandRows
    ) {
        let (cx, cy) = center;
        let w = size * 0.22;
        let h = size * 0.16;
        let gap = size * 0.09;
        let lines = match icon {
            UiIcon::ChevronsDownUp | UiIcon::CollapseRows => [
                plinth_render::Stroke::Line(cx - w, cy - gap - h, cx, cy - gap),
                plinth_render::Stroke::Line(cx, cy - gap, cx + w, cy - gap - h),
                plinth_render::Stroke::Line(cx - w, cy + gap + h, cx, cy + gap),
                plinth_render::Stroke::Line(cx, cy + gap, cx + w, cy + gap + h),
            ],
            _ => [
                plinth_render::Stroke::Line(cx - w, cy - gap, cx, cy - gap - h),
                plinth_render::Stroke::Line(cx, cy - gap - h, cx + w, cy - gap),
                plinth_render::Stroke::Line(cx - w, cy + gap, cx, cy + gap + h),
                plinth_render::Stroke::Line(cx, cy + gap + h, cx + w, cy + gap),
            ],
        };
        frame.stroke(&lines, width, color, clip);
        return;
    }
    // CPUI 提供左右分栏和底部面板，复用同一字形表示上下分栏和顶部面板。
    let degrees = match icon {
        UiIcon::Rows2 => 90.0,
        UiIcon::LayoutTop => 180.0,
        _ => 0.0,
    };
    native::draw_turned(
        frame,
        (icon.glyph(), degrees),
        center,
        size,
        width,
        color,
        clip,
    );
}

pub fn draw_semantic(
    frame: &mut Frame<'_>,
    icon: UiIcon,
    center: (f32, f32),
    size: f32,
    color: Color,
    clip: Rect,
) {
    draw_variant(frame, icon, center, size, true, color, clip);
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_render::Renderer;

    #[test]
    fn all_bundled_icons_render_non_empty_pixels() {
        let bg = Color::hex(0x101216);
        let fg = Color::hex(0xf4f6fa);
        for scale in [1.0, 2.0] {
            let mut renderer =
                Renderer::offscreen(32.0, 32.0, scale, bg, None, None).expect("offscreen");
            for emphasized in [false, true] {
                for &icon in UiIcon::ALL {
                    renderer.invalidate();
                    renderer.draw(|frame| {
                        draw_variant(
                            frame,
                            icon,
                            (16.0, 16.0),
                            16.0,
                            emphasized,
                            fg,
                            frame.bounds(),
                        );
                    });
                    let image = renderer.image().expect("offscreen image");
                    let bg_px = image.pixels[0];
                    let painted = image.pixels.iter().filter(|&&px| px != bg_px).count();
                    assert!(
                        painted > 0,
                        "bundled icon {icon:?} (emphasized={emphasized}) produced zero non-background pixels"
                    );
                }
            }
        }
    }

    #[test]
    fn panel_group_icon_whitelist_resolves_to_bundled_icons() {
        for &slug in plinth_config::plugin::keys::PANEL_GROUP_ICONS {
            assert!(
                UiIcon::from_slug(slug).is_some(),
                "PANEL_GROUP_ICONS entry {slug:?} has no matching UiIcon"
            );
        }
        assert!(UiIcon::from_slug("does-not-exist").is_none());
    }
}
