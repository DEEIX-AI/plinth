//! 提示条：编辑区右上角的提示、状态栏的临时消息，以及提示条上的按钮。

use plinth_i18n::t;

use super::*;
use crate::app::animation::NOTICE_REENTER;

/// 点击提示条按钮后执行的操作。
#[derive(Debug, Clone, PartialEq)]
pub enum NoticeAction {
    #[cfg(not(target_arch = "wasm32"))]
    DisableTelemetry,
    /// 「取消」：取消文件树里正在进行的复制。
    CancelCopy,
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "only the desktop uploader posts this notice")
    )]
    CancelImageUpload,
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "only the desktop uploader posts this notice")
    )]
    ImageUploadDetails,
    /// 「查看更新日志」：在阅读标签中打开上次运行的版本（没有记录时为 `None`）之后的各版。
    ReleaseNotes(Option<String>),
    /// 「另存为…」：只读或无写入权限导致保存失败时引导另存到新位置。
    SaveAs(DocumentId),
    /// 重新检查刚才读不到的文件，不放弃本地编辑。
    RetryDisk(Vec<DocumentId>),
    /// 打开刚才写成的冲突副本，打开前再次核对。
    OpenCopy(plinth_editor::SavedCopy),
    /// 在只读比较页中查看刚合入的外部修改。
    ReviewMerge(Box<crate::app::workspace::compare::MergeReview>),
    /// 仅限本次比较页和与之对应的原稿。
    UndoMerge(
        crate::app::diff::ReviewTab,
        Box<plinth_editor::SaveConfirmation>,
    ),
}

/// 提示的种类，决定提示条左侧的图标和颜色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NoticeKind {
    /// 说明情况，不需要处理。
    Info,
    /// 操作完成。
    Done,
    /// 需要用户注意或处理，但操作没有失败。
    #[default]
    Warning,
    /// 操作失败。
    Error,
}

/// 到期后正在淡出的提示条。
pub struct NoticeGhost {
    /// 提示的种类。
    pub kind: NoticeKind,
    /// 提示的消息。
    pub message: String,
    /// 按钮上的文字；没有按钮时为 `None`。
    pub label: Option<&'static str>,
    /// 淡出的动画时钟。
    pub clock: Clock,
}

impl NoticeAction {
    /// 是否这条提示说明的事情正在进行：提示条上显示转动的图标，而不是提醒图标。
    pub fn in_progress(&self) -> bool {
        matches!(self, Self::CancelCopy | Self::CancelImageUpload)
    }

    /// 按钮上显示的文字。
    pub fn label(&self) -> &'static str {
        match self {
            Self::CancelCopy | Self::CancelImageUpload => t!("workspace-notice-cancel"),
            Self::ImageUploadDetails => t!("upload-image-details"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::DisableTelemetry => t!("settings-telemetry-disable"),
            NoticeAction::ReleaseNotes(_) => t!("workspace-notice-release-notes"),
            NoticeAction::SaveAs(_) => t!("workspace-notice-save-as"),
            NoticeAction::RetryDisk(_) => t!("editor-retry"),
            NoticeAction::OpenCopy(_) => t!("editor-disk-open-copy"),
            NoticeAction::ReviewMerge(_) => t!("editor-merge-review"),
            NoticeAction::UndoMerge(..) => t!("editor-merge-undo"),
        }
    }
}

/// 状态栏消息（由 [`App::flash`] 设置）显示的时间（4 秒）。
pub(in crate::app) const FLASH_DURATION: Duration = Duration::from_secs(4);

/// 编辑区右上角提示条显示的时间（5 秒）。
const NOTICE_DURATION: Duration = Duration::from_secs(5);

/// 操作完成提示条显示的时间（2.2 秒）：简短明确，不长期遮挡右上角。
const NOTICE_DONE_DURATION: Duration = Duration::from_millis(2200);

/// 带按钮的提示条显示的时间（10 秒）；比普通提示更长，便于用户来得及点击。
const NOTICE_ACTION_DURATION: Duration = Duration::from_secs(10);

impl App {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn usage_notice(&mut self) {
        self.notify_with(
            NoticeKind::Info,
            t!("settings-telemetry-notice"),
            NoticeAction::DisableTelemetry,
        );
    }

    /// 在状态栏显示一条临时消息，显示时间为 [`FLASH_DURATION`]，用于操作结果和一般提示。
    ///
    /// 隐藏状态栏或正在设置界面中时改用右上角的提示（[`App::notify`]），否则这条消息看不到。
    pub(crate) fn flash(&mut self, message: impl Into<String>) {
        if !self.status_bar_shown() || self.settings.standalone || self.settings.open {
            self.notify(NoticeKind::Info, message);
            return;
        }
        self.status.message = Some(message.into());
        self.status.until = Some(Instant::now() + FLASH_DURATION);
        self.request_redraw();
    }

    /// 显示一条「操作完成」反馈：在状态栏或设置浮层右上角以完成图标短暂提示。
    pub(crate) fn flash_done(&mut self, message: impl Into<String>) {
        if !self.status_bar_shown() || self.settings.standalone || self.settings.open {
            self.notify(NoticeKind::Done, message);
            return;
        }
        self.status.message = Some(message.into());
        self.status.until = Some(Instant::now() + NOTICE_DONE_DURATION);
        self.request_redraw();
    }

    /// 清除 [`App::flash`] 显示的消息：状态已经变化，消息不再成立时调用。
    ///
    /// 隐藏状态栏时消息显示在提示条上，清除提示条。
    pub(crate) fn clear_flash(&mut self) {
        self.status.message = None;
        self.status.until = None;
        if !self.status_bar_shown() || self.settings.standalone || self.settings.open {
            self.clear_notice();
        }
        self.request_redraw();
    }

