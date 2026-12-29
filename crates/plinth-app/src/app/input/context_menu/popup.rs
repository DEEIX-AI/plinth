//! 窗口内绘制的菜单：没有系统菜单可用时（macOS 以外的平台，以及没有窗口的测试中），
//! 右键菜单和按钮菜单在窗口里画出来，由应用自己处理悬停、点击和按键。
//!
//! 菜单项从 [`MenuEntry`] 生成，编号与系统菜单相同，选中后按编号找回命令，交给
//! [`App::run_menu_command`]；状态栏路径的目录菜单例外，各行是文件和目录
//! （[`PopupRow::Entry`]），目录停留时才读内容。只有命令的菜单可以键入文字筛选（见
//! [`PopupMenu::query`]），语言、编码这类长列表不必逐行移动。

use std::path::{Path, PathBuf};

use winit::event::MouseButton;
use winit::keyboard::{Key, NamedKey};

use plinth_i18n::t;

use super::*;

/// 标签列表菜单的图标边长（逻辑像素）。
///
/// 文件图标为 12 × 15，无法放入其他菜单 15 × 12 的图标位，因此改用 16 × 16 的图标位，
/// 状态栏路径的目录菜单也使用该尺寸。
pub(super) const TAB_LIST_ICON: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkspaceMenuIcon {
    Builtin,
    Cloud,
    Local,
}

impl WorkspaceMenuIcon {
    pub(crate) fn for_path(path: &Path, managed: bool) -> Self {
        if managed {
            Self::Builtin
        } else if crate::system::detect_sync_provider(path).is_system_managed() {
            Self::Cloud
        } else {
            Self::Local
        }
    }
}

/// 菜单项左边的图标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuIcon {
    /// 最近打开的目录：与文件树中的目录相同的图标和颜色。
    Folder,
    /// 工作区切换菜单项：区分为内置、云盘或本地文件夹，并标记是否置顶。
    Workspace {
        kind: WorkspaceMenuIcon,
        pinned: bool,
    },
    /// 最近打开的一组目录：两个叠放的目录。
    Folders,
    /// 标签列表的第几项：标签上的图标（文件类型图标，日志标签为 Git 图标）。
    Tab(usize),
    /// 目录菜单中的文件：文件类型的记号和它在深色、浅色配色下的颜色（同文件树）。
    File(icons::FileGlyph, [u32; 2]),
    /// Windows / Linux 窗口内菜单的单色矢量锚点图标。
    Anchor(crate::icons::UiIcon),
    /// Callout 提示块类别切换菜单中的单色矢量图标（非 macOS 与无窗口测试使用）。
    Callout(plinth_preview::markdown::Alert),
}

impl MenuIcon {
    /// 图标位的逻辑尺寸（宽，高）。
    pub(crate) fn size(self) -> (f32, f32) {
        match self {
            MenuIcon::Tab(_) | MenuIcon::File(..) => (TAB_LIST_ICON, TAB_LIST_ICON),
            MenuIcon::Folder | MenuIcon::Folders => MENU_ICON,
            MenuIcon::Workspace { .. } => (15.0, 14.0),
            MenuIcon::Anchor(_) | MenuIcon::Callout(_) => (14.0, 14.0),
        }
    }
}

/// 在 `center` 处绘制 Callout 类别切换菜单的单色矢量图标，对应 macOS 的五枚 SF Symbol。
pub(crate) fn draw_callout_menu_icon(
    frame: &mut plinth_render::Frame<'_>,
    alert: plinth_preview::markdown::Alert,
    (cx, cy): (f32, f32),
    color: plinth_render::Color,
    clip: Rect,
) {
    use plinth_preview::markdown::Alert;
    use plinth_render::Stroke;

    let r = 5.6;
    let strokes: &[Stroke] = match alert {
        Alert::Note => &[
            Stroke::Circle(cx, cy, r),
            Stroke::Line(cx, cy - 2.35, cx, cy - 2.25),
            Stroke::Line(cx, cy - 0.3, cx, cy + 2.65),
        ],
        Alert::Tip => &[
            Stroke::Circle(cx, cy - 0.9, 3.6),
            Stroke::Line(cx - 1.9, cy + 3.6, cx + 1.9, cy + 3.6),
            Stroke::Line(cx - 1.25, cy + 5.1, cx + 1.25, cy + 5.1),
        ],
        Alert::Important => &[
            Stroke::Circle(cx, cy, r),
            Stroke::Line(cx, cy - 2.75, cx, cy + 0.7),
            Stroke::Line(cx, cy + 2.4, cx, cy + 2.55),
        ],
        Alert::Warning => &[
            Stroke::Line(cx, cy - 5.1, cx + 5.3, cy + 4.3),
            Stroke::Line(cx + 5.3, cy + 4.3, cx - 5.3, cy + 4.3),
            Stroke::Line(cx - 5.3, cy + 4.3, cx, cy - 5.1),
            Stroke::Line(cx, cy - 1.7, cx, cy + 1.2),
            Stroke::Line(cx, cy + 2.6, cx, cy + 2.75),
        ],
        Alert::Caution => &[
            Stroke::Circle(cx, cy, r),
            Stroke::Line(cx - 2.2, cy - 2.2, cx + 2.2, cy + 2.2),
            Stroke::Line(cx + 2.2, cy - 2.2, cx - 2.2, cy + 2.2),
        ],
    };
    frame.stroke(strokes, 1.2, color, clip);
}

/// 窗口内菜单何时为命令/子菜单附加克制锚点图标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum PopupAnchorMode {
    None,
    TopLevelOnly,
    AppMenuRoot,
}

/// 子菜单 `items` 这一行用谁的图标：第一项打开整个目录组时用它的，其余子菜单没有图标。
pub(super) fn submenu_lead(items: &[MenuEntry]) -> Option<MenuCommand> {
    match items.first() {
        Some(&MenuEntry::Item(command @ MenuCommand::OpenGroup(_), _)) => Some(command),
        _ => None,
    }
}

/// 菜单中的一行。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PopupRow {
    Heading(String),
    /// 分隔线。
    Separator,
    /// 一条命令：文字、左边的图标、快捷键的显示文字、是否可用、是否打勾、编号（同系统菜单的
    /// tag）。
    Item {
        label: MenuLabel,
        icon: Option<MenuIcon>,
        key: String,
        enabled: bool,
        checked: bool,
        tag: isize,
        destructive: bool,
        /// `MenuCommand::Font(idx)` 在 `plinth_render::installed_fonts()` 中的下标，避免每帧反查。
        preview_font: Option<usize>,
    },
    /// 子菜单：标题、图标、是否打勾、子项。
    Submenu {
        label: MenuLabel,
        icon: Option<MenuIcon>,
        checked: bool,
        rows: Vec<PopupRow>,
    },
    /// 目录菜单中的一个文件或目录，含名字、路径、是否目录、是否打勾。
    ///
    /// 打勾表示当前文件及其各级上层目录。目录停留时展开内容，文件选中时打开。
    Entry {
        name: String,
        path: PathBuf,
        dir: bool,
        checked: bool,
    },
    /// 筛选时第一行写出键入的文字，前面是搜索图标；不能选中。
    Query(String),
    /// 内嵌四档正文宽度胶囊行（布尔值表示是否可用；可用时点击或 `←`/`→` 实时切换，不关闭菜单）。
    TextWidth(bool),
    /// 分组内就地展开/收起「查看更多」的开关行（点击或回车切换，不关闭菜单）。
    MoreToggle {
        id: usize,
        label: String,
        expanded: bool,
    },
}

/// 分组内折叠的更多菜单项（用于就地展开/收起与搜索穿透）。
#[derive(Debug, Clone)]
pub(crate) struct MoreGroup {
    pub label: String,
    pub expanded_label: String,
    pub expanded: bool,
    pub rows: Vec<PopupRow>,
}

impl PopupRow {
    /// 是否可以悬停和选中；分隔线和不可用的命令返回 `false`。
    pub(crate) fn selectable(&self) -> bool {
        match self {
            PopupRow::Heading(_) | PopupRow::Separator | PopupRow::Query(_) => false,
            PopupRow::Item { enabled, .. } => *enabled,
            PopupRow::Submenu { .. } | PopupRow::Entry { .. } | PopupRow::MoreToggle { .. } => true,
            PopupRow::TextWidth(enabled) => *enabled,
        }
    }

    /// 是否在停留时展开子菜单：子菜单行和目录行返回 `true`。
    fn expands(&self) -> bool {
        matches!(
            self,
            PopupRow::Submenu { .. } | PopupRow::Entry { dir: true, .. }
        )
    }
}

/// 窗口内菜单局部交互命中（例如悬停显现的工作目录移除关闭按钮）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PopupHit {
    /// 移除工作目录列表菜单中下标为 `idx`（`roots[idx]`, `idx > 0`）的目录。
    RemoveWorkspace(usize),
    #[cfg(not(target_arch = "wasm32"))]
    RemoveTheme(usize),
    /// 清空带顶部圆角搜索框的选择器中的搜索词。
    ClearSearch,
    /// 点击字体选择器底部的固定按钮（打开字体库与降级链二级页）。
    FooterAction,
    /// 内嵌正文宽度胶囊点击某档位（就地应用，不关闭菜单）。
    TextWidth(plinth_config::TextWidth),
}

impl PopupHit {
    /// 点击后会关闭菜单或打开确认弹窗的局部控件，统一延后至 `MouseUp` 触发以支持移出取消。
    fn defers_to_mouse_up(self) -> bool {
        !matches!(
            self,
            Self::RemoveWorkspace(_) | Self::ClearSearch | Self::TextWidth(_)
        )
    }
}

/// 打开着的一级菜单：最外层的菜单，或者展开的子菜单。
#[derive(Debug, Clone, Default)]
pub(crate) struct PopupLevel {
    /// 各行。
    pub rows: Vec<PopupRow>,
    /// 子菜单展开自哪一行（上一级菜单里的下标）；最外层为 `None`。
    pub parent: Option<usize>,
    /// 鼠标或键盘停在的那一行。
    pub hover: Option<usize>,
    /// 内容比菜单高时向下滚动的距离（逻辑像素）。
    pub scroll: f32,
    /// 绘制时记下的外框；还没有绘制过时为空。
    pub rect: Rect,
    /// 绘制时记下的各行位置（已减去滚动距离），与 `rows` 一一对应。
    pub row_rects: Vec<Rect>,
    /// 内容的总高度（逻辑像素），绘制时记下，滚动时限制范围。
    pub content: f32,
    /// 可滚动列表视口高度（逻辑像素）；带固定搜索框的选择器菜单小于 `rect.h`。
    pub scroll_viewport_h: f32,
    /// 可滚动列表视口矩形（逻辑像素）；选择器用于裁剪行命中与滚动定位。
    pub list_clip: Rect,
    /// 最近一次绘制时通过 `plinth-cpui` 收集的局部控件命中表（如 `#230` 目录关闭按钮）。
    pub hits: crate::ui::HitMap<PopupHit>,
    /// 指针最近一次悬停到的局部控件标识（用于水平移入行尾按钮时触发局部重绘）。
    pub hovered_hit: Option<PopupHit>,
}

