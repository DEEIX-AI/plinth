//! 文件树里在后台进行的复制（拖入、粘贴）：超过一定时间还没有结束时在右上角显示进度，可以取消。

use std::collections::{HashMap, HashSet, VecDeque};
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

struct RunningCopy {
    copying: Arc<Copying>,
    root: PathBuf,
}

struct QueuedCopy {
    copying: Arc<Copying>,
    launch: Box<dyn FnOnce() + Send>,
}

/// 按工作区串行调度的文件复制队列。
#[derive(Default)]
pub struct Copies {
    /// 尚未结束的各次复制（含队列中等待执行的），按开始的先后。
    running: Vec<RunningCopy>,
    /// 当前已有后台任务在运行的工作区根目录。
    active_roots: HashSet<PathBuf>,
    /// 各工作区等待串行执行的复制任务。
    queued: HashMap<PathBuf, VecDeque<QueuedCopy>>,
    /// 下一次显示或更新进度的时刻；没有复制在进行时为 `None`。
    due: Option<Instant>,
}

impl Copies {
    fn enqueue(
        &mut self,
        root: PathBuf,
        copying: Arc<Copying>,
        launch: Box<dyn FnOnce() + Send>,
        spawn: impl FnOnce(Box<dyn FnOnce() + Send>),
    ) {
        self.running.push(RunningCopy {
            copying: Arc::clone(&copying),
            root: root.clone(),
        });
        if self.due.is_none() {
            self.due = Some(Instant::now() + PROGRESS_DELAY);
        }
        if self.active_roots.insert(root.clone()) {
            spawn(launch);
        } else {
            self.queued
                .entry(root)
                .or_default()
                .push_back(QueuedCopy { copying, launch });
        }
    }

    fn finish(
        &mut self,
        copying: &Arc<Copying>,
        spawn: impl FnOnce(Box<dyn FnOnce() + Send>),
    ) -> bool {
        let root = self
            .running
            .iter()
            .position(|entry| Arc::ptr_eq(&entry.copying, copying))
            .map(|idx| self.running.remove(idx).root);
        if let Some(root) = root {
            let mut next_launch = None;
            if let Some(queue) = self.queued.get_mut(&root) {
                while let Some(queued) = queue.pop_front() {
                    if queued.copying.is_cancelled() {
                        self.running
                            .retain(|entry| !Arc::ptr_eq(&entry.copying, &queued.copying));
                        continue;
                    }
                    next_launch = Some(queued.launch);
                    break;
                }
                if queue.is_empty() {
                    self.queued.remove(&root);
                }
            }
            if let Some(launch) = next_launch {
                spawn(launch);
            } else {
                self.active_roots.remove(&root);
            }
        }
        let all_cancelled = self
            .running
            .iter()
            .all(|entry| entry.copying.is_cancelled());
        if all_cancelled {
            self.due = None;
        }
        all_cancelled
    }

