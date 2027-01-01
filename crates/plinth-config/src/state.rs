//! 运行状态：最近打开的目录、每个目录上次的现场、退出时开着的目录和项目自带工具的选择。
//!
//! 状态由程序维护，保存为 `state.json`。读取时容错：格式错误时返回空状态，类型不符或越界的项
//! 被丢弃，其余仍然读取。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::json::Json;

/// 最近打开的目录的最大数量（个），全部列在「打开最近的项目」中。
pub const MAX_RECENT: usize = 50;

/// 最近打开的文件的最大数量（个），与最近目录相同，列在「打开最近的项目」的目录之后。
pub const MAX_RECENT_FILES: usize = MAX_RECENT;

/// 项目名菜单列出的最近目录数（个），与徽章颜色数相同：菜单中的目录颜色互不相同。
pub const RECENT_IN_MENU: usize = BADGE_COLORS;

/// 保存现场的目录数和退出时记下的其他窗口数的上限（个）。
pub const MAX_SESSIONS: usize = 10;

/// 项目徽章的颜色数量（种）。
pub const BADGE_COLORS: usize = 10;

/// 旧版 Git 提交历史中保留的消息条数上限。
pub const MAX_COMMIT_MESSAGES: usize = 50;

/// 记住的 Markdown 标题折叠状态的文档路径数上限。
pub const MAX_FOLDED_HEADING_DOCS: usize = 128;

impl State {
    /// 更新旧版 Git 提交历史。相同的消息移到最前，超过上限时丢掉最旧的。
    pub fn remember_commit_message(&mut self, message: &str) {
        if message.is_empty() {
            return;
        }
        self.commit_messages.retain(|m| m != message);
        self.commit_messages.insert(0, message.to_owned());
        self.commit_messages.truncate(MAX_COMMIT_MESSAGES);
    }
}

/// 由程序维护的运行状态：最近目录、各目录的现场和项目工具选择。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct State {
    /// 最近打开的目录，最新的在前，不重复。
    pub recent: Vec<PathBuf>,
    /// 最近打开的文件，最新的在前，不重复；所有窗口共用。
    pub recent_files: Vec<PathBuf>,
    /// Explicit file locks survive tab closure. OS restrictions and window locks are separate.
    pub readonly_files: BTreeSet<PathBuf>,
    /// Legacy recent-note data, preserved on disk but not used by the notebook.
    pub recent_note_edits: Vec<PathBuf>,
    /// Legacy favorites data, preserved on disk but not used by the notebook.
    pub note_favorites: Vec<PathBuf>,
    /// Legacy order of the removed home tabs.
    pub home_tab_order: Vec<String>,
    /// Notebook property definitions by root; note values remain in the Markdown files.
    pub note_property_schema: BTreeMap<String, Json>,
    /// Independently switchable local folders, most recently opened first.
    pub notebook_workspaces: Vec<PathBuf>,
    /// 用户在「常用文件夹与同步」中置顶的目录，按置顶顺序排列，不重复。
    pub pinned_folders: Vec<PathBuf>,
    /// 每个目录上次的现场，最近的在前，每个目录一条，最多 [`MAX_SESSIONS`] 条。
    pub sessions: Vec<Session>,
    /// 没有打开目录时的现场（独立打开的文件标签、选区等）；没有时为 `None`。
    pub folderless_session: Option<Session>,
    /// 上次退出时开着的目录；退出时没有打开目录则为 `None`，下次启动显示开始页。
    pub last: Option<PathBuf>,
    /// 上次退出时其他窗口开着的目录（`last` 是当前窗口的），下次启动时各开一个窗口；没有
    /// 打开目录的窗口不记录。
    ///
    /// 只在退出时写入。
    pub others: Vec<PathBuf>,
    // 旧版 Git 界面已移除。保留下列提交和日志偏好，避免保存状态时丢失旧数据。
    /// 旧版提交列表是否按目录分组。为 `false` 时平铺。
    pub commit_tree: bool,
    /// 旧版提交列表的排序方式。`name` 按文件名，`status` 按更改类型，空字符串按路径。
    pub commit_sort: String,
    /// 旧版提交列表是否包含其他仓库的更改。`None` 表示沿用当时的视图默认值。
    pub commit_all_repositories: Option<bool>,
    /// 旧版 Git 日志是否显示分支面板，默认显示。
    pub log_branches: Option<bool>,
    /// 旧版 Git 日志的可见列（`author`、`date`、`hash`），默认显示作者和日期。
    pub log_columns: Option<Vec<String>>,
    /// 旧版 Git 提交信息，最新的在前。读取时最多保留 [`MAX_COMMIT_MESSAGES`] 条非空消息。
    pub commit_messages: Vec<String>,
    /// 旧版提交前是否检查新增内容中的 TODO 和 FIXME。
    pub commit_check_todo: bool,
    /// 旧版提交前是否格式化待提交的文件。
    pub commit_reformat: bool,
    /// 旧版提交时启用签署行（`Signed-off-by`）的仓库根目录。
    pub sign_off_repos: Vec<PathBuf>,
    /// PDF 预览是否隐藏页面缩略图栏；默认显示。所有窗口共用，下次启动沿用。
    pub pdf_thumbnails_hidden: bool,
    /// Markdown 预览左侧的标题列表是否钉住、一直展开；默认只在鼠标停留时展开。所有窗口共用，
    /// 下次启动沿用。
    pub markdown_toc_pinned: bool,
    /// Per-document folded Markdown heading keys (`h{level}:{occ}:{title}`), capped to [`MAX_FOLDED_HEADING_DOCS`].
    pub markdown_folded_headings: BTreeMap<PathBuf, Vec<String>>,
    /// 写作工作区侧栏是否默认显示大纲视图；`false`（默认）时显示目录视图。所有窗口共用，下次启动沿用。
    pub sidebar_outline: bool,
    /// 无文件夹（草稿）模式下侧栏是否展开；`None` 表示尚未手动切换，按默认规则决定。
    pub draft_sidebar_open: Option<bool>,
    /// 侧栏宽度（逻辑像素）；`None` 表示没有调整过。所有视图、窗口和仓库共用，下次启动沿用。
    pub panel_width: Option<f32>,
    /// 右侧边栏宽度（逻辑像素）；`None` 表示使用默认宽度。所有窗口共用，下次启动沿用。
    pub right_panel_width: Option<f32>,
    /// 各类能预览的文件打开时的显示方式：键为种类（`markdown`、`table`、`json`、`svg`、
    /// `mermaid`、`html`、`base`），值为 `"source"`（源代码）、`"split"`（分栏）或 `"preview"`
    /// （只看预览），没有记录的种类默认进入预览。记录用户最近一次在标签栏右端为该类文件选择的方式，
    /// 下次启动沿用。
    pub preview_modes: BTreeMap<String, String>,
    /// 快速搜索是否展开正文预览。只由用户切换，窗口过窄不改偏好。
    pub quick_search_preview: bool,
    /// 上次关闭的普通窗口的大小和位置；没有记录时为 `None`。
    pub window: Option<WindowFrame>,
    /// 由外部文件打开的独立文档窗口，单独记住它的大小和位置。
    pub standalone_window: Option<WindowFrame>,
    /// 上次运行的程序的版本号（如 `0.1.626`）；没有记录时为 `None`。启动时与当前版本比较，
    /// 得知这是否为更新之后的第一次启动。
    pub version: Option<String>,
    /// First launch was interrupted before choosing where to write.
    pub setup_pending: bool,
    /// 从磁盘映像等位置运行时不询问是否移到「应用程序」文件夹：用户曾选择不移动并勾选「不再
    /// 询问」。仅在 macOS 上使用。
    pub stay_outside_applications: bool,
    /// 最近列表前 [`BADGE_COLORS`] 个目录的徽章颜色（值在 `0..BADGE_COLORS` 之内），互不相同；
    /// 更早的目录按名字取色。
    ///
    /// 目录进入这一段时选一个其他目录未使用的颜色，之后保持不变，使项目名旁和最近项目菜单中
    /// 始终显示同一种颜色。
    badges: Vec<(PathBuf, usize)>,
    /// 旧版项目格式化工具的确认记录，最近的在前。保留旧选择，不据此运行工具。
    ///
    /// 每项为（工具所在目录，是否运行该目录中的程序）；`false` 表示改用系统安装的程序。
    /// 最多 [`MAX_TOOL_CHOICES`] 项。
    tool_choices: Vec<(PathBuf, bool)>,
    /// 按路径记录的信任选择，最近的在前，最多 [`MAX_TOOL_CHOICES`] 项。
    ///
    /// 旧版 Git 以仓库根目录记录配置指纹。终端以 Python 虚拟环境目录和数值 `1`
    /// 记录用户同意加载该环境。拒绝只在本次运行中有效，不写入此表。
    trusted_repos: Vec<(PathBuf, u64)>,
}