/// 窗口内绘制的菜单。
#[derive(Debug, Clone)]
pub(crate) struct PopupMenu {
    /// 打开着的各级菜单，第 0 级是弹出的菜单。
    pub levels: Vec<PopupLevel>,
    /// 弹出的位置：菜单的左上角；`right_aligned` 时是右上角。
    pub at: (f32, f32),
    /// 菜单向左展开（拆分按钮、标签列表的菜单）。
    pub right_aligned: bool,
    /// 打勾的那一行对准 `at`（状态栏的缩进、行尾菜单，和弹出式按钮一样）。
    pub at_checked: bool,
    /// 第一级菜单的最小宽度（逻辑像素）；没有要求时为 0。
    pub min_width: f32,
    /// 目录菜单：当前文件的路径，展开目录时据此给它的各级上层目录打勾；其他菜单为 `None`。
    pub current: Option<PathBuf>,
    /// 键入的筛选输入框；支持光标移动、选区、复制/粘贴、全选和撤销。
    ///
    /// 只在第一级各行全是命令（没有子菜单、目录项）时筛选：按名称不区分大小写地匹配，名称以
    /// 键入的文字开头的排在前面，其余保持原来的顺序。
    pub query_field: crate::field::TextField,
    /// 正在搜索框内拖拽选字。
    pub(crate) dragging_query: bool,
    /// 开始筛选前第一级的全部行；没有筛选时为 `None`。
    all: Option<Vec<PopupRow>>,
    /// 带有 `MoreToggle` 占位符的原始行模板（未展开时保留折叠位置）。
    base_rows: Option<Vec<PopupRow>>,
    /// 各折叠分组的标签、展开状态与子行。
    pub(crate) more_groups: Vec<MoreGroup>,
    /// 搜索框为空且无拼音组字时显示的占位提示；仅桌面主菜单或搜索选择器设置。
    pub search_placeholder: Option<String>,
    /// 主题选择器的下拉菜单使用固定搜索框，不播放展开动画。
    pub picker_style: bool,
    /// 弹窗最大高度（逻辑像素）；超出后仅列表区域可滚动。
    pub max_height: Option<f32>,
    /// 顶部圆角搜索框选择器底部的固定操作按钮文字（例如「字体库与降级链…」）。
    pub footer_action: Option<String>,
    /// 首次绘制 picker 时把初始选中项（如当前字体/主题）滚动到可见范围内。
    pub reveal_initial_hover: bool,
    /// 搜索框中正在输入的输入法预编辑文字。
    pub preedit: String,
    /// 当前展开级联子菜单时在父行上最后停留的锚点（用于构造 [`plinth_cpui::headless::SafePolygon`]）。
    submenu_origin: Option<(f32, f32)>,
    /// 打开本次菜单的那一次按下位置；松开前若拖移超过统一拖动阈值并落在可选项上则直接触发（macOS press-drag-release）。
    pub(crate) opened_on_press: Option<(f32, f32)>,
    /// 菜单已打开后在某个会关闭菜单的条目上按下，待松开时仍在该条目上才提交。
    pub(crate) tracking_press: bool,
    /// `picker_style` 菜单首次绘制时若因下方空间不足向上翻转，则记住触发控件高度，避免过滤变矮后漂移脱钩。
    pub(crate) flipped_above_trigger_h: Option<f32>,
    /// 悬停在子菜单触发行上的延迟展开目标（防止纵向滑过时闪开子菜单）。
    pub(crate) pending_submenu: Option<(usize, usize, web_time::Instant)>,
}

const SUBMENU_HOVER_DELAY: web_time::Duration = web_time::Duration::from_millis(130);

impl PopupMenu {
    /// 由第一级菜单的各行 `rows` 创建。
    ///
    /// `at` 是弹出位置，`flags` 是 `(at_checked, right_aligned)` 两个标志。
    pub(crate) fn new(rows: Vec<PopupRow>, at: (f32, f32), flags: (bool, bool)) -> PopupMenu {
        PopupMenu {
            levels: vec![PopupLevel {
                rows,
                ..PopupLevel::default()
            }],
            at,
            at_checked: flags.0,
            right_aligned: flags.1,
            min_width: 0.0,
            current: None,
            query_field: crate::field::TextField::default(),
            dragging_query: false,
            all: None,
            base_rows: None,
            more_groups: Vec::new(),
            search_placeholder: None,
            picker_style: false,
            max_height: None,
            footer_action: None,
            reveal_initial_hover: false,
            preedit: String::new(),
            submenu_origin: None,
            opened_on_press: None,
            tracking_press: false,
            flipped_above_trigger_h: None,
            pending_submenu: None,
        }
    }

    /// 是否可以键入文字筛选：带顶部搜索框的桌面主菜单始终支持筛选，其它菜单只在没有子菜单或
    /// 目录项时筛选。
    pub(in crate::app) fn filterable(&self) -> bool {
        if self.search_placeholder.is_some() {
            return true;
        }
        let rows = self.all.as_ref().unwrap_or(&self.levels[0].rows);
        self.levels.len() == 1
            && !(rows.iter()).any(|r| {
                matches!(
                    r,
                    PopupRow::Heading(_) | PopupRow::Submenu { .. } | PopupRow::Entry { .. }
                )
            })
    }

    /// 安装分组内「查看更多」折叠组，并将模板行物化到第 0 级菜单。
    pub(crate) fn install_more_groups(&mut self, groups: Vec<MoreGroup>) {
        if groups.is_empty() {
            return;
        }
        let template = self.levels[0].rows.clone();
        self.levels[0].rows = materialize_more_rows(&template, &groups);
        self.base_rows = Some(template);
        self.more_groups = groups;
    }

    /// 当前搜索框内的筛选文字。
    pub(crate) fn query(&self) -> &str {
        self.query_field.text()
    }

    /// 切换第 `id` 个「查看更多」分组的展开/收起状态，不关闭菜单。
    pub(crate) fn toggle_more(&mut self, id: usize) {
        let Some(group) = self.more_groups.get_mut(id) else {
            return;
        };
        group.expanded = !group.expanded;
        if self.query().is_empty()
            && let Some(template) = self.base_rows.as_deref()
        {
            let rows = materialize_more_rows(template, &self.more_groups);
            let hover_toggle = rows
                .iter()
                .position(|r| matches!(r, PopupRow::MoreToggle { id: gid, .. } if *gid == id));
            let level = &mut self.levels[0];
            level.rows = rows;
            level.row_rects.clear();
            level.hover = hover_toggle.or_else(|| level.rows.iter().position(PopupRow::selectable));
        }
    }

    /// 按当前 [`Self::query_field`] 的文字重新筛选第一级各行，同时保留输入框的光标、选区与撤销栈。
    pub(crate) fn sync_query(&mut self) {
        let query = self.query_field.text().to_owned();
        self.levels.truncate(1);
        self.submenu_origin = None;
        self.preedit.clear();
        if self.all.is_none() {
            let rect = self.levels[0].rect;
            if rect.w > 0.0 {
                if self.picker_style {
                    self.min_width = self.min_width.max(rect.w);
                } else {
                    (self.at, self.min_width) = ((rect.x, rect.y), rect.w);
                    (self.right_aligned, self.at_checked) = (false, false);
                }
            }
            self.all = Some(self.levels[0].rows.clone());
        }
        let recursive = self.search_placeholder.is_some() && !self.picker_style;
        let rows = if query.is_empty() {
            let saved = self.all.take().unwrap_or_default();
            if let Some(template) = self.base_rows.as_deref() {
                materialize_more_rows(template, &self.more_groups)
            } else {
                saved
            }
        } else if recursive {
            filtered_recursive(self.all.as_deref().unwrap_or_default(), &query)
        } else if let Some(template) = self.base_rows.as_deref() {
            let mut pool = Vec::new();
            for row in template {
                if let PopupRow::MoreToggle { id, .. } = row
                    && let Some(group) = self.more_groups.get(*id)
                {
                    pool.extend(group.rows.iter().cloned());
                } else {
                    pool.push(row.clone());
                }
            }
            filtered(&pool, &query)
        } else {
            filtered(self.all.as_deref().unwrap_or_default(), &query)
        };
        let level = &mut self.levels[0];
        level.rows = rows;
        level.scroll = 0.0;
        level.hover = if self.picker_style {
            level
                .rows
                .iter()
                .position(|r| matches!(r, PopupRow::Item { checked: true, .. }))
                .or_else(|| level.rows.iter().position(PopupRow::selectable))
        } else if recursive && query.is_empty() {
            None
        } else {
            level.rows.iter().position(PopupRow::selectable)
        };
    }

    /// 把筛选文字换成 `query`，按它重新列出第一级的各行，停在第一个能选的行上。
    ///
    /// 第一次筛选时把菜单固定在当前的位置和宽度：列出的行变少时菜单不移动、不变窄。
    pub(crate) fn set_query(&mut self, query: String) {
        self.query_field.set_text(&query);
        if query.is_empty() {
            self.query_field.set_caret(0, false);
        } else {
            self.query_field.set_caret(query.len(), false);
        }
        self.sync_query();
    }
}

fn materialize_more_rows(template: &[PopupRow], groups: &[MoreGroup]) -> Vec<PopupRow> {
    let mut out = Vec::with_capacity(template.len());
    for row in template {
        if let PopupRow::MoreToggle { id, .. } = row
            && let Some(group) = groups.get(*id)
        {
            if group.expanded {
                out.extend(group.rows.iter().cloned());
                out.push(PopupRow::MoreToggle {
                    id: *id,
                    label: group.expanded_label.clone(),
                    expanded: true,
                });
            } else {
                out.push(PopupRow::MoreToggle {
                    id: *id,
                    label: group.label.clone(),
                    expanded: false,
                });
            }
        } else {
            out.push(row.clone());
        }
    }
    out
}

/// `all` 中名称含有 `query`（不区分大小写）的命令，前面加一行写出键入的文字；名称以 `query`
/// 开头的排在前面。没有匹配时在键入的文字下面写一行不可选的说明。
fn filtered(all: &[PopupRow], typed: &str) -> Vec<PopupRow> {
    let trimmed = typed.trim();
    let tokens: Vec<String> = trimmed.split_whitespace().map(str::to_lowercase).collect();
    let first_token = tokens.first().map(String::as_str).unwrap_or("");
    let mut matched: Vec<(bool, &PopupRow)> = (all.iter())
        .filter_map(|row| match row {
            PopupRow::Item { label, .. } => {
                let title = label.title.to_lowercase();
                let detail = label
                    .detail
                    .as_deref()
                    .map(str::to_lowercase)
                    .unwrap_or_default();
                let hit = tokens
                    .iter()
                    .all(|tok| title.contains(tok) || detail.contains(tok));
                hit.then(|| (!title.starts_with(first_token), row))
            }
            _ => None,
        })
        .collect();
    matched.sort_by_key(|(later, _)| *later);
    let mut rows = vec![PopupRow::Query(typed.to_owned())];
    if matched.is_empty() {
        rows.push(PopupRow::Item {
            label: MenuLabel::plain(t!("menu-filter-no-match")),
            icon: None,
            key: String::new(),
            enabled: false,
            checked: false,
            tag: 0,
            destructive: false,
            preview_font: None,
        });
    }
    rows.extend(matched.into_iter().map(|(_, row)| row.clone()));
    rows
}

