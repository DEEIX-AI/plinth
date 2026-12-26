//! 并行搜索一批文件：一个线程取出要搜索的文件，若干线程读文件并匹配，匹配总数有上限。

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::thread;

use plinth_core::Lines;

use crate::lines::{LineMatch, search_lines};
use crate::matcher::Matcher;
use crate::query::Filter;
use crate::scan::search_file;
use crate::walk::{dependency_folders, nested_repositories, walker, walker_with_ignored};
use crate::{SearchQueue, is_listed_file};

/// 并行读文件的线程数上限（个，含取文件的线程）。
///
/// 每个线程同一时刻最多处理一个文件；读文件和匹配受磁盘与内存带宽所限，更多线程收益很小。
pub const MAX_THREADS: usize = 4;

/// 搜索哪些文件。
pub enum Scope {
    /// 遍历这些目录下的全部文件，按 `filter` 过滤；`ignored` 为是否也搜索被忽略的文件。
    ///
    /// 不搜索被忽略的文件时，其中的嵌套版本库（见 [`nested_repositories`]）按各自的忽略规则搜索。
    Tree {
        /// 依次遍历的目录，各自按所在的仓库判断忽略规则。
        dirs: Vec<PathBuf>,
        /// 「包含」「排除」的规则。
        filter: Filter,
        /// 是否也搜索被 `.gitignore` 等规则忽略的文件。
        ignored: bool,
    },
    /// 只搜索这些目录下的依赖目录（见 [`dependency_folders`]），其中被忽略的文件也搜索。
    Dependencies(Vec<PathBuf>),
    /// 只搜索这些文件。
    Files(Vec<PathBuf>),
}

impl Scope {
    /// 依次给出要搜索的文件；目录边遍历边给出。`stop` 置位后查找嵌套版本库提前结束。
    pub fn paths<'a>(&'a self, stop: &'a AtomicBool) -> Box<dyn Iterator<Item = PathBuf> + 'a> {
        let files = |builder: ignore::WalkBuilder| {
            (builder.build().flatten())
                .filter(|entry| {
                    (entry.file_type()).is_some_and(|kind| is_listed_file(kind, entry.path()))
                })
                .map(ignore::DirEntry::into_path)
        };
        match self {
            Scope::Tree {
                dirs,
                filter,
                ignored,
            } => Box::new(dirs.iter().flat_map(move |dir| {
                let walk = move |root: &Path| {
                    let mut builder = if *ignored {
                        walker_with_ignored(root)
                    } else {
                        walker(root)
                    };
                    builder.overrides(filter.pruning());
                    files(builder).filter(|path| filter.includes(path))
                };
                // 目录走完之后再找嵌套版本库，先给出的结果不必等待查找。
                let nested = std::iter::once(*ignored).flat_map(move |ignored| {
                    let roots = match ignored {
                        true => Vec::new(),
                        false => nested_repositories(dir, stop),
                    };
                    roots.into_iter().flat_map(move |root| walk(&root))
                });
                walk(dir).chain(nested)
            })),
            Scope::Dependencies(dirs) => Box::new(
                (dirs.iter())
                    .flat_map(|dir| dependency_folders(dir))
                    .flat_map(move |dir| files(walker_with_ignored(&dir))),
            ),
            Scope::Files(files) => Box::new(
                files
                    .iter()
                    .filter(|path| crate::is_search_target(path))
                    .cloned(),
            ),
        }
    }
}

/// 一次搜索共用的匹配数上限与停止标志。
pub struct Budget {
    limit: usize,
    /// 已记入的匹配数，由多个线程共用。
    count: AtomicUsize,
    /// 是否因达到上限而停止，即结果不全。
    truncated: AtomicBool,
    /// 搜索是否应当停止：被取消，或达到了上限。
    stop: AtomicBool,
}

