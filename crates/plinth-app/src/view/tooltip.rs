//! 悬停提示绘制：紧凑反色「标签 + 指向三角箭头」样式。

use plinth_core::Lines;
use plinth_i18n::t;
use plinth_render::{Color, FontKind, Frame, Rect};

use super::{
    App, Hover, Palette, ShadowLevel, TOOLTIP_DELAY, TOOLTIP_MAX_WIDTH, paint_shadow, ui_text_small,
};
use crate::app::animation::LinkTooltip;
use crate::app::{
    ChromeHover, EditorHover, MarkdownHover, OverlayHover, PreviewHover, SidebarHover, StatusHover,
    TerminalHover,
};
use crate::layout::SearchParts;

/// 鼠标在按钮上停留满 `TOOLTIP_DELAY`（500 毫秒）才显示，避免鼠标扫过时闪现。提示位于按钮
/// 下方并水平居中；下方放不下时（状态栏上的按钮）改在上方；概览标尺上的提示位于标尺左侧。
pub(super) fn draw_tooltip(app: &App, frame: &mut Frame<'_>) {
    let previous_link = app.overlays.tooltip.link.take();
    // 鼠标刚离开的提示在原处淡出。
    if let Some((button, label, beside, clock)) = &app.overlays.tooltip.leaving {
        draw_tip(app, frame, (*button, label, *beside), clock.fade_out());
    }
    // 停留时间不足时直接返回，不拼接提示文字，也不查找命中框。
    let rested = app
        .overlays
        .tooltip
        .since
        .is_some_and(|since| since.elapsed() >= TOOLTIP_DELAY);
    if !rested {
        return;
    }
    let mut link_target = None;
    let tip = panel_tooltip(app)
        .or_else(|| truncated_tooltip(app, frame))
        .or_else(|| editor_and_chrome_tooltip(app, frame, &previous_link, &mut link_target));
    let Some((button, label)) = tip else {
        return;
    };
    let opacity = app.tooltip_opacity();
    let card = draw_tip(app, frame, (button, &label, false), opacity);
    if let Some((source, target)) = link_target.filter(|_| opacity > 0.0) {
        *app.overlays.tooltip.link.borrow_mut() = Some(LinkTooltip {
            card,
            anchor: button,
            source,
            pane: app.editor.panes.focused,
            target: target.clone(),
        });
    }
    *app.overlays.tooltip.last.borrow_mut() = Some((button, label, false));
}

