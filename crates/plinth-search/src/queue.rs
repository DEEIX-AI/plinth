//! 目录遍历和文件匹配之间的有界队列，桌面端和远端服务使用相同的调度。

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, PoisonError};

const QUEUE_MAX: usize = 1024;

/// 单线程遍历、多个线程读取。遇到新目录时先让其中一个文件参加匹配，
/// 避免首批结果一直被前一个大目录的积压文件挡住。
#[derive(Default)]
pub struct SearchQueue {
    state: Mutex<Pending>,
    ready: Condvar,
}

#[derive(Default)]
struct Pending {
    first: VecDeque<PathBuf>,
    rest: VecDeque<PathBuf>,
    last_dir: PathBuf,
    prefer_rest: bool,
    closed: bool,
}

impl Pending {
    fn take(&mut self) -> Option<PathBuf> {
        // 两队都有积压时交替取，连续的小目录不会饿死大目录中的其余文件。
        if (self.prefer_rest || self.first.is_empty()) && !self.rest.is_empty() {
            self.prefer_rest = false;
            self.rest.pop_front()
        } else if !self.first.is_empty() {
            self.prefer_rest = true;
            self.first.pop_front()
        } else {
            None
        }
    }
}

impl SearchQueue {
    /// 放入路径。已满时返回一个待处理文件，由遍历线程亲自搜索。
    pub fn push(&self, path: PathBuf) -> Option<PathBuf> {
        let mut pending = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let overflow = if pending.first.len() + pending.rest.len() >= QUEUE_MAX {
            pending.take()
        } else {
            None
        };
        let dir = path.parent().unwrap_or(Path::new(""));
        if dir.as_os_str() != pending.last_dir.as_os_str() {
            dir.clone_into(&mut pending.last_dir);
            pending.first.push_back(path);
        } else {
            pending.rest.push_back(path);
        }
        self.ready.notify_one();
        overflow
    }

    /// 遍历完成后唤醒所有等待的线程。
    pub fn close(&self) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closed = true;
        self.ready.notify_all();
    }

    /// 阻塞到有文件可取。关闭且取空后返回 `None`。
    pub fn pop(&self) -> Option<PathBuf> {
        let mut pending = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(path) = pending.take() {
                return Some(path);
            }
            if pending.closed {
                return None;
            }
            pending = self
                .ready
                .wait(pending)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    #[test]
    fn a_new_directory_gets_a_turn_before_the_backlog_drains() {
        let q = SearchQueue::default();
        for i in 0..128 {
            assert!(q.push(format!("large/{i}.md").into()).is_none());
        }
        q.push("small/first.md".into());
        q.push("small/next.md".into());
        q.close();
        let paths: Vec<_> = std::iter::from_fn(|| q.pop()).collect();
        assert!(paths[..3].iter().any(|p| p == Path::new("small/first.md")));
        assert_eq!(paths.len(), 130);
        assert_eq!(paths.last().unwrap(), Path::new("small/next.md"));
    }

    #[test]
    fn many_new_directories_cannot_starve_pending_files() {
        let q = SearchQueue::default();
        q.push("large/first.md".into());
        q.push("large/next.md".into());
        for i in 0..128 {
            q.push(format!("small-{i}/first.md").into());
        }
        q.close();
        assert_eq!(q.pop().as_deref(), Some(Path::new("large/first.md")));
        assert_eq!(q.pop().as_deref(), Some(Path::new("large/next.md")));
    }

    #[test]
    fn full_and_closed_queue_returns_every_path_once() {
        let q = SearchQueue::default();
        let mut paths = Vec::new();
        let expected: Vec<PathBuf> = (0..QUEUE_MAX * 3)
            .map(|i| format!("{:04}/{i}.md", i / 4).into())
            .collect();
        for path in &expected {
            paths.extend(q.push(path.clone()));
        }
        assert_eq!(paths.len(), expected.len() - QUEUE_MAX);
        q.close();
        paths.extend(std::iter::from_fn(|| q.pop()));
        paths.sort();
        let mut expected = expected;
        expected.sort();
        assert_eq!(paths, expected);
    }
}
