//! Typed bundled SVG icon registry (`MingCute` v1.60, Apache-2.0 License, plus Plinth-authored
//! search glyphs `regex`, `replace`, `replace-all`).
//!
//! Every [`UiIcon`] embeds both `regular/` (outline) and `filled/` variants and resolves lazily per
//! [`IconStyle`] choice (`Smart`, `Regular`, `Filled`) before rendering through `plinth_render`.

use std::cell::Cell;
use std::sync::LazyLock;

use plinth_config::IconStyle;
use plinth_render::{Color, Frame, Rect};

use super::svg::SvgIcon;

thread_local! {
    static ICON_STYLE: Cell<IconStyle> = const { Cell::new(IconStyle::Smart) };
    static EMPHASIZED: Cell<bool> = const { Cell::new(false) };
}

/// Sets the active icon style used for subsequent icon draws on the current UI thread.
pub fn set_style(style: IconStyle) {
    ICON_STYLE.with(|cell| cell.set(style));
}

/// Runs `f` with the emphasized (active/selected/toggled) icon flag temporarily set.
///
/// In [`IconStyle::Smart`] mode, emphasized draws resolve to filled `MingCute` variants.
pub fn with_emphasized<R>(emphasized: bool, f: impl FnOnce() -> R) -> R {
    EMPHASIZED.with(|cell| {
        let prev = cell.replace(emphasized);
        let result = f();
        cell.set(prev);
        result
    })
}

#[inline]
fn use_filled_variant(semantic_filled: bool) -> bool {
    match ICON_STYLE.with(Cell::get) {
        IconStyle::Smart => semantic_filled || EMPHASIZED.with(Cell::get),
        IconStyle::Regular => false,
        IconStyle::Filled => true,
    }
}

/// Canonical bundled SVG UI icons (`crates/plinth-app/assets/icons/{regular,filled}/<name>.svg`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiIcon {
    AlignLeft,
    ArrowDown,
    ArrowLeft,
    ArrowLeftRight,
    ArrowRight,
    ArrowUp,
    ArrowUpNarrowWide,
    Binary,
    Bold,
    Bookmark,
    Box,
    Braces,
    Brackets,
    Calendar,
    Certificate,
    CheckCircle,
    ChevronsDownUp,
    ChevronsUpDown,
    Clipboard,
    CloseCircle,
    Cloud,
    Code,
    CodeXml,
    Columns2,
    Command,
    ComposeNew,
    Contrast,
    Copy,
    CornerDownLeft,
    Crosshair,
    Cube,
    Database,
    Download,
    Ellipsis,
    Eraser,
    ExternalLink,
    Eye,
    FileCode,
    FileMusic,
    FilePlus,
    FileSpreadsheet,
    FileText,
    FileVideo,
    FileX,
    FileZip,
    Files,
    Folder,
    FolderOpen,
    FolderPlus,
    FolderTree,
    Folders,
    Font,
    Fullscreen,
    FullscreenExit,
    Funnel,
    GitBranch,
    Globe,
    Hash,
    Heading1,
    Heading2,
    Heading3,
    Highlighter,
    Home,
    Image,
    Info,
    Italic,
    Key,
    Keyboard,
    LayoutBottom,
    LayoutList,
    LayoutRight,
    LayoutTop,
    Link,
    List,
    ListOrdered,
    ListTree,
    ListX,
    Lock,
    LockOpen,
    Markdown,
    Menu,
    Minus,
    Package,
    PanelLeft,
    Paperclip,
    Pencil,
    Pin,
    Plus,
    Printer,
    Puzzle,
    Quote,
    Radiobox,
    Redo2,
    RefreshCw,
    Regex,
    Replace,
    ReplaceAll,
    Rows2,
    Scissors,
    Search,
    Settings,
    SidebarClose,
    SidebarOpen,
    Sigma,
    SquareCheck,
    SquareChevronRight,
    SquareTerminal,
    Strikethrough,
    Table,
    Teacup,
    Terminal,
    Trash2,
    Underline,
    Undo2,
    Upload,
    Warning,
    Workflow,
    X,
    ZoomIn,
    ZoomOut,
}

