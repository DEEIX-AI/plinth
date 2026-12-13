//! 状态栏：右侧可点击的项（缩进、行尾、编码、分支、终端开关）和左侧的路径。

use std::path::{Path, PathBuf};

use plinth_config::{StatusBarDateFormat, StatusBarMode};
use plinth_i18n::t;

use crate::layout::StatusBarChip;

use super::*;

pub(super) mod breadcrumb;
pub(crate) mod language_picker;
pub(super) mod menus;
pub(super) mod motion;
pub(super) mod status_bar;
pub(crate) mod words;

const SAVED_NOTICE_DURATION: web_time::Duration = web_time::Duration::from_secs(2);

/// 活动文档创建时间 / 编辑时间的按路径缓存（保存原时间戳，支持切换格式即时生效）。
#[derive(Default)]
pub(crate) struct FileDateCache {
    path: Option<PathBuf>,
    generation: u64,
    created_secs: Option<i64>,
    modified_secs: Option<i64>,
}

/// 活动 Markdown 文档标题列表的按 `(DocumentId, revision)` 缓存，避免状态栏每帧重扫整篇文档。
#[derive(Default)]
pub(crate) struct HeadingCache {
    pub(super) key: Option<(DocumentId, u64)>,
    pub(super) headings: Vec<plinth_editor::symbols::Symbol>,
}

/// 根据已知本地日期部件与时间差按指定 [`StatusBarDateFormat`] 格式化状态栏日期文本。
pub(crate) fn format_status_date_parts(
    (year, month, day, hour, minute): (i32, i32, i32, i32, i32),
    now_date: (i32, i32, i32),
    yesterday_date: (i32, i32, i32),
    diff_secs: i64,
    format: StatusBarDateFormat,
) -> String {
    match format {
        StatusBarDateFormat::Relative => {
            if (0..60).contains(&diff_secs) {
                t!("workspace-status-date-just-now").to_owned()
            } else if (60..3600).contains(&diff_secs) {
                t!(
                    "workspace-status-date-minutes-ago",
                    minutes = diff_secs / 60
                )
            } else if (year, month, day) == now_date {
                t!(
                    "workspace-status-date-today",
                    time = format!("{hour:02}:{minute:02}")
                )
            } else if (year, month, day) == yesterday_date {
                t!(
                    "workspace-status-date-yesterday",
                    time = format!("{hour:02}:{minute:02}")
                )
            } else if year == now_date.0 {
                format!("{month:02}-{day:02}")
            } else {
                format!("{year:04}-{month:02}-{day:02}")
            }
        }
        StatusBarDateFormat::ShortDateTime => format!("{month:02}-{day:02} {hour:02}:{minute:02}"),
        StatusBarDateFormat::FullDateTime => {
            format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
        }
        StatusBarDateFormat::DateOnly => format!("{year:04}-{month:02}-{day:02}"),
    }
}

/// 将 Unix 时间戳按指定格式转换为本地时间可读文案。
pub(crate) fn format_status_timestamp(
    secs: i64,
    now_secs: i64,
    format: StatusBarDateFormat,
) -> String {
    let (year, month, day, hour, minute, _) = crate::system::local_time_from_secs(secs);
    let (ny, nm, nd, _, _, _) = crate::system::local_time_from_secs(now_secs);
    let (yy, ym, yd, _, _, _) = crate::system::local_time_from_secs(now_secs - 86_400);
    format_status_date_parts(
        (year, month, day, hour, minute),
        (ny, nm, nd),
        (yy, ym, yd),
        now_secs.saturating_sub(secs),
        format,
    )
}