fn editor_and_chrome_tooltip<'a>(
    app: &'a App,
    frame: &mut Frame<'_>,
    previous_link: &Option<LinkTooltip>,
    link_target: &mut Option<(
        (plinth_editor::DocumentId, u64),
        &'a plinth_preview::note_links::LinkTarget,
    )>,
) -> Option<(Rect, String)> {
    let tip: (Rect, String) = match app.pointer.hover {
        Hover::Editor(EditorHover::Search(crate::layout::SearchButton::Expand)) => (
            SearchParts::new(app.layout.search).rect(crate::layout::SearchButton::Expand),
            if app.bars.find.replace_open {
                t!("workspace-tip-hide-replace")
            } else {
                t!("workspace-tip-replace")
            }
            .to_owned(),
        ),
        Hover::Editor(EditorHover::Search(button)) => (
            SearchParts::new(app.layout.search).rect(button),
            button.label(),
        ),
        Hover::Editor(EditorHover::SourceTableAction(
            crate::app::hits::SourceTableAction::Align,
        )) => {
            let rect = app
                .hits
                .source_table_actions
                .rect_of(&crate::app::hits::SourceTableAction::Align)?;
            (rect, t!("source-table-align-tip").to_owned())
        }
        Hover::Editor(EditorHover::SourceFenceAction(action)) => {
            let rect = app.hits.source_fence_actions.rect_of(&action)?;
            let label = match action {
                crate::app::hits::SourceFenceAction::Copy(_) => t!("preview-code-copy"),
                crate::app::hits::SourceFenceAction::PreviewMermaid(_) => {
                    t!("source-fence-preview")
                }
            };
            (rect, label.to_owned())
        }
        Hover::Editor(EditorHover::Gutter) => gutter_fold_tooltip(app)?,
        Hover::Sidebar(SidebarHover::PluginPanel(hit @ crate::app::hits::PanelHit::More)) => (
            app.hits.panel.rows.rect_of(&hit)?,
            t!("workspace-tip-more").to_owned(),
        ),
        Hover::Sidebar(SidebarHover::PluginPanel(hit @ crate::app::hits::PanelHit::Tool(tool))) => {
            (
                app.hits.panel.rows.rect_of(&hit)?,
                t!("sidebar-tools-tooltip", name = app.sidebar_tool_title(tool)),
            )
        }
        Hover::Sidebar(SidebarHover::PluginPanel(
            hit @ (crate::app::hits::PanelHit::Tree | crate::app::hits::PanelHit::Sort),
        )) => {
            let rect = app.hits.panel.rows.rect_of(&hit)?;
            let label = match hit {
                crate::app::hits::PanelHit::Tree => {
                    if app.panels.right_sidebar.tools.tree {
                        t!("workspace-tip-flat")
                    } else {
                        t!("workspace-tip-tree")
                    }
                }
                _ => t!("workspace-tip-sort"),
            };
            (rect, label.to_owned())
        }
        Hover::Sidebar(SidebarHover::TreeTool(tool)) => {
            let button = app
                .hits
                .sidebar_header
                .rect_of(&crate::app::hits::SidebarHeaderHit::Tool(tool))?;
            (button, tool.label().to_owned())
        }
        Hover::Sidebar(SidebarHover::TreeMore) => {
            let button = app
                .hits
                .sidebar_header
                .rect_of(&crate::app::hits::SidebarHeaderHit::More)?;
            (button, t!("workspace-tip-more").to_owned())
        }
        Hover::Sidebar(SidebarHover::TreeRowAction(row, action)) => {
            let button = app.hits.tree_row_actions.rect_of(&(row, action))?;
            let label = match action {
                crate::app::TreeRowAction::NewNote => t!("workspace-tree-tool-new-file"),
                crate::app::TreeRowAction::More => t!("workspace-tip-more"),
            };
            (button, label.to_owned())
        }
        Hover::Sidebar(SidebarHover::CloudBadge(_)) => {
            let (x, y) = app.mouse();
            let badge = app.hits.cloud_badges.hit_rect_at(x, y)?;
            let &status = app.hits.cloud_badges.at(x, y)?;
            (badge, status.label().to_owned())
        }
        Hover::Chrome(ChromeHover::AppMenuButton) => (
            app.layout.app_menu_button,
            t!("workspace-tip-menu").to_owned(),
        ),
        Hover::Chrome(ChromeHover::SidebarButton) => {
            let label = if app.sidebar_open() || app.panels.sidebar.peek {
                t!("workspace-tip-collapse")
            } else {
                t!("workspace-tip-expand")
            };
            (app.layout.sidebar_button, label.to_owned())
        }
        Hover::Chrome(ChromeHover::RightSidebarButton) => {
            let label = if app.right_sidebar_open() || app.panels.right_sidebar.peek {
                t!("workspace-tip-right-sidebar-hide")
            } else {
                t!("workspace-tip-right-sidebar-show")
            };
            (app.layout.right_sidebar_button, label.to_owned())
        }
        Hover::Chrome(ChromeHover::WorkspaceHistory(step)) => (
            app.hits
                .top_bar
                .rect_of(&crate::app::hits::TopBarHit::History(step))
                .unwrap_or_default(),
            match step {
                crate::app::HistoryStep::Forward => t!("cmd-go-forward"),
                crate::app::HistoryStep::Back => t!("cmd-go-back"),
            }
            .to_owned(),
        ),
        Hover::Chrome(ChromeHover::Browser) => {
            (app.layout.browser, t!("preview-browser-open").to_owned())
        }
        Hover::Chrome(ChromeHover::TerminalButton) => {
            let label = if app.terminal.open {
                t!("workspace-tip-terminal-hide")
            } else {
                t!("workspace-tip-terminal-show")
            };
            (app.layout.terminal_button, label.to_owned())
        }
        Hover::Chrome(ChromeHover::Preview(mode)) => {
            use plinth_editor::PreviewMode::*;
            let [source, split, preview] = crate::layout::preview_segments(app.layout.preview);
            match mode {
                Source => (source, t!("preview-mode-source").to_owned()),
                Split => (split, t!("preview-mode-split").to_owned()),
                Preview
                    if app.editor.active().is_some_and(|doc| {
                        doc.preview_kind() == Some(plinth_editor::PreviewKind::Html)
                    }) =>
                {
                    (preview, t!("preview-html-static").to_owned())
                }
                Preview => (preview, t!("preview-mode-preview").to_owned()),
            }
        }
        Hover::Markdown(MarkdownHover::SelectionTool(tool)) => {
            let rect = app
                .hits
                .selection_bar
                .rect_of(&crate::app::hits::SelectionBarHit::Tool(tool))?;
            (rect, tool.label().to_owned())
        }
        Hover::Markdown(MarkdownHover::LinkHover(action)) => {
            link_hover_tooltip(app, frame, action)?
        }
        Hover::Markdown(MarkdownHover::DiagramTool(tool)) => diagram_tool_tooltip(app, tool)?,
        Hover::Markdown(MarkdownHover::Toc(
            target @ crate::app::preview::markdown::TocTarget::Pin,
        )) => {
            let rect = app.hits.markdown_toc.rect_of(&target)?;
            let label = if app.state.markdown_toc_pinned {
                t!("preview-markdown-toc-unpin")
            } else {
                t!("preview-markdown-toc-pin")
            };
            (rect, label.to_owned())
        }
        // Markdown 预览中的链接：提示地址，脚注的编号提示脚注的内容；可编辑的预览中另起一行
        // 说明怎样打开。
        Hover::Markdown(MarkdownHover::Link(i)) | Hover::Markdown(MarkdownHover::LinkText(i))
            if !app.markdown_link_is_control(i) =>
        {
            let (rect, crate::app::hits::MarkdownHit::Link(target)) =
                app.hits.markdown_links.get(i)?
            else {
                return None;
            };
            if app.markdown_live() && app.markdown_hide_syntax() && !target.is_footnote() {
                return None;
            }
            let source = app.editor.active().map(|doc| (doc.id, doc.revision));
            let (x, y) = app.mouse();
            if !rect.contains(x, y)
                && !previous_link.as_ref().is_some_and(|tip| {
                    Some(tip.source) == source
                        && tip.anchor == *rect
                        && tip.target == *target
                        && tip.contains(x, y)
                })
            {
                return None;
            }
            *link_target = source.map(|source| (source, target));
            let text = match target {
                plinth_preview::note_links::LinkTarget::Footnote { id, is_ref: false } => match app
                    .preview
                    .markdown
                    .session
                    .parsed
                    .as_ref()
                    .and_then(|p| p.footnote_text(id))
                {
                    Some(note) => note,
                    None => target.display_label().into_owned(),
                },
                plinth_preview::note_links::LinkTarget::Footnote { is_ref: true, .. } => {
                    return None;
                }
                _ => target.display_label().into_owned(),
            };
            // 无法打开的链接另起一行显示原因。
            let text = match app.preview.markdown.links.get(target) {
                Some(broken) => format!("{text}\n{}", broken.reason()),
                None => text,
            };
            let key = if cfg!(target_os = "macos") {
                "⌘"
            } else {
                "Ctrl"
            };
            match app.pointer.hover {
                Hover::Markdown(MarkdownHover::LinkText(_)) => {
                    let hint = t!("preview-markdown-link-hint", key = key);
                    (*rect, format!("{text}\n{hint}"))
                }
                _ => (*rect, text),
            }
        }
        Hover::Markdown(MarkdownHover::Link(i))
            if matches!(
                app.hits.markdown_links.get(i),
                Some((_, crate::app::hits::MarkdownHit::CopyCode { .. }))
            ) =>
        {
            let (rect, _) = &app.hits.markdown_links[i];
            (*rect, t!("preview-code-copy").to_owned())
        }
        Hover::Markdown(MarkdownHover::Link(i)) => {
            use plinth_preview::markdown::properties::control::{
                NestedAction, PropertyControl, RowAction,
            };
            let (rect, _) = app.hits.markdown_links.get(i)?;
            let control = app.hits.property_control(i)?;
            let (x, y) = app.mouse();
            if !rect.contains(x, y) {
                return None;
            }
            let label = match control {
                PropertyControl::Add => t!("properties-add"),
                PropertyControl::Fields => t!("properties-source-done"),
                PropertyControl::Cancel => t!("properties-source-cancel"),
                PropertyControl::Source => t!("properties-view-source"),
                PropertyControl::Row(_, RowAction::Type)
                | PropertyControl::Nested(_, NestedAction::Type) => t!("properties-type"),
                PropertyControl::Row(_, RowAction::AddItem)
                | PropertyControl::Nested(_, NestedAction::AddItem) => {
                    t!("properties-add-item")
                }
                PropertyControl::Nested(_, NestedAction::AddKey) => t!("properties-add"),
                PropertyControl::Row(_, RowAction::RemoveItem(_))
                | PropertyControl::Nested(_, NestedAction::Delete) => {
                    t!("properties-remove-item")
                }
                PropertyControl::Row(_, RowAction::Delete) => t!("properties-delete-field"),
                _ => return None,
            };
            (*rect, label.to_owned())
        }
        Hover::Markdown(MarkdownHover::SourceButton(button)) => {
            let (rect, label) = app.source_button_tooltip_rect(button)?;
            (rect, label.to_owned())
        }
        _ => return None,
    };
    Some(tip)
}