/// 递归检索带级联子菜单的桌面主菜单：同时匹配命令名与所属子菜单路径。
fn filtered_recursive(all: &[PopupRow], typed: &str) -> Vec<PopupRow> {
    fn visit<'a>(
        rows: &'a [PopupRow],
        trail: &mut Vec<&'a str>,
        query: &str,
        out: &mut Vec<((bool, bool, bool), PopupRow)>,
    ) {
        for row in rows {
            match row {
                PopupRow::Item {
                    label,
                    icon,
                    key,
                    enabled,
                    checked,
                    tag,
                    destructive,
                    preview_font,
                } if *tag > 0 => {
                    let title = label.title.to_lowercase();
                    let title_hit = title.contains(query);
                    let trail_hit = trail.iter().any(|t| t.to_lowercase().contains(query));
                    if title_hit || trail_hit {
                        let mut item_label = label.clone();
                        if item_label.subtitle.is_none() && !trail.is_empty() {
                            item_label.subtitle = Some(trail.join(" › "));
                        }
                        out.push((
                            (!enabled, !title.starts_with(query), !title_hit),
                            PopupRow::Item {
                                label: item_label,
                                icon: *icon,
                                key: key.clone(),
                                enabled: *enabled,
                                checked: *checked,
                                tag: *tag,
                                destructive: *destructive,
                                preview_font: *preview_font,
                            },
                        ));
                    }
                }
                PopupRow::Submenu { label, rows, .. } => {
                    trail.push(label.title.as_str());
                    visit(rows, trail, query, out);
                    trail.pop();
                }
                _ => {}
            }
        }
    }

    let query = typed.to_lowercase();
    let mut matched = Vec::new();
    let mut trail = Vec::new();
    visit(all, &mut trail, &query, &mut matched);
    matched.sort_by_key(|(rank, _)| *rank);

    let mut rows = vec![PopupRow::Query(typed.to_owned())];
    if matched.is_empty() {
        rows.push(PopupRow::Item {
            label: MenuLabel::plain(t!("menu-filter-no-match")),
            icon: None,
            key: String::new(),
            enabled: false,
            checked: false,
            tag: 0,
            destructive: false,
            preview_font: None,
        });
    } else {
        rows.extend(matched.into_iter().map(|(_, row)| row));
    }
    rows
}

impl PopupMenu {
    /// 返回点 `(x, y)` 落在第几级菜单的第几行，行号是该级 `rows` 的下标。
    ///
    /// 落在菜单的空白处（上下边距）时行号为 `None`；不在任何一级菜单上时返回 `None`。
    pub(crate) fn hit(&self, x: f32, y: f32) -> Option<(usize, Option<usize>)> {
        // 后展开的子菜单压在上面，先查。
        self.levels.iter().enumerate().rev().find_map(|(l, level)| {
            if !level.rect.contains(x, y) {
                return None;
            }
            let row = if self.picker_style && l == 0 && level.list_clip.h > 0.0 {
                if level.row_rects.first().is_some_and(|r| r.contains(x, y)) {
                    Some(0)
                } else if level.list_clip.contains(x, y) {
                    level
                        .row_rects
                        .iter()
                        .enumerate()
                        .skip(1)
                        .find_map(|(i, r)| r.contains(x, y).then_some(i))
                } else {
                    None
                }
            } else {
                level.row_rects.iter().position(|r| {
                    r.contains(x, y)
                        && r.y >= level.rect.y
                        && r.bottom() <= level.rect.bottom() + 0.5
                })
            };
            Some((l, row))
        })
    }

    /// 停在第 `level` 级的第 `row` 行：更深的子菜单收起；这一行是子菜单时展开它。
    fn hover(&mut self, level: usize, row: Option<usize>) {
        self.levels.truncate(level + 1);
        self.submenu_origin = None;
        let current = &mut self.levels[level];
        current.hover = row.filter(|&r| current.rows[r].selectable());
        let Some(r) = current.hover else {
            return;
        };
        let rows = match &current.rows[r] {
            PopupRow::Submenu { rows, .. } => rows.clone(),
            PopupRow::Entry {
                path, dir: true, ..
            } => folder_rows(path, self.current.as_deref().unwrap_or(path)),
            _ => return,
        };
        self.levels.push(PopupLevel {
            rows,
            parent: Some(r),
            ..PopupLevel::default()
        });
    }

    /// 在最深一级菜单中把停着的行移到上一个或下一个能选的行，越过两端时绕回。
    fn step(&mut self, down: bool) {
        let level = self.levels.len() - 1;
        let rows = &self.levels[level].rows;
        if let Some(next) = crate::ui::headless::step_index(
            self.levels[level].hover,
            if down { 1 } else { -1 },
            rows.len(),
            true,
            |i| !rows[i].selectable(),
        ) {
            self.levels[level].hover = Some(next);
            self.reveal(level, next);
        }
    }

    /// 在最深一级菜单中跳到第一项或最后一项可选项（不绕回）。
    pub(in crate::app) fn jump_edge(&mut self, last: bool) {
        let level = self.levels.len() - 1;
        let rows = &self.levels[level].rows;
        let target = if last {
            rows.iter().rposition(PopupRow::selectable)
        } else {
            rows.iter().position(PopupRow::selectable)
        };
        if let Some(next) = target {
            self.levels[level].hover = Some(next);
            self.reveal(level, next);
        }
    }

    /// 在最深一级菜单中按可视行数翻页（至少 5 个可选项），到达首尾时停住。
    fn step_page(&mut self, down: bool) {
        let level = self.levels.len() - 1;
        let viewport = if self.levels[level].scroll_viewport_h > 0.0 {
            self.levels[level].scroll_viewport_h
        } else {
            self.levels[level].rect.h
        };
        let step = ((viewport / 25.0).floor() as usize).max(5);
        let selectable: Vec<usize> = self.levels[level]
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.selectable().then_some(i))
            .collect();
        if selectable.is_empty() {
            return;
        }
        let next = match self.levels[level]
            .hover
            .and_then(|cur| selectable.iter().position(|&i| i == cur))
        {
            Some(pos) if down => selectable[(pos + step).min(selectable.len() - 1)],
            Some(pos) => selectable[pos.saturating_sub(step)],
            None if down => selectable[step.min(selectable.len() - 1)],
            None => selectable[selectable.len() - 1],
        };
        self.levels[level].hover = Some(next);
        self.reveal(level, next);
    }

    /// 滚动第 `level` 级菜单，使第 `row` 行完整露出来。
    fn reveal(&mut self, level: usize, row: usize) {
        let picker = self.picker_style && level == 0;
        let level = &mut self.levels[level];
        let (Some(rect), true) = (level.row_rects.get(row), level.rect.h > 0.0) else {
            return;
        };
        let (top, bottom) = if picker && level.list_clip.h > 0.0 {
            (level.list_clip.y, level.list_clip.bottom())
        } else if picker {
            (
                level
                    .row_rects
                    .first()
                    .map_or(level.rect.y + POPUP_PAD, |r| r.bottom() + 2.0),
                level.rect.bottom() - POPUP_PAD,
            )
        } else {
            (level.rect.y + POPUP_PAD, level.rect.bottom() - POPUP_PAD)
        };
        let max = if level.scroll_viewport_h > 0.0 {
            (level.content - level.scroll_viewport_h).max(0.0)
        } else {
            (level.content - level.rect.h).max(0.0)
        };
        if rect.y < top {
            level.scroll -= top - rect.y;
        } else if rect.bottom() > bottom {
            level.scroll += rect.bottom() - bottom;
        }
        level.scroll = level.scroll.clamp(0.0, max);
    }
}

/// 菜单上下的内边距（逻辑像素，经验值）：菜单外框与第一行、最后一行之间各留出的空隙。
pub(crate) const POPUP_PAD: f32 = 5.0;
/// 左边打勾那一列的宽度（逻辑像素）：勾选标记宽 9.5、中心距列首 14.5，其余是与菜单外框的空隙。
pub(crate) const CHECK_COLUMN: f32 = 26.0;
/// 有图标的菜单中图标那一列的宽度（逻辑像素）：最宽的图标位 16，加上到文字的间距。
pub(crate) const ICON_COLUMN: f32 = 22.0;
/// 有图标的菜单中文字离菜单左边的距离（逻辑像素）。
pub(crate) const POPUP_TEXT_X: f32 = CHECK_COLUMN + ICON_COLUMN;

/// 返回目录菜单中目录 `dir` 的各行：文件和目录，目录与文件之间一条分隔线。
///
/// 读取失败、空目录或项数过多时有一行灰色的说明（`folder_entries`）。`current` 是当前文件，
/// 它和它的各级上层目录打勾。
pub(crate) fn folder_rows(dir: &Path, current: &Path) -> Vec<PopupRow> {
    use crate::app::status::breadcrumb::{FolderEntry, folder_entries};
    use plinth_editor::EntryKind;
    folder_entries(dir, current)
        .into_iter()
        .map(|entry| match entry {
            FolderEntry::Item {
                name,
                path,
                kind,
                checked,
            } => PopupRow::Entry {
                name,
                path,
                dir: kind == EntryKind::Dir,
                checked,
            },
            FolderEntry::Separator => PopupRow::Separator,
            FolderEntry::Note(note) => PopupRow::Item {
                label: MenuLabel::plain(&note),
                icon: None,
                key: String::new(),
                enabled: false,
                checked: false,
                tag: 0,
                destructive: false,
                preview_font: None,
            },
        })
        .collect()
}

impl App {
    /// 把菜单项 `entries` 变成窗口内菜单的各行；`numbered` 是已经编到的号。
    ///
    /// 编号方式与 [`MenuEntry::command_at`] 相同，因此选中后按编号就能找回命令。
    pub(in crate::app) fn popup_rows(
        &mut self,
        entries: &[MenuEntry],
        context: Context,
        anchor_mode: PopupAnchorMode,
        numbered: &mut isize,
    ) -> Vec<PopupRow> {
        let mut unused_more = Vec::new();
        self.popup_rows_with_more(entries, context, anchor_mode, numbered, &mut unused_more)
    }

