//! 配置文件：各平台的路径、JSON 解析、范围校验和写回。
//!
//! [`Config`] 是用户编写的用户级配置（各平台的路径见 [`config_path`]），项目级配置见
//! [`Config::load_project`]；[`State`] 是程序维护的运行状态，存在 [`state_path`] 指向的
//! `state.json` 中。写入都先写临时文件并落盘，再改名覆盖。

pub mod attribution;
mod config;
pub mod export_presets;
pub mod files;
mod font;
pub mod history;
mod json;
mod lsp_command;
pub mod plugin;
mod run;
pub use run::{RunConfig, split_tool_command};
pub mod local_history;
mod state;
pub mod sync;
mod version;
pub mod workspace;
pub mod workspaces;

pub use attribution::AttributionDocument;
pub use config::{
    AutoSave, Backup, BulletMarker, Config, ConfigEditError, ConfigEditResult, ConfigFieldMeta,
    ConfigValueKind, DefaultEol, DefaultFileName, DefaultNoteExt, DropFileAction,
    ExportAfterAction, ExportImageScale, ExternalFileOpen, FileIcons, FileTreeSortOrder,
    FileTreeVisibility, FocusMode, FolderDrop, FrontMatterExport, FrontMatterView, IconStyle,
    ImageInsertAction, ImagePathStyle, LayoutPreset, LinkClickBehavior, LinkUpdatePolicy,
    MathAlign, Motion, MotionPreferences, OptionAsMeta, OutlineSide, PdfPageSize, RenderWhitespace,
    Saved, StartupBehavior, StatusBarDateFormat, StatusBarMode, SurfaceStyle, SyncConflictPolicy,
    TabBarMode, TabStyle, TextDirection, TextWidth, ThemeChoice, TrashDestination, TreeMenuStyle,
    UiDensity, UpdateChannel, WordCountUnit, config_json_schema, config_path,
    config_schema_entries,
};
pub use export_presets::{ExportPreset, ExportPresets, export_presets_path};
pub use font::{FontRequest, font_list, resolve_font, resolve_font_list};
pub use history::{
    HISTORY_SPEC_VERSION, HistoryAuthorKind, HistoryEvent, HistoryMeta, HistoryOp, LineBlame,
    MAX_HISTORY_BLOB_BYTES, RevertFileAction, RevertPlan, RevertTarget, WorkspaceHistory,
    sha256_hex,
};
pub use json::Json;
pub use state::{
    BADGE_COLORS, MAX_COMMIT_MESSAGES, MAX_RECENT, MAX_RECENT_FILES, MAX_SESSIONS, PaneNode,
    RECENT_IN_MENU, Session, SessionPane, SessionPanes, State, Tab, TerminalSession, WindowFrame,
    state_path,
};
pub use version::{compare_versions, compare_versions_for_channel};
pub use workspace::{
    DEFAULT_GITIGNORE, MAX_SIDECAR_BYTES, WORKSPACE_DIR, WORKSPACE_SPEC_VERSION, WorkspaceLayout,
    WorkspaceLock,
};
pub use workspaces::{
    WORKSPACES_SCHEMA_VERSION, WorkspaceEntry, WorkspaceKind, WorkspaceRegistry,
    bootstrap_managed_workspace, bootstrap_named_workspace, locale_is_chinese,
    managed_workspaces_root, sanitize_workspace_dir_name, starter_markdown, welcome_markdown,
    workspaces_path,
};
