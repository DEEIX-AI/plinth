//! Active pointer drag state grouped by UI domain.

use plinth_render::Rect;

use crate::app::{diff, preview};
use crate::layout::Scrollbar;

/// Active mouse drag interaction.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::app) enum Drag {
    None,
    Editor(EditorDrag),
    Divider(DividerDrag),
    Markdown(MarkdownDrag),
    Preview(PreviewDrag),
    Terminal(TerminalDrag),
    Settings(SettingsDrag),
}

/// Drags inside the text editor, minimap, scrollbars, and focused text fields.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::app) enum EditorDrag {
    /// Text selection; `by_word` expands by word from `origin`.
    Select {
        by_word: bool,
        origin: (usize, usize),
    },
    /// Line selection anchored on `line`.
    SelectLine { line: usize },
    /// Column selection anchored at `(line, display_col)`.
    Columns { anchor: (usize, usize) },
    /// Option/Alt drag adding a selection from character offset `origin`.
    AddSelect { origin: usize },
    /// Minimap thumb drag starting at logical Y `from` with scroll `scroll`.
    Minimap { from: f32, scroll: f64 },
    /// Scrollbar thumb drag where `grab` is pointer distance from thumb start.
    Scrollbar { bar: Scrollbar, grab: f32 },
    /// Text selection inside the currently focused single-line input field.
    Field,
}

/// Drags resizing layout dividers between panes, sidebar, split preview, or terminal.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::app) enum DividerDrag {
    Splitter { start_x: f32, start_width: f32 },
    RightSplitter { start_x: f32, start_width: f32 },
    Terminal { start: f32, size: f32 },
    Split { start_x: f32, start_left: f32 },
    Pane { index: usize },
}

/// Drags inside live/rendered Markdown previews.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::app) enum MarkdownDrag {
    Text,
    Link {
        version: Option<preview::markdown::MarkdownVersion>,
        target: plinth_preview::note_links::LinkTarget,
        start: (f32, f32),
        click_count: Option<u8>,
    },
    Image {
        image: crate::app::preview::markdown::resize::ImageAt,
        start: (f32, f32),
        click_count: Option<u8>,
    },
    TableColResize {
        /// Keep the press point until motion commits the gesture to resizing.
        click: Option<(f32, f32)>,
    },
    TableCells,
    TableHandle,
    BlockHandle,
    MarginMarquee,
}

/// Drags inside JSON, Bases, image, and Diff previews.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::app) enum PreviewDrag {
    Json {
        at: (f32, f32),
    },
    BaseColumn {
        col_idx: usize,
        start_x: f32,
        start_w: f32,
    },
    Picture {
        at: (f32, f32),
    },
    DiffSelect {
        unit: diff::SelectUnit,
        origin: (usize, usize),
        add: bool,
    },
    DiffColumns {
        anchor: (usize, usize),
    },
    DiffSelectRead {
        side: usize,
        unit: diff::SelectUnit,
        origin: (usize, usize),
    },
}

/// Drags inside the integrated terminal panel.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::app) enum TerminalDrag {
    Select,
    Mouse(plinth_pty::input::Button),
}

/// Drags inside settings overlay controls.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::app) enum SettingsDrag {
    FontChain {
        from: usize,
        start: (f32, f32),
        active: bool,
    },
    Card {
        grab: (f32, f32),
    },
    SidebarTransparency {
        track: Rect,
        value: u8,
    },
    Slider {
        setting: crate::layout::Setting,
        track: Rect,
        dirty: bool,
    },
    StudioColorPicker {
        channel: crate::app::settings::theme_studio::StudioColorChannel,
        rect: Rect,
    },
}