/// 画一条提示：对着 `button`，内容 `label`；`beside` 时放在按钮左侧（概览标尺紧靠窗口右边缘），
/// 否则放在按钮下方。整条按 `opacity` 变淡，用于淡入淡出。
pub(super) fn draw_tip(
    app: &App,
    frame: &mut Frame<'_>,
    tip: (Rect, &str, bool),
    opacity: f32,
) -> Rect {
    let (button, label, beside) = tip;
    frame.with_opacity(opacity, |frame| {
        draw_tag_card(
            app,
            frame,
            button,
            label,
            app.layout.window,
            TagCardPlacement {
                beside,
                prefer_above: false,
            },
        )
    })
}

/// 在指定裁剪/限制边界 `bounds` 内为 `anchor` 绘制紧凑反色提示标签（带指向三角箭头）。
pub(in crate::view) fn draw_tag_in(
    app: &App,
    frame: &mut Frame<'_>,
    anchor: Rect,
    label: &str,
    bounds: Rect,
    prefer_above: bool,
) -> Rect {
    draw_tag_card(
        app,
        frame,
        anchor,
        label,
        bounds,
        TagCardPlacement {
            beside: false,
            prefer_above,
        },
    )
}

fn tag_colors(p: &Palette) -> (Color, Color, Color, Color) {
    if p.dark {
        (
            Color::hex(0xF2F3F5),
            Color::hex(0x18191C),
            Color::hex(0x18191C).alpha(0.68),
            Color::hex(0x000000).alpha(0.32),
        )
    } else {
        (
            Color::hex(0x1E1F23),
            Color::hex(0xFFFFFF),
            Color::hex(0xFFFFFF).alpha(0.72),
            Color::hex(0x000000).alpha(0.18),
        )
    }
}

#[derive(Clone, Copy)]
struct TagCardPlacement {
    beside: bool,
    prefer_above: bool,
}

