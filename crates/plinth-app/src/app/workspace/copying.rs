//! 文件树里在后台进行的复制（拖入、粘贴）：超过一定时间还没有结束时在右上角显示进度，可以取消。

use std::sync::Arc;
use web_time::{Duration, Instant};

use plinth_editor::Copying;
use plinth_editor::paste::CopyError;
use plinth_i18n::t;

use super::*;

/// 复制开始后多久还没有结束才显示进度（800 ms）：很快结束的复制不显示提示。
///
/// 取值与常见编辑器在资源管理器中复制、上传文件时显示进度之前的等待一致。
const PROGRESS_DELAY: Duration = Duration::from_millis(800);

/// 进度上的数字每隔多久更新一次（1 秒）：更新更频繁时数字跳动，难以读出。
///
/// 取值与常见编辑器在操作完成前的进度更新间隔一致。
const PROGRESS_REFRESH: Duration = Duration::from_secs(1);

/// 文件树里正在后台进行的各次复制。
#[derive(Default)]
pub struct Copies {
    /// 尚未结束的各次复制，按开始的先后。
    running: Vec<Arc<Copying>>,
    /// 下一次显示或更新进度的时刻；没有复制在进行时为 `None`。
    due: Option<Instant>,
}

/// 把字节数 `bytes` 写成便于阅读的大小：不足 1 KB 时写字节数，其余取一位小数（1 KB 为 1024
/// 字节）。
fn size_label(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut size = bytes as f64 / 1024.0;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    format!("{size:.1} {}", UNITS[unit])
}

/// 复制 `copying` 的进度说明：正在复制的一项的名字和已复制的大小，单个文件时还有总大小。
fn progress_label(copying: &Copying) -> String {
    let (name, total) = copying.item();
    let done = size_label(copying.copied());
    match total {
        Some(total) => t!(
            "workspace-tree-copying-file",
            name = name,
            done = done,
            total = size_label(total)
        ),
        None => t!("workspace-tree-copying-folder", name = name, done = done),
    }
}

/// 把一次复制的结果 `result` 分成复制好的各项和失败的原因（由 `failed` 写出）；`copying` 被取消时
/// 不算失败，取消之前复制好的各项照常列出。
pub(in crate::app) fn copy_outcome(
    result: Result<Vec<PathBuf>, CopyError>,
    copying: &Copying,
    failed: impl FnOnce(&Path, &std::io::Error) -> String,
) -> (Vec<PathBuf>, Option<String>) {
    match result {
        Ok(done) => (done, None),
        Err(CopyError { done, .. }) if copying.is_cancelled() => (done, None),
        Err(CopyError { path, error, done }) => (done, Some(failed(&path, &error))),
    }
}

impl App {
    /// 在后台执行一次复制 `work`，完成后把它的结果经 `done` 包成事件送回界面线程。没有事件循环
    /// （测试中）时就地执行，返回结果。
    pub(in crate::app) fn spawn_copy<R: Send + 'static>(
        &mut self,
        work: impl FnOnce(&Copying) -> R + Send + 'static,
        done: impl FnOnce(R, Arc<Copying>) -> UserEvent + Send + 'static,
    ) -> Option<R> {
        let copying = Arc::new(Copying::default());
        let Some(proxy) = self.link.proxy.clone() else {
            return Some(work(&copying));
        };
        self.panels.tree.copies.running.push(Arc::clone(&copying));
        if self.panels.tree.copies.due.is_none() {
            self.panels.tree.copies.due = Some(Instant::now() + PROGRESS_DELAY);
        }
        plinth_editor::background::spawn(move || {
            let result = work(&copying);
            let _ = proxy.send_event(done(result, copying));
        });
        None
    }

    /// 复制 `copying` 结束：不再显示它的进度，返回它是否是被取消的。
    pub(in crate::app) fn copy_finished(&mut self, copying: &Arc<Copying>) -> bool {
        let copies = &mut self.panels.tree.copies;
        copies.running.retain(|other| !Arc::ptr_eq(other, copying));
        if copies.running.iter().all(|other| other.is_cancelled()) {
            copies.due = None;
            if self.notice.action == Some(NoticeAction::CancelCopy) {
                self.dismiss_notice();
            }
        }
        if copying.is_cancelled() {
            self.flash(t!("workspace-tree-copy-canceled"));
        }
        copying.is_cancelled()
    }

    /// 取消正在进行的各次复制：各自正在复制的一项停止，已复制完的各项保留。
    pub(in crate::app) fn cancel_copies(&mut self) {
        for copying in &self.panels.tree.copies.running {
            copying.cancel();
        }
        self.panels.tree.copies.due = None;
    }

    /// 到时刻时显示或更新复制的进度，返回下一次的时刻；没有复制在进行时返回 `None`。
    ///
    /// 显示最早开始的一次。右上角正显示着别的提示时不替换它，等它消失之后再显示。
    pub(in crate::app) fn copy_tick(&mut self, now: Instant) -> Option<Instant> {
        let due = self.panels.tree.copies.due?;
        if now < due {
            return Some(due);
        }
        let ours = self.notice.action == Some(NoticeAction::CancelCopy);
        let running =
            (self.panels.tree.copies.running.iter()).find(|copying| !copying.is_cancelled());
        if let Some(message) = running.map(|copying| progress_label(copying)) {
            if ours {
                // 只换文字：提示条留在原处，不重新播放入场动画。
                if self.notice.text.as_deref() != Some(message.as_str()) {
                    self.notice.text = Some(message);
                    self.request_redraw();
                }
            } else if self.notice.text.is_none() {
                self.notify_pinned(message, NoticeAction::CancelCopy);
            }
        }
        let next = now + PROGRESS_REFRESH;
        self.panels.tree.copies.due = Some(next);
        Some(next)
    }
}