fn now_unix_secs() -> i64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// 状态栏的界面状态：临时消息及其期限、可点击的区域、内容切换的过渡。
pub struct StatusState {
    /// 状态栏上的临时消息。
    pub(crate) message: Option<String>,
    pub(in crate::app) until: Option<Instant>,
    /// 最近一次完成保存的文档与时间，用于在状态栏温和显示短暂的「已保存」。
    pub(crate) saved_notice: Option<(DocumentId, Instant)>,
    /// 状态栏右侧各项的过渡状态。
    pub(crate) motion: StatusMotion,
    /// Markdown 文档的字数。
    pub(crate) words: words::Words,
    /// 当前文档创建/编辑时间缓存的版本号，保存或重载时递增。
    pub(crate) file_date_gen: u64,
    /// 状态栏显示用的创建/编辑时间戳缓存。
    pub(crate) file_dates: FileDateCache,
    /// 当前 Markdown 文档的标题缓存，按 `(DocumentId, revision)` 失效。
    pub(crate) headings: std::cell::RefCell<HeadingCache>,
    /// 最近一次可见的状态栏模式，供命令/快捷键重新打开时恢复。
    pub(crate) last_visible_mode: Option<StatusBarMode>,
    /// 指针是否悬停在任一悬浮状态栏胶囊内。
    pub(crate) floating_hover: bool,
    /// 悬浮状态栏自动淡出当前动画透明系数（0.0 = 闲置淡出，1.0 = 完全清晰）。
    pub(crate) floating_clarity: f32,
    /// 悬浮状态栏自动淡出上一次动画采样时刻。
    pub(crate) floating_fade_at: Option<Instant>,
}

impl Default for StatusState {
    fn default() -> Self {
        Self {
            message: None,
            until: None,
            saved_notice: None,
            motion: StatusMotion::default(),
            words: words::Words::default(),
            file_date_gen: 0,
            file_dates: FileDateCache::default(),
            headings: std::cell::RefCell::default(),
            last_visible_mode: None,
            floating_hover: false,
            floating_clarity: 1.0,
            floating_fade_at: None,
        }
    }
}

impl App {
    pub(crate) fn status_bar_show_position(&self) -> bool {
        self.config.status_bar_show_position.unwrap_or(false)
    }

    pub(crate) fn status_bar_show_save_state(&self) -> bool {
        self.config.status_bar_show_save_state.unwrap_or(true)
    }

    pub(crate) fn status_bar_show_spell_check(&self) -> bool {
        self.config.status_bar_show_spell_check.unwrap_or(false)
    }

    pub(crate) fn status_bar_show_encoding(&self) -> bool {
        self.config.status_bar_show_encoding.unwrap_or(false)
    }

    pub(crate) fn status_bar_show_words(&self) -> bool {
        self.config.status_bar_show_words.unwrap_or(true)
    }

    pub(crate) fn status_bar_show_lines(&self) -> bool {
        self.config.status_bar_show_lines.unwrap_or(false)
    }

    pub(crate) fn status_bar_show_read_time(&self) -> bool {
        self.config.status_bar_show_read_time.unwrap_or(true)
    }

    pub(crate) fn status_bar_show_backlinks(&self) -> bool {
        self.config.status_bar_show_backlinks.unwrap_or(false)
    }

    pub(crate) fn status_bar_show_modified(&self) -> bool {
        self.config.status_bar_show_modified.unwrap_or(true)
    }

    pub(crate) fn status_bar_show_created(&self) -> bool {
        self.config.status_bar_show_created.unwrap_or(false)
    }

    pub(crate) fn status_bar_show_focus(&self) -> bool {
        self.config.status_bar_show_focus.unwrap_or(false)
    }

    pub(crate) fn status_bar_show_typewriter(&self) -> bool {
        self.config.status_bar_show_typewriter.unwrap_or(false)
    }

    pub(crate) fn status_bar_show_text_direction(&self) -> bool {
        self.config.status_bar_show_text_direction.unwrap_or(false)
    }

    pub(crate) fn status_bar_show_selection(&self) -> bool {
        self.config.status_bar_show_selection.unwrap_or(true)
    }

    pub(crate) fn status_bar_auto_fade(&self) -> bool {
        self.config.status_bar_auto_fade.unwrap_or(false)
    }

    pub(crate) fn status_bar_date_format(&self) -> StatusBarDateFormat {
        self.config.status_bar_date_format.unwrap_or_default()
    }

