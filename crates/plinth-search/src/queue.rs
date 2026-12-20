//! 目录遍历和文件匹配之间的有界队列，桌面端和远端服务使用相同的调度。

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, PoisonError};

// 队列太短时，遍历线程会困在前几个大目录里代读文件，新目录的优先级也就无从生效。
// 短路径允许多看几个目录，长路径另按实际分配的容量限流，不按最大队长预分配。
const QUEUE_MAX: usize = 8192;
const PATH_BYTES_MAX: usize = 1 << 20;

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
    path_bytes: usize,
    waiting: usize,
    has_reader: bool,
    prefer_rest: bool,
    closed: bool,
}

impl Pending {
    fn take(&mut self) -> Option<PathBuf> {
        // 两队都有积压时交替取，连续的小目录不会饿死大目录中的其余文件。
        let path = if (self.prefer_rest || self.first.is_empty()) && !self.rest.is_empty() {
            self.prefer_rest = false;
            self.rest.pop_front()
        } else if !self.first.is_empty() {
            self.prefer_rest = true;
            self.first.pop_front()
        } else {
            None
        }?;
        self.path_bytes -= path.capacity();
        Some(path)
    }
}

impl SearchQueue {
    /// 放入路径。队列已满或尚无读线程时，返回一个文件交给遍历线程搜索。
    /// 线程池繁忙时帮手可能迟到甚至不启动，不能等队列填满才开始匹配。
    pub fn push(&self, path: PathBuf) -> Option<PathBuf> {
        let mut pending = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if !pending.has_reader || path.capacity() > PATH_BYTES_MAX - pending.path_bytes {
            return Some(path);
        }
        let overflow = if pending.first.len() + pending.rest.len() >= QUEUE_MAX {
            pending.take()
        } else {
            None
        };
        pending.path_bytes += path.capacity();
        let dir = path.parent().unwrap_or(Path::new(""));
        if dir.as_os_str() != pending.last_dir.as_os_str() {
            dir.clone_into(&mut pending.last_dir);
            pending.first.push_back(path);
        } else {
            pending.rest.push_back(path);
        }
        if pending.waiting > 0 {
            self.ready.notify_one();
        }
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
        pending.has_reader = true;
        loop {
            if let Some(path) = pending.take() {
                return Some(path);
            }
            if pending.closed {
                return None;
            }
            pending.waiting += 1;
            pending = self
                .ready
                .wait(pending)
                .unwrap_or_else(PoisonError::into_inner);
            pending.waiting -= 1;
        }
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    // 模拟读线程已开始工作，正在读盘，还没来得及取下一个文件。
    fn busy_queue() -> SearchQueue {
        let queue = SearchQueue::default();
        queue.state.lock().unwrap().has_reader = true;
        queue
    }

    #[test]
    fn walk_without_helpers_starts_matching_immediately() {
        let queue = SearchQueue::default();
        let path = PathBuf::from("first.md");
        assert_eq!(queue.push(path.clone()), Some(path));
        queue.close();
        assert_eq!(queue.pop(), None);
    }

    #[test]
    fn a_new_directory_gets_a_turn_before_the_backlog_drains() {
        let q = busy_queue();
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
        let q = busy_queue();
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
        let q = busy_queue();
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

    #[test]
    fn walk_can_reach_sibling_directories_while_readers_are_busy() {
        let queue = busy_queue();
        for dir in 0..12 {
            for file in 0..400 {
                let path = PathBuf::from(format!("workspace/folder-{dir}/{file}.md"));
                assert!(queue.push(path).is_none(), "walker blocked in folder {dir}");
            }
        }
        queue.close();
        for dir in 0..12 {
            assert_eq!(
                queue.pop().unwrap(),
                PathBuf::from(format!("workspace/folder-{dir}/0.md"))
            );
            queue.pop().unwrap();
        }
    }

    #[test]
    fn long_paths_apply_backpressure_before_the_count_limit() {
        let queue = busy_queue();
        let prefix = "nested/".repeat(300);
        let mut returned = Vec::new();
        let mut paths = Vec::new();
        for i in 0..1024 {
            let path = PathBuf::from(format!("{prefix}{i}.md"));
            returned.extend(queue.push(path.clone()));
            paths.push(path);
        }
        assert!(!returned.is_empty());
        queue.close();
        returned.extend(std::iter::from_fn(|| queue.pop()));
        returned.sort();
        paths.sort();
        assert_eq!(returned, paths);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn parallel_walk_delivers_all_directories_once_and_honors_stop() {
        use crate::{Budget, Matcher, search_parallel};
        use std::ops::ControlFlow;
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

        let matcher = Matcher::new("needle", Default::default()).unwrap();
        let paths = || (0..12_000).map(|i| PathBuf::from(format!("dir-{}/{i}", i / 500)));
        let budget = Budget::new(20_000);
        let seen = Mutex::new(Vec::new());
        search_parallel(paths(), &matcher, &budget, |_, path| {
            seen.lock().unwrap().push(path.to_owned());
            ControlFlow::Continue(())
        });
        let mut received = seen.into_inner().unwrap();
        received.sort();
        let mut expected: Vec<_> = paths().collect();
        expected.sort();
        assert_eq!(received.len(), expected.len());
        assert_eq!(received, expected);

        let calls = AtomicUsize::new(0);
        search_parallel(paths(), &matcher, &budget, |_, _| {
            calls.fetch_add(1, Relaxed);
            ControlFlow::Break(())
        });
        assert!(budget.stopped());
        assert!((1..=crate::MAX_THREADS).contains(&calls.load(Relaxed)));
    }
}