fn draw_tag_card(
    app: &App,
    frame: &mut Frame<'_>,
    button: Rect,
    label: &str,
    bounds: Rect,
    placement: TagCardPlacement,
) -> Rect {
    let TagCardPlacement {
        beside,
        prefer_above,
    } = placement;
    let radius = app.palette.tooltip_radius();
    const PAD_X: f32 = 9.0;
    const PAD_Y: f32 = 4.0;
    const LINE: f32 = 16.0;
    const ARROW_HALF: f32 = 4.0;
    const ARROW_H: f32 = 4.5;
    const GAP: f32 = 3.0;
    const OVERLAP: f32 = 0.5;
    const MIN_W: f32 = 24.0;

    let size = app.fonts.ui_small;
    let max_width = TOOLTIP_MAX_WIDTH.min((bounds.w - 8.0).max(MIN_W));
    let room = (max_width - PAD_X * 2.0).max(1.0);
    let lines = tip_lines(label, room, |piece| {
        frame.measure(FontKind::Ui, size, piece)
    });
    let name_w = lines
        .iter()
        .map(|(line, _)| frame.measure(FontKind::Ui, size, line))
        .fold(0.0, f32::max);
    let width = (name_w + PAD_X * 2.0).clamp(MIN_W, max_width);
    let height = PAD_Y * 2.0 + LINE * lines.len() as f32;

    let (rect, arrow) = if beside {
        let x = (button.x - GAP - ARROW_H - width).max(bounds.x + 4.0);
        let y = (button.y + (button.h - height) / 2.0).clamp(
            bounds.y + 4.0,
            (bounds.bottom() - height - 4.0).max(bounds.y + 4.0),
        );
        let rect = Rect::new(x, y, width, height);
        let arrow = (rect.h >= radius * 2.0 + ARROW_HALF * 2.0 + 1.0).then(|| {
            let ay = (button.y + button.h / 2.0).clamp(
                rect.y + radius + ARROW_HALF + 0.5,
                (rect.bottom() - radius - ARROW_HALF - 0.5).max(rect.y + radius + ARROW_HALF + 0.5),
            );
            [
                (rect.right() - OVERLAP, ay - ARROW_HALF),
                (rect.right() + ARROW_H, ay),
                (rect.right() - OVERLAP, ay + ARROW_HALF),
            ]
        });
        (rect, arrow)
    } else {
        let below_y = button.bottom() + GAP + ARROW_H;
        let above_y = button.y - GAP - ARROW_H - height;
        let place_above = if prefer_above {
            above_y >= bounds.y + 4.0 || below_y + height > bounds.bottom() - 4.0
        } else {
            below_y + height > bounds.bottom() - 4.0 && above_y >= bounds.y + 4.0
        };
        let y = if place_above {
            above_y.max(bounds.y + 4.0)
        } else {
            below_y.min((bounds.bottom() - height - 4.0).max(bounds.y + 4.0))
        };
        let x = (button.x + (button.w - width) / 2.0).clamp(
            bounds.x + 4.0,
            (bounds.right() - width - 4.0).max(bounds.x + 4.0),
        );
        let rect = Rect::new(x, y, width, height);
        let arrow = (rect.w >= radius * 2.0 + ARROW_HALF * 2.0 + 1.0).then(|| {
            let ax = (button.x + button.w / 2.0).clamp(
                rect.x + radius + ARROW_HALF + 0.5,
                (rect.right() - radius - ARROW_HALF - 0.5).max(rect.x + radius + ARROW_HALF + 0.5),
            );
            if place_above {
                [
                    (ax - ARROW_HALF, rect.bottom() - OVERLAP),
                    (ax + ARROW_HALF, rect.bottom() - OVERLAP),
                    (ax, rect.bottom() + ARROW_H),
                ]
            } else {
                [
                    (ax, rect.y - ARROW_H),
                    (ax + ARROW_HALF, rect.y + OVERLAP),
                    (ax - ARROW_HALF, rect.y + OVERLAP),
                ]
            }
        });
        (rect, arrow)
    };

    let (bg, fg, sub, shadow) = tag_colors(&app.palette);
    let mut shadow_spec = app.palette.shadow_spec(ShadowLevel::Tooltip);
    shadow_spec.color = shadow;
    frame.within(bounds, |frame| {
        paint_shadow(frame, rect, radius, shadow_spec, None);
    });
    if let Some(pts) = arrow {
        frame.polygon(&pts, bg, bounds);
    }
    frame.rect_clipped(rect, bg, radius, bounds);

    for (i, &(line, body)) in lines.iter().enumerate() {
        let row = Rect::new(rect.x, rect.y + PAD_Y + LINE * i as f32, rect.w, LINE);
        let color = if body { fg } else { sub };
        ui_text_small(frame, app, rect.x + PAD_X, row, line, color, rect);
    }
    rect
}

/// 把提示正文 `name` 按宽度 `room`（逻辑像素）折行，返回各行及其是否属于正文段。
///
/// `name` 以 `\n` 分段，第一段为正文，其余为说明；正文折出的各行都属于正文段。
pub(super) fn tip_lines(
    name: &str,
    room: f32,
    mut measure: impl FnMut(&str) -> f32,
) -> Vec<(&str, bool)> {
    let mut lines = Vec::new();
    let width = room.max(1.0);
    for (i, part) in name.split('\n').enumerate() {
        let wrapped = crate::layout::wrap_text(part, width, &mut measure);
        lines.extend(wrapped.into_iter().map(|line| (line, i == 0)));
    }
    lines
}