    fn popup_item_row(
        &mut self,
        command: MenuCommand,
        enabled: bool,
        context: Context,
        anchor_mode: PopupAnchorMode,
        tag: isize,
    ) -> PopupRow {
        let mut key = command
            .shortcut(context)
            .map(|s| s.label(keymap::Os::CURRENT))
            .unwrap_or_default();
        if key.is_empty()
            && matches!(command, MenuCommand::DesktopAction(Action::Quit))
            && cfg!(target_os = "windows")
        {
            key = "Alt+F4".to_owned();
        }
        #[cfg(not(target_arch = "wasm32"))]
        let force_download = matches!(
            command,
            MenuCommand::Desktop(DesktopMenuCommand::InstallCatalogLanguage(_))
        );
        #[cfg(target_arch = "wasm32")]
        let force_download = false;
        let icon = if force_download {
            Some(MenuIcon::Anchor(
                crate::app::desktop_menu::spec::MenuAnchorIcon::Download.icon(),
            ))
        } else {
            self.menu_icon_kind(command).or_else(|| {
                (anchor_mode != PopupAnchorMode::None)
                    .then(|| match command {
                        MenuCommand::CalloutKind(alert) => Some(MenuIcon::Callout(alert)),
                        _ => super::anchors::command_anchor_icon(command)
                            .map(|a| MenuIcon::Anchor(a.icon())),
                    })
                    .flatten()
            })
        };
        PopupRow::Item {
            label: self.menu_label(command),
            icon,
            key,
            enabled,
            checked: self.menu_checked(command),
            tag,
            destructive: matches!(
                command,
                MenuCommand::Delete
                    | MenuCommand::PropertyNestedDelete
                    | MenuCommand::BaseDeleteView
                    | MenuCommand::DesktopAction(Action::Quit | Action::DeleteFile)
            ),
            preview_font: match command {
                MenuCommand::Font(idx) => Some(idx),
                MenuCommand::QuickFont(family, _) => plinth_render::find_installed_family(family),
                _ => None,
            },
        }
    }

    pub(in crate::app) fn popup_rows_with_more(
        &mut self,
        entries: &[MenuEntry],
        context: Context,
        anchor_mode: PopupAnchorMode,
        numbered: &mut isize,
        more_groups: &mut Vec<MoreGroup>,
    ) -> Vec<PopupRow> {
        let mut rows = Vec::new();
        for entry in entries {
            match entry {
                MenuEntry::Item(command, enabled) => {
                    *numbered += 1;
                    rows.push(self.popup_item_row(
                        *command,
                        *enabled,
                        context,
                        anchor_mode,
                        *numbered,
                    ));
                }
                // macOS 按住 `⌥` 时用备选项替换前一项（对齐 AppKit `isAlternate`），其余时候只占编号。
                MenuEntry::Alternate(command, enabled) => {
                    *numbered += 1;
                    if cfg!(target_os = "macos")
                        && self.pointer.modifiers.alt_key()
                        && let Some(prev @ PopupRow::Item { .. }) = rows.last_mut()
                    {
                        *prev = self.popup_item_row(
                            *command,
                            *enabled,
                            context,
                            anchor_mode,
                            *numbered,
                        );
                    }
                }
                MenuEntry::Submenu(title, submenu_icon, items) => {
                    let child_mode = match anchor_mode {
                        PopupAnchorMode::AppMenuRoot => PopupAnchorMode::TopLevelOnly,
                        PopupAnchorMode::TopLevelOnly | PopupAnchorMode::None => {
                            PopupAnchorMode::None
                        }
                    };
                    let children = self.popup_rows(items, context, child_mode, numbered);
                    let icon = submenu_lead(items)
                        .and_then(|c| self.menu_icon_kind(c))
                        .or_else(|| {
                            (anchor_mode == PopupAnchorMode::TopLevelOnly)
                                .then(|| submenu_icon.map(|a| MenuIcon::Anchor(a.icon())))
                                .flatten()
                        });
                    rows.push(PopupRow::Submenu {
                        label: MenuLabel::plain(title),
                        icon,
                        checked: false,
                        rows: children,
                    });
                }
                MenuEntry::More {
                    label,
                    expanded_label,
                    items,
                } => {
                    let children = self.popup_rows_with_more(
                        items,
                        context,
                        anchor_mode,
                        numbered,
                        more_groups,
                    );
                    if !children.is_empty() {
                        let expanded = children
                            .iter()
                            .any(|r| matches!(r, PopupRow::Item { checked: true, .. }));
                        let id = more_groups.len();
                        let shown = if expanded {
                            expanded_label.clone()
                        } else {
                            label.clone()
                        };
                        more_groups.push(MoreGroup {
                            label: label.clone(),
                            expanded_label: expanded_label.clone(),
                            expanded,
                            rows: children,
                        });
                        rows.push(PopupRow::MoreToggle {
                            id,
                            label: shown,
                            expanded,
                        });
                    }
                }
                MenuEntry::Heading(title) => {
                    rows.push(PopupRow::Heading(title.clone()));
                }
                MenuEntry::TextWidth(enabled) => {
                    rows.push(PopupRow::TextWidth(*enabled));
                }
                MenuEntry::Separator => {
                    // 开头、结尾和连着的分隔线不画。
                    if rows.last().is_some_and(|r| *r != PopupRow::Separator) {
                        rows.push(PopupRow::Separator);
                    }
                }
            }
        }
        if rows.last() == Some(&PopupRow::Separator) {
            rows.pop();
        }
        rows
    }

    /// 窗口内的菜单。
    pub(crate) fn popup(&self) -> Option<&PopupMenu> {
        self.overlays.context_menu.as_ref()?.popup.as_ref()
    }

    pub(in crate::app) fn popup_mut(&mut self) -> Option<&mut PopupMenu> {
        self.overlays.context_menu.as_mut()?.popup.as_mut()
    }

    /// 当前弹出菜单是否带有激活的搜索输入框（字体选择器、主菜单，或已开始键入筛选的菜单）。
    pub(crate) fn has_popup_search_field(&self) -> bool {
        self.popup().is_some_and(|p| {
            p.filterable()
                && (p.picker_style || p.search_placeholder.is_some() || !p.query().is_empty())
        })
    }

    /// 返回当前可筛选弹出菜单的搜索输入框。
    pub(crate) fn popup_search_field_mut(&mut self) -> Option<&mut crate::field::TextField> {
        self.popup_mut()
            .filter(|p| p.filterable())
            .map(|p| &mut p.query_field)
    }

    /// 关掉窗口内的菜单，不执行任何命令。
    pub(in crate::app) fn dismiss_popup(&mut self) {
        if self.popup().is_some() {
            self.overlays.context_menu = None;
            self.overlays.menu_button = None;
            self.ime.preedit_cursor = None;
            self.ime.field_preedit.clear();
            self.refresh_pointer_hover();
            self.request_redraw();
        }
    }

    /// 选中编号为 `tag` 的命令：关掉菜单，执行它。
    fn choose_popup(&mut self, tag: isize) {
        let command = self
            .overlays
            .context_menu
            .as_ref()
            .and_then(|menu| MenuEntry::command_at(&menu.entries, tag));
        if let Some(menu) = &mut self.overlays.context_menu {
            menu.popup = None;
        }
        if let Some(command) = command {
            self.run_menu_command(command);
        }
        self.overlays.context_menu = None;
        self.overlays.menu_button = None;
        self.refresh_pointer_hover();
        self.request_redraw();
    }

    /// 鼠标移到 `(x, y)`；窗口内的菜单打开时返回 `true`，此时只有菜单响应悬停。
    pub(in crate::app) fn popup_mouse_move(&mut self, x: f32, y: f32) -> bool {
        let delay_submenu = self.window.handle.is_some() && self.animations_on();
        let Some(popup) = self.popup_mut() else {
            return false;
        };
        if popup.dragging_query {
            let pos = popup.query_field.view.position_at_point(x, y);
            popup.query_field.set_caret(pos, true);
            self.reset_blink();
            self.request_overlay_redraw();
            return true;
        }
        let before_len = popup.levels.len();
        let before_hover: Vec<(Option<usize>, Option<usize>)> =
            popup.levels.iter().map(|l| (l.parent, l.hover)).collect();
        let before_hit = popup.levels.last().and_then(|l| l.hovered_hit);
        let picker = popup.picker_style;
        if let Some((level, row)) = popup.hit(x, y) {
            if picker {
                if let Some(r) = row
                    && popup.levels[level]
                        .rows
                        .get(r)
                        .is_some_and(PopupRow::selectable)
                {
                    popup.levels[level].hover = Some(r);
                }
            } else {
                let same = popup.levels.len() > level + 1
                    && popup.levels[level + 1].parent == row
                    && row.is_some();
                // 停在已经展开的子菜单的那一行上：子菜单不动，刷新三角安全走廊起点。
                if same {
                    popup.pending_submenu = None;
                    popup.submenu_origin = Some((x, y));
                } else {
                    let in_corridor = popup.levels.len() > level + 1
                        && popup.submenu_origin.is_some_and(|origin| {
                            let target = popup.levels[level + 1].rect;
                            crate::ui::headless::SafePolygon::new(origin, target, 6.0)
                                .contains((x, y))
                        });
                    if !in_corridor {
                        let expands = row
                            .and_then(|r| popup.levels[level].rows.get(r))
                            .is_some_and(PopupRow::expands);
                        if delay_submenu
                            && expands
                            && let Some(r) = row
                        {
                            let already_pending = popup
                                .pending_submenu
                                .is_some_and(|(pl, pr, _)| pl == level && pr == r);
                            popup.levels.truncate(level + 1);
                            popup.submenu_origin = None;
                            popup.levels[level].hover = Some(r);
                            if !already_pending {
                                popup.pending_submenu = Some((
                                    level,
                                    r,
                                    web_time::Instant::now() + SUBMENU_HOVER_DELAY,
                                ));
                            }
                        } else {
                            popup.pending_submenu = None;
                            popup.hover(level, row);
                            if popup.levels.len() > level + 1 {
                                popup.submenu_origin = Some((x, y));
                            }
                        }
                    }
                }
            }
        } else if !picker && let Some(last) = popup.levels.last_mut() {
            // 移出菜单：最深一级的停留取消，已经展开的子菜单留着。
            popup.pending_submenu = None;
            last.hover = None;
            popup.submenu_origin = None;
        }
        let after_hit = popup
            .levels
            .iter()
            .rev()
            .find_map(|l| l.hits.at(x, y).copied());
        if let Some(last) = popup.levels.last_mut() {
            last.hovered_hit = after_hit;
        }
        let changed = popup.levels.len() != before_len
            || popup
                .levels
                .iter()
                .map(|l| (l.parent, l.hover))
                .ne(before_hover)
            || after_hit != before_hit;
        if changed {
            self.request_overlay_redraw();
        }
        self.update_cursor_icon();
        true
    }

    /// 到达子菜单悬停延迟阈值时展开待展开的子菜单。
    pub(in crate::app) fn popup_submenu_tick(
        &mut self,
        now: web_time::Instant,
    ) -> Option<web_time::Instant> {
        let (level, row, due) = self.popup()?.pending_submenu?;
        if now < due {
            return Some(due);
        }
        let mouse = self.pointer.mouse;
        if let Some(popup) = self.popup_mut() {
            popup.pending_submenu = None;
            let still_valid = popup
                .levels
                .get(level)
                .and_then(|l| l.rows.get(row))
                .is_some_and(PopupRow::expands);
            if still_valid {
                popup.hover(level, Some(row));
                if popup.levels.len() > level + 1 {
                    popup.submenu_origin = Some(mouse);
                }
                self.request_overlay_redraw();
            }
        }
        None
    }

