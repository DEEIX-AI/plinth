//! Mouse hover target grouped by UI domain.

use crate::app::{
    ConflictAction, DeletedAction, DiffTarget, HistoryStep, OutlineTarget, PickerPart,
    PlaceholderAction, StartAction, StatusItem, TreeRowAction, WindowControl, preview, terminal,
    workspace,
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
    SidebarButton,
    RightSidebarButton,
    WorkspaceHistory(HistoryStep),
    Tab(usize, bool),
    NewTab,
    TabList,
    Preview(plinth_editor::PreviewMode),
    Browser,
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
    Outline(OutlineTarget),
    RightSidebar(workspace::right_sidebar::RightSidebarHit),
    Panel(PanelButton),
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
    SourceButton(crate::app::hits::SourceButtonKind),
    Image,
    TableColResize(usize, usize),
    HeadingFold(usize),
    BlockHandle,
}

/// Hover targets in structured previews (JSON, Bases, PDF, Diff, Review, and Inspector).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewHover {
    Json(preview::json::Target),
    Base(preview::base::Target),
    PdfTool(crate::app::preview::pdf::PdfTool),
    Diff(DiffTarget),
    Review(crate::app::review::Action),
    Inspector(crate::app::inspector::Action),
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
                | Self::NewTab
                | Self::Preview(_)
                | Self::Browser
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
                    workspace::notebook::SidebarTarget::FilesTab
                        | workspace::notebook::SidebarTarget::Search
                        | workspace::notebook::SidebarTarget::NewNote
                        | workspace::notebook::SidebarTarget::NewFolder
                        | workspace::notebook::SidebarTarget::CollapseAll
                        | workspace::notebook::SidebarTarget::TreeMenu
                        | workspace::notebook::SidebarTarget::ViewModeToggle
                        | workspace::notebook::SidebarTarget::MoreFolders
                        | workspace::notebook::SidebarTarget::OpenFolder
                        | workspace::notebook::SidebarTarget::Update(_)
                        | workspace::notebook::SidebarTarget::Settings
                )
                | Self::Outline(OutlineTarget::Pin)
                | Self::RightSidebar(
                    workspace::right_sidebar::RightSidebarHit::Tab(_)
                        | workspace::right_sidebar::RightSidebarHit::CopyPath
                        | workspace::right_sidebar::RightSidebarHit::RevealFile,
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
                | Self::RowAction(..)
        )
    }
}

impl EditorHover {
    pub fn has_tooltip(self) -> bool {
        matches!(self, Self::Search(_))
    }
}

impl MarkdownHover {
    pub fn has_tooltip(self) -> bool {
        matches!(
            self,
            Self::Link(_) | Self::LinkText(_) | Self::RemoteImage(_) | Self::SourceButton(_)
        )
    }
}

impl PreviewHover {
    pub fn has_tooltip(self) -> bool {
        if matches!(self, Self::Inspector(_)) {
            return true;
        }
        if let Self::Review(action) = self {
            return matches!(
                action,
                crate::app::review::Action::Open(_)
                    | crate::app::review::Action::PrevHunk
                    | crate::app::review::Action::NextHunk
                    | crate::app::review::Action::ToggleInline
                    | crate::app::review::Action::RestoreHunk
                    | crate::app::review::Action::KeepHunk
            );
        }
        matches!(
            self,
            Self::Diff(
                DiffTarget::Previous
                    | DiffTarget::Next
                    | DiffTarget::Layout
                    | DiffTarget::Collapse
                    | DiffTarget::Resolve(
                        _,
                        ConflictAction::TakeDisk
                            | ConflictAction::KeepBoth
                            | ConflictAction::KeepMine
                    )
            )
        )
    }
}

impl TerminalHover {
    pub fn has_tooltip(self) -> bool {
        matches!(
            self,
            Self::Header(
                terminal::HeaderHit::Position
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
        matches!(self, Self::Start(StartAction::Update(_)))
    }
}

impl StatusHover {
    pub fn has_tooltip(self) -> bool {
        matches!(
            self,
            Self::Item(
                StatusItem::Settings
                    | StatusItem::ReadOnly
                    | StatusItem::Update
                    | StatusItem::Words
                    | StatusItem::Zoom
                    | StatusItem::Backlinks
                    | StatusItem::Terminal,
            )
        )
    }
}

impl Hover {
    pub(crate) fn is_review(self) -> bool {
        matches!(
            self,
            Self::Preview(PreviewHover::Review(_) | PreviewHover::Inspector(_))
        )
    }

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