fn notebook_nav_tooltip(
    app: &App,
    target: crate::app::workspace::notebook::SidebarTarget,
) -> Option<(Rect, String)> {
    use crate::app::workspace::notebook::SidebarTarget::*;
    let nav = &app.panels.sidebar.navigation;
    match target {
        ModeTab(mode) => {
            let rect = nav
                .mode_tabs
                .iter()
                .find(|(_, m)| *m == mode)
                .map(|(r, _)| *r)?;
            let label = match mode {
                crate::app::workspace::SidebarFileMode::Tree => t!("workspace-tip-tree"),
                crate::app::workspace::SidebarFileMode::FlatList => t!("workspace-tip-flat"),
                crate::app::workspace::SidebarFileMode::Outline => t!("workspace-outline-title"),
            };
            Some((rect, label.to_owned()))
        }
        Locate => Some((nav.locate, t!("workspace-tree-tool-locate").to_owned())),
        Search => {
            let label = t!("workspace-tip-search");
            let mut tip = label.to_owned();
            if app.notebook_sidebar()
                && let Some(key) = crate::keymap::shortcut(crate::keymap::Action::QuickOpen)
            {
                tip = format!("{label}  {key}");
            }
            Some((nav.search, tip))
        }
        NewNote => None,
        NewMenu => Some((nav.new_menu, t!("workspace-tip-new-menu").to_owned())),
        TreeMenu => Some((nav.tree_menu, t!("workspace-tip-sort").to_owned())),
        FolderMenu => app.cloud_upload_issue().map(|path| {
            let tip = t!(
                "workspace-icloud-upload-issue",
                name = plinth_editor::display_name(path).into_owned()
            );
            (nav.folder_menu, tip)
        }),
        OpenFolder => Some((
            nav.open_folder,
            t!("workspace-notebook-open-folder").to_owned(),
        )),
        ForgetRecent(i) => nav
            .recent_forget
            .iter()
            .find(|(_, idx)| *idx == i)
            .map(|(rect, _)| (*rect, t!("workspace-tip-forget-recent").to_owned())),
        MoreFolders => Some((nav.more, t!("workspace-notebook-more-folders").to_owned())),
        Update(_) => super::status::update_tooltip(app).map(|text| (nav.update, text)),
        Settings => Some((nav.settings, t!("workspace-tip-settings").to_owned())),
        _ => None,
    }
}

fn terminal_header_tooltip(
    app: &App,
    hit: crate::app::terminal::HeaderHit,
) -> Option<(Rect, String)> {
    use crate::app::terminal::{FindPart, HeaderHit};
    let rect = app.hits.terminal.rect_of(&hit)?;
    let label = match hit {
        HeaderHit::New => t!("terminal-new").to_owned(),
        HeaderHit::Close(_) => t!("workspace-tip-close-tab").to_owned(),
        HeaderHit::Restart => t!("terminal-restart").to_owned(),
        HeaderHit::Tab(i) if app.terminal_tab_list().is_some() => {
            app.terminal.tabs.get(i)?.label().to_owned()
        }
        HeaderHit::ShellMenu => t!("terminal-shell-select").to_owned(),
        HeaderHit::Find(part) => match part {
            FindPart::Bar => return None,
            FindPart::Previous => t!("cmd-find-previous"),
            FindPart::Next => t!("cmd-find-next"),
            FindPart::Close => t!("workspace-find-close"),
            FindPart::Case => t!("workspace-find-match-case"),
            FindPart::Word => t!("workspace-find-whole-word"),
            FindPart::Regex => t!("workspace-find-use-regex"),
        }
        .to_owned(),
        HeaderHit::Maximize => if app.terminal.maximized {
            t!("workspace-tip-restore")
        } else {
            t!("workspace-tip-maximize")
        }
        .to_owned(),
        HeaderHit::Position => if app.terminal_right() {
            t!("terminal-dock-bottom")
        } else {
            t!("terminal-dock-right")
        }
        .to_owned(),
        HeaderHit::Hide => t!("workspace-tip-collapse").to_owned(),
        _ => return None,
    };
    Some((rect, label))
}

fn status_tooltip(app: &App, item: crate::app::StatusItem) -> Option<(Rect, String)> {
    use crate::app::StatusItem;
    let rect = app
        .hits
        .status
        .rect_of(&crate::app::hits::StatusHit::Item(item))?;
    let text = match item {
        StatusItem::ReadOnly => t!("workspace-tip-readonly").to_owned(),
        StatusItem::Update => crate::view::status::update_tooltip(app)?,
        StatusItem::Settings => t!("workspace-tip-settings").to_owned(),
        StatusItem::Words => t!("workspace-status-words-tip").to_owned(),
        StatusItem::Zoom => t!("workspace-status-zoom-tip").to_owned(),
        StatusItem::Backlinks => t!("workspace-status-backlinks-tip").to_owned(),
        StatusItem::HeadingOutline => t!("workspace-status-outline-tip").to_owned(),
        StatusItem::Position => t!("workspace-status-position-tip").to_owned(),
        StatusItem::SaveState => t!("workspace-status-save-state-tip").to_owned(),
        StatusItem::EncodingEol => t!("workspace-status-encoding-tip").to_owned(),
        StatusItem::SpellCheck => t!("workspace-status-spell-tip").to_owned(),
        StatusItem::FocusMode => t!("workspace-status-focus-tip").to_owned(),
        StatusItem::TypewriterMode => t!("workspace-status-typewriter-tip").to_owned(),
        StatusItem::TextDirection => t!("workspace-status-text-direction-tip").to_owned(),
        _ => return None,
    };
    Some((rect, text))
}

