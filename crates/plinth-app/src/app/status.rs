//! 状态栏：右侧可点击的项（缩进、行尾、编码、分支、终端开关）和左侧的路径。

use std::path::{Path, PathBuf};

use plinth_config::StatusBarDateFormat;
use plinth_i18n::t;

use super::*;

pub(super) mod breadcrumb;
pub(crate) mod language_picker;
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
#[derive(Default)]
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
}

impl App {
    pub(crate) fn status_bar_show_words(&self) -> bool {
        self.config.status_bar_show_words.unwrap_or(true)
    }

    pub(crate) fn status_bar_show_lines(&self) -> bool {
        self.config.status_bar_show_lines.unwrap_or(true)
    }

    pub(crate) fn status_bar_show_read_time(&self) -> bool {
        self.config.status_bar_show_read_time.unwrap_or(true)
    }

    pub(crate) fn status_bar_show_modified(&self) -> bool {
        self.config.status_bar_show_modified.unwrap_or(true)
    }

    pub(crate) fn status_bar_show_created(&self) -> bool {
        self.config.status_bar_show_created.unwrap_or(false)
    }

    pub(crate) fn status_bar_date_format(&self) -> StatusBarDateFormat {
        self.config.status_bar_date_format.unwrap_or_default()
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_status_dates_across_all_modes() {
        let now_date = (2026, 12, 12);
        let yesterday_date = (2026, 12, 11);

        assert_eq!(
            format_status_date_parts(
                (2026, 12, 12, 14, 18),
                now_date,
                yesterday_date,
                25,
                StatusBarDateFormat::Relative,
            ),
            t!("workspace-status-date-just-now")
        );
        assert_eq!(
            format_status_date_parts(
                (2026, 12, 12, 14, 12),
                now_date,
                yesterday_date,
                6 * 60 + 10,
                StatusBarDateFormat::Relative,
            ),
            t!("workspace-status-date-minutes-ago", minutes = 6)
        );
        assert_eq!(
            format_status_date_parts(
                (2026, 12, 12, 9, 5),
                now_date,
                yesterday_date,
                5 * 3600,
                StatusBarDateFormat::Relative,
            ),
            t!("workspace-status-date-today", time = "09:05")
        );
        assert_eq!(
            format_status_date_parts(
                (2026, 12, 11, 21, 30),
                now_date,
                yesterday_date,
                20 * 3600,
                StatusBarDateFormat::Relative,
            ),
            t!("workspace-status-date-yesterday", time = "21:30")
        );
        assert_eq!(
            format_status_date_parts(
                (2026, 10, 3, 18, 0),
                now_date,
                yesterday_date,
                70 * 86_400,
                StatusBarDateFormat::Relative,
            ),
            "10-03"
        );
        assert_eq!(
            format_status_date_parts(
                (2025, 8, 9, 12, 0),
                now_date,
                yesterday_date,
                400 * 86_400,
                StatusBarDateFormat::Relative,
            ),
            "2025-08-09"
        );
        assert_eq!(
            format_status_date_parts(
                (2026, 12, 12, 14, 18),
                now_date,
                yesterday_date,
                120,
                StatusBarDateFormat::ShortDateTime,
            ),
            "12-12 14:18"
        );
        assert_eq!(
            format_status_date_parts(
                (2026, 12, 12, 14, 18),
                now_date,
                yesterday_date,
                120,
                StatusBarDateFormat::FullDateTime,
            ),
            "2026-12-12 14:18"
        );
        assert_eq!(
            format_status_date_parts(
                (2026, 12, 12, 14, 18),
                now_date,
                yesterday_date,
                120,
                StatusBarDateFormat::DateOnly,
            ),
            "2026-12-12"
        );
    }
}