macro_rules! icon_table {
    ($( $variant:ident => $file:literal ),* $(,)?) => {
        impl UiIcon {
            #[cfg(test)]
            const ALL: &'static [Self] = &[ $(Self::$variant),* ];

            fn parsed(self, filled: bool) -> &'static SvgIcon {
                match self {
                    $(
                        Self::$variant => {
                            if filled {
                                static ICON_FILLED: LazyLock<SvgIcon> = LazyLock::new(|| {
                                    SvgIcon::parse(include_str!(concat!(
                                        "../../assets/icons/filled/",
                                        $file,
                                        ".svg"
                                    )))
                                    .expect(concat!(
                                        "bundled filled SVG must parse: ",
                                        $file,
                                        ".svg"
                                    ))
                                });
                                &ICON_FILLED
                            } else {
                                static ICON_REGULAR: LazyLock<SvgIcon> = LazyLock::new(|| {
                                    SvgIcon::parse(include_str!(concat!(
                                        "../../assets/icons/regular/",
                                        $file,
                                        ".svg"
                                    )))
                                    .expect(concat!(
                                        "bundled regular SVG must parse: ",
                                        $file,
                                        ".svg"
                                    ))
                                });
                                &ICON_REGULAR
                            }
                        }
                    )*
                }
            }
        }
    };
}

icon_table! {
    AlignLeft => "align-left",
    ArrowDown => "arrow-down",
    ArrowLeft => "arrow-left",
    ArrowLeftRight => "arrow-left-right",
    ArrowRight => "arrow-right",
    ArrowUp => "arrow-up",
    ArrowUpNarrowWide => "arrow-up-narrow-wide",
    Binary => "binary",
    Bold => "bold",
    Bookmark => "bookmark",
    Box => "box",
    Braces => "braces",
    Brackets => "brackets",
    Calendar => "calendar",
    Certificate => "certificate",
    CheckCircle => "check-circle",
    ChevronsDownUp => "chevrons-down-up",
    ChevronsUpDown => "chevrons-up-down",
    Clipboard => "clipboard",
    CloseCircle => "close-circle",
    Cloud => "cloud",
    Code => "code",
    CodeXml => "code-xml",
    Columns2 => "columns-2",
    Command => "command",
    ComposeNew => "compose-new",
    Contrast => "contrast",
    Copy => "copy",
    CornerDownLeft => "corner-down-left",
    Crosshair => "crosshair",
    Cube => "cube",
    Database => "database",
    Download => "download",
    Ellipsis => "ellipsis",
    Eraser => "eraser",
    ExternalLink => "external-link",
    Eye => "eye",
    FileCode => "file-code",
    FileMusic => "file-music",
    FilePlus => "file-plus",
    FileSpreadsheet => "file-spreadsheet",
    FileText => "file-text",
    FileVideo => "file-video",
    FileX => "file-x",
    FileZip => "file-zip",
    Files => "files",
    Folder => "folder",
    FolderOpen => "folder-open",
    FolderPlus => "folder-plus",
    FolderTree => "folder-tree",
    Folders => "folders",
    Font => "font",
    Fullscreen => "fullscreen",
    FullscreenExit => "fullscreen-exit",
    Funnel => "funnel",
    GitBranch => "git-branch",
    Globe => "globe",
    Hash => "hash",
    Heading1 => "heading-1",
    Heading2 => "heading-2",
    Heading3 => "heading-3",
    Highlighter => "highlighter",
    Home => "home",
    Image => "image",
    Info => "info",
    Italic => "italic",
    Key => "key",
    Keyboard => "keyboard",
    LayoutBottom => "layout-bottom",
    LayoutList => "layout-list",
    LayoutRight => "layout-right",
    LayoutTop => "layout-top",
    Link => "link",
    List => "list",
    ListOrdered => "list-ordered",
    ListTree => "list-tree",
    ListX => "list-x",
    Lock => "lock",
    LockOpen => "lock-open",
    Markdown => "markdown",
    Menu => "menu",
    Minus => "minus",
    Package => "package",
    PanelLeft => "panel-left",
    Paperclip => "paperclip",
    Pencil => "pencil",
    Pin => "pin",
    Plus => "plus",
    Printer => "printer",
    Puzzle => "puzzle",
    Quote => "quote",
    Radiobox => "radiobox",
    Redo2 => "redo-2",
    RefreshCw => "refresh-cw",
    Regex => "regex",
    Replace => "replace",
    ReplaceAll => "replace-all",
    Rows2 => "rows-2",
    Scissors => "scissors",
    Search => "search",
    Settings => "settings",
    SidebarClose => "sidebar-close",
    SidebarOpen => "sidebar-open",
    Sigma => "sigma",
    SquareCheck => "square-check",
    SquareChevronRight => "square-chevron-right",
    SquareTerminal => "square-terminal",
    Strikethrough => "strikethrough",
    Table => "table",
    Teacup => "teacup",
    Terminal => "terminal",
    Trash2 => "trash-2",
    Underline => "underline",
    Undo2 => "undo-2",
    Upload => "upload",
    Warning => "warning",
    Workflow => "workflow",
    X => "x",
    ZoomIn => "zoom-in",
    ZoomOut => "zoom-out",
}