    pub(crate) fn status_bar_chip_on(&self, chip: StatusBarChip) -> bool {
        match chip {
            StatusBarChip::Position => self.status_bar_show_position(),
            StatusBarChip::SaveState => self.status_bar_show_save_state(),
            StatusBarChip::SpellCheck => self.status_bar_show_spell_check(),
            StatusBarChip::Encoding => self.status_bar_show_encoding(),
            StatusBarChip::Words => self.status_bar_show_words(),
            StatusBarChip::ReadTime => self.status_bar_show_read_time(),
            StatusBarChip::Lines => self.status_bar_show_lines(),
            StatusBarChip::Backlinks => self.status_bar_show_backlinks(),
            StatusBarChip::ModifiedDate => self.status_bar_show_modified(),
            StatusBarChip::CreatedDate => self.status_bar_show_created(),
            StatusBarChip::Focus => self.status_bar_show_focus(),
            StatusBarChip::Typewriter => self.status_bar_show_typewriter(),
            StatusBarChip::TextDirection => self.status_bar_show_text_direction(),
        }
    }

    pub(in crate::app) fn toggle_status_bar_chip(&mut self, chip: StatusBarChip) {
        let next = !self.status_bar_chip_on(chip);
        match chip {
            StatusBarChip::Position => self.config.status_bar_show_position = Some(next),
            StatusBarChip::SaveState => self.config.status_bar_show_save_state = Some(next),
            StatusBarChip::SpellCheck => self.config.status_bar_show_spell_check = Some(next),
            StatusBarChip::Encoding => self.config.status_bar_show_encoding = Some(next),
            StatusBarChip::Words => self.config.status_bar_show_words = Some(next),
            StatusBarChip::ReadTime => self.config.status_bar_show_read_time = Some(next),
            StatusBarChip::Lines => self.config.status_bar_show_lines = Some(next),
            StatusBarChip::Backlinks => self.config.status_bar_show_backlinks = Some(next),
            StatusBarChip::ModifiedDate => self.config.status_bar_show_modified = Some(next),
            StatusBarChip::CreatedDate => self.config.status_bar_show_created = Some(next),
            StatusBarChip::Focus => self.config.status_bar_show_focus = Some(next),
            StatusBarChip::Typewriter => self.config.status_bar_show_typewriter = Some(next),
            StatusBarChip::TextDirection => self.config.status_bar_show_text_direction = Some(next),
        }
        self.save_config();
        self.request_redraw();
    }

    pub(in crate::app) fn mark_document_saved(&mut self, id: DocumentId) {
        self.status.saved_notice = Some((id, Instant::now()));
        self.invalidate_file_dates();
        self.record_local_history(id);
    }

    pub(in crate::app) fn invalidate_file_dates(&mut self) {
        self.status.file_date_gen = self.status.file_date_gen.wrapping_add(1);
    }

    /// 读取并缓存活动文档的创建时间戳与编辑时间戳（Unix 秒），避免绘制期间每帧查询磁盘元数据。
    pub(crate) fn active_file_date_secs(
        &mut self,
        path: Option<&Path>,
    ) -> (Option<i64>, Option<i64>) {
        let Some(path) = path else {
            return (None, None);
        };
        if self.status.file_dates.path.as_deref() == Some(path)
            && self.status.file_dates.generation == self.status.file_date_gen
        {
            return (
                self.status.file_dates.created_secs,
                self.status.file_dates.modified_secs,
            );
        }
        let (created_secs, modified_secs) = match plinth_backend::fs::metadata(path) {
            Ok(meta) => (meta.created.map(|s| s.secs), meta.modified.map(|s| s.secs)),
            Err(_) => (None, None),
        };
        self.status.file_dates = FileDateCache {
            path: Some(path.to_path_buf()),
            generation: self.status.file_date_gen,
            created_secs,
            modified_secs,
        };
        (created_secs, modified_secs)
    }

    /// 读取并按当前 [`StatusBarDateFormat`] 格式化活动文档的创建时间与编辑时间。
    pub(crate) fn active_file_dates(
        &mut self,
        path: Option<&Path>,
    ) -> (Option<String>, Option<String>) {
        let (created_secs, modified_secs) = self.active_file_date_secs(path);
        let fmt = self.status_bar_date_format();
        let now = now_unix_secs();
        (
            created_secs.map(|s| format_status_timestamp(s, now, fmt)),
            modified_secs.map(|s| format_status_timestamp(s, now, fmt)),
        )
    }

