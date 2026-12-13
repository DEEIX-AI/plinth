//! Typed Lucide SVG icon registry (`https://lucide.dev`, ISC License).
//!
//! All bundled SVG files under `crates/plinth-app/assets/icons/` are embedded at compile time,
//! parsed once per icon into [`SvgIcon`], and rendered through `plinth_render` with uniform stroke
//! weights and dynamic theme colors.

use std::sync::LazyLock;

use plinth_render::{Color, Frame, Rect};

use super::svg::SvgIcon;

/// Canonical bundled Lucide UI icons (`crates/plinth-app/assets/icons/<name>.svg`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LucideIcon {
    ArrowDown,
    ArrowLeft,
    ArrowLeftRight,
    ArrowRight,
    ArrowUp,
    ArrowUpNarrowWide,
    Bold,
    Bookmark,
    Calendar,
    ChevronsDownUp,
    ChevronsUpDown,
    Clipboard,
    Cloud,
    Code,
    CodeXml,
    Columns2,
    Command,
    Contrast,
    Copy,
    Crosshair,
    Download,
    Ellipsis,
    Eraser,
    Eye,
    FilePlus,
    FileX,
    Folder,
    FolderPlus,
    FolderTree,
    Funnel,
    Globe,
    Hash,
    Heading1,
    Heading2,
    Heading3,
    Highlighter,
    Image,
    Info,
    Italic,
    Keyboard,
    LayoutList,
    Link,
    List,
    ListOrdered,
    ListTree,
    ListX,
    Lock,
    LockOpen,
    Menu,
    Minus,
    PanelLeft,
    Paperclip,
    Pencil,
    Pin,
    Plus,
    Printer,
    Puzzle,
    Quote,
    Redo2,
    RefreshCw,
    Regex,
    Replace,
    ReplaceAll,
    Rows2,
    Scissors,
    Search,
    Settings,
    Sigma,
    SquareCheck,
    SquareChevronRight,
    SquareTerminal,
    Strikethrough,
    Table,
    Trash2,
    Underline,
    Undo2,
    Upload,
    Workflow,
    X,
    ZoomIn,
    ZoomOut,
}

macro_rules! lucide_table {
    ($( $variant:ident => $file:literal ),* $(,)?) => {
        impl LucideIcon {
            fn parsed(self) -> &'static SvgIcon {
                match self {
                    $(
                        Self::$variant => {
                            static ICON: LazyLock<SvgIcon> = LazyLock::new(|| {
                                SvgIcon::parse(include_str!(concat!(
                                    "../../assets/icons/",
                                    $file,
                                    ".svg"
                                )))
                                .expect(concat!("bundled Lucide SVG must parse: ", $file, ".svg"))
                            });
                            &ICON
                        }
                    )*
                }
            }
        }
    };
}

lucide_table! {
    ArrowDown => "arrow-down",
    ArrowLeft => "arrow-left",
    ArrowLeftRight => "arrow-left-right",
    ArrowRight => "arrow-right",
    ArrowUp => "arrow-up",
    ArrowUpNarrowWide => "arrow-up-narrow-wide",
    Bold => "bold",
    Bookmark => "bookmark",
    Calendar => "calendar",
    ChevronsDownUp => "chevrons-down-up",
    ChevronsUpDown => "chevrons-up-down",
    Clipboard => "clipboard",
    Cloud => "cloud",
    Code => "code",
    CodeXml => "code-xml",
    Columns2 => "columns-2",
    Command => "command",
    Contrast => "contrast",
    Copy => "copy",
    Crosshair => "crosshair",
    Download => "download",
    Ellipsis => "ellipsis",
    Eraser => "eraser",
    Eye => "eye",
    FilePlus => "file-plus",
    FileX => "file-x",
    Folder => "folder",
    FolderPlus => "folder-plus",
    FolderTree => "folder-tree",
    Funnel => "funnel",
    Globe => "globe",
    Hash => "hash",
    Heading1 => "heading-1",
    Heading2 => "heading-2",
    Heading3 => "heading-3",
    Highlighter => "highlighter",
    Image => "image",
    Info => "info",
    Italic => "italic",
    Keyboard => "keyboard",
    LayoutList => "layout-list",
    Link => "link",
    List => "list",
    ListOrdered => "list-ordered",
    ListTree => "list-tree",
    ListX => "list-x",
    Lock => "lock",
    LockOpen => "lock-open",
    Menu => "menu",
    Minus => "minus",
    PanelLeft => "panel-left",
    Paperclip => "paperclip",
    Pencil => "pencil",
    Pin => "pin",
    Plus => "plus",
    Printer => "printer",
    Puzzle => "puzzle",
    Quote => "quote",
    Redo2 => "redo-2",
    RefreshCw => "refresh-cw",
    Regex => "regex",
    Replace => "replace",
    ReplaceAll => "replace-all",
    Rows2 => "rows-2",
    Scissors => "scissors",
    Search => "search",
    Settings => "settings",
    Sigma => "sigma",
    SquareCheck => "square-check",
    SquareChevronRight => "square-chevron-right",
    SquareTerminal => "square-terminal",
    Strikethrough => "strikethrough",
    Table => "table",
    Trash2 => "trash-2",
    Underline => "underline",
    Undo2 => "undo-2",
    Upload => "upload",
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

/// Draws a static Lucide icon centered at `center` scaled to square `size`.
pub fn draw(
    frame: &mut Frame<'_>,
    icon: LucideIcon,
    center: (f32, f32),
    size: f32,
    color: Color,
    clip: Rect,
) {
    icon.parsed()
        .draw(frame, center, size, stroke_for_size(size), color, clip);
}