    /// 在编辑区右上角显示一条 `kind` 种类的提示，显示时间为 [`NOTICE_DURATION`]（完成类提示为
    /// [`NOTICE_DONE_DURATION`]），用于出错、冲突、未保存等需要用户注意的情况。
    ///
    /// 已有提示正在显示时（哪怕文案相同），先快速收起再重新滑出入场，让连续操作（如连按两次复制）
    /// 有清晰的重新触发反馈。
    pub(in crate::app) fn notify(&mut self, kind: NoticeKind, message: impl Into<String>) {
        let message = message.into();
        let replacing = self.notice.text.is_some() || self.notice.leaving.is_some();
        self.notice.entering = self.clock(if replacing { NOTICE_REENTER } else { POPUP_IN });
        self.notice.reentering = replacing;
        self.notice.kind = kind;
        self.notice.text = Some(message);
        let duration = if kind == NoticeKind::Done {
            NOTICE_DONE_DURATION
        } else {
            NOTICE_DURATION
        };
        self.notice.until = Some(Instant::now() + duration);
        self.notice.action = None;
        self.notice.leaving = None;
        self.request_redraw();
    }

    /// 返回 `shown`，即系统的提示框或面板是否弹出了。
    ///
    /// 没有弹出（窗口上已挂着别的提示框或面板）时提示用户先关闭它，
    /// 否则这次操作既不执行也不说明原因。
    pub(in crate::app) fn dialog_shown(&mut self, shown: bool) -> bool {
        if !shown {
            self.flash(t!("common-close-dialog-first"));
        }
        shown
    }

    /// 显示带一个按钮的提示（例如「查看输出」），显示时间为 [`NOTICE_ACTION_DURATION`]。
    pub(in crate::app) fn notify_with(
        &mut self,
        kind: NoticeKind,
        message: impl Into<String>,
        action: NoticeAction,
    ) {
        self.notify(kind, message);
        self.notice.until = Some(Instant::now() + NOTICE_ACTION_DURATION);
        self.notice.action = Some(action);
    }

    /// 显示带一个按钮的提示并一直保留：用于正在进行、不知道何时结束的事情，结束时由调用方
    /// 用 [`App::dismiss_notice`] 收起。被别的提示替换后不再恢复。
    pub(in crate::app) fn notify_pinned(
        &mut self,
        message: impl Into<String>,
        action: NoticeAction,
    ) {
        self.notify_with(NoticeKind::Info, message, action);
        self.notice.until = None;
    }

    /// 收起当前的提示。
    pub(in crate::app) fn dismiss_notice(&mut self) {
        self.clear_notice();
        self.request_redraw();
    }

    /// 收起提示条，返回它的文字和按钮操作；清除提示的各处都经过这里，避免漏掉某个字段。
    pub(super) fn clear_notice(&mut self) -> (Option<String>, Option<NoticeAction>) {
        self.notice.until = None;
        self.hits.notice.clear();
        self.notice.entering = None;
        self.notice.reentering = false;
        (self.notice.text.take(), self.notice.action.take())
    }

    /// 执行提示条上按钮对应的操作，并收起提示。
    pub(in crate::app) fn run_notice_action(&mut self) {
        let Some(action) = self.notice.action.take() else {
            return;
        };
        self.clear_notice();
        match action {
            #[cfg(not(target_arch = "wasm32"))]
            NoticeAction::DisableTelemetry => {
                let setting = crate::layout::Setting::Telemetry;
                if self.switch_on(setting) {
                    self.settings_toggle(setting);
                }
            }
            NoticeAction::CancelImageUpload => self.cancel_image_upload(),
            NoticeAction::ImageUploadDetails => self.show_last_image_upload(),
            NoticeAction::CancelCopy => self.cancel_copies(),
            NoticeAction::ReleaseNotes(previous) => {
                self.open_release_notes(crate::release_notes::Scope::Since(previous));
            }
            NoticeAction::SaveAs(id) => self.pick(crate::app::Pick::SaveAs(id)),
            NoticeAction::OpenCopy(copy) => {
                if self.verify_conflict_copy(&copy) {
                    self.open_path(copy.path());
                }
            }
            NoticeAction::ReviewMerge(review) => self.review_merge(*review),
            NoticeAction::UndoMerge(tab, source) => self.undo_merge(tab, &source),
            NoticeAction::RetryDisk(ids) => {
                let paths: Vec<_> = ids
                    .into_iter()
                    .filter_map(|id| self.editor.document(id)?.path.clone())
                    .collect();
                self.sync_documents(Some(&paths));
            }
        }
        self.request_redraw();
    }
}

/// 右上角提示条的状态：文字、按钮、显示期限以及出现和消失的过渡。
#[derive(Default)]
pub struct Notice {
    /// 编辑区右上角需要用户注意的提示。
    pub(crate) text: Option<String>,
    /// 提示的种类。
    pub(crate) kind: NoticeKind,
    pub(in crate::app) until: Option<Instant>,
    /// 提示条上的按钮。
    pub(crate) action: Option<NoticeAction>,
    /// 提示条出现的动画；结束后为 `None`。
    pub(crate) entering: Option<crate::app::animation::Clock>,
    /// 本次出现是否正在替换上一条提示：先快速淡出、短暂停顿后再重新滑入。
    pub(crate) reentering: bool,
    /// 到期后正在淡出的提示条：消息、按钮文字和消失的动画。
    pub(crate) leaving: Option<NoticeGhost>,
}