    pub(crate) fn saved_notice_visible(&self, id: DocumentId) -> bool {
        self.status
            .saved_notice
            .is_some_and(|(saved_id, at)| saved_id == id && at.elapsed() < SAVED_NOTICE_DURATION)
    }

    pub(in crate::app) fn saved_notice_tick(&mut self, now: Instant) -> Option<Instant> {
        let (_, at) = self.status.saved_notice?;
        let due = at + SAVED_NOTICE_DURATION;
        if now >= due {
            self.status.saved_notice = None;
            self.request_redraw();
            None
        } else {
            Some(due)
        }
    }

    fn status_floating_target_clarity(&self) -> f32 {
        let menu_open = matches!(self.overlays.menu_button, Some(MenuButton::Status(_)));
        if !self.status_bar_auto_fade() || self.status.floating_hover || menu_open {
            1.0
        } else {
            0.0
        }
    }

    /// 悬浮状态栏胶囊当前应采用的总体不透明度（关闭自动淡出时恒为 `1.0`）。
    pub(crate) fn status_floating_alpha(&self) -> f32 {
        if self.status_bar_mode() != StatusBarMode::Floating || !self.status_bar_auto_fade() {
            return 1.0;
        }
        let target = self.status_floating_target_clarity();
        let clarity = if self.animations_on() {
            self.status.floating_clarity
        } else {
            target
        };
        0.38 + 0.62 * clarity.clamp(0.0, 1.0)
    }

    /// 更新鼠标是否位于悬浮状态栏胶囊内；配合自动淡出在悬停时清晰显示。
    pub(in crate::app) fn update_status_floating_hover(&mut self, x: f32, y: f32) {
        let hovered = self.status_bar_mode() == StatusBarMode::Floating
            && self
                .hits
                .status_capsules
                .iter()
                .any(|capsule| capsule.contains(x, y));
        if hovered == self.status.floating_hover {
            return;
        }
        self.status.floating_hover = hovered;
        if self.status_bar_auto_fade() {
            if self.animations_on() {
                self.status.floating_fade_at = Some(Instant::now());
            } else {
                self.status.floating_clarity = if hovered { 1.0 } else { 0.0 };
                self.status.floating_fade_at = None;
            }
            self.request_redraw();
        }
    }

    /// 推进悬浮状态栏自动淡出动画；尚未到达目标时返回下一帧预期时刻。
    pub(in crate::app) fn status_fade_tick(&mut self, now: Instant) -> Option<Instant> {
        if self.status_bar_mode() != StatusBarMode::Floating || !self.status_bar_auto_fade() {
            self.status.floating_fade_at = None;
            return None;
        }
        let target = self.status_floating_target_clarity();
        if !self.animations_on() {
            if (self.status.floating_clarity - target).abs() > 0.001 {
                self.status.floating_clarity = target;
                self.request_redraw();
            }
            self.status.floating_fade_at = None;
            return None;
        }
        let Some(prev) = self.status.floating_fade_at else {
            if (self.status.floating_clarity - target).abs() > 0.005 {
                self.status.floating_fade_at = Some(now);
                return Some(now + web_time::Duration::from_millis(16));
            }
            return None;
        };
        let dt = now.saturating_duration_since(prev).as_secs_f32().min(0.05);
        self.status.floating_fade_at = Some(now);
        let speed = if target > self.status.floating_clarity {
            8.0
        } else {
            4.5
        };
        let delta = target - self.status.floating_clarity;
        if delta.abs() <= speed * dt + 0.005 {
            self.status.floating_clarity = target;
            self.status.floating_fade_at = None;
            self.request_redraw();
            None
        } else {
            self.status.floating_clarity += delta.signum() * speed * dt;
            self.request_redraw();
            Some(now + web_time::Duration::from_millis(16))
        }
    }
}
