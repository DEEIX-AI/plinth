//! Mouse hover target grouped by UI domain.

use crate::app::{
    ConflictAction, DeletedAction, DiffTarget, HistoryStep, PickerPart, PlaceholderAction,
    StartAction, StatusItem, TreeRowAction, WindowControl, preview, terminal, workspace,
};
use crate::layout::{PanelButton, RowAction, Scrollbar, SearchButton, SidebarView, TreeTool};

/// Mouse hover target used for hover highlights, cursors, and delayed tooltips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hover {
    None,
    Chrome(ChromeHover),
    Sidebar(SidebarHover),
    Editor(EditorHover),
    Markdown(MarkdownHover),
    Preview(PreviewHover),
    Terminal(TerminalHover),
    Overlay(OverlayHover),
    Status(StatusHover),
}

/// Hover targets in window chrome, title bar, tabs, and banner cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeHover {
    WindowControl(WindowControl),
    ResizeEdge(winit::window::ResizeDirection),
    AppMenuButton,
    TitleMenu(usize),
    SidebarButton,
    RightSidebarButton,
    WorkspaceHistory(HistoryStep),
    Tab(usize, bool),
    NewTab,
    TabList,
    Preview(plinth_editor::PreviewMode),
    Browser,
    TerminalButton,
    DocAction(workspace::doc_chrome::DocActionButton),
    NoticeButton,
    ConflictButton(ConflictAction),
    DeletedButton(DeletedAction),
}

/// Hover targets in the sidebar, file tree, outline, and search panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarHover {
    ProjectName,
    ViewTab(SidebarView),
    TreeTool(TreeTool),
    TreeMore,
    TreeRow(usize),
    TreeRowAction(usize, TreeRowAction),
    CloudBadge(usize),
    NotebookNav(workspace::notebook::SidebarTarget),
    Panel(PanelButton),
    PluginPanel(crate::app::hits::PanelHit),
    Result(usize),
    RowAction(usize, RowAction),
}

/// Hover targets in the text editor canvas, bars, scrollbars, and split dividers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorHover {
    Minimap,
    Search(SearchButton),
    Sticky(usize),
    Gutter,
    Folded(usize),
    LongLine(usize),
    SourceTableAction(crate::app::hits::SourceTableAction),
    SourceFenceAction(crate::app::hits::SourceFenceAction),
    SourceTask(usize),
    Scrollbar(Scrollbar),
    Splitter,
    RightSplitter,
    TerminalDivider,
    SplitDivider,
    PaneDivider(usize),
}

/// Hover targets in live/rendered Markdown previews and overlays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkdownHover {
    Link(usize),
    LinkText(usize),
    RemoteImage(usize),
    Suggest(usize),
    SelectionTool(crate::app::preview::markdown::toolbar::Tool),
    LinkHover(crate::app::preview::markdown::seamless::LinkHoverAction),
    DiagramTool(crate::app::preview::markdown::DiagramTool),
    SourceButton(crate::app::hits::SourceButtonKind),
    Image,
    TableColResize(usize, usize),
    HeadingFold(usize),
    BlockHandle,
    Toc(crate::app::preview::markdown::TocTarget),
}

/// Hover targets in structured previews (JSON, Bases, PDF, and Diff).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewHover {
    Json(preview::json::Target),
    Base(preview::base::Target),
    PdfTool(crate::app::preview::pdf::PdfTool),
    Diff(DiffTarget),
}

/// Hover targets in the integrated terminal panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalHover {
    Header(terminal::HeaderHit),
    Block(terminal::BlockHit),
}

/// Hover targets in picker overlays, start page, and placeholder views.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayHover {
    PickerRow(usize),
    PickerPart(PickerPart),
    Start(StartAction),
    Placeholder(PlaceholderAction),
}

/// Hover targets in the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusHover {
    Crumb(usize),
    Item(StatusItem),
}

impl ChromeHover {
    pub fn has_tooltip(self) -> bool {
        matches!(
            self,
            Self::AppMenuButton
                | Self::SidebarButton
                | Self::RightSidebarButton
                | Self::WorkspaceHistory(_)
                | Self::TabList
                | Self::Tab(_, true)
                | Self::NewTab
                | Self::Preview(_)
                | Self::Browser
                | Self::TerminalButton
                | Self::DocAction(_)
        )
    }
}