/// 旧版工具选择和路径信任记录各自的条数上限。
const MAX_TOOL_CHOICES: usize = 50;

/// 窗口没有最大化、全屏时的大小和位置，以及关闭时是否最大化。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WindowFrame {
    /// 窗口外框左上角的（横，纵）坐标（物理像素）；系统不告诉应用窗口的位置时为 `None`。
    pub position: Option<(f64, f64)>,
    /// 内容区的宽度（逻辑像素）。
    pub width: f64,
    /// 内容区的高度（逻辑像素）。
    pub height: f64,
    /// 记录时窗口所在显示器的缩放比例，用于在物理像素和逻辑像素之间换算。
    pub scale: f64,
    /// 关闭时是否最大化。
    pub maximized: bool,
}

/// Workspace choices only. Search text, drill-down targets and plugin row indices are transient.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SidebarSession {
    /// Left file view. An absent or unknown value opens the tree.
    pub file_mode: Option<String>,
    /// Whether the pinned group is collapsed.
    pub pinned_collapsed: bool,
    /// Stable ID of the selected right sidebar tool.
    pub tool: Option<String>,
    /// Direction filter in the links panel.
    pub links_filter: Option<String>,
    /// Show nested tags as a tree.
    pub tag_tree: bool,
    /// Sort tags alphabetically instead of by frequency.
    pub alphabetical: bool,
}

/// 一个目录的现场：按顺序排列的标签、活动标签的下标，以及各文件的书签。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Session {
    /// 目录路径。
    pub folder: PathBuf,
    /// 打开着的标签，按标签栏中的顺序排列。
    pub tabs: Vec<Tab>,
    /// 活动标签在 `tabs` 中的下标（从 0 起）。
    pub active: Option<usize>,
    /// 各文件的书签（行号从 0 起），包括当前未打开的文件。
    pub bookmarks: Vec<(PathBuf, Vec<usize>)>,
    /// 各文件的大纲中收起的符号，包括当前未打开的文件；没有收起符号的文件不记录。
    ///
    /// 每个符号记为从最外层上级到自身的名字，以 `\u{1f}`（单元分隔符）连接。
    pub outline: Vec<(PathBuf, Vec<String>)>,
    /// 各文件中折叠的块（开头行，末尾行；行号从 0 起），包括当前未打开的文件。
    pub folds: Vec<(PathBuf, Vec<(usize, usize)>)>,
    /// 各 PDF 文件的阅读位置，包括当前未打开的文件；位于文档开头的文件不记录。
    ///
    /// 位置记为视口顶边所在的页（页号从 0 起），以及视口顶边到该页顶边的距离与页高之比。
    pub pdf_places: Vec<(PathBuf, (usize, f32))>,
    /// 各 EPUB 文件的阅读位置，包括当前未打开的文件；位于书的开头的文件不记录。
    ///
    /// 位置记为视口顶边所在的顶层块（从 0 起），以及视口顶边到该块上边缘的距离与块高之比。
    pub book_places: Vec<(PathBuf, (usize, f32))>,
    /// 终端面板；终端里没有标签时为 `None`。
    pub terminal: Option<TerminalSession>,
    /// 附加的目录，按添加的顺序。
    pub folders: Vec<PathBuf>,
    /// 用户给这组目录起的名字；没有起名时为 `None`。
    pub name: Option<String>,
    /// 打开着的标签中用户设为只读的文件。
    pub readonly: Vec<PathBuf>,
    /// Slots of locked drafts in this backup session, before missing tabs are skipped.
    pub readonly_drafts: Vec<usize>,
    /// 窗口是否把全部标签设为只读。
    pub readonly_all: bool,
    /// 已打开文件手动选择的编码名称，未指定时自动检测。
    pub encodings: Vec<(PathBuf, String)>,
    /// Source editor scroll positions, in display rows and horizontal logical pixels.
    pub text_scrolls: Vec<(PathBuf, (f64, f32))>,
    /// Markdown preview offset and properties visibility by saved tab slot.
    pub markdown_views: BTreeMap<usize, (f32, bool)>,
    /// 侧栏是否收起；没有记录过的目录为 `false`，打开时显示文件树。
    pub sidebar_hidden: bool,
    /// 右侧边栏是否展开；默认为 `false`（收起）。
    pub right_sidebar_open: bool,
    /// Selected sidebar views and filters for this folder.
    pub sidebar: SidebarSession,
    /// 是否启用文件树与文件夹卡片的手动排序。
    pub manual_sort: bool,
    /// 各目录的手动排序条目名列表（仅保存在系统应用数据目录，不污染工作区）。
    pub manual_orders: Vec<(PathBuf, Vec<String>)>,
    /// Pinned note paths in this workspace (stored locally in state.json, never `.plinth/`).
    pub pinned_notes: Vec<PathBuf>,
    /// 上次可见的展开目录，旧会话默认只展开工作区根目录。
    pub expanded_folders: Vec<PathBuf>,
    /// Indices into `tabs` for pinned editor tabs.
    pub pinned_tabs: Vec<usize>,
    /// 开着这个目录的窗口关闭时的大小和位置；没有记录时用 [`State::window`]。
    pub window: Option<WindowFrame>,
    /// 编辑区拆分成的窗格；没有拆分时为 `None`。
    pub panes: Option<SessionPanes>,
}

/// 现场里的终端面板：各标签的工作目录（按标签栏中的顺序）、正在看的标签、面板开着没有、大小。
///
/// 只恢复标签和目录，里面的程序不恢复。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TerminalSession {
    /// 各标签的工作目录；空路径表示打开的目录。
    pub tabs: Vec<PathBuf>,
    /// 各标签上用户起的名字，和 `tabs` 一一对应；空的是没起，比 `tabs` 短时后面的都没起。
    pub names: Vec<String>,
    /// 各标签从菜单选的 shell 的启动命令，和 `tabs` 一一对应；空的是默认 shell，比 `tabs` 短时
    /// 后面的都是默认 shell。
    pub shells: Vec<String>,
    /// 正在看的标签在 `tabs` 中的下标（从 0 起）。
    pub active: usize,
    /// 面板是否展开。
    pub open: bool,
    /// 面板在编辑区下面时的高度（逻辑像素），0 表示默认值。
    pub height: f32,
    /// 面板在编辑区右边时的宽度（逻辑像素），0 表示默认值。
    pub width: f32,
    /// 面板是否最大化（铺满编辑区）。
    pub maximized: bool,
}