#[inline]
fn stroke_for_size(size: f32) -> f32 {
    if size <= 10.5 {
        1.05
    } else if size <= 13.5 {
        1.15
    } else if size <= 16.5 {
        1.22
    } else {
        1.30
    }
}

/// Draws a bundled SVG icon centered at `center` scaled to square `size`.
///
/// In [`IconStyle::Smart`], this draws the outline (`regular`) variant unless called inside
/// [`with_emphasized`]`(true, ...)`.
pub fn draw(
    frame: &mut Frame<'_>,
    icon: UiIcon,
    center: (f32, f32),
    size: f32,
    color: Color,
    clip: Rect,
) {
    let filled = use_filled_variant(false);
    icon.parsed(filled)
        .draw(frame, center, size, stroke_for_size(size), color, clip);
}

/// Draws a semantic status SVG icon (`warning`, `done`, `error`).
///
/// In [`IconStyle::Smart`] and [`IconStyle::Filled`] this resolves to the `filled` variant;
/// in [`IconStyle::Regular`] it stays outlined.
pub fn draw_semantic(
    frame: &mut Frame<'_>,
    icon: UiIcon,
    center: (f32, f32),
    size: f32,
    color: Color,
    clip: Rect,
) {
    let filled = use_filled_variant(true);
    icon.parsed(filled)
        .draw(frame, center, size, stroke_for_size(size), color, clip);
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_render::Renderer;

    #[test]
    fn all_bundled_icons_parse_and_render_non_empty_pixels() {
        let bg = Color::hex(0x101216);
        let fg = Color::hex(0xf4f6fa);
        let mut renderer = Renderer::offscreen(32.0, 32.0, 2.0, bg, None, None).expect("offscreen");
        for style in [IconStyle::Regular, IconStyle::Filled] {
            set_style(style);
            for &icon in UiIcon::ALL {
                renderer.invalidate();
                renderer.draw(|frame| {
                    draw(frame, icon, (16.0, 16.0), 16.0, fg, frame.bounds());
                });
                let image = renderer.image().expect("offscreen image");
                let bg_px = image.pixels[0];
                let painted = image.pixels.iter().filter(|&&px| px != bg_px).count();
                assert!(
                    painted > 0,
                    "bundled icon {icon:?} ({style:?}) produced zero non-background pixels"
                );
            }
        }
        set_style(IconStyle::Smart);
    }

    #[test]
    fn icon_style_and_emphasis_matrix_resolves_expected_variants() {
        set_style(IconStyle::Smart);
        assert!(!use_filled_variant(false));
        assert!(use_filled_variant(true));
        with_emphasized(true, || {
            assert!(use_filled_variant(false));
            assert!(use_filled_variant(true));
            with_emphasized(false, || {
                assert!(!use_filled_variant(false));
                assert!(use_filled_variant(true));
            });
            assert!(use_filled_variant(false));
        });
        assert!(!use_filled_variant(false));

        set_style(IconStyle::Regular);
        assert!(!use_filled_variant(false));
        assert!(!use_filled_variant(true));
        with_emphasized(true, || {
            assert!(!use_filled_variant(false));
            assert!(!use_filled_variant(true));
        });

        set_style(IconStyle::Filled);
        assert!(use_filled_variant(false));
        assert!(use_filled_variant(true));
        with_emphasized(false, || {
            assert!(use_filled_variant(false));
            assert!(use_filled_variant(true));
        });

        set_style(IconStyle::Smart);
    }
}
