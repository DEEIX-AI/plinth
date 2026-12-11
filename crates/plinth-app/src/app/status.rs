//! 状态栏：右侧可点击的项（缩进、行尾、编码、分支、终端开关）和左侧的路径。

use super::*;

pub(super) mod breadcrumb;
pub(crate) mod language_picker;
pub(super) mod motion;
pub(super) mod status_bar;
pub(super) mod words;

const SAVED_NOTICE_DURATION: web_time::Duration = web_time::Duration::from_secs(2);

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
}

impl App {
    pub(in crate::app) fn mark_document_saved(&mut self, id: DocumentId) {
        self.status.saved_notice = Some((id, Instant::now()));
        self.record_local_history(id);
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