    fn cancel_all(&mut self) {
        for entry in &self.running {
            entry.copying.cancel();
        }
        for (_, mut queue) in self.queued.drain() {
            while let Some(queued) = queue.pop_front() {
                queued.copying.cancel();
                self.running
                    .retain(|entry| !Arc::ptr_eq(&entry.copying, &queued.copying));
            }
        }
        self.due = None;
    }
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
    /// 按工作区 `root` 串行在后台执行复制 `work`，完成后把它的结果经 `done` 包成事件送回界面线程。
    /// 没有事件循环（测试中）时就地执行，返回结果。
    pub(in crate::app) fn spawn_copy_for<R: Send + 'static>(
        &mut self,
        root: PathBuf,
        work: impl FnOnce(&Copying) -> R + Send + 'static,
        done: impl FnOnce(R, Arc<Copying>) -> UserEvent + Send + 'static,
    ) -> Option<R> {
        let copying = Arc::new(Copying::default());
        let Some(proxy) = self.link.proxy.clone() else {
            return Some(work(&copying));
        };
        let copying_for_thread = Arc::clone(&copying);
        let launch: Box<dyn FnOnce() + Send> = Box::new(move || {
            let result = work(&copying_for_thread);
            let _ = proxy.send_event(done(result, copying_for_thread));
        });
        self.panels
            .tree
            .copies
            .enqueue(root, copying, launch, plinth_editor::background::spawn);
        None
    }

    /// 复制 `copying` 结束：不再显示它的进度，并唤醒同一工作区的下一项等待任务；返回它是否是被取消的。
    pub(in crate::app) fn copy_finished(&mut self, copying: &Arc<Copying>) -> bool {
        let all_cancelled = self
            .panels
            .tree
            .copies
            .finish(copying, plinth_editor::background::spawn);
        if all_cancelled && self.notice.action == Some(NoticeAction::CancelCopy) {
            self.dismiss_notice();
        }
        if copying.is_cancelled() {
            self.flash(t!("workspace-tree-copy-canceled"));
        }
        copying.is_cancelled()
    }

    /// 取消正在进行的各次复制：各自正在复制的一项停止，已复制完的各项保留，排队中未开始的任务直接移除。
    pub(in crate::app) fn cancel_copies(&mut self) {
        self.panels.tree.copies.cancel_all();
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
        let running = self
            .panels
            .tree
            .copies
            .running
            .iter()
            .find(|entry| !entry.copying.is_cancelled());
        if let Some(message) = running.map(|entry| progress_label(&entry.copying)) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_serializes_same_root_and_runs_distinct_roots_concurrently() {
        let mut copies = Copies::default();
        let root_a = PathBuf::from("/tmp/ws-a");
        let root_b = PathBuf::from("/tmp/ws-b");
        let mut spawned: Vec<Box<dyn FnOnce() + Send>> = Vec::new();

        let c1 = Arc::new(Copying::default());
        let c2 = Arc::new(Copying::default());
        let c3 = Arc::new(Copying::default());
        let cb = Arc::new(Copying::default());
        let log = Arc::new(std::sync::Mutex::new(Vec::<&'static str>::new()));

        let push = |label: &'static str, log: &Arc<std::sync::Mutex<Vec<&'static str>>>| {
            let log = Arc::clone(log);
            Box::new(move || log.lock().unwrap().push(label)) as Box<dyn FnOnce() + Send>
        };

        copies.enqueue(root_a.clone(), Arc::clone(&c1), push("a1", &log), |j| {
            spawned.push(j)
        });
        copies.enqueue(root_a.clone(), Arc::clone(&c2), push("a2", &log), |j| {
            spawned.push(j)
        });
        copies.enqueue(root_a.clone(), Arc::clone(&c3), push("a3", &log), |j| {
            spawned.push(j)
        });
        copies.enqueue(root_b.clone(), Arc::clone(&cb), push("b1", &log), |j| {
            spawned.push(j)
        });

        assert_eq!(spawned.len(), 2);
        spawned.remove(0)();
        spawned.remove(0)();
        assert_eq!(*log.lock().unwrap(), vec!["a1", "b1"]);
        assert!(copies.active_roots.contains(&root_a));
        assert!(copies.active_roots.contains(&root_b));

        assert!(!copies.finish(&c1, |j| spawned.push(j)));
        assert_eq!(spawned.len(), 1);
        spawned.remove(0)();
        assert_eq!(*log.lock().unwrap(), vec!["a1", "b1", "a2"]);

        assert!(!copies.finish(&c2, |j| spawned.push(j)));
        assert_eq!(spawned.len(), 1);
        spawned.remove(0)();
        assert_eq!(*log.lock().unwrap(), vec!["a1", "b1", "a2", "a3"]);

        assert!(!copies.finish(&cb, |j| spawned.push(j)));
        assert!(!copies.active_roots.contains(&root_b));
        assert!(copies.finish(&c3, |j| spawned.push(j)));
        assert!(copies.active_roots.is_empty());
        assert!(copies.queued.is_empty());
        assert!(copies.running.is_empty());
    }

    #[test]
    fn cancel_all_drops_queued_jobs_and_leaves_no_leaks() {
        let mut copies = Copies::default();
        let root = PathBuf::from("/tmp/ws-cancel");
        let mut spawned: Vec<Box<dyn FnOnce() + Send>> = Vec::new();
        let c1 = Arc::new(Copying::default());
        let c2 = Arc::new(Copying::default());
        let c3 = Arc::new(Copying::default());

        copies.enqueue(root.clone(), Arc::clone(&c1), Box::new(|| {}), |j| {
            spawned.push(j)
        });
        copies.enqueue(root.clone(), Arc::clone(&c2), Box::new(|| {}), |j| {
            spawned.push(j)
        });
        copies.enqueue(root, Arc::clone(&c3), Box::new(|| {}), |j| spawned.push(j));

        assert_eq!(copies.running.len(), 3);
        copies.cancel_all();
        assert!(c1.is_cancelled());
        assert!(c2.is_cancelled());
        assert!(c3.is_cancelled());
        assert!(copies.queued.is_empty());
        assert_eq!(copies.running.len(), 1);
        assert!(copies.due.is_none());

        assert!(copies.finish(&c1, |j| spawned.push(j)));
        assert_eq!(spawned.len(), 1);
        assert!(copies.active_roots.is_empty());
        assert!(copies.running.is_empty());
    }
}