impl Budget {
    /// 最多记入 `limit` 处匹配。
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            count: AtomicUsize::new(0),
            truncated: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        }
    }

    /// 返回离上限还差的匹配数（处）；已经达到上限时返回 `None`。
    ///
    /// 单个文件收满该数量之后不必再往下找：单个文件（例如压缩后的大文件）可能含远多于上限的匹配，
    /// 每处还带一段预览。
    pub fn remaining(&self) -> Option<usize> {
        let left = self.limit.saturating_sub(self.count.load(Relaxed));
        (left > 0).then_some(left)
    }

    /// 记入一个文件的匹配 `matches`，截去超出上限的部分（可能截空）；达到上限时记下结果不全，
    /// 让各线程停止，返回 `Break`。
    pub fn take(&self, matches: &mut Vec<LineMatch>) -> ControlFlow<()> {
        let (available, flow) = self.reserve(matches.len());
        matches.truncate(available);
        flow
    }

    /// 成批行匹配和仅命中文件名的单条结果共用上限。
    pub(crate) fn reserve(&self, count: usize) -> (usize, ControlFlow<()>) {
        let before = self.count.fetch_add(count, Relaxed);
        let left = self.limit.saturating_sub(before);
        if count < left {
            return (count, ControlFlow::Continue(()));
        }
        self.truncated.store(true, Relaxed);
        self.stop();
        (left, ControlFlow::Break(()))
    }

    /// 记下结果不全：别处（远端主机上）的搜索达到了上限。
    pub fn mark_truncated(&self) {
        self.truncated.store(true, Relaxed);
    }

    /// 是否因达到上限而停止，即结果不全。
    pub fn truncated(&self) -> bool {
        self.truncated.load(Relaxed)
    }

    /// 让搜索尽快停止。
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }

    /// 搜索是否应当停止。
    pub fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }

    /// 停止标志本身，交给按块读文件的循环随时查看。
    pub fn stop_flag(&self) -> &AtomicBool {
        &self.stop
    }
}

/// 搜索文件的一个线程：各自持有匹配器的副本和读文件的缓冲。
pub struct Searcher<'a> {
    /// 每个线程各一个：正则的每个副本有自己的缓存，多个线程共用一个时会争用缓存。
    matcher: Matcher,
    /// 读文件的缓冲，同一线程复用。
    buffer: Vec<u8>,
    budget: &'a Budget,
}

impl<'a> Searcher<'a> {
    /// 按 `matcher` 搜索，匹配数计入 `budget`。
    pub fn new(matcher: &Matcher, budget: &'a Budget) -> Self {
        Self {
            matcher: matcher.clone(),
            buffer: Vec::new(),
            budget,
        }
    }

    /// 搜索磁盘上的文件 `path`，最多收到上限为止；没有匹配、二进制或无法读取时返回 `None`。
    /// 第二项表示是否有字节按 U+FFFD 替换字符解码。
    pub fn file(&mut self, path: &Path) -> Option<(Vec<LineMatch>, bool)> {
        let limit = self.budget.remaining()?;
        let (matches, lossy) = search_file(
            &self.matcher,
            &mut self.buffer,
            path,
            limit,
            self.budget.stop_flag(),
        )?;
        (!matches.is_empty()).then_some((matches, lossy))
    }

    /// 搜索内存中的文本（有未保存修改的文档）；没有匹配时返回 `None`。
    pub fn text(&self, text: &impl Lines) -> Option<Vec<LineMatch>> {
        let matches = search_lines(&self.matcher, text, self.budget.remaining()?);
        (!matches.is_empty()).then_some(matches)
    }
}

/// 并行搜索 `paths` 中的文件：当前线程取出文件放进队列，另有至多 [`MAX_THREADS`] − 1 个线程从
/// 队列取文件交给 `visit`，取完后当前线程也参与。`visit` 返回 `Break` 时停止整个搜索。
///
/// 文件读取和匹配是主要开销，因此由多个线程并行处理；搜索被停止（[`Budget::stop`]）后不再
/// 处理新的文件。
pub fn search_parallel(
    paths: impl Iterator<Item = PathBuf>,
    matcher: &Matcher,
    budget: &Budget,
    visit: impl Fn(&mut Searcher<'_>, &Path) -> ControlFlow<()> + Sync,
) {
    let threads = thread::available_parallelism()
        .map_or(2, |n| n.get())
        .min(MAX_THREADS);
    let queue = SearchQueue::default();
    let handle = |searcher: &mut Searcher<'_>, path: &Path| {
        if !budget.stopped() && visit(searcher, path).is_break() {
            budget.stop();
        }
    };

    thread::scope(|scope| {
        for _ in 1..threads {
            scope.spawn(|| {
                let mut searcher = Searcher::new(matcher, budget);
                while !budget.stopped()
                    && let Some(path) = queue.pop()
                {
                    handle(&mut searcher, &path);
                }
            });
        }

        let mut searcher = Searcher::new(matcher, budget);
        for path in paths {
            if budget.stopped() {
                break;
            }
            if let Some(path) = queue.push(path) {
                handle(&mut searcher, &path);
            }
        }
        queue.close();
        // 取完之后当前线程也从队列取文件处理。
        while !budget.stopped()
            && let Some(path) = queue.pop()
        {
            handle(&mut searcher, &path);
        }
    });
}