    /// 当 macOS `⌥` 修饰键变化时，就地切换包含 [`MenuEntry::Alternate`] 的自绘菜单项。
    pub(in crate::app) fn sync_popup_alternate_modifiers(&mut self) {
        if !cfg!(target_os = "macos") {
            return;
        }
        fn has_alternate(entries: &[MenuEntry]) -> bool {
            entries.iter().any(|e| match e {
                MenuEntry::Alternate(..) => true,
                MenuEntry::Submenu(_, _, items) | MenuEntry::More { items, .. } => {
                    has_alternate(items)
                }
                _ => false,
            })
        }
        let Some((target, entries)) = self.overlays.context_menu.as_ref().and_then(|m| {
            let popup = m.popup.as_ref()?;
            if popup.picker_style || !popup.query().is_empty() || !has_alternate(&m.entries) {
                return None;
            }
            Some((m.target.clone(), m.entries.clone()))
        }) else {
            return;
        };
        let context = self.menu_key_context(&target);
        let anchor_mode = if matches!(target, MenuTarget::AppMenu) {
            PopupAnchorMode::AppMenuRoot
        } else if super::anchors::target_uses_anchor_icons(&target) {
            PopupAnchorMode::TopLevelOnly
        } else {
            PopupAnchorMode::None
        };
        let mut more_groups = Vec::new();
        let rows =
            self.popup_rows_with_more(&entries, context, anchor_mode, &mut 0, &mut more_groups);
        if let Some(popup) = self.popup_mut() {
            popup.levels.truncate(1);
            popup.pending_submenu = None;
            popup.more_groups = more_groups;
            popup.base_rows = None;
            if let Some(level) = popup.levels.first_mut() {
                let prev_hover = level.hover;
                level.rows = rows;
                level.row_rects.clear();
                level.hover =
                    prev_hover.filter(|&i| level.rows.get(i).is_some_and(PopupRow::selectable));
            }
        }
        self.request_overlay_redraw();
    }

    /// 按下鼠标按键 `button`；这次按下由菜单处理时返回 `true`。
    ///
    /// 点在可用的命令上执行它，点在子菜单上展开它；左键点在菜单外面关掉菜单，这次按下不再
    /// 交给下面；右键点在菜单外面时先关掉菜单，再把事件交给下面，在新的位置弹出那里的菜单。
    pub(in crate::app) fn popup_mouse_down(&mut self, button: MouseButton) -> bool {
        if self.popup().is_none() {
            return false;
        }
        let (x, y) = self.pointer.mouse;
        let is_workspace_menu = matches!(
            self.overlays.context_menu.as_ref().map(|m| &m.target),
            Some(MenuTarget::NotebookWorkspaces { .. })
        );
        let right_click = button == MouseButton::Right
            || (cfg!(target_os = "macos")
                && button == MouseButton::Left
                && self.pointer.modifiers.control_key());
        if is_workspace_menu && right_click {
            let hit_tag = {
                let Some(popup) = self.popup() else {
                    return false;
                };
                match popup.hit(x, y) {
                    Some((0, Some(row))) => match popup.levels[0].rows.get(row) {
                        Some(PopupRow::Item { tag, .. }) => Some(Some(*tag)),
                        _ => Some(None),
                    },
                    Some(_) => Some(None),
                    None => None,
                }
            };
            let Some(tag_opt) = hit_tag else {
                self.dismiss_popup();
                return false;
            };
            let clicked_workspace = tag_opt.and_then(|tag| {
                let menu = self.overlays.context_menu.as_ref()?;
                let MenuTarget::NotebookWorkspaces { items } = &menu.target else {
                    return None;
                };
                let Some(MenuCommand::SwitchNotebookWorkspace(i)) =
                    MenuEntry::command_at(&menu.entries, tag)
                else {
                    return None;
                };
                items.get(i).map(|item| item.path.clone())
            });
            if let Some(path) = clicked_workspace {
                self.dismiss_popup();
                self.open_context_menu(MenuTarget::NotebookWorkspaceItem(path), (x, y));
            }
            return true;
        }
        let click_count = if button == MouseButton::Left
            && self.popup().is_some_and(|p| {
                p.hit(x, y).is_some_and(|(lvl, row)| {
                    p.levels[lvl].hits.at(x, y).is_none()
                        && row.is_some_and(|r| {
                            matches!(p.levels[lvl].rows.get(r), Some(PopupRow::Query(_)))
                        })
                })
            }) {
            self.click_count(x, y)
        } else {
            1
        };
        let shift = self.pointer.modifiers.shift_key();
        let Some(popup) = self.popup_mut() else {
            return false;
        };
        popup.opened_on_press = None;
        if button == MouseButton::Right && popup.hit(x, y).is_none() {
            self.dismiss_popup();
            return false;
        }
        let mut clicked_query = false;
        let outcome = match popup.hit(x, y) {
            Some((level, row)) => {
                if button == MouseButton::Left
                    && let Some(&hit) = popup.levels[level].hits.at(x, y)
                {
                    if hit.defers_to_mouse_up() {
                        popup.tracking_press = true;
                        Outcome::Redraw
                    } else {
                        Outcome::Action(hit)
                    }
                } else if let Some(row) = row {
                    match &popup.levels[level].rows[row] {
                        PopupRow::Query(_) => {
                            if button == MouseButton::Left {
                                let pos = popup.query_field.view.position_at_point(x, y);
                                match click_count {
                                    2 => popup.query_field.select_word_at(pos),
                                    3 => popup.query_field.select_all(),
                                    _ => {
                                        popup.query_field.set_caret(pos, shift);
                                        popup.dragging_query = true;
                                    }
                                }
                            }
                            clicked_query = true;
                            Outcome::Redraw
                        }
                        PopupRow::Item { enabled: true, .. }
                        | PopupRow::Entry { dir: false, .. } => {
                            popup.tracking_press = true;
                            popup.levels[level].hover = Some(row);
                            Outcome::Redraw
                        }
                        PopupRow::MoreToggle { id, .. } => Outcome::ToggleMore(*id),
                        r if r.expands() => {
                            popup.pending_submenu = None;
                            popup.hover(level, Some(row));
                            Outcome::Redraw
                        }
                        _ => Outcome::Redraw,
                    }
                } else {
                    Outcome::Redraw
                }
            }
            None => Outcome::Dismiss,
        };
        self.popup_outcome(outcome);
        if clicked_query {
            self.reset_blink();
            self.update_ime_area();
        }
        self.update_cursor_icon();
        true
    }

    /// 松开鼠标按键 `button`：遵循 macOS 菜单交互——按下后移出菜单松开即取消；
    /// 按下弹出菜单并拖至可选项上松开（press-drag-release）即一步触发。
    pub(in crate::app) fn popup_mouse_up(&mut self, button: MouseButton) -> bool {
        if !matches!(button, MouseButton::Left | MouseButton::Right) {
            return false;
        }
        let (x, y) = self.pointer.mouse;
        let Some(popup) = self.popup_mut() else {
            return false;
        };
        let dragging_query = std::mem::take(&mut popup.dragging_query);
        let tracking = std::mem::take(&mut popup.tracking_press);
        let drag_release = popup.opened_on_press.take().is_some_and(|(ox, oy)| {
            super::mouse::drag_session::exceeded_drag_threshold((ox, oy), (x, y))
                && popup.levels[0].rect.w > 0.0
        });
        if dragging_query && !tracking && !drag_release {
            self.request_overlay_redraw();
            return true;
        }
        if !tracking && !drag_release {
            return true;
        }
        let outcome = match popup.hit(x, y) {
            Some((level, row)) => {
                if button == MouseButton::Left
                    && let Some(&hit) = popup.levels[level].hits.at(x, y)
                {
                    if hit.defers_to_mouse_up() {
                        Outcome::Action(hit)
                    } else {
                        Outcome::Redraw
                    }
                } else if let Some(row) = row {
                    match &popup.levels[level].rows[row] {
                        PopupRow::Item {
                            enabled: true, tag, ..
                        } => Outcome::Choose(*tag),
                        PopupRow::MoreToggle { id, .. } => Outcome::ToggleMore(*id),
                        PopupRow::Entry {
                            path, dir: false, ..
                        } => Outcome::Open(path.clone()),
                        _ => Outcome::Redraw,
                    }
                } else {
                    Outcome::Redraw
                }
            }
            None => Outcome::Redraw,
        };
        self.popup_outcome(outcome);
        self.update_cursor_icon();
        true
    }

