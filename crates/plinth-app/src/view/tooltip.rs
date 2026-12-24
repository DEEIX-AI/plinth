//! 悬停提示绘制：紧凑反色「标签 + 指向三角箭头」样式。

use plinth_i18n::t;
use plinth_render::{Color, FontKind, Frame, Rect};

use super::{App, Hover, Palette, TOOLTIP_DELAY, TOOLTIP_MAX_WIDTH, ui_text_small};
use crate::app::animation::LinkTooltip;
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
    let (button, label): (Rect, String) = match panel_tooltip(app) {
        Some(tip) => tip,
        None => match app.pointer.hover {
            Hover::Search(crate::layout::SearchButton::Expand) => (
                SearchParts::new(app.layout.search).rect(crate::layout::SearchButton::Expand),
                if app.bars.find.replace_open {
                    t!("workspace-tip-hide-replace")
                } else {
                    t!("workspace-tip-replace")
                }
                .to_owned(),
            ),
            Hover::Search(button) => (
                SearchParts::new(app.layout.search).rect(button),
                button.label(),
            ),
            Hover::TreeTool(tool) => match app.hits.tree_tools.iter().find(|(_, t)| *t == tool) {
                Some(&(button, _)) => (button, tool.label().to_owned()),
                None => return,
            },
            Hover::TreeMore => match app.hits.tree_more {
                Some(button) => (button, t!("workspace-tip-more").to_owned()),
                None => return,
            },
            Hover::TreeRowAction(row, action) => {
                match app
                    .hits
                    .tree_row_actions
                    .iter()
                    .rev()
                    .find(|&&(_, r, a)| r == row && a == action)
                {
                    Some(&(button, _, _)) => {
                        let label = match action {
                            crate::app::TreeRowAction::NewNote => {
                                t!("workspace-tree-tool-new-file")
                            }
                            crate::app::TreeRowAction::More => t!("workspace-tip-more"),
                        };
                        (button, label.to_owned())
                    }
                    None => return,
                }
            }
            Hover::CloudBadge(_) => {
                let (x, y) = app.mouse();
                let Some(&(badge, status)) =
                    app.hits.cloud_badges.iter().find(|(r, _)| r.contains(x, y))
                else {
                    return;
                };
                (badge, status.label().to_owned())
            }
            Hover::AppMenuButton => (
                app.layout.app_menu_button,
                t!("workspace-tip-menu").to_owned(),
            ),
            Hover::SidebarButton => {
                let label = if app.sidebar_open() || app.panels.sidebar.peek {
                    t!("workspace-tip-collapse")
                } else {
                    t!("workspace-tip-expand")
                };
                (app.layout.sidebar_button, label.to_owned())
            }
            Hover::WorkspaceHistory(step) => (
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
            Hover::Browser => (app.layout.browser, t!("preview-browser-open").to_owned()),
            Hover::TerminalButton => {
                let label = if app.terminal.open {
                    t!("workspace-tip-terminal-hide")
                } else {
                    t!("workspace-tip-terminal-show")
                };
                (app.layout.terminal_button, label.to_owned())
            }
            Hover::Preview(mode) => {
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
            Hover::SelectionTool(tool) => {
                let Some(&(rect, _)) = app.hits.selection_tools.iter().find(|(_, t)| *t == tool)
                else {
                    return;
                };
                (rect, tool.label().to_owned())
            }
            // Markdown 预览中的链接：提示地址，脚注的编号提示脚注的内容；可编辑的预览中另起一行
            // 说明怎样打开。
            Hover::MarkdownLink(i) | Hover::MarkdownLinkText(i)
                if !app.markdown_link_is_control(i) =>
            {
                let Some((rect, url)) = app.hits.markdown_links.get(i) else {
                    return;
                };
                if app.markdown_live() && app.markdown_hide_syntax() && !url.starts_with("#fn") {
                    return;
                }
                let source = app.editor.active().map(|doc| (doc.id, doc.revision));
                let (x, y) = app.mouse();
                if !rect.contains(x, y)
                    && !previous_link.is_some_and(|tip| {
                        Some(tip.source) == source
                            && tip.anchor == *rect
                            && tip.target == *url
                            && tip.contains(x, y)
                    })
                {
                    return;
                }
                link_target = source.map(|source| (source, url));
                let note = (url.strip_prefix("#fn-")).and_then(|n| {
                    app.preview
                        .markdown
                        .session
                        .parsed
                        .as_ref()?
                        .footnote_text(n)
                });
                let text = match note {
                    Some(note) => note,
                    None if url.starts_with("#fnref-") => return,
                    None => url.clone(),
                };
                // 无法打开的链接另起一行显示原因。
                let text = match app.preview.markdown.links.get(url) {
                    Some(broken) => format!("{text}\n{}", broken.reason()),
                    None => text,
                };
                let key = if cfg!(target_os = "macos") {
                    "⌘"
                } else {
                    "Ctrl"
                };
                match app.pointer.hover {
                    Hover::MarkdownLinkText(_) => {
                        let hint = t!("preview-markdown-link-hint", key = key);
                        (*rect, format!("{text}\n{hint}"))
                    }
                    _ => (*rect, text),
                }
            }
            Hover::MarkdownLink(i)
                if app
                    .hits
                    .markdown_links
                    .get(i)
                    .is_some_and(|(_, url)| url == crate::app::preview::markdown::laid::COPY) =>
            {
                let (rect, _) = &app.hits.markdown_links[i];
                (*rect, t!("preview-code-copy").to_owned())
            }
            Hover::MarkdownLink(i) => {
                use plinth_preview::markdown::properties::control::{
                    NestedAction, PropertyControl, RowAction,
                };
                let (Some((rect, _)), Some(control)) =
                    (app.hits.markdown_links.get(i), app.hits.property_control(i))
                else {
                    return;
                };
                let (x, y) = app.mouse();
                if !rect.contains(x, y) {
                    return;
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
                    _ => return,
                };
                (*rect, label.to_owned())
            }
            Hover::SourceButton(button) => {
                let Some((rect, label)) = app.source_button_tooltip_rect(button) else {
                    return;
                };
                (rect, label.to_owned())
            }
            _ => return,
        },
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
    const RADIUS: f32 = 6.0;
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
        let arrow = (rect.h >= RADIUS * 2.0 + ARROW_HALF * 2.0 + 1.0).then(|| {
            let ay = (button.y + button.h / 2.0).clamp(
                rect.y + RADIUS + ARROW_HALF + 0.5,
                (rect.bottom() - RADIUS - ARROW_HALF - 0.5).max(rect.y + RADIUS + ARROW_HALF + 0.5),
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
        let arrow = (rect.w >= RADIUS * 2.0 + ARROW_HALF * 2.0 + 1.0).then(|| {
            let ax = (button.x + button.w / 2.0).clamp(
                rect.x + RADIUS + ARROW_HALF + 0.5,
                (rect.right() - RADIUS - ARROW_HALF - 0.5).max(rect.x + RADIUS + ARROW_HALF + 0.5),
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
    frame.within(bounds, |frame| {
        frame.shadow(rect, RADIUS, 8.0, 2.0, shadow, None);
    });
    if let Some(pts) = arrow {
        frame.polygon(&pts, bg, bounds);
    }
    frame.rect_clipped(rect, bg, RADIUS, bounds);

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

/// 返回面板/工作区部件的悬停提示（按钮矩形和简洁提示文本）；没有提示时返回 `None`。
pub(in crate::view) fn panel_tooltip(app: &App) -> Option<(Rect, String)> {
    use crate::app::{DiffTarget, OutlineTarget, ResultRow};
    use crate::layout::{PanelButton, PanelTool, RowAction, SearchButton};
    match app.pointer.hover {
        Hover::Start(action @ crate::app::StartAction::Update(_)) => {
            let (rect, _) = app.hits.start.iter().find(|(_, entry)| *entry == action)?;
            Some((*rect, super::status::update_tooltip(app)?))
        }
        Hover::NotebookNav(target) => {
            use crate::app::workspace::notebook::SidebarTarget::*;
            let nav = &app.panels.sidebar.navigation;
            match target {
                FilesTab => Some((nav.files_tab, t!("workspace-tip-files").to_owned())),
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
                NewNote => Some((nav.new_note, t!("workspace-tip-new-note").to_owned())),
                NewFolder => Some((nav.new_folder, t!("workspace-tip-new-folder").to_owned())),
                CollapseAll => Some((
                    nav.collapse_all,
                    if app.tree_has_expanded_folders() {
                        t!("workspace-tip-collapse-all")
                    } else {
                        t!("workspace-tip-expand-all")
                    }
                    .to_owned(),
                )),
                TreeMenu => Some((nav.tree_menu, t!("workspace-tip-sort").to_owned())),
                ViewModeToggle => {
                    let label = if app.panels.sidebar.file_mode
                        == crate::app::workspace::SidebarFileMode::FlatList
                    {
                        t!("workspace-tip-tree")
                    } else {
                        t!("workspace-tip-flat")
                    };
                    Some((nav.view_mode, label.to_owned()))
                }
                FolderMenu => app.editor.root().map(|root| {
                    let tip = match app.cloud_upload_issue() {
                        Some(path) => t!(
                            "workspace-icloud-upload-issue",
                            name = plinth_editor::display_name(path).into_owned()
                        ),
                        None => plinth_editor::display_name(root).into_owned(),
                    };
                    (nav.folder_menu, tip)
                }),
                OpenFolder => Some((
                    nav.open_folder,
                    t!("workspace-notebook-open-folder").to_owned(),
                )),
                MoreFolders => Some((nav.more, t!("workspace-notebook-more-folders").to_owned())),
                Update(_) => super::status::update_tooltip(app).map(|text| (nav.update, text)),
                Settings => Some((nav.settings, t!("workspace-tip-settings").to_owned())),
                _ => None,
            }
        }
        Hover::TerminalHeader(hit @ crate::app::terminal::HeaderHit::New) => {
            let rect = app.hits.terminal.iter().find(|(_, h)| *h == hit)?.0;
            Some((rect, t!("terminal-new").to_owned()))
        }
        Hover::TerminalHeader(hit @ crate::app::terminal::HeaderHit::Tab(i))
            if app.terminal_tab_list().is_some() =>
        {
            let rect = app.hits.terminal.iter().find(|(_, h)| *h == hit)?.0;
            Some((rect, app.terminal.tabs.get(i)?.label().to_owned()))
        }
        Hover::TerminalHeader(hit @ crate::app::terminal::HeaderHit::ShellMenu) => {
            let rect = app.hits.terminal.iter().find(|(_, h)| *h == hit)?.0;
            Some((rect, t!("terminal-shell-select").to_owned()))
        }
        Hover::TerminalHeader(hit @ crate::app::terminal::HeaderHit::Find(part)) => {
            use crate::app::terminal::FindPart;
            let label = match part {
                FindPart::Bar => return None,
                FindPart::Previous => t!("cmd-find-previous"),
                FindPart::Next => t!("cmd-find-next"),
                FindPart::Close => t!("workspace-find-close"),
                FindPart::Case => t!("workspace-find-match-case"),
                FindPart::Word => t!("workspace-find-whole-word"),
                FindPart::Regex => t!("workspace-find-use-regex"),
            };
            let rect = app.hits.terminal.iter().find(|(_, h)| *h == hit)?.0;
            Some((rect, label.to_owned()))
        }
        Hover::TerminalHeader(hit @ crate::app::terminal::HeaderHit::Maximize) => {
            let rect = app.hits.terminal.iter().find(|(_, h)| *h == hit)?.0;
            let label = if app.terminal.maximized {
                t!("workspace-tip-restore")
            } else {
                t!("workspace-tip-maximize")
            };
            Some((rect, label.to_owned()))
        }
        Hover::TerminalHeader(hit @ crate::app::terminal::HeaderHit::Position) => {
            let rect = app.hits.terminal.iter().find(|(_, h)| *h == hit)?.0;
            let label = if app.terminal_right() {
                t!("terminal-dock-bottom")
            } else {
                t!("terminal-dock-right")
            };
            Some((rect, label.to_owned()))
        }
        Hover::TerminalHeader(hit @ crate::app::terminal::HeaderHit::Hide) => {
            let rect = app.hits.terminal.iter().find(|(_, h)| *h == hit)?.0;
            Some((rect, t!("workspace-tip-collapse").to_owned()))
        }
        Hover::Status(item @ crate::app::StatusItem::ReadOnly) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, t!("workspace-tip-readonly").to_owned()))
        }
        Hover::Status(item @ crate::app::StatusItem::Update) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, crate::view::status::update_tooltip(app)?))
        }
        Hover::Status(item @ crate::app::StatusItem::Settings) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, t!("workspace-tip-settings").to_owned()))
        }
        Hover::Status(item @ crate::app::StatusItem::Words) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, t!("workspace-status-words-tip").to_owned()))
        }
        Hover::Status(item @ crate::app::StatusItem::Zoom) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, t!("workspace-status-zoom-tip").to_owned()))
        }
        Hover::Status(item @ crate::app::StatusItem::Backlinks) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, t!("workspace-status-backlinks-tip").to_owned()))
        }
        Hover::Status(item @ crate::app::StatusItem::HeadingOutline) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, t!("workspace-status-outline-tip").to_owned()))
        }
        Hover::Status(item @ crate::app::StatusItem::Position) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, t!("workspace-status-position-tip").to_owned()))
        }
        Hover::Status(item @ crate::app::StatusItem::SaveState) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, t!("workspace-status-save-state-tip").to_owned()))
        }
        Hover::Status(item @ crate::app::StatusItem::EncodingEol) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, t!("workspace-status-encoding-tip").to_owned()))
        }
        Hover::Status(item @ crate::app::StatusItem::SpellCheck) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, t!("workspace-status-spell-tip").to_owned()))
        }
        Hover::Status(item @ crate::app::StatusItem::FocusMode) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, t!("workspace-status-focus-tip").to_owned()))
        }
        Hover::Status(item @ crate::app::StatusItem::TypewriterMode) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, t!("workspace-status-typewriter-tip").to_owned()))
        }
        Hover::Status(item @ crate::app::StatusItem::TextDirection) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, t!("workspace-status-text-direction-tip").to_owned()))
        }
        Hover::Outline(OutlineTarget::Pin) => {
            let rect = app
                .hits
                .outline
                .iter()
                .find(|(_, t)| *t == OutlineTarget::Pin)?
                .0;
            let label = if app.panels.outline.pinned {
                t!("workspace-doc-outline-unpin")
            } else {
                t!("workspace-doc-outline-pin")
            };
            Some((rect, label.to_owned()))
        }
        Hover::Diff(target) => {
            let rect = app.hits.diff.iter().find(|(_, t)| *t == target)?.0;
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
        Hover::TabList => Some((app.tabs.list?, t!("workspace-tip-all-tabs").to_owned())),
        Hover::NewTab => (app.tabs.new_tab.w > 0.0).then(|| {
            (
                app.tabs.new_tab,
                t!("workspace-notebook-new-tab").to_owned(),
            )
        }),
        Hover::DocAction(button) => {
            use crate::app::workspace::doc_chrome::DocActionButton;
            match button {
                #[cfg(not(target_arch = "wasm32"))]
                DocActionButton::Plugin(i) => {
                    let item = app.extensions.items.get(i)?;
                    let rect = app
                        .doc_action_rects()
                        .into_iter()
                        .find(|(_, b)| *b == button)?
                        .0;
                    Some((rect, format!("{} · {}", item.title, item.id)))
                }
                DocActionButton::More => (app.layout.doc_actions.w > 0.0).then(|| {
                    let more = app.doc_action_rects()[0].0;
                    (more, t!("workspace-tip-more").to_owned())
                }),
            }
        }
        Hover::ViewTab(view) => {
            let rect = app.sidebar_tabs().into_iter().find(|(_, v)| *v == view)?.0;
            Some((rect, view.label()))
        }
        Hover::Panel(PanelButton::Tool(tool)) => {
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
        Hover::Panel(PanelButton::Expand) => {
            let label = if app.panels.global.replace_open {
                t!("workspace-tip-hide-replace")
            } else {
                t!("workspace-tip-replace")
            };
            Some((app.panel_parts().expand, label.to_owned()))
        }
        Hover::Panel(
            button @ (PanelButton::Case
            | PanelButton::Word
            | PanelButton::Regex
            | PanelButton::ReplaceAll),
        ) => {
            let parts = app.panel_parts();
            let (rect, same) = match button {
                PanelButton::Case => (parts.case_toggle, SearchButton::Case),
                PanelButton::Word => (parts.word_toggle, SearchButton::Word),
                PanelButton::Regex => (parts.regex_toggle, SearchButton::Regex),
                _ => (parts.replace_all, SearchButton::ReplaceAll),
            };
            Some((rect, same.label()))
        }
        Hover::Panel(PanelButton::Ignored) => Some((
            app.panel_parts().ignored_toggle,
            t!("workspace-search-include-ignored").to_owned(),
        )),
        Hover::Panel(PanelButton::Details) => {
            let label = if app.panels.global.details_open {
                t!("workspace-search-hide-filters")
            } else {
                t!("workspace-search-filter-files")
            };
            Some((app.panel_parts().details, label.to_owned()))
        }
        Hover::RowAction(index, action) => {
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