/// 返回面板/工作区部件的悬停提示（按钮矩形和简洁提示文本）；没有提示时返回 `None`。
pub(in crate::view) fn panel_tooltip(app: &App) -> Option<(Rect, String)> {
    use crate::app::{DiffTarget, ResultRow};
    use crate::layout::{PanelButton, PanelTool, RowAction, SearchButton};
    match app.pointer.hover {
        Hover::Overlay(OverlayHover::Start(action @ crate::app::StartAction::Update(_))) => {
            let rect = app.hits.start.rect_of(&action)?;
            Some((rect, super::status::update_tooltip(app)?))
        }
        Hover::Sidebar(SidebarHover::NotebookNav(target)) => notebook_nav_tooltip(app, target),
        Hover::Terminal(TerminalHover::Header(hit)) => terminal_header_tooltip(app, hit),
        Hover::Status(StatusHover::Item(item)) => status_tooltip(app, item),
        Hover::Preview(PreviewHover::Diff(target)) => {
            let rect = app.hits.diff.rect_of(&target)?;
            let label = match target {
                DiffTarget::Later(_) | DiffTarget::Resolve(..) => return None,
                DiffTarget::Previous => t!("workspace-tip-previous-change"),
                DiffTarget::Next => t!("workspace-tip-next-change"),
                DiffTarget::Layout if app.editor.diff_unified => {
                    t!("workspace-tip-diff-side-by-side")
                }
                DiffTarget::Layout => t!("workspace-tip-diff-inline"),
                _ if app.editor.active()?.diff.as_deref()?.collapses() => {
                    t!("workspace-tip-expand-unchanged")
                }
                _ => t!("workspace-tip-collapse-unchanged"),
            };
            Some((rect, label.to_owned()))
        }
        Hover::Chrome(ChromeHover::TabList) => {
            Some((app.tabs.list?, t!("workspace-tip-all-tabs").to_owned()))
        }
        Hover::Chrome(ChromeHover::Tab(index, true)) => {
            let hit = app.hits.tabs.iter().find(|h| h.index == index)?;
            let pinned = app
                .editor
                .documents
                .get(index)
                .is_some_and(plinth_editor::Document::is_pinned);
            let label = if pinned {
                t!("menu-tab-unpin")
            } else {
                t!("workspace-tip-close-tab")
            };
            Some((hit.close, label.to_owned()))
        }
        Hover::Overlay(OverlayHover::PickerPart(part)) => picker_part_tooltip(app, part),
        Hover::Preview(PreviewHover::PdfTool(tool)) => pdf_tool_tooltip(app, tool),
        Hover::Preview(PreviewHover::Json(target)) => json_tool_tooltip(app, target),
        Hover::Preview(PreviewHover::Base(crate::app::preview::base::Target::AddView)) => {
            let &(rect, _) = app
                .preview
                .base
                .layout
                .hits
                .iter()
                .find(|(_, t)| *t == crate::app::preview::base::Target::AddView)?;
            Some((rect, t!("workspace-tip-add-view").to_owned()))
        }
        Hover::Chrome(ChromeHover::NewTab) => (app.tabs.new_tab.w > 0.0).then(|| {
            (
                app.tabs.new_tab,
                t!("workspace-notebook-new-tab").to_owned(),
            )
        }),
        Hover::Chrome(ChromeHover::DocAction(button)) => {
            use crate::app::workspace::doc_chrome::DocActionButton;
            match button {
                DocActionButton::More => (app.layout.doc_actions.w > 0.0).then(|| {
                    let more = app.doc_action_rects()[0].0;
                    (more, t!("workspace-tip-more").to_owned())
                }),
            }
        }
        Hover::Sidebar(SidebarHover::ViewTab(view)) => {
            let rect = app.sidebar_tabs().into_iter().find(|(_, v)| *v == view)?.0;
            Some((rect, view.label()))
        }
        Hover::Sidebar(SidebarHover::Panel(PanelButton::Tool(tool))) => {
            let parts = app.panel_parts();
            let rect = parts.tools.iter().find(|(_, t)| *t == tool)?.0;
            let label = match tool {
                PanelTool::Refresh => t!("workspace-search-tool-refresh"),
                PanelTool::Clear => t!("workspace-search-tool-clear"),
                PanelTool::CollapseAll if app.panels.global.all_collapsed() => {
                    t!("workspace-tip-expand")
                }
                PanelTool::CollapseAll => t!("workspace-tip-collapse"),
            };
            Some((rect, label.to_owned()))
        }
        Hover::Sidebar(SidebarHover::Panel(PanelButton::Expand)) => {
            let label = if app.panels.global.replace_open {
                t!("workspace-tip-hide-replace")
            } else {
                t!("workspace-tip-replace")
            };
            Some((app.panel_parts().expand, label.to_owned()))
        }
        Hover::Sidebar(SidebarHover::Panel(
            button @ (PanelButton::Case
            | PanelButton::Word
            | PanelButton::Regex
            | PanelButton::ReplaceAll),
        )) => {
            let parts = app.panel_parts();
            let (rect, same) = match button {
                PanelButton::Case => (parts.case_toggle, SearchButton::Case),
                PanelButton::Word => (parts.word_toggle, SearchButton::Word),
                PanelButton::Regex => (parts.regex_toggle, SearchButton::Regex),
                _ => (parts.replace_all, SearchButton::ReplaceAll),
            };
            Some((rect, same.label()))
        }
        Hover::Sidebar(SidebarHover::Panel(PanelButton::Ignored)) => Some((
            app.panel_parts().ignored_toggle,
            t!("workspace-search-include-ignored").to_owned(),
        )),
        Hover::Sidebar(SidebarHover::Panel(PanelButton::Details)) => {
            let label = if app.panels.global.details_open {
                t!("workspace-search-hide-filters")
            } else {
                t!("workspace-search-filter-files")
            };
            Some((app.panel_parts().details, label.to_owned()))
        }
        Hover::Sidebar(SidebarHover::RowAction(index, action)) => {
            let (replace, dismiss) = app.result_actions(index);
            let is_file = matches!(
                app.panels.global.rows().get(index),
                Some(ResultRow::File(_) | ResultRow::More(..))
            );
            match action {
                RowAction::Replace => {
                    let label = if is_file {
                        t!("workspace-search-row-replace-all")
                    } else {
                        t!("workspace-search-row-replace")
                    };
                    Some((replace?, label.to_owned()))
                }
                RowAction::Dismiss => {
                    Some((dismiss, t!("workspace-search-row-dismiss").to_owned()))
                }
            }
        }
        _ => None,
    }
}