    /// 执行菜单上一次操作的结果。
    fn popup_outcome(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Redraw => {
                self.request_overlay_redraw();
            }
            Outcome::Choose(tag) => self.choose_popup(tag),
            Outcome::ToggleMore(id) => {
                if let Some(popup) = self.popup_mut() {
                    popup.toggle_more(id);
                }
                self.request_overlay_redraw();
            }
            Outcome::Action(PopupHit::RemoveWorkspace(idx)) => {
                self.remove_notebook_workspace_from_popup(idx)
            }
            #[cfg(not(target_arch = "wasm32"))]
            Outcome::Action(PopupHit::RemoveTheme(idx)) => {
                self.dismiss_popup();
                self.confirm_remove_theme(idx);
            }
            Outcome::Action(PopupHit::ClearSearch) => {
                if let Some(popup) = self.popup_mut() {
                    popup.set_query(String::new());
                }
                self.update_ime_area();
                self.request_overlay_redraw();
            }
            Outcome::Action(PopupHit::FooterAction) => {
                let target = self
                    .overlays
                    .context_menu
                    .as_ref()
                    .map(|menu| menu.target.clone());
                self.dismiss_popup();
                if let Some(MenuTarget::Font(setting)) = target {
                    let base = match setting {
                        Setting::QuickFont(slot) => slot.base(),
                        s => s,
                    };
                    if base.opens_font_subpage() {
                        self.open_font_subpage(base);
                    }
                }
            }
            Outcome::Action(PopupHit::TextWidth(width)) => {
                self.set_markdown_text_width(width);
                self.request_overlay_redraw();
            }
            Outcome::Open(path) => {
                self.dismiss_popup();
                self.open_path(&path);
            }
            Outcome::Dismiss => self.dismiss_popup(),
        }
    }

    /// 从侧栏底部工作目录弹出菜单中直接移除第 `root_idx` 个未使用目录（不删除磁盘文件），
    /// 并原地刷新菜单行以便连续清理多个目录。
    fn remove_notebook_workspace_from_popup(&mut self, root_idx: usize) {
        let Some(menu) = self.overlays.context_menu.as_mut() else {
            return;
        };
        let MenuTarget::NotebookWorkspaces { items } = &mut menu.target else {
            return;
        };
        if items
            .get(root_idx)
            .is_none_or(|item| self.editor.root() == Some(&item.path))
        {
            return;
        }
        let removed = items.remove(root_idx);
        if removed.duplicate {
            let mut matches = items.iter_mut().filter(|item| item.title == removed.title);
            if let Some(last) = matches.next()
                && matches.next().is_none()
            {
                last.duplicate = false;
            }
        }
        let count = items.len();
        let path = removed.path;
        let name = removed.title;
        if self.registries.workspaces.remove_by_path(&path) {
            self.save_workspaces();
        }
        self.update_state(|state| {
            state.remove_sync_folder(&path);
            state.notebook_workspaces.retain(|p| p != &path);
        });
        self.flash(t!("workspace-hidden-toast", name = name));

        // 先更新目标，再按新的编号生成文字、图标和选中标记。
        let entries =
            super::present::notebook_workspace_entries(count, self.sidebar_root().is_some());
        let mode = PopupAnchorMode::TopLevelOnly;
        let rows = self.popup_rows(&entries, Context::Other, mode, &mut 0);

        let Some(menu) = self.overlays.context_menu.as_mut() else {
            return;
        };
        menu.entries = entries;
        if let Some(popup) = menu.popup.as_mut() {
            popup.levels.truncate(1);
            if let Some(level) = popup.levels.first_mut() {
                level.rows = rows;
                level.hover = level
                    .hover
                    .filter(|&i| level.rows.get(i).is_some_and(PopupRow::selectable));
                level.row_rects.clear();
                level.hits = crate::ui::HitMap::new();
                level.hovered_hit = None;
            }
        }
        self.request_overlay_redraw();
    }

    /// 滚轮：窗口内的菜单打开时返回 `true`，滚动鼠标下的那一级菜单。
    pub(in crate::app) fn popup_wheel(&mut self, dy: f32) -> bool {
        let (x, y) = self.pointer.mouse;
        let Some(popup) = self.popup_mut() else {
            return false;
        };
        if let Some((level, _)) = popup.hit(x, y) {
            let level = &mut popup.levels[level];
            let viewport = if level.scroll_viewport_h > 0.0 {
                level.scroll_viewport_h
            } else {
                level.rect.h
            };
            let max = (level.content - viewport).max(0.0);
            let next = (level.scroll - dy).clamp(0.0, max);
            if (next - level.scroll).abs() > 0.01 {
                level.scroll = next;
                self.request_overlay_redraw();
            }
        }
        true
    }

    /// 按键：窗口内的菜单打开时返回 `true`，菜单之外的快捷键都不处理。
    ///
    /// `↑` `↓` 移动，`→` 展开子菜单，`←` 收起，`Home`/`End`/`PageUp`/`PageDown` 首尾跳转与翻页，
    /// `↩` 或空格选中，`Esc` 先收起子菜单、再关掉菜单。可筛选菜单的搜索框复用 [`crate::field::TextField`]，
    /// 支持全选、复制、剪切、粘贴、撤销重做、光标移动和选区编辑。
    pub(in crate::app) fn popup_key(
        &mut self,
        event: &crate::app::input::keyboard::KeyPress,
        base: &str,
        cmd: bool,
    ) -> bool {
        if self.popup().is_none() {
            return false;
        }
        let mods = self.pointer.modifiers;
        let shift = mods.shift_key();
        let mac = cfg!(target_os = "macos");
        let current_width_idx = self.segmented_index(crate::layout::Setting::ContentWidth);
        let shortcut = mods.control_key() || mods.super_key() || (!mac && mods.alt_key());
        let has_field = self.has_popup_search_field();
        let filterable = self.popup().is_some_and(PopupMenu::filterable);
        if cmd
            && let Some(action) =
                crate::keymap::field_edit_action(base, shift, crate::keymap::Os::CURRENT)
        {
            if action == crate::keymap::Action::Paste && filterable {
                self.paste();
                return true;
            }
            if has_field && self.run_field_edit_action(action) {
                return true;
            }
        }
        let unit = if mac && cmd {
            crate::field::Unit::Line
        } else if (mac && mods.alt_key()) || (!mac && cmd) {
            crate::field::Unit::Word
        } else {
            crate::field::Unit::Char
        };
        if has_field && mac && !cmd && mods.control_key() {
            use crate::field::{Direction, Unit};
            match base {
                "a" => {
                    self.edit_field(|f| {
                        f.move_caret(Unit::Paragraph, Direction::Backward, shift);
                        false
                    });
                    return true;
                }
                "e" => {
                    self.edit_field(|f| {
                        f.move_caret(Unit::Paragraph, Direction::Forward, shift);
                        false
                    });
                    return true;
                }
                "f" => {
                    self.edit_field(|f| {
                        f.move_caret(Unit::Char, Direction::Forward, shift);
                        false
                    });
                    return true;
                }
                "b" => {
                    self.edit_field(|f| {
                        f.move_caret(Unit::Char, Direction::Backward, shift);
                        false
                    });
                    return true;
                }
                "d" => {
                    self.edit_field(|f| f.delete(Unit::Char, true));
                    return true;
                }
                "h" => {
                    self.edit_field(|f| f.delete(Unit::Char, false));
                    return true;
                }
                "k" => {
                    self.edit_field(|f| f.delete(Unit::Paragraph, true));
                    return true;
                }
                _ => {}
            }
        }
        let Some(popup) = self.popup_mut() else {
            return false;
        };
        if matches!(event.logical_key, Key::Named(NamedKey::Escape)) && !popup.preedit.is_empty() {
            popup.preedit.clear();
            self.ime.field_preedit.clear();
            self.ime.preedit_cursor = None;
            self.update_ime_area();
            self.request_overlay_redraw();
            return true;
        }
        let picker = popup.picker_style;
        let query_non_empty = !popup.query().is_empty();
        if has_field && (picker || query_non_empty) {
            use crate::field::Direction;
            match &event.logical_key {
                Key::Named(NamedKey::Backspace) => {
                    self.edit_field(|f| f.delete(unit, false));
                    return true;
                }
                Key::Named(NamedKey::Delete) => {
                    self.edit_field(|f| f.delete(unit, true));
                    return true;
                }
                Key::Named(NamedKey::ArrowLeft) if picker || query_non_empty => {
                    let level = popup.levels.len() - 1;
                    if level == 0 {
                        self.edit_field(|f| {
                            f.move_caret(unit, Direction::Backward, shift);
                            false
                        });
                        return true;
                    }
                }
                Key::Named(NamedKey::ArrowRight) if picker || query_non_empty => {
                    let level = popup.levels.len() - 1;
                    let expands = popup.levels[level]
                        .hover
                        .and_then(|r| popup.levels[level].rows.get(r))
                        .is_some_and(PopupRow::expands);
                    if level == 0 && !expands {
                        self.edit_field(|f| {
                            f.move_caret(unit, Direction::Forward, shift);
                            false
                        });
                        return true;
                    }
                }
                Key::Named(NamedKey::Home) if !mac && query_non_empty && !cmd => {
                    self.edit_field(|f| {
                        f.move_to_edge(Direction::Backward, shift);
                        false
                    });
                    return true;
                }
                Key::Named(NamedKey::End) if !mac && query_non_empty && !cmd => {
                    self.edit_field(|f| {
                        f.move_to_edge(Direction::Forward, shift);
                        false
                    });
                    return true;
                }
                _ => {}
            }
        }
        let Some(popup) = self.popup_mut() else {
            return false;
        };
        let typed = match &event.logical_key {
            Key::Character(text) if !shortcut && filterable => Some(text.as_str()),
            Key::Named(NamedKey::Space) if (picker && !shortcut) || query_non_empty => Some(" "),
            _ => None,
        };
        if let Some(text) = typed.filter(|s| !s.chars().any(char::is_control)) {
            if popup.query_field.insert(text) {
                popup.sync_query();
            }
            self.reset_blink();
            self.update_ime_area();
            self.request_overlay_redraw();
            return true;
        }
        if matches!(event.logical_key, Key::Named(NamedKey::Escape)) && !picker && query_non_empty {
            popup.set_query(String::new());
            self.reset_blink();
            self.update_ime_area();
            self.request_overlay_redraw();
            return true;
        }
        let level = popup.levels.len() - 1;
        let hovered = popup.levels[level].hover;
        let row = hovered.map(|r| &popup.levels[level].rows[r]);
        if !picker && matches!(row, Some(PopupRow::TextWidth(true))) {
            let outcome = match &event.logical_key {
                Key::Named(NamedKey::ArrowLeft) => {
                    let prev = current_width_idx.saturating_sub(1);
                    Some(Outcome::Action(PopupHit::TextWidth(
                        plinth_config::TextWidth::ALL[prev],
                    )))
                }
                Key::Named(NamedKey::ArrowRight) => {
                    let next = (current_width_idx + 1).min(plinth_config::TextWidth::ALL.len() - 1);
                    Some(Outcome::Action(PopupHit::TextWidth(
                        plinth_config::TextWidth::ALL[next],
                    )))
                }
                Key::Named(NamedKey::Enter | NamedKey::Space) => Some(Outcome::Dismiss),
                _ => None,
            };
            if let Some(outcome) = outcome {
                self.popup_outcome(outcome);
                return true;
            }
        }
        let outcome = match &event.logical_key {
            Key::Named(NamedKey::ArrowUp) if mac && cmd => {
                popup.jump_edge(false);
                Outcome::Redraw
            }
            Key::Named(NamedKey::ArrowDown) if mac && cmd => {
                popup.jump_edge(true);
                Outcome::Redraw
            }
            Key::Named(NamedKey::Home) => {
                popup.jump_edge(false);
                Outcome::Redraw
            }
            Key::Named(NamedKey::End) => {
                popup.jump_edge(true);
                Outcome::Redraw
            }
            Key::Named(NamedKey::PageUp) => {
                popup.step_page(false);
                Outcome::Redraw
            }
            Key::Named(NamedKey::PageDown) => {
                popup.step_page(true);
                Outcome::Redraw
            }
            Key::Named(NamedKey::ArrowDown) => {
                popup.step(true);
                Outcome::Redraw
            }
            Key::Named(NamedKey::ArrowUp) => {
                popup.step(false);
                Outcome::Redraw
            }
            Key::Named(NamedKey::ArrowRight | NamedKey::Enter | NamedKey::Space)
                if !picker && row.is_some_and(PopupRow::expands) =>
            {
                popup.hover(level, hovered);
                popup.step(true);
                Outcome::Redraw
            }
            Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Space)
                if !picker || matches!(event.logical_key, Key::Named(NamedKey::Enter)) =>
            {
                match row {
                    Some(PopupRow::Item {
                        enabled: true, tag, ..
                    }) => Outcome::Choose(*tag),
                    Some(PopupRow::MoreToggle { id, .. }) => Outcome::ToggleMore(*id),
                    Some(PopupRow::Entry {
                        path, dir: false, ..
                    }) => Outcome::Open(path.clone()),
                    _ => Outcome::Redraw,
                }
            }
            Key::Named(NamedKey::ArrowLeft | NamedKey::Escape) if level > 0 => {
                popup.levels.pop();
                Outcome::Redraw
            }
            Key::Named(NamedKey::Escape) => Outcome::Dismiss,
            _ => Outcome::Redraw,
        };
        self.popup_outcome(outcome);
        true
    }

    /// 同 [`App::popup_key`]，给的是按键的逻辑键（供测试直接调用）。
    #[cfg(test)]
    pub(in crate::app) fn popup_logical_key(&mut self, key: &Key) -> bool {
        let mods = self.pointer.modifiers;
        let cmd = if cfg!(target_os = "macos") {
            mods.super_key()
        } else {
            mods.control_key()
        };
        let base = match key {
            Key::Character(s) => s.to_lowercase(),
            _ => String::new(),
        };
        let press = crate::app::input::keyboard::KeyPress {
            state: winit::event::ElementState::Pressed,
            logical_key: key.clone(),
            physical_key: winit::keyboard::PhysicalKey::Unidentified(
                winit::keyboard::NativeKeyCode::Unidentified,
            ),
            location: winit::keyboard::KeyLocation::Standard,
            text: None,
            repeat: false,
        };
        self.popup_key(&press, &base, cmd)
    }

    /// 窗口内可筛选的菜单打开时接管输入法事件，把组字与提交文字写入搜索框。
    pub(in crate::app) fn popup_ime(&mut self, ime: &winit::event::Ime) -> bool {
        let Some(popup) = self
            .overlays
            .context_menu
            .as_mut()
            .and_then(|menu| menu.popup.as_mut())
            .filter(|p| p.filterable())
        else {
            return false;
        };
        let mut need_ime_area = false;
        let mut need_blink = false;
        let mut need_redraw = false;
        match ime {
            winit::event::Ime::Preedit(text, range) => {
                self.ime.preedit_cursor = range.map(|(s, _)| s);
                self.ime.field_preedit.clone_from(text);
                popup.preedit.clone_from(text);
                need_blink = true;
                need_redraw = true;
            }
            winit::event::Ime::Commit(text) => {
                self.ime.preedit_cursor = None;
                self.ime.field_preedit.clear();
                popup.preedit.clear();
                if !text.chars().any(char::is_control) && popup.query_field.insert(text) {
                    popup.sync_query();
                    need_ime_area = true;
                }
                need_blink = true;
                need_redraw = true;
            }
            winit::event::Ime::Disabled => {
                self.ime.preedit_cursor = None;
                self.ime.field_preedit.clear();
                if !popup.preedit.is_empty() {
                    popup.preedit.clear();
                    need_redraw = true;
                }
            }
            winit::event::Ime::Enabled => {}
        }
        if need_ime_area {
            self.update_ime_area();
        }
        if need_blink {
            self.reset_blink();
        }
        if need_redraw {
            self.request_overlay_redraw();
        }
        true
    }

    /// 状态栏缩进、行尾、编码菜单中当前使用的那一项打勾；「排除的语言」菜单中已被排除的语言打勾；
    /// 格式化工具菜单中当前使用的那一项打勾。
    pub(in crate::app) fn menu_checked(&self, command: MenuCommand) -> bool {
        if let MenuCommand::NotebookNameOrder(reverse) = command {
            return !self.panels.sidebar.sort_by_modified
                && !self.panels.sidebar.sort_by_created
                && !self.panels.sidebar.manual_sort
                && self.panels.sidebar.reverse_name_order == reverse;
        }
        if command == MenuCommand::TreeModifiedOrder {
            return !self.panels.sidebar.manual_sort && self.panels.sidebar.sort_by_modified;
        }
        if command == MenuCommand::TreeCreatedOrder {
            return !self.panels.sidebar.manual_sort && self.panels.sidebar.sort_by_created;
        }
        if command == MenuCommand::NotebookShowHidden {
            return self.switch_on(crate::layout::Setting::ShowHiddenFiles);
        }
        if command == MenuCommand::NotebookRespectGitignore {
            return self.switch_on(crate::layout::Setting::FilesRespectGitignore);
        }
        if command == MenuCommand::NotebookHideCodeAndConfig {
            return self.config.files_show_code == Some(false)
                && self.config.files_show_config == Some(false);
        }
        if let Some(MenuTarget::NoteProperty(menu)) =
            self.overlays.context_menu.as_ref().map(|m| &m.target)
        {
            match command {
                MenuCommand::PropertyOption(i) => {
                    return menu
                        .options
                        .get(i)
                        .is_some_and(|option| menu.chosen.contains(option));
                }
                MenuCommand::PropertyNestedType(kind) => {
                    return menu.value_kind == Some(kind);
                }
                MenuCommand::PropertyNestedToggleFlow => {
                    return menu.flow_active;
                }
                _ => {}
            }
        }
        if let (Some(MenuTarget::CalloutKind { current, .. }), MenuCommand::CalloutKind(alert)) = (
            self.overlays.context_menu.as_ref().map(|m| &m.target),
            command,
        ) {
            return *current == alert;
        }
        if let MenuCommand::ShowTab(i) = command {
            return self.editor.active == Some(i);
        }
        if let MenuCommand::SwitchNotebookWorkspace(i) = command {
            return matches!(
                &self.overlays.context_menu,
                Some(ContextMenu {
                    target: MenuTarget::NotebookWorkspaces { items },
                    ..
                }) if items.get(i).is_some_and(|item| self.editor.root() == Some(&item.path))
            );
        }
        if command == MenuCommand::TerminalMaximize {
            return self.terminal.maximized;
        }
        if let MenuCommand::DesktopAction(action) = command {
            return self.desktop_menu_state(action).checked;
        }
        if command == MenuCommand::ToggleFullscreen {
            return self.is_fullscreen();
        }
        if let MenuCommand::TextWidth(width) = command {
            return plinth_config::TextWidth::ALL
                .get(self.segmented_index(crate::layout::Setting::ContentWidth))
                == Some(&width);
        }
        if let MenuCommand::Table(op) = command
            && let Some(MenuTarget::TableHandle {
                kind: TableMenuKind::Column { align, .. },
                ..
            }) = self.overlays.context_menu.as_ref().map(|m| &m.target)
        {
            use plinth_preview::markdown::Align;
            return matches!(
                (op, align),
                ("left", Align::Left) | ("center", Align::Center) | ("right", Align::Right)
            );
        }
        if command == MenuCommand::MarkdownLineNumbers {
            return self.markdown_line_numbers_on();
        }
        if let MenuCommand::ZoomPercent(pct) = command {
            return self.config.ui_zoom.unwrap_or(100) == pct;
        }
        if command == MenuCommand::MarkdownCodeLineNumbers {
            return self.markdown_code_line_numbers_on();
        }
        if let Some(MenuTarget::Base(menu)) = self.overlays.context_menu.as_ref().map(|m| &m.target)
        {
            use plinth_preview::base::SortDir;
            return match command {
                MenuCommand::BaseSortAsc => menu.active_sort == Some(SortDir::Asc),
                MenuCommand::BaseSortDesc => menu.active_sort == Some(SortDir::Desc),
                MenuCommand::BaseGroupClear => menu.active_group.is_none(),
                MenuCommand::BaseGroupColumn => {
                    !menu.col_key.is_empty()
                        && menu.active_group.as_deref() == Some(menu.col_key.as_str())
                }
                MenuCommand::BaseGroupProperty(i) => {
                    menu.note_keys.get(i).is_some()
                        && menu.note_keys.get(i) == menu.active_group.as_ref()
                }
                MenuCommand::BaseSummary(op) => menu.active_summary == op,
                MenuCommand::BaseViewKind(kind) => menu.view_kind == kind,
                MenuCommand::BaseFilterPickProp(i) => {
                    menu.prop_choices.get(i).is_some()
                        && menu.prop_choices.get(i) == menu.active_filter_prop.as_ref()
                }
                MenuCommand::BaseFilterPickOp(op) => menu.active_filter_op == Some(op),
                _ if self.status_menu_checked(command) => true,
                _ => false,
            };
        }

        // 状态栏的缩进、行尾、编码、语言菜单：当前使用的那一种。
        let status_doc = match &self.overlays.context_menu {
            Some(ContextMenu {
                target:
                    MenuTarget::Indent(id)
                    | MenuTarget::LineEnding(id)
                    | MenuTarget::Encoding(id)
                    | MenuTarget::StatusEncodingEol(id)
                    | MenuTarget::ReopenEncoding(id)
                    | MenuTarget::SaveEncoding(id)
                    | MenuTarget::Language(id),
                ..
            }) => self.editor.document(*id),
            _ => None,
        };
        if let Some(doc) = status_doc {
            let tab_width = self.editor.tab_width;
            return match command {
                MenuCommand::IndentUsingSpaces => matches!(doc.indent(), Indent::Spaces(_)),
                MenuCommand::IndentUsingTabs => doc.indent() == Indent::Tabs,
                MenuCommand::IndentSize(n) => doc.indent_size(tab_width) == n,
                MenuCommand::LineEnding(eol) => doc.line_ending == eol,
                MenuCommand::ReopenEncoding(i) | MenuCommand::SaveEncoding(i) => {
                    CHOICES.get(i).is_some_and(|(e, _)| *e == doc.encoding)
                }
                MenuCommand::UseLanguage(i) => (plinth_syntax::languages().get(i))
                    .is_some_and(|l| std::ptr::eq(*l, doc.highlighter.language())),
                MenuCommand::UsePlainText => doc.highlighter.language().id == "text",
                _ if self.status_menu_checked(command) => true,
                _ => false,
            };
        }

        self.menu_checked_settings(command)
    }

    fn menu_checked_settings(&self, command: MenuCommand) -> bool {
        match command {
            MenuCommand::StartupBehavior(i) => {
                plinth_config::StartupBehavior::ALL.get(i)
                    == Some(&self.config.effective_startup_behavior())
            }
            MenuCommand::DefaultFileLocationNone | MenuCommand::DefaultFileLocationPreset(_) => {
                let Some(MenuTarget::DefaultFileLocation { selected, .. }) =
                    self.overlays.context_menu.as_ref().map(|m| &m.target)
                else {
                    return false;
                };
                match command {
                    MenuCommand::DefaultFileLocationPreset(i) => *selected == Some(i),
                    _ => selected.is_none(),
                }
            }
            MenuCommand::MarkdownDropFileAction(i) => {
                plinth_config::DropFileAction::ALL.get(i)
                    == Some(&self.effective_drop_file_action())
            }
            MenuCommand::ImageHost(i) => self.host_menu().0 == i,
            MenuCommand::FileIconTheme(i) => self.file_icon_choice() == i,
            MenuCommand::FileTreeSortOrder(i) => {
                plinth_config::FileTreeSortOrder::ALL.get(i) == Some(&self.file_tree_sort_order())
            }
            #[cfg(not(target_arch = "wasm32"))]
            MenuCommand::Desktop(DesktopMenuCommand::FontTag(_, checked)) => checked,
            MenuCommand::SettingsLanguage(choice) => {
                (!self.extensions_enabled()
                    || self.extensions.active_localization_index().is_none())
                    && self.config.language.unwrap_or_default() == choice
            }
            MenuCommand::SettingsExternalLocale(i) => {
                self.extensions_enabled() && self.extensions.active_localization_index() == Some(i)
            }
            #[cfg(not(target_arch = "wasm32"))]
            MenuCommand::Desktop(DesktopMenuCommand::InstallCatalogLanguage(choice)) => {
                self.catalog_language(choice).is_some_and(|r| {
                    self.extensions
                        .active_localization()
                        .is_some_and(|(_, loc)| {
                            loc.key
                                .strip_prefix(r.id.as_str())
                                .is_some_and(|rest| rest.starts_with(':'))
                        })
                })
            }
            MenuCommand::OpenFolderMode(choice) => self.config.open_folder_in_new_window == choice,
            MenuCommand::DropFolder(i) => {
                plinth_config::FolderDrop::ALL.get(i)
                    == Some(&self.config.drop_folder.unwrap_or_default())
            }
            MenuCommand::ExternalFileOpen(i) => {
                plinth_config::ExternalFileOpen::ALL.get(i)
                    == Some(&self.config.external_file_open.unwrap_or_default())
            }
            MenuCommand::NetworkProxySystem => {
                matches!(
                    plinth_editor::proxy::mode_from_config(
                        self.config.system_proxy,
                        self.config.network_proxy.as_deref()
                    ),
                    plinth_editor::proxy::ProxyMode::System
                )
            }
            MenuCommand::NetworkProxyDirect => {
                matches!(
                    plinth_editor::proxy::mode_from_config(
                        self.config.system_proxy,
                        self.config.network_proxy.as_deref()
                    ),
                    plinth_editor::proxy::ProxyMode::Direct
                )
            }
            MenuCommand::NetworkProxyCustom => {
                matches!(
                    plinth_editor::proxy::mode_from_config(
                        self.config.system_proxy,
                        self.config.network_proxy.as_deref()
                    ),
                    plinth_editor::proxy::ProxyMode::Custom(_)
                )
            }
            MenuCommand::ExportPreset(i) => self
                .registries
                .export_presets
                .presets
                .get(i)
                .is_some_and(|p| p.id == self.registries.export_presets.active_id),
            MenuCommand::ExportSubpagePreset(i) => i == self.export_subpage_selected_index(),
            MenuCommand::DefaultShell(i) => {
                let configured = self.configured_shell().map(|shell| shell.command);
                let listed = i.and_then(|i| self.terminal.shells.get(i));
                configured == listed.map(|shell| shell.command.clone())
            }
            MenuCommand::DefaultShellCustom => self.configured_shell().is_some_and(|configured| {
                (self.terminal.shells.iter()).all(|shell| shell.command != configured.command)
            }),
            MenuCommand::OptionAsMeta(i) => {
                let current =
                    (self.config.option_as_meta).unwrap_or(plinth_config::OptionAsMeta::Left);
                plinth_config::OptionAsMeta::ALL.get(i) == Some(&current)
            }
            MenuCommand::ThemeOption(kind, index) => self.theme_option_index(kind) == index,
            MenuCommand::ThemeGroup(group, index) => self.theme_group_choice_index(group) == index,
            MenuCommand::ThemeBuiltin(i) => {
                let dark = matches!(
                    self.overlays.context_menu.as_ref().map(|m| &m.target),
                    Some(MenuTarget::DarkTheme)
                );
                let previewing = self
                    .theme
                    .preview
                    .as_ref()
                    .is_some_and(|preview| preview.variant(dark).is_some());
                let active_id = self
                    .theme
                    .registry
                    .select(self.configured_theme(dark), dark)
                    .meta
                    .id
                    .clone();
                !previewing
                    && crate::theme::registry::ThemeRegistry::builtins()
                        .get(i)
                        .is_some_and(|theme| theme.meta.id == active_id)
            }
            MenuCommand::ThemeCustom(index) => {
                let dark = matches!(
                    self.overlays.context_menu.as_ref().map(|m| &m.target),
                    Some(MenuTarget::DarkTheme)
                );
                let previewing = self
                    .theme
                    .preview
                    .as_ref()
                    .is_some_and(|preview| preview.variant(dark).is_some());
                let active_id = self
                    .theme
                    .registry
                    .select(self.configured_theme(dark), dark)
                    .meta
                    .id
                    .clone();
                !previewing
                    && self
                        .theme
                        .registry
                        .custom_by_index(index)
                        .is_some_and(|theme| theme.meta.id == active_id)
            }
            MenuCommand::WordCountUnit(i) => {
                plinth_config::WordCountUnit::ALL.get(i) == Some(&self.word_count_unit())
            }
            MenuCommand::MarkdownFontSize(None) => {
                self.config.markdown_custom_font_size == Some(false)
                    || self.config.markdown_font_size.is_none()
            }
            MenuCommand::MarkdownFontSize(Some(i)) => {
                self.config.markdown_custom_font_size != Some(false)
                    && crate::layout::FONT_SIZE_OPTIONS.get(i).is_some_and(|&v| {
                        self.config
                            .markdown_font_size
                            .is_some_and(|cur| (cur - v).abs() < 0.05)
                    })
            }
            MenuCommand::MarkdownFontSizeCustom => {
                self.config.markdown_custom_font_size != Some(false)
                    && self.config.markdown_font_size.is_some_and(|cur| {
                        crate::layout::FONT_SIZE_OPTIONS
                            .iter()
                            .all(|&v| (cur - v).abs() >= 0.05)
                    })
            }
            MenuCommand::LineHeight(None) => self.config.markdown_line_height.is_none(),
            MenuCommand::LineHeight(Some(i)) => {
                crate::layout::LINE_HEIGHT_OPTIONS.get(i).is_some_and(|&v| {
                    self.config
                        .markdown_line_height
                        .is_some_and(|cur| (cur - v).abs() < 0.0005)
                })
            }
            MenuCommand::LineHeightCustom => self.config.markdown_line_height.is_some_and(|cur| {
                crate::layout::LINE_HEIGHT_OPTIONS
                    .iter()
                    .all(|&v| (cur - v).abs() >= 0.0005)
            }),
            MenuCommand::LetterSpacing(None) => self.config.markdown_letter_spacing.is_none(),
            MenuCommand::LetterSpacing(Some(i)) => crate::layout::LETTER_SPACING_OPTIONS
                .get(i)
                .is_some_and(|&value| {
                    self.config
                        .markdown_letter_spacing
                        .is_some_and(|current| (current - value).abs() < 0.0005)
                }),
            MenuCommand::LetterSpacingCustom => {
                self.config.markdown_letter_spacing.is_some_and(|cur| {
                    crate::layout::LETTER_SPACING_OPTIONS
                        .iter()
                        .all(|&v| (cur - v).abs() >= 0.0005)
                })
            }
            MenuCommand::ContentWidth(None) => {
                self.config.markdown_content_width.is_none()
                    && self.config.markdown_text_width != Some(plinth_config::TextWidth::Full)
            }
            MenuCommand::ContentWidth(Some(i)) => {
                crate::layout::CONTENT_WIDTH_OPTIONS.get(i)
                    == self.config.markdown_content_width.as_ref()
            }
            MenuCommand::ContentWidthFull => {
                self.config.markdown_content_width.is_none()
                    && self.config.markdown_text_width == Some(plinth_config::TextWidth::Full)
            }
            MenuCommand::ContentWidthCustom => self
                .config
                .markdown_content_width
                .is_some_and(|v| !crate::layout::CONTENT_WIDTH_OPTIONS.contains(&v)),
            MenuCommand::ParagraphSpacing(None) => self.config.markdown_paragraph_spacing.is_none(),
            MenuCommand::ParagraphSpacing(Some(i)) => crate::layout::PARAGRAPH_SPACING_OPTIONS
                .get(i)
                .is_some_and(|&v| {
                    self.config
                        .markdown_paragraph_spacing
                        .is_some_and(|cur| (cur - v).abs() < 0.0005)
                }),
            MenuCommand::ParagraphSpacingCustom => {
                self.config.markdown_paragraph_spacing.is_some_and(|cur| {
                    crate::layout::PARAGRAPH_SPACING_OPTIONS
                        .iter()
                        .all(|&v| (cur - v).abs() >= 0.0005)
                })
            }
            MenuCommand::FirstLineIndent(i) => crate::layout::FIRST_LINE_INDENT_OPTIONS
                .get(i)
                .is_some_and(|&v| v == self.markdown_first_line_indent()),
            MenuCommand::QuickFont(family, _) => {
                let Some(ContextMenu {
                    target: MenuTarget::Font(setting @ Setting::QuickFont(_)),
                    ..
                }) = &self.overlays.context_menu
                else {
                    return false;
                };
                plinth_config::font_list(self.font_value(*setting).as_deref()).first()
                    == Some(&family)
            }
            MenuCommand::FontDefault | MenuCommand::Font(_) => {
                let Some(ContextMenu {
                    target: MenuTarget::Font(setting),
                    ..
                }) = &self.overlays.context_menu
                else {
                    return false;
                };
                // 字体菜单只看列表中的第一个字体。
                let list = plinth_config::font_list(self.font_value(*setting).as_deref());
                let fonts = plinth_render::installed_fonts();
                let name = |i: usize| fonts.get(i).map(|f| f.name.as_str());
                match command {
                    MenuCommand::Font(i) => name(i).is_some_and(|n| list.first() == Some(&n)),
                    _ => list.is_empty(),
                }
            }
            _ if self.status_menu_checked(command) => true,
            _ => false,
        }
    }

    /// 返回菜单项左边的图标：最近的目录用目录图标，工作树用分支图标，标签列表用标签上的图标；
    /// 其他命令没有图标。
    pub(in crate::app) fn menu_icon_kind(&self, command: MenuCommand) -> Option<MenuIcon> {
        match command {
            MenuCommand::OpenRecent(i) | MenuCommand::OpenRecentInNewWindow(i) => {
                let group = (self.state.recent.get(i))
                    .is_some_and(|folder| self.recent_group(folder).is_some());
                Some(if group {
                    MenuIcon::Folders
                } else {
                    MenuIcon::Folder
                })
            }
            MenuCommand::OpenGroup(_) => Some(MenuIcon::Folders),
            MenuCommand::GroupFolder(..) => Some(MenuIcon::Folder),
            MenuCommand::SwitchNotebookWorkspace(i) => {
                let MenuTarget::NotebookWorkspaces { items } =
                    &self.overlays.context_menu.as_ref()?.target
                else {
                    return None;
                };
                let item = items.get(i)?;
                Some(MenuIcon::Workspace {
                    kind: WorkspaceMenuIcon::for_path(&item.path, item.managed),
                    pinned: item.pinned,
                })
            }
            MenuCommand::ShowTab(i) => self.editor.documents.get(i).map(|_| MenuIcon::Tab(i)),
            _ => None,
        }
    }
}

/// 菜单上一次操作的结果。
///
/// 执行命令前要先关掉菜单，因此把结果先记下，关掉菜单之后再做。
enum Outcome {
    /// 只需重画。
    Redraw,
    /// 选中了此编号的命令。
    Choose(isize),
    /// 切换分组内「查看更多」折叠区。
    ToggleMore(usize),
    /// 菜单行中的独立操作。
    Action(PopupHit),
    /// 目录菜单中选中了该文件。
    Open(PathBuf),
    /// 关掉菜单。
    Dismiss,
}