impl SidebarHover {
    pub fn has_tooltip(self) -> bool {
        matches!(
            self,
            Self::TreeTool(_)
                | Self::TreeMore
                | Self::TreeRowAction(..)
                | Self::CloudBadge(_)
                | Self::ViewTab(_)
                | Self::NotebookNav(
                    workspace::notebook::SidebarTarget::ModeTab(_)
                        | workspace::notebook::SidebarTarget::Search
                        | workspace::notebook::SidebarTarget::NewNote
                        | workspace::notebook::SidebarTarget::NewMenu
                        | workspace::notebook::SidebarTarget::Locate
                        | workspace::notebook::SidebarTarget::FolderMenu
                        | workspace::notebook::SidebarTarget::ForgetRecent(_)
                        | workspace::notebook::SidebarTarget::TreeMenu
                        | workspace::notebook::SidebarTarget::FlatRow(_)
                        | workspace::notebook::SidebarTarget::OutlineItem(_)
                        | workspace::notebook::SidebarTarget::MoreFolders
                        | workspace::notebook::SidebarTarget::OpenFolder
                        | workspace::notebook::SidebarTarget::Update(_)
                        | workspace::notebook::SidebarTarget::Settings
                )
                | Self::Panel(
                    PanelButton::Tool(_)
                        | PanelButton::Details
                        | PanelButton::Ignored
                        | PanelButton::Expand
                        | PanelButton::Case
                        | PanelButton::Word
                        | PanelButton::Regex
                        | PanelButton::ReplaceAll
                )
                | Self::PluginPanel(
                    crate::app::hits::PanelHit::Tool(_)
                        | crate::app::hits::PanelHit::More
                        | crate::app::hits::PanelHit::Tree
                        | crate::app::hits::PanelHit::Sort
                        | crate::app::hits::PanelHit::Item(_)
                )
                | Self::RowAction(..)
        )
    }
}

impl EditorHover {
    pub fn has_tooltip(self) -> bool {
        matches!(
            self,
            Self::Search(_)
                | Self::SourceTableAction(_)
                | Self::SourceFenceAction(_)
                | Self::Gutter
        )
    }
}

impl MarkdownHover {
    pub fn has_tooltip(self) -> bool {
        matches!(
            self,
            Self::Link(_)
                | Self::LinkText(_)
                | Self::SelectionTool(_)
                | Self::LinkHover(_)
                | Self::DiagramTool(_)
                | Self::SourceButton(_)
                | Self::Toc(
                    crate::app::preview::markdown::TocTarget::Pin
                        | crate::app::preview::markdown::TocTarget::Heading(_)
                )
        )
    }
}

impl PreviewHover {
    pub fn has_tooltip(self) -> bool {
        matches!(
            self,
            Self::PdfTool(_)
                | Self::Json(
                    preview::json::Target::Fit
                        | preview::json::Target::ZoomIn
                        | preview::json::Target::ZoomOut
                )
                | Self::Base(preview::base::Target::AddView)
                | Self::Diff(
                    DiffTarget::Previous
                        | DiffTarget::Next
                        | DiffTarget::Layout
                        | DiffTarget::Collapse
                )
        )
    }
}

impl TerminalHover {
    pub fn has_tooltip(self) -> bool {
        matches!(
            self,
            Self::Header(
                terminal::HeaderHit::New
                    | terminal::HeaderHit::Close(_)
                    | terminal::HeaderHit::Restart
                    | terminal::HeaderHit::Position
                    | terminal::HeaderHit::Maximize
                    | terminal::HeaderHit::ShellMenu
                    | terminal::HeaderHit::Find(_)
                    | terminal::HeaderHit::Hide,
            )
        )
    }
}

impl OverlayHover {
    pub fn has_tooltip(self) -> bool {
        matches!(
            self,
            Self::Start(StartAction::Update(_))
                | Self::PickerPart(
                    PickerPart::ToggleFilterBar
                        | PickerPart::ToggleQuickPreview
                        | PickerPart::ClearSearchInput
                        | PickerPart::ClearFolderScope
                        | PickerPart::ClearSearchType
                        | PickerPart::ClearModifiedFilter
                        | PickerPart::ForgetFolder(_)
                        | PickerPart::PreviewCopyPath
                        | PickerPart::PreviewOpen
                )
        )
    }
}

impl StatusHover {
    pub fn has_tooltip(self) -> bool {
        matches!(
            self,
            Self::Crumb(_)
                | Self::Item(
                    StatusItem::Settings
                        | StatusItem::ReadOnly
                        | StatusItem::Update
                        | StatusItem::Words
                        | StatusItem::Zoom
                        | StatusItem::Backlinks
                        | StatusItem::SaveState
                        | StatusItem::FocusMode
                        | StatusItem::TypewriterMode,
                )
        )
    }
}

impl Hover {
    /// Whether this hover target shows a delayed tooltip.
    pub fn has_tooltip(self) -> bool {
        match self {
            Self::None => false,
            Self::Chrome(h) => h.has_tooltip(),
            Self::Sidebar(h) => h.has_tooltip(),
            Self::Editor(h) => h.has_tooltip(),
            Self::Markdown(h) => h.has_tooltip(),
            Self::Preview(h) => h.has_tooltip(),
            Self::Terminal(h) => h.has_tooltip(),
            Self::Overlay(h) => h.has_tooltip(),
            Self::Status(h) => h.has_tooltip(),
        }
    }
}