/// 为 Markdown 源码模式下行号栏悬停的可折叠/已折叠块（Frontmatter、围栏代码块、标题节）生成摘要提示。
fn gutter_fold_tooltip(app: &App) -> Option<(Rect, String)> {
    if !app.writing_markdown_source() {
        return None;
    }
    let line = app.motion.gutter_hover_line?;
    let doc = app.editor.active()?;
    let text = doc.text();
    if line >= text.line_count() {
        return None;
    }
    let end_line = doc.folds().fold_end(line).or_else(|| {
        let ranges = plinth_editor::scopes::fold_ranges(
            text,
            doc.highlighter.language(),
            doc.tab_width(app.editor.tab_width),
            &mut |_| false,
        );
        ranges.into_iter().find(|r| r.start == line).map(|r| r.end)
    })?;
    let lines = end_line.saturating_sub(line);
    if lines == 0 {
        return None;
    }
    let label = if line == 0
        && plinth_editor::scopes::frontmatter_range(text).is_some_and(|r| r.end == end_line)
    {
        t!("source-fold-tip-frontmatter", lines = lines)
    } else if let Some(info) = crate::app::editor::source_actions::fenced_block_at(text, line) {
        if info.lang.is_empty() {
            t!("source-fold-tip-fence", lines = lines)
        } else {
            t!(
                "source-fold-tip-fence-lang",
                lang = info.lang.as_str(),
                lines = lines
            )
        }
    } else {
        let cap = end_line.min(line.saturating_add(500));
        let mut words = 0usize;
        for l in (line + 1)..=cap {
            let s = text.line_prefix(l, plinth_core::text::MAX_LINE_BYTES);
            for ch in s.slice().chars() {
                if ('\u{4E00}'..='\u{9FFF}').contains(&ch) {
                    words += 1;
                }
            }
            words += s
                .slice()
                .chars()
                .collect::<String>()
                .split_whitespace()
                .filter(|w| !w.chars().all(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)))
                .count();
        }
        t!("source-fold-tip-heading", lines = lines, words = words)
    };
    let scroll = app.editor_view_line(doc);
    let lh = app.editor_line_height();
    let y = app.layout.text.y + (doc.row_of(line) as f64 - scroll) as f32 * lh;
    let rect = Rect::new(app.layout.gutter.x, y, app.layout.gutter.w, lh);
    Some((rect, label))
}

fn picker_part_tooltip(app: &App, part: crate::app::PickerPart) -> Option<(Rect, String)> {
    use crate::app::PickerPart;
    let rect = app.hits.picker_parts.rect_of(&part)?;
    let label = match part {
        PickerPart::ToggleFilterBar => t!("workspace-tip-filter-toggle"),
        PickerPart::ToggleQuickPreview => t!("workspace-tip-quick-preview"),
        PickerPart::ClearSearchInput
        | PickerPart::ClearFolderScope
        | PickerPart::ClearSearchType
        | PickerPart::ClearModifiedFilter => t!("workspace-tip-clear"),
        PickerPart::ForgetFolder(_) => t!("workspace-tip-forget-recent"),
        PickerPart::PreviewCopyPath => t!("workspace-tip-copy-path"),
        PickerPart::PreviewOpen => t!("workspace-tip-open-file"),
        _ => return None,
    };
    Some((rect, label.to_owned()))
}

fn pdf_tool_tooltip(app: &App, tool: crate::app::preview::pdf::PdfTool) -> Option<(Rect, String)> {
    use crate::app::preview::pdf::PdfTool;
    let rect = app.hits.pdf_tools.rect_of(&tool)?;
    let label = match tool {
        PdfTool::Thumbnails => t!("workspace-tip-pdf-thumbnails"),
        PdfTool::ZoomOut => t!("cmd-zoom-out"),
        PdfTool::ZoomReset => t!("workspace-tip-zoom-reset"),
        PdfTool::ZoomIn => t!("cmd-zoom-in"),
    };
    Some((rect, label.to_owned()))
}

fn json_tool_tooltip(
    app: &App,
    target: crate::app::preview::json::Target,
) -> Option<(Rect, String)> {
    use crate::app::preview::json::Target;
    let &(rect, _) = app.preview.json.hits.iter().find(|(_, t)| *t == target)?;
    let label = match target {
        Target::Fit => t!("preview-json-fit"),
        Target::ZoomIn => t!("cmd-zoom-in"),
        Target::ZoomOut => t!("cmd-zoom-out"),
        _ => return None,
    };
    Some((rect, label.to_owned()))
}