/// 现场里的一个标签：已保存的文件，或未保存文档的备份。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tab {
    /// 已保存到磁盘的文件。
    File(PathBuf),
    /// 未保存过的新文件：内容保存在备份中，值为备份文件名。
    Untitled(String),
}

impl State {
    /// 读取指定文件中的状态；文件不存在、无法读取或格式不对时返回空状态。
    pub fn load_from(path: &Path) -> State {
        plinth_backend::fs::read_to_string(path)
            .ok()
            .map(|text| State::parse(&text))
            .unwrap_or_default()
    }

    /// 解析状态文件内容；格式错误或顶层不是对象时返回空状态。
    ///
    /// 类型不符或越界的项被丢弃，其余仍然读取。
    pub fn parse(text: &str) -> State {
        let Some(root) = Json::parse(text) else {
            return State::default();
        };
        let Some(root) = root.as_object() else {
            return State::default();
        };

        let paths = |value: Option<&Json>| -> Vec<PathBuf> {
            value
                .and_then(Json::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Json::as_str)
                        .filter(|s| !s.is_empty())
                        .map(PathBuf::from)
                        .collect()
                })
                .unwrap_or_default()
        };

        let mut recent = Vec::new();
        for path in paths(root.get("recent")) {
            if !recent.contains(&path) && recent.len() < MAX_RECENT {
                recent.push(path);
            }
        }
        let mut recent_files = Vec::new();
        for path in paths(root.get("recentFiles")) {
            if !recent_files.contains(&path) && recent_files.len() < MAX_RECENT_FILES {
                recent_files.push(path);
            }
        }

        let mut recent_note_edits = Vec::new();
        for path in paths(root.get("recentNoteEdits")) {
            if !recent_note_edits.contains(&path) && recent_note_edits.len() < MAX_RECENT_FILES {
                recent_note_edits.push(path);
            }
        }
        let mut note_favorites = paths(root.get("noteFavorites"));
        let mut seen = std::collections::HashSet::new();
        note_favorites.retain(|path| seen.insert(path.clone()));

        // 已保存的文件写成路径字符串，未保存过的新文件写成 `{"untitled": 备份文件名}`。
        let tab = |value: &Json| -> Option<Tab> {
            if let Some(path) = value.as_str() {
                return (!path.is_empty()).then(|| Tab::File(PathBuf::from(path)));
            }
            let name = value.as_object()?.get("untitled")?.as_str()?;
            (!name.is_empty()).then(|| Tab::Untitled(name.to_owned()))
        };
        let session = |value: &Json, require_folder: bool| -> Option<Session> {
            let s = value.as_object()?;
            let folder = match s
                .get("folder")
                .and_then(Json::as_str)
                .filter(|f| !f.is_empty())
            {
                Some(folder) => PathBuf::from(folder),
                None if !require_folder => PathBuf::new(),
                None => return None,
            };
            let tabs: Vec<Tab> = s
                .get("files")
                .and_then(Json::as_array)
                .unwrap_or_default()
                .iter()
                .filter_map(tab)
                .collect();
            let active = s
                .get("active")
                .and_then(Json::as_number)
                .filter(|n| *n >= 0.0 && n.fract() == 0.0)
                .map(|n| n as usize)
                .filter(|&i| i < tabs.len());
            let bookmarks = s
                .get("bookmarks")
                .and_then(Json::as_object)
                .map(|files| {
                    files
                        .iter()
                        .filter(|(path, _)| !path.is_empty())
                        .map(|(path, lines)| {
                            let lines = lines
                                .as_array()
                                .unwrap_or_default()
                                .iter()
                                .filter_map(Json::as_number)
                                .filter(|n| *n >= 0.0 && n.fract() == 0.0)
                                .map(|n| n as usize)
                                .collect();
                            (PathBuf::from(path), lines)
                        })
                        .filter(|(_, lines): &(PathBuf, Vec<usize>)| !lines.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let folds = s
                .get("folds")
                .and_then(Json::as_object)
                .map(|files| {
                    let line = |n: &Json| {
                        let n = n.as_number().filter(|n| *n >= 0.0 && n.fract() == 0.0)?;
                        Some(n as usize)
                    };
                    let block = |pair: &Json| match pair.as_array()? {
                        [start, end] => Some((line(start)?, line(end)?)),
                        _ => None,
                    };
                    files
                        .iter()
                        .filter(|(path, _)| !path.is_empty())
                        .map(|(path, blocks)| {
                            let blocks = blocks.as_array().unwrap_or_default();
                            let blocks = blocks.iter().filter_map(block);
                            (PathBuf::from(path), blocks.filter(|(s, e)| s < e).collect())
                        })
                        .filter(|(_, blocks): &(PathBuf, Vec<(usize, usize)>)| !blocks.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let outline = s
                .get("outline")
                .and_then(Json::as_object)
                .map(|files| {
                    files
                        .iter()
                        .filter(|(path, _)| !path.is_empty())
                        .map(|(path, symbols)| {
                            let symbols = symbols
                                .as_array()
                                .unwrap_or_default()
                                .iter()
                                .filter_map(Json::as_str)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                                .collect();
                            (PathBuf::from(path), symbols)
                        })
                        .filter(|(_, symbols): &(PathBuf, Vec<String>)| !symbols.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let pdf_places = read_places(s.get("pdfPlaces"));
            let book_places = read_places(s.get("bookPlaces"));
            let terminal = s.get("terminal").and_then(Json::as_object).and_then(|t| {
                let number = |key| {
                    t.get(key)
                        .and_then(Json::as_number)
                        .filter(|n| n.is_finite() && *n >= 0.0)
                };
                let tabs: Vec<PathBuf> = t
                    .get("tabs")?
                    .as_array()?
                    .iter()
                    .filter_map(Json::as_str)
                    .map(PathBuf::from)
                    .collect();
                let shells = t.get("shells").and_then(Json::as_array).map(|shells| {
                    let shells = shells.iter().map(|s| s.as_str().unwrap_or_default());
                    shells.map(str::to_owned).collect()
                });
                let names = t.get("names").and_then(Json::as_array).map(|names| {
                    let names = names.iter().map(|n| n.as_str().unwrap_or_default());
                    names.map(str::to_owned).collect()
                });
                (!tabs.is_empty()).then(|| TerminalSession {
                    active: number("active").map_or(0, |n| (n as usize).min(tabs.len() - 1)),
                    tabs,
                    names: names.unwrap_or_default(),
                    shells: shells.unwrap_or_default(),
                    open: t.get("open").and_then(Json::as_bool).unwrap_or(false),
                    height: number("height").unwrap_or(0.0) as f32,
                    width: number("width").unwrap_or(0.0) as f32,
                    maximized: t.get("maximized").and_then(Json::as_bool).unwrap_or(false),
                })
            });
            let folders = (s
                .get("folders")
                .and_then(Json::as_array)
                .into_iter()
                .flatten())
            .filter_map(Json::as_str)
            .map(PathBuf::from)
            .collect();
            let readonly = (s
                .get("readOnly")
                .and_then(Json::as_array)
                .into_iter()
                .flatten())
            .filter_map(Json::as_str)
            .map(PathBuf::from)
            .collect();
            let encodings = s
                .get("encodings")
                .and_then(Json::as_object)
                .into_iter()
                .flatten()
                .filter_map(|(path, value)| {
                    let encoding = value.as_str().filter(|encoding| !encoding.is_empty())?;
                    Some((PathBuf::from(path), encoding.to_owned()))
                })
                .collect();
            let text_scrolls = s
                .get("textScrolls")
                .and_then(Json::as_object)
                .into_iter()
                .flatten()
                .filter_map(|(path, value)| {
                    let [line, x] = value.as_array()? else {
                        return None;
                    };
                    let (line, x) = (line.as_number()?, x.as_number()? as f32);
                    (line.is_finite() && line >= 0.0 && x.is_finite() && x >= 0.0)
                        .then(|| (PathBuf::from(path), (line, x)))
                })
                .collect();
            let manual_orders = s
                .get("manualOrders")
                .and_then(Json::as_object)
                .into_iter()
                .flatten()
                .filter_map(|(path, value)| {
                    let names: Vec<String> = value
                        .as_array()?
                        .iter()
                        .filter_map(Json::as_str)
                        .map(str::to_owned)
                        .collect();
                    (!names.is_empty()).then(|| (PathBuf::from(path), names))
                })
                .collect();
            let mut pinned_notes = paths(s.get("pinnedNotes"));
            let mut seen_pinned_notes = std::collections::HashSet::new();
            pinned_notes.retain(|path| seen_pinned_notes.insert(path.clone()));
            let tab_indices = |key: &str| {
                let mut seen = std::collections::HashSet::new();
                s.get(key)
                    .and_then(Json::as_array)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(Json::as_number)
                    .filter(|n| *n >= 0.0 && n.fract() == 0.0)
                    .map(|n| n as usize)
                    .filter(|&i| i < tabs.len() && seen.insert(i))
                    .collect::<Vec<_>>()
            };
            let markdown_views = s
                .get("markdownViews")
                .and_then(Json::as_object)
                .into_iter()
                .flatten()
                .filter_map(|(slot, value)| {
                    let slot = slot.parse::<usize>().ok()?;
                    let [y, expanded] = value.as_array()? else {
                        return None;
                    };
                    let y = y.as_number()? as f32;
                    (slot < tabs.len() && y.is_finite() && y >= 0.)
                        .then_some((slot, (y, expanded.as_bool()?)))
                })
                .collect();
            let pinned_tabs = tab_indices("pinnedTabs");
            let readonly_drafts = tab_indices("readOnlyDrafts")
                .into_iter()
                .filter(|&i| matches!(tabs[i], Tab::Untitled(_)))
                .collect();
            Some(Session {
                folder,
                encodings,
                text_scrolls,
                markdown_views,
                tabs,
                active,
                bookmarks,
                outline,
                folds,
                pdf_places,
                book_places,
                terminal,
                folders,
                readonly,
                readonly_drafts,
                readonly_all: s.get("readOnlyAll").and_then(Json::as_bool) == Some(true),
                name: s.get("name").and_then(Json::as_str).map(str::to_owned),
                sidebar_hidden: (s.get("sidebarHidden").and_then(Json::as_bool)).unwrap_or(false),
                right_sidebar_open: (s.get("rightSidebarOpen").and_then(Json::as_bool))
                    .unwrap_or(false),
                sidebar: SidebarSession {
                    file_mode: s
                        .get("sidebarFileMode")
                        .and_then(Json::as_str)
                        .map(str::to_owned),
                    pinned_collapsed: s.get("pinnedCollapsed").and_then(Json::as_bool)
                        == Some(true),
                    tool: s
                        .get("rightSidebarTool")
                        .and_then(Json::as_str)
                        .map(str::to_owned),
                    links_filter: s
                        .get("linksFilter")
                        .and_then(Json::as_str)
                        .map(str::to_owned),
                    tag_tree: s.get("tagTree").and_then(Json::as_bool) == Some(true),
                    alphabetical: s.get("tagAlphabetical").and_then(Json::as_bool) == Some(true),
                },
                manual_sort: s.get("manualSort").and_then(Json::as_bool) == Some(true),
                manual_orders,
                pinned_notes,
                expanded_folders: paths(s.get("expandedFolders")),
                pinned_tabs,
                window: (s.get("window").and_then(Json::as_object)).and_then(window_frame),
                panes: s.get("panes").and_then(read_panes),
            })
        };

        let badges = root
            .get("badges")
            .and_then(Json::as_object)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|(path, color)| {
                        let color = color.as_number().filter(|n| n.fract() == 0.0)?;
                        Some((PathBuf::from(path), color as usize))
                    })
                    .collect()
            })
            .unwrap_or_default();

        let tool_choices = root
            .get("toolChoices")
            .and_then(Json::as_array)
            .unwrap_or_default()
            .iter()
            .filter_map(|item| {
                let item = item.as_object()?;
                let folder = item.get("folder")?.as_str().filter(|f| !f.is_empty())?;
                Some((PathBuf::from(folder), item.get("run")?.as_bool()?))
            })
            .take(MAX_TOOL_CHOICES)
            .collect();

        // 指纹是 64 位，存成十六进制字符串：JSON 的数字按 f64 读，精度不够，装不下。
        let trusted_repos = root
            .get("trustedRepos")
            .and_then(Json::as_array)
            .unwrap_or_default()
            .iter()
            .filter_map(|item| {
                let item = item.as_object()?;
                let folder = item.get("folder")?.as_str().filter(|f| !f.is_empty())?;
                let fingerprint =
                    u64::from_str_radix(item.get("fingerprint")?.as_str()?, 16).ok()?;
                Some((PathBuf::from(folder), fingerprint))
            })
            .take(MAX_TOOL_CHOICES)
            .collect();

        let saved_workspaces = root.get("notebookWorkspaces");
        let mut notebook_workspaces = paths(saved_workspaces);
        if let Some(groups) = saved_workspaces.and_then(Json::as_object) {
            // The preview used to group attached folders under a root. Keep every
            // referenced path as a separate switch target, without touching the files.
            notebook_workspaces.extend(groups.keys().map(PathBuf::from));
            notebook_workspaces.extend(groups.values().flat_map(|value| paths(Some(value))));
        }
        let mut seen = std::collections::HashSet::new();
        notebook_workspaces.retain(|p| p.is_absolute() && seen.insert(p.clone()));

        let mut pinned_folders = paths(root.get("pinnedFolders"));
        let mut seen_pinned = std::collections::HashSet::new();
        pinned_folders.retain(|p| p.is_absolute() && seen_pinned.insert(p.clone()));

        let mut state = State {
            recent,
            recent_files,
            recent_note_edits,
            note_favorites,
            notebook_workspaces,
            pinned_folders,
            home_tab_order: root
                .get("homeTabOrder")
                .and_then(Json::as_array)
                .unwrap_or_default()
                .iter()
                .filter_map(Json::as_str)
                .take(3)
                .map(str::to_owned)
                .collect(),
            note_property_schema: root
                .get("notePropertySchema")
                .and_then(Json::as_object)
                .cloned()
                .unwrap_or_default(),
            badges,
            tool_choices,
            trusted_repos,
            ..State::default()
        };
        // 旧文件和手工修改过的文件里，颜色可能缺失、重复或越界；读入后统一理顺。
        state.assign_badges();
        for s in root
            .get("sessions")
            .and_then(Json::as_array)
            .unwrap_or_default()
            .iter()
            .filter_map(|v| session(v, true))
        {
            if !state.sessions.iter().any(|old| old.folder == s.folder)
                && state.sessions.len() < MAX_SESSIONS
            {
                state.sessions.push(s);
            }
        }
        state.folderless_session = root
            .get("folderlessSession")
            .and_then(|v| session(v, false));
        state.readonly_files = paths(root.get("readOnlyFiles")).into_iter().collect();
        // Older versions only recorded locks for tabs that were still open.
        for session in state.sessions.iter().chain(&state.folderless_session) {
            state
                .readonly_files
                .extend(session.readonly.iter().cloned());
        }
        state.last = root
            .get("last")
            .and_then(Json::as_str)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        // 旧版曾默认排成树，只记录选了平铺（`commitFlat`）；默认平铺后该项不再读入。
        state.commit_tree = root
            .get("commitTree")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        state.commit_sort = root
            .get("commitSort")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_owned();
        state.commit_all_repositories = root.get("commitAllRepositories").and_then(Json::as_bool);
        state.log_branches = root.get("logBranches").and_then(Json::as_bool);
        state.log_columns = (root.get("logColumns").and_then(Json::as_array)).map(|columns| {
            let names = columns.iter().filter_map(Json::as_str);
            names.map(str::to_owned).collect()
        });
        state.commit_messages = (root.get("commitMessages").and_then(Json::as_array))
            .unwrap_or_default()
            .iter()
            .filter_map(Json::as_str)
            .filter(|m| !m.is_empty())
            .take(MAX_COMMIT_MESSAGES)
            .map(str::to_owned)
            .collect();
        state.commit_check_todo = root.get("commitCheckTodo").and_then(Json::as_bool) == Some(true);
        state.commit_reformat = root.get("commitReformat").and_then(Json::as_bool) == Some(true);
        state.pdf_thumbnails_hidden = root
            .get("pdfThumbnailsHidden")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        state.markdown_toc_pinned =
            root.get("markdownTocPinned").and_then(Json::as_bool) == Some(true);
        state.markdown_folded_headings = root
            .get("markdownFoldedHeadings")
            .and_then(Json::as_object)
            .map(|map| {
                map.iter()
                    .filter_map(|(k, v)| {
                        let items: Vec<String> = v
                            .as_array()?
                            .iter()
                            .filter_map(Json::as_str)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect();
                        (!items.is_empty()).then(|| (PathBuf::from(k), items))
                    })
                    .take(MAX_FOLDED_HEADING_DOCS)
                    .collect()
            })
            .unwrap_or_default();
        state.sidebar_outline = root.get("sidebarOutline").and_then(Json::as_bool) == Some(true);
        state.draft_sidebar_open = root.get("draftSidebarOpen").and_then(Json::as_bool);
        state.stay_outside_applications = root
            .get("stayOutsideApplications")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        state.panel_width = root
            .get("panelWidth")
            .and_then(Json::as_number)
            .map(|width| width as f32)
            .filter(|width| width.is_finite() && *width > 0.0);
        state.right_panel_width = root
            .get("rightPanelWidth")
            .and_then(Json::as_number)
            .map(|width| width as f32)
            .filter(|width| width.is_finite() && *width > 0.0);
        state.window = root
            .get("window")
            .and_then(Json::as_object)
            .and_then(window_frame);
        state.standalone_window = root
            .get("standaloneWindow")
            .and_then(Json::as_object)
            .and_then(window_frame);
        state.setup_pending = root
            .get("initialSetupPending")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        state.version = root
            .get("version")
            .and_then(Json::as_str)
            .filter(|v| !v.is_empty())
            .map(str::to_owned);
        state.preview_modes = preview_modes(root.get("previewMode"));
        state.quick_search_preview = root
            .get("quickSearchPreview")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        for path in paths(root.get("otherWindows")) {
            if !state.others.contains(&path) && state.others.len() < MAX_SESSIONS {
                state.others.push(path);
            }
        }
        for path in paths(root.get("signOffRepos")) {
            if !state.sign_off_repos.contains(&path) {
                state.sign_off_repos.push(path);
            }
        }

        // 旧格式只记单个 `session`，即上次退出时的目录。
        if let Some(old) = root.get("session").and_then(|v| session(v, true))
            && state.sessions.is_empty()
        {
            state.last = Some(old.folder.clone());
            state.sessions.push(old);
        }

        state
    }

    /// 返回上次退出时开着的目录的现场，启动时据此恢复；没有时返回 `None`。
    pub fn last_session(&self) -> Option<&Session> {
        self.session_for(self.last.as_deref()?)
    }

    /// 返回目录 `folder` 上次的现场；没有记录时返回 `None`。
    pub fn session_for(&self, folder: &Path) -> Option<&Session> {
        self.sessions.iter().find(|s| s.folder == folder)
    }

    /// Find the deepest existing recorded workspace directory containing `path`.
    pub fn recorded_workspace_for(&self, path: &Path) -> Option<PathBuf> {
        let target = crate::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let mut best: Option<(usize, PathBuf)> = None;
        for candidate in self.notebook_workspaces.iter().chain(self.recent.iter()) {
            if !candidate.is_dir() {
                continue;
            }
            let root =
                crate::files::canonicalize(candidate).unwrap_or_else(|_| candidate.to_path_buf());
            if target == root || !target.starts_with(&root) {
                continue;
            }
            let depth = root.components().count();
            if best
                .as_ref()
                .is_none_or(|(best_depth, _)| depth > *best_depth)
            {
                best = Some((depth, root));
            }
        }
        best.map(|(_, root)| root)
    }

    /// Remember a folder as an independent workspace. A still older saved session
    /// may be the only record of its attached folders, so offer those once as well.
    pub fn register_notebook(&mut self, root: &Path) {
        if !self.notebook_workspaces.iter().any(|path| path == root) {
            let older = self
                .session_for(root)
                .map(|s| s.folders.clone())
                .unwrap_or_default();
            for path in older {
                if path.is_absolute() && path != root && !self.notebook_workspaces.contains(&path) {
                    self.notebook_workspaces.push(path);
                }
            }
        }
        self.notebook_workspaces.retain(|path| path != root);
        self.notebook_workspaces.insert(0, root.to_owned());
    }

    /// 返回目录 `path` 当前是否已置顶在常用文件夹列表顶部。
    pub fn is_folder_pinned(&self, path: &Path) -> bool {
        self.pinned_folders.iter().any(|p| p == path)
    }

    /// 切换目录 `path` 的置顶状态，返回切换后是否处于置顶状态。
    pub fn toggle_pinned_folder(&mut self, path: &Path) -> bool {
        if self.is_folder_pinned(path) {
            self.pinned_folders.retain(|p| p != path);
            false
        } else {
            self.pinned_folders.insert(0, path.to_path_buf());
            true
        }
    }

    /// 记录并置顶一个常用同步文件夹；不会重复加入。
    pub fn remember_sync_folder(&mut self, path: &Path) {
        self.pinned_folders.retain(|p| p != path);
        self.pinned_folders.insert(0, path.to_path_buf());
        self.notebook_workspaces.retain(|p| p != path);
        self.notebook_workspaces.insert(0, path.to_path_buf());
    }

    /// 从常用文件夹列表与独立工作区列表中移除 `path`；不会删除磁盘上的任何文件。
    pub fn remove_sync_folder(&mut self, path: &Path) {
        self.pinned_folders.retain(|p| p != path);
        self.notebook_workspaces.retain(|p| p != path);
    }

    /// Keep older session readers in sync, including when unlocked in a standalone window.
    pub fn set_file_readonly(&mut self, path: PathBuf, locked: bool) {
        if locked {
            self.readonly_files.insert(path);
        } else {
            self.readonly_files.remove(&path);
            for session in self.sessions.iter_mut().chain(&mut self.folderless_session) {
                session.readonly.retain(|file| file != &path);
            }
        }
    }

    /// 记录一个目录的现场并移到最前面。
    ///
    /// 同目录的旧记录被替换，超出 [`MAX_SESSIONS`] 的从末尾移除。
    pub fn set_session(&mut self, session: Session) {
        self.sessions.retain(|s| s.folder != session.folder);
        self.sessions.insert(0, session);
        self.sessions.truncate(MAX_SESSIONS);
    }

    /// 序列化为 `state.json` 的内容，末尾带一个换行符。
    ///
    /// `last` 没有值，`previewMode` 为空，`recentFiles`、`otherWindows`、`signOffRepos`、`toolChoices`、
    /// `trustedRepos` 为空，`commitTree`、
    /// `commitAllRepositories`、`pdfThumbnailsHidden`、`stayOutsideApplications` 为假时省略
    /// 对应的键。
    pub fn to_json(&self) -> String {
        let path = |p: &PathBuf| Json::String(p.to_string_lossy().into_owned());
        let mut fields = vec![(
            "recent",
            Json::Array(self.recent.iter().map(path).collect()),
        )];

        if !self.readonly_files.is_empty() {
            fields.push((
                "readOnlyFiles",
                Json::Array(self.readonly_files.iter().map(&path).collect()),
            ));
        }
        if !self.recent_files.is_empty() {
            let files = self.recent_files.iter().map(path).collect();
            fields.push(("recentFiles", Json::Array(files)));
        }
        if !self.recent_note_edits.is_empty() {
            fields.push((
                "recentNoteEdits",
                Json::Array(self.recent_note_edits.iter().map(path).collect()),
            ));
        }
        if !self.note_favorites.is_empty() {
            fields.push((
                "noteFavorites",
                Json::Array(self.note_favorites.iter().map(path).collect()),
            ));
        }
        if !self.home_tab_order.is_empty() {
            fields.push((
                "homeTabOrder",
                Json::Array(
                    self.home_tab_order
                        .iter()
                        .cloned()
                        .map(Json::String)
                        .collect(),
                ),
            ));
        }
        if !self.notebook_workspaces.is_empty() {
            fields.push((
                "notebookWorkspaces",
                Json::Array(self.notebook_workspaces.iter().map(path).collect()),
            ));
        }
        if !self.pinned_folders.is_empty() {
            fields.push((
                "pinnedFolders",
                Json::Array(self.pinned_folders.iter().map(path).collect()),
            ));
        }
        if !self.note_property_schema.is_empty() {
            fields.push((
                "notePropertySchema",
                Json::Object(self.note_property_schema.clone()),
            ));
        }
        if let Some(last) = &self.last {
            fields.push(("last", path(last)));
        }
        if !self.others.is_empty() {
            fields.push((
                "otherWindows",
                Json::Array(self.others.iter().map(path).collect()),
            ));
        }

        if self.commit_tree {
            fields.push(("commitTree", Json::Bool(true)));
        }
        if !self.commit_sort.is_empty() {
            fields.push(("commitSort", Json::String(self.commit_sort.clone())));
        }
        if !self.sign_off_repos.is_empty() {
            fields.push((
                "signOffRepos",
                Json::Array(self.sign_off_repos.iter().map(path).collect()),
            ));
        }
        if let Some(all) = self.commit_all_repositories {
            fields.push(("commitAllRepositories", Json::Bool(all)));
        }
        if let Some(shown) = self.log_branches {
            fields.push(("logBranches", Json::Bool(shown)));
        }
        if let Some(columns) = &self.log_columns {
            let names = columns.iter().map(|c| Json::String(c.clone()));
            fields.push(("logColumns", Json::Array(names.collect())));
        }
        if !self.commit_messages.is_empty() {
            let messages = self.commit_messages.iter().map(|m| Json::String(m.clone()));
            fields.push(("commitMessages", Json::Array(messages.collect())));
        }
        if self.commit_check_todo {
            fields.push(("commitCheckTodo", Json::Bool(true)));
        }
        if self.commit_reformat {
            fields.push(("commitReformat", Json::Bool(true)));
        }
        if self.pdf_thumbnails_hidden {
            fields.push(("pdfThumbnailsHidden", Json::Bool(true)));
        }
        if self.markdown_toc_pinned {
            fields.push(("markdownTocPinned", Json::Bool(true)));
        }
        if !self.markdown_folded_headings.is_empty() {
            let map = self
                .markdown_folded_headings
                .iter()
                .filter(|(_, items)| !items.is_empty())
                .take(MAX_FOLDED_HEADING_DOCS)
                .map(|(path, items)| {
                    (
                        path.to_string_lossy().into_owned(),
                        Json::Array(items.iter().cloned().map(Json::String).collect()),
                    )
                })
                .collect();
            fields.push(("markdownFoldedHeadings", Json::Object(map)));
        }
        if self.sidebar_outline {
            fields.push(("sidebarOutline", Json::Bool(true)));
        }
        if let Some(open) = self.draft_sidebar_open {
            fields.push(("draftSidebarOpen", Json::Bool(open)));
        }
        if self.stay_outside_applications {
            fields.push(("stayOutsideApplications", Json::Bool(true)));
        }
        if let Some(width) = self.panel_width {
            fields.push(("panelWidth", Json::Number(f64::from(width))));
        }
        if let Some(width) = self.right_panel_width {
            fields.push(("rightPanelWidth", Json::Number(f64::from(width))));
        }
        if self.quick_search_preview {
            fields.push(("quickSearchPreview", Json::Bool(true)));
        }
        if !self.preview_modes.is_empty() {
            let modes = self.preview_modes.iter();
            let modes = modes.map(|(kind, mode)| (kind.clone(), Json::String(mode.clone())));
            fields.push(("previewMode", Json::Object(modes.collect())));
        }
        if self.setup_pending {
            fields.push(("initialSetupPending", Json::Bool(true)));
        }
        if let Some(version) = &self.version {
            fields.push(("version", Json::String(version.clone())));
        }
        if let Some(frame) = &self.window {
            fields.push(("window", window_json(frame)));
        }
        if let Some(frame) = &self.standalone_window {
            fields.push(("standaloneWindow", window_json(frame)));
        }

        let badges = self.badges.iter().map(|(folder, color)| {
            let folder = folder.to_string_lossy().into_owned();
            (folder, Json::Number(*color as f64))
        });
        fields.push(("badges", Json::object(badges)));

        let tab = |tab: &Tab| match tab {
            Tab::File(file) => path(file),
            Tab::Untitled(name) => Json::object(vec![("untitled", Json::String(name.clone()))]),
        };
        let session_json = |session: &Session| -> Json {
            let mut items = vec![("files", Json::Array(session.tabs.iter().map(tab).collect()))];
            if !session.folder.as_os_str().is_empty() {
                items.push(("folder", path(&session.folder)));
            }
            if let Some(active) = session.active {
                items.push(("active", Json::Number(active as f64)));
            }
            if !session.bookmarks.is_empty() {
                let files = session.bookmarks.iter().map(|(file, lines)| {
                    let lines = lines.iter().map(|&l| Json::Number(l as f64)).collect();
                    (file.to_string_lossy().into_owned(), Json::Array(lines))
                });
                items.push(("bookmarks", Json::Object(files.collect())));
            }
            if !session.folds.is_empty() {
                let files = session.folds.iter().map(|(file, blocks)| {
                    let pair = |&(start, end): &(usize, usize)| {
                        Json::Array(vec![Json::Number(start as f64), Json::Number(end as f64)])
                    };
                    let blocks = blocks.iter().map(pair).collect();
                    (file.to_string_lossy().into_owned(), Json::Array(blocks))
                });
                items.push(("folds", Json::Object(files.collect())));
            }
            if !session.outline.is_empty() {
                let files = session.outline.iter().map(|(file, symbols)| {
                    let symbols = symbols.iter().cloned().map(Json::String).collect();
                    (file.to_string_lossy().into_owned(), Json::Array(symbols))
                });
                items.push(("outline", Json::Object(files.collect())));
            }
            if !session.pdf_places.is_empty() {
                items.push(("pdfPlaces", write_places(&session.pdf_places)));
            }
            if !session.book_places.is_empty() {
                items.push(("bookPlaces", write_places(&session.book_places)));
            }
            if let Some(t) = &session.terminal {
                let number = |n: f32| Json::Number(f64::from(n));
                let mut fields = vec![
                    ("tabs", Json::Array(t.tabs.iter().map(path).collect())),
                    ("active", Json::Number(t.active as f64)),
                    ("open", Json::Bool(t.open)),
                    ("height", number(t.height)),
                    ("width", number(t.width)),
                ];
                // 没有最大化时不写。
                if t.maximized {
                    fields.push(("maximized", Json::Bool(true)));
                }
                // 都没起名字时不写。
                if t.names.iter().any(|n| !n.is_empty()) {
                    let names = t.names.iter().map(|n| Json::String(n.clone()));
                    fields.push(("names", Json::Array(names.collect())));
                }
                // 都是默认 shell 时不写。
                if t.shells.iter().any(|s| !s.is_empty()) {
                    let shells = t.shells.iter().map(|s| Json::String(s.clone()));
                    fields.push(("shells", Json::Array(shells.collect())));
                }
                items.push(("terminal", Json::object(fields)));
            }
            if !session.folders.is_empty() {
                let folders = session.folders.iter().map(&path);
                items.push(("folders", Json::Array(folders.collect())));
            }
            if session.readonly_all {
                items.push(("readOnlyAll", Json::Bool(true)));
            }
            if !session.markdown_views.is_empty() {
                let views = session.markdown_views.iter().map(|(slot, &(y, expanded))| {
                    (
                        slot.to_string(),
                        Json::Array(vec![Json::Number(f64::from(y)), Json::Bool(expanded)]),
                    )
                });
                items.push(("markdownViews", Json::Object(views.collect())));
            }
            if !session.text_scrolls.is_empty() {
                let positions = session.text_scrolls.iter().map(|(path, (line, x))| {
                    (
                        path.to_string_lossy().into_owned(),
                        Json::Array(vec![Json::Number(*line), Json::Number(f64::from(*x))]),
                    )
                });
                items.push(("textScrolls", Json::Object(positions.collect())));
            }
            if !session.encodings.is_empty() {
                let encodings = session.encodings.iter().map(|(path, name)| {
                    (
                        path.to_string_lossy().into_owned(),
                        Json::String(name.clone()),
                    )
                });
                items.push(("encodings", Json::Object(encodings.collect())));
            }
            if !session.readonly.is_empty() {
                let files = session.readonly.iter().map(&path);
                items.push(("readOnly", Json::Array(files.collect())));
            }
            if let Some(name) = &session.name {
                items.push(("name", Json::String(name.clone())));
            }
            // 展开是默认状态，不写。
            if session.sidebar_hidden {
                items.push(("sidebarHidden", Json::Bool(true)));
            }
            // 收起是默认状态，不写。
            if session.right_sidebar_open {
                items.push(("rightSidebarOpen", Json::Bool(true)));
            }
            let sidebar = &session.sidebar;
            for (key, value) in [
                ("sidebarFileMode", &sidebar.file_mode),
                ("rightSidebarTool", &sidebar.tool),
                ("linksFilter", &sidebar.links_filter),
            ] {
                if let Some(value) = value {
                    items.push((key, Json::String(value.clone())));
                }
            }
            for (key, enabled) in [
                ("pinnedCollapsed", sidebar.pinned_collapsed),
                ("tagTree", sidebar.tag_tree),
                ("tagAlphabetical", sidebar.alphabetical),
            ] {
                if enabled {
                    items.push((key, Json::Bool(true)));
                }
            }
            if session.manual_sort {
                items.push(("manualSort", Json::Bool(true)));
            }
            if !session.manual_orders.is_empty() {
                let orders = session.manual_orders.iter().map(|(dir, names)| {
                    let list = names.iter().cloned().map(Json::String).collect();
                    (dir.to_string_lossy().into_owned(), Json::Array(list))
                });
                items.push(("manualOrders", Json::Object(orders.collect())));
            }
            if !session.expanded_folders.is_empty() {
                let folders = session.expanded_folders.iter().map(&path);
                items.push(("expandedFolders", Json::Array(folders.collect())));
            }
            if !session.pinned_notes.is_empty() {
                let files = session.pinned_notes.iter().map(&path);
                items.push(("pinnedNotes", Json::Array(files.collect())));
            }
            for (key, slots) in [
                ("pinnedTabs", &session.pinned_tabs),
                ("readOnlyDrafts", &session.readonly_drafts),
            ] {
                if !slots.is_empty() {
                    let indices = slots.iter().map(|&i| Json::Number(i as f64)).collect();
                    items.push((key, Json::Array(indices)));
                }
            }
            if let Some(frame) = &session.window {
                items.push(("window", window_json(frame)));
            }
            if let Some(panes) = &session.panes {
                items.push(("panes", panes_json(panes)));
            }
            Json::object(items)
        };
        let sessions = self.sessions.iter().map(&session_json);
        fields.push(("sessions", Json::Array(sessions.collect())));
        if let Some(session) = self
            .folderless_session
            .as_ref()
            .filter(|s| !s.tabs.is_empty())
        {
            fields.push(("folderlessSession", session_json(session)));
        }

        if !self.tool_choices.is_empty() {
            let choices = self.tool_choices.iter().map(|(folder, run)| {
                Json::object(vec![("folder", path(folder)), ("run", Json::Bool(*run))])
            });
            fields.push(("toolChoices", Json::Array(choices.collect())));
        }
        if !self.trusted_repos.is_empty() {
            let repos = self.trusted_repos.iter().map(|(folder, fingerprint)| {
                Json::object(vec![
                    ("folder", path(folder)),
                    ("fingerprint", Json::String(format!("{fingerprint:016x}"))),
                ])
            });
            fields.push(("trustedRepos", Json::Array(repos.collect())));
        }

        let mut out = Json::object(fields).write(0);
        out.push('\n');
        out
    }

    /// 原子地写入 `path`：先写临时文件再改名。
    ///
    /// 与 [`Config::save_to`](crate::Config::save_to) 相同，不提供不带路径的写法，避免测试写入
    /// 真实文件。
    ///
    /// # Errors
    ///
    /// 目录创建失败、没有写权限或磁盘错误时返回对应的 `std::io::Error`。
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        crate::files::write_atomic(path, &self.to_json())
    }

    /// 读出 `path` 中现在的状态，用 `change` 修改后写回，返回修改后的状态和写入的结果。
    ///
    /// 多个 plinth 进程（各开一个目录）共用一个状态文件，每次写都重新读一遍再改，避免旧副本
    /// 覆盖其他进程写入的最近列表、现场和书签；读改写期间锁住旁边的 `<文件>.lock`（建议锁），
    /// 两个进程不会交错。锁文件打不开时仍然读改写。
    ///
    /// # Errors
    ///
    /// 写回失败时返回对应的 `std::io::Error`。
    pub fn update(path: &Path, change: impl FnOnce(&mut State)) -> (State, std::io::Result<()>) {
        #[cfg(not(target_arch = "wasm32"))]
        let lock = path.parent().and_then(|dir| {
            std::fs::create_dir_all(dir).ok()?;
            let file = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(path.with_extension("lock"))
                .ok()?;
            file.lock().ok()?;
            Some(file)
        });
        let mut state = State::load_from(path);
        change(&mut state);
        let result = state.save_to(path);
        #[cfg(not(target_arch = "wasm32"))]
        drop(lock);
        (state, result)
    }

    /// 记录打开了一个目录：移到最前面，超出 [`MAX_RECENT`] 的从末尾移除。
    ///
    /// 首次进入最近列表的目录会被分配一个徽章颜色。
    pub fn remember(&mut self, folder: &Path) {
        self.recent.retain(|p| p != folder);
        self.recent.insert(0, folder.to_path_buf());
        self.recent.truncate(MAX_RECENT);
        self.assign_badges();
    }

    /// 记录打开了一个文件：移到最前面，超出 [`MAX_RECENT_FILES`] 的从末尾移除。
    pub fn remember_file(&mut self, file: &Path) {
        remember_recent_path(&mut self.recent_files, file);
    }

    /// 记录一次成功保存的笔记修改；打开或浏览笔记时不调用。
    pub fn remember_note_edit(&mut self, file: &Path) {
        remember_recent_path(&mut self.recent_note_edits, file);
    }

    /// 从最近列表中移除文件 `file`（文件已不存在）。
    pub fn forget_file(&mut self, file: &Path) {
        self.recent_files.retain(|p| p != file);
    }

    /// 从最近列表中移除目录 `folder`（目录已不存在，或用户选择移除）。
    ///
    /// 同时丢弃该目录的现场；该目录是上次退出时的目录时，清空 `last`。其徽章颜色被释放，
    /// 供之后的目录使用。
    pub fn forget(&mut self, folder: &Path) {
        self.recent.retain(|p| p != folder);
        self.sessions.retain(|s| s.folder != folder);
        if self.last.as_deref() == Some(folder) {
            self.last = None;
        }
        self.assign_badges();
    }

    /// 查找旧版工具选择。`true` 表示选用 `folder` 中的程序，`false` 表示选用系统工具。
    pub fn tool_choice(&self, folder: &Path) -> Option<bool> {
        self.tool_choices
            .iter()
            .find(|(p, _)| p == folder)
            .map(|&(_, run)| run)
    }

    /// 记录对 `folder` 中项目自带工具的选择并移到最前面，超出 `MAX_TOOL_CHOICES` 的从末尾移除。
    pub fn set_tool_choice(&mut self, folder: &Path, run: bool) {
        self.tool_choices.retain(|(p, _)| p != folder);
        self.tool_choices.insert(0, (folder.to_path_buf(), run));
        self.tool_choices.truncate(MAX_TOOL_CHOICES);
    }

    /// 查找 `root` 对应的旧版 Git 配置指纹或终端的虚拟环境加载许可。
    pub fn trusted_repo(&self, root: &Path) -> Option<u64> {
        self.trusted_repos
            .iter()
            .find(|(p, _)| p == root)
            .map(|&(_, fingerprint)| fingerprint)
    }

    /// 更新 `root` 的信任记录并移到最前。终端同意加载虚拟环境时传入 `1`。
    pub fn trust_repo(&mut self, root: &Path, fingerprint: u64) {
        self.trusted_repos.retain(|(p, _)| p != root);
        self.trusted_repos
            .insert(0, (root.to_path_buf(), fingerprint));
        self.trusted_repos.truncate(MAX_TOOL_CHOICES);
    }

    /// 返回目录 `folder` 的徽章颜色（值在 `0..BADGE_COLORS` 之内）；不在最近列表的前
    /// [`BADGE_COLORS`] 个中时按名字计算一个。
    pub fn badge_color(&self, folder: &Path) -> usize {
        self.badges
            .iter()
            .find(|(p, _)| p == folder)
            .map_or_else(|| preferred_color(folder), |&(_, color)| color)
    }

    /// 使最近列表前 [`BADGE_COLORS`] 个目录各有一个互不相同的颜色。
    ///
    /// 已有的颜色保持不变，新来的目录从按名字算出的颜色起向后取第一个未占用的颜色。
    fn assign_badges(&mut self) {
        // 先保留已有的颜色，再给新来的目录分配：新来的目录排在列表最前面，先分配会占用其他
        // 目录已有的颜色。
        let mut taken = [false; BADGE_COLORS];
        let mut colors: Vec<Option<usize>> = self
            .recent
            .iter()
            .take(BADGE_COLORS)
            .map(|folder| {
                let color = self
                    .badges
                    .iter()
                    .find(|(p, _)| p == folder)
                    .map(|&(_, color)| color)
                    .filter(|&color| color < BADGE_COLORS && !taken[color])?;
                taken[color] = true;
                Some(color)
            })
            .collect();

        for (folder, color) in self.recent.iter().zip(&mut colors) {
            if color.is_none() {
                let start = preferred_color(folder);
                let free = (0..BADGE_COLORS)
                    .map(|i| (start + i) % BADGE_COLORS)
                    .find(|&c| !taken[c])
                    .unwrap_or(start);
                taken[free] = true;
                *color = Some(free);
            }
        }

        self.badges = self
            .recent
            .iter()
            .cloned()
            .zip(colors.into_iter().flatten())
            .collect();
    }
}

/// 返回按目录名计算的颜色：32 位 FNV-1a 哈希对 `BADGE_COLORS` 取余。
///
/// 选用 FNV-1a 是因为其结果在各平台、各版本间一致，标准库的哈希不保证这一点。
fn preferred_color(folder: &Path) -> usize {
    let name = folder.file_name().unwrap_or(folder.as_os_str());
    let hash = name
        .as_encoded_bytes()
        .iter()
        .fold(0x811c_9dc5_u32, |h, &b| {
            (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
        });
    hash as usize % BADGE_COLORS
}

fn remember_recent_path(paths: &mut Vec<PathBuf>, file: &Path) {
    paths.retain(|path| path != file);
    paths.insert(0, file.to_path_buf());
    paths.truncate(MAX_RECENT_FILES);
}

/// 返回状态文件的路径；无法确定用户目录时返回 `None`。
///
/// 各平台按自己的约定：
///
/// - macOS：`~/Library/Application Support/Plinth/state.json`
/// - Linux：`$XDG_STATE_HOME/plinth/state.json`，未设置时为 `~/.local/state/plinth/state.json`
/// - Windows：`%LOCALAPPDATA%\Plinth\state.json`（不随账户漫游：内容都是本机路径）
///
/// 便携版放在便携数据目录中（见 [`crate::files::portable_dir`]）。
pub fn state_path() -> Option<PathBuf> {
    let dir = crate::files::state_dir()?;
    Some(dir.join("state.json"))
}

/// 编辑区拆分成的窗格：排列、各窗格的标签和前台的窗格。
#[derive(Debug, Clone, PartialEq)]
pub struct SessionPanes {
    /// 窗格的排列，叶子是 `panes` 中的序号。
    pub tree: PaneNode,
    /// 各窗格的标签。
    pub panes: Vec<SessionPane>,
    /// 前台的窗格（`panes` 中的序号）。
    pub focused: usize,
}

/// 窗格排列的节点。
#[derive(Debug, Clone, PartialEq)]
pub enum PaneNode {
    /// 一个窗格（`SessionPanes::panes` 中的序号）。
    Pane(usize),
    /// 拆成两半：`column` 为真时上下排，`share` 是前一半所占的比例。
    Split {
        /// 是否上下排。
        column: bool,
        /// 前一半所占的比例。
        share: f32,
        /// 前一半。
        first: Box<PaneNode>,
        /// 后一半。
        second: Box<PaneNode>,
    },
}

/// 一个窗格的标签：`Session::tabs` 中的序号，以及其中的当前标签。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SessionPane {
    /// 标签，按标签栏中的顺序。
    pub tabs: Vec<usize>,
    /// 当前标签。
    pub active: Option<usize>,
}

mod codec;
use codec::{
    panes_json, preview_modes, read_panes, read_places, window_frame, window_json, write_places,
};

#[cfg(test)]
mod tests;