fn diagram_tool_tooltip(
    app: &App,
    tool: crate::app::preview::markdown::DiagramTool,
) -> Option<(Rect, String)> {
    use crate::app::preview::markdown::DiagramTool;
    let view = app.preview.markdown.diagram.as_ref()?;
    let &(rect, _) = view.buttons.iter().find(|(_, t)| *t == tool)?;
    let label = match tool {
        DiagramTool::Prev => t!("workspace-tip-viewer-prev"),
        DiagramTool::Next => t!("workspace-tip-viewer-next"),
        DiagramTool::ZoomOut => t!("cmd-zoom-out"),
        DiagramTool::Fit => t!("workspace-tip-viewer-fit"),
        DiagramTool::ZoomIn => t!("cmd-zoom-in"),
        DiagramTool::Close => t!("common-close"),
        DiagramTool::Thumb(_) => return None,
    };
    Some((rect, label.to_owned()))
}

fn link_hover_tooltip(
    app: &App,
    frame: &mut Frame<'_>,
    action: crate::app::preview::markdown::seamless::LinkHoverAction,
) -> Option<(Rect, String)> {
    use crate::app::preview::markdown::seamless::LinkHoverAction;
    let hover = app.preview.markdown.link_hover.as_ref()?;
    let &(rect, _) = hover.buttons.iter().find(|(_, a)| *a == action)?;
    match action {
        LinkHoverAction::Open => {
            let preview =
                super::preview::markdown::seamless_popover::format_url_preview(&hover.url);
            let max_w = super::preview::markdown::seamless_popover::HOVER_URL_MAX_W;
            if frame.measure(FontKind::Ui, app.fonts.ui_small, preview) > max_w + 0.5 {
                Some((rect, hover.url.clone()))
            } else {
                None
            }
        }
        LinkHoverAction::Copy => Some((rect, t!("workspace-tip-link-copy").to_owned())),
        LinkHoverAction::Edit => Some((rect, t!("workspace-tip-link-edit").to_owned())),
        LinkHoverAction::Unlink => Some((rect, t!("workspace-tip-link-unlink").to_owned())),
    }
}

fn truncated_tooltip(app: &App, frame: &mut Frame<'_>) -> Option<(Rect, String)> {
    use crate::app::workspace::flat_list::FLAT_ROW;
    use crate::app::workspace::notebook::SidebarTarget;
    match app.pointer.hover {
        Hover::Sidebar(SidebarHover::NotebookNav(SidebarTarget::NewNote)) => {
            let nav = &app.panels.sidebar.navigation;
            let full = t!("workspace-tip-new-note");
            (nav.new_label != Some(full)).then(|| (nav.new_note, full.to_owned()))
        }
        Hover::Markdown(MarkdownHover::Toc(
            target @ crate::app::preview::markdown::TocTarget::Heading(i),
        )) => {
            let full = app.preview.markdown.toc.truncated_title(i)?;
            let rect = app.hits.markdown_toc.rect_of(&target)?;
            Some((rect, full.to_owned()))
        }
        Hover::Sidebar(SidebarHover::NotebookNav(SidebarTarget::OutlineItem(idx))) => {
            let (row, _, _) = app
                .panels
                .sidebar
                .navigation
                .outline_rows
                .iter()
                .find(|(_, raw, _)| *raw == idx)?;
            let item = app.panels.outline.items.get(idx)?;
            let depth = app.panels.outline.depths.get(idx).copied().unwrap_or(0);
            let text_x =
                super::workspace::outline_text_x(*row, depth, app.panels.outline.has_parents);
            let max_w = (row.right() - 8.0 - text_x).max(0.0);
            if frame.measure(FontKind::Ui, app.fonts.ui, &item.name) > max_w + 0.5 {
                Some((*row, item.name.clone()))
            } else {
                None
            }
        }
        Hover::Sidebar(SidebarHover::PluginPanel(hit @ crate::app::hits::PanelHit::Item(i))) => {
            if !app.hits.panel.truncated.contains(&i) {
                return None;
            }
            let rect = app.hits.panel.rows.rect_of(&hit)?;
            let item = app.panels.right_sidebar.tools.rows.get(i)?;
            let text = if item.detail.is_empty() {
                item.name.clone()
            } else {
                format!("{}\n{}", item.name, item.detail)
            };
            Some((rect, text))
        }
        Hover::Sidebar(SidebarHover::NotebookNav(SidebarTarget::FolderMenu)) => {
            let root = app.sidebar_root()?;
            let switcher = app.panels.sidebar.navigation.folder_menu;
            let raw_name = app.sidebar_workspace_name(root);
            let name_x = switcher.x + 25.0;
            let max_w = (switcher.right() - 20.0 - name_x).max(0.0);
            let semibold = plinth_render::Faux {
                bold: false,
                italic: false,
                weight: Some(600),
            };
            if frame.measure_faux(FontKind::Ui, semibold, app.fonts.ui, &raw_name) > max_w + 0.5 {
                Some((switcher, raw_name))
            } else {
                None
            }
        }
        Hover::Sidebar(SidebarHover::NotebookNav(SidebarTarget::FlatRow(i))) => {
            let item = app.panels.sidebar.flat_notes.items.get(i)?;
            let title = super::workspace::flat_list::card_title(app, frame, item);
            if title.stem != item.stem {
                let card = app.flat_viewport().row(i, FLAT_ROW).inset(8.0, 2.0);
                Some((card, item.stem.clone()))
            } else {
                None
            }
        }
        Hover::Status(StatusHover::Crumb(i)) => {
            let rect = app.hits.crumbs.rect_of(&i)?;
            let crumb = app.crumbs().into_iter().nth(i)?;
            let full_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &crumb.name);
            let text_room = (rect.w - 10.0).max(0.0);
            if full_w > text_room + 0.5 {
                Some((rect, crumb.name))
            } else {
                None
            }
        }
        _ => None,
    }
}
