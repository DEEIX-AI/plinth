//! `FSEvents` 无法启动时，小范围改用 kqueue。只在目录结构变化时重建监视集合。
use std::collections::HashMap;
use std::fs::{self, File, Metadata};
use std::io;
use std::net::Shutdown;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use kqueue::{EventData, EventFilter, FilterFlag, Ident, Vnode, Watcher};
use notify::{Error, ErrorKind, Event, EventKind, Result};

// 按 256 个描述符预算，重建时新旧两代共存，给应用其余部分留出约一半。
// 全局额度也约束多个窗口和附加目录。链接和特殊文件同样计入遍历上限，但不打开。
const MAX_ENTRIES: usize = 64;
const CONTROL_FDS: usize = 3; // kqueue 和退出信号的一对套接字
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

// 每个监视器只为新旧集合中较大的一份计费，另一份的余量留给重建。
// 否则两个窗口各自能启动，却可能在第一次重命名时挤掉彼此。
#[derive(Default)]
struct Budget(usize);

impl Budget {
    fn reserve(&mut self, count: usize) -> Result<()> {
        if count > self.0 {
            let extra = count - self.0;
            if ACTIVE.fetch_add(extra, Ordering::Relaxed) + extra > MAX_ENTRIES + CONTROL_FDS {
                ACTIVE.fetch_sub(extra, Ordering::Relaxed);
                return Err(Error::new(ErrorKind::MaxFilesWatch));
            }
            self.0 = count;
        }
        Ok(())
    }

    fn shrink(&mut self, count: usize) {
        ACTIVE.fetch_sub(self.0 - count, Ordering::Relaxed);
        self.0 = count;
    }
}

impl Drop for Budget {
    fn drop(&mut self) {
        self.shrink(0);
    }
}

struct Entry {
    file: Option<File>,
    metadata: Metadata,
}

fn stamp(meta: &Metadata) -> (u64, u64, i64, i64) {
    (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
}

struct WatchSet {
    queue: Watcher,
    entries: HashMap<PathBuf, Entry>,
}

impl WatchSet {
    fn add(
        &mut self,
        path: &Path,
        meta: Metadata,
        recurse: bool,
        budget: &mut Budget,
    ) -> Result<()> {
        budget.reserve(self.entries.len() + 1 + CONTROL_FDS)?;
        let mut entry = Entry {
            file: None,
            metadata: meta,
        };
        let dir = entry.metadata.is_dir();
        if dir || entry.metadata.is_file() {
            // O_EVTONLY 不读取文件内容，也不阻止卷卸载。拒绝路径中任一级变成链接。
            let file = File::options()
                .read(true)
                .custom_flags(libc::O_EVTONLY | libc::O_NOFOLLOW_ANY)
                .open(path)?;
            self.queue.add_file(
                &file,
                EventFilter::EVFILT_VNODE,
                FilterFlag::NOTE_WRITE
                    | FilterFlag::NOTE_ATTRIB
                    | FilterFlag::NOTE_RENAME
                    | FilterFlag::NOTE_DELETE
                    | FilterFlag::NOTE_REVOKE
                    | FilterFlag::NOTE_EXTEND,
            )?;
            entry.file = Some(file);
        }
        self.entries.insert(path.to_owned(), entry);
        if recurse && dir {
            for child in fs::read_dir(path)? {
                let child = child?;
                self.add(&child.path(), child.metadata()?, true, budget)?;
            }
        }
        Ok(())
    }

    fn register(
        root: &Path,
        single: Option<&Path>,
        stop: &UnixStream,
        budget: &mut Budget,
    ) -> Result<Self> {
        let mut set = Self {
            queue: Watcher::new()?,
            entries: HashMap::new(),
        };
        let meta = root.symlink_metadata()?;
        if !meta.is_dir() {
            return Err(Error::path_not_found());
        }
        set.add(root, meta, single.is_none(), budget)?;
        if let Some(path) = single {
            match path.symlink_metadata() {
                Ok(meta) if meta.is_file() => set.add(path, meta, false, budget)?,
                Ok(_) => return Err(Error::path_not_found()),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        set.queue.add_fd(
            stop.as_raw_fd(),
            EventFilter::EVFILT_READ,
            FilterFlag::empty(),
        )?;
        set.queue.watch()?;
        // 目录在枚举与注册之间可能发生变化。不能把不完整的监视集合报告为就绪。
        for entry in set.entries.values_mut() {
            if let Some(file) = &entry.file {
                let current = file.metadata()?;
                if entry.metadata.is_dir() && stamp(&entry.metadata) != stamp(&current) {
                    return Err(io::Error::from(io::ErrorKind::WouldBlock).into());
                }
                entry.metadata = current;
            }
        }
        budget.shrink(set.entries.len() + CONTROL_FDS);
        Ok(set)
    }

    fn load(
        root: &Path,
        single: Option<&Path>,
        stop: &UnixStream,
        budget: &mut Budget,
    ) -> Result<Self> {
        // 同一批新建、重命名可能还在进行。只对枚举期间的竞态短暂退避，
        // 不在持续变动的目录里忙等，也不把不完整的快照当成成功。
        for millis in [2, 8] {
            match Self::register(root, single, stop, budget) {
                Err(error) if matches!(&error.kind, ErrorKind::Io(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::NotFound)) =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(millis));
                }
                result => return result,
            }
        }
        Self::register(root, single, stop, budget)
    }

    fn listen(
        mut self,
        root: &Path,
        single: Option<&Path>,
        stop: &UnixStream,
        mut budget: Budget,
        report: &impl Fn(Result<Event>, bool),
    ) -> Result<()> {
        while let Some(event) = self.queue.poll_forever(None) {
            match event.data {
                EventData::ReadReady(_) => return Ok(()),
                EventData::Error(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                EventData::Error(e) => return Err(e.into()),
                EventData::Vnode(Vnode::Write | Vnode::Extend | Vnode::Attrib) => {
                    if let Some((path, entry)) = self.entries.iter_mut().find(|(_, e)| {
                        e.metadata.is_file()
                            && e.file
                                .as_ref()
                                .is_some_and(|f| event.ident == Ident::Fd(f.as_raw_fd()))
                    }) {
                        if let Some(file) = &entry.file {
                            entry.metadata = file.metadata()?;
                        }
                        report(Ok(Event::new(EventKind::Any).add_path(path.clone())), false);
                        continue;
                    }
                }
                _ => {}
            }
            // 目录事件没有文件名。替换后先接管新 inode，再报告旧名、新名和并发改写。
            let next = Self::load(root, single, stop, &mut budget)?;
            let mut change = Event::new(EventKind::Any);
            for (path, old) in &self.entries {
                if path != root
                    && next
                        .entries
                        .get(path)
                        .is_none_or(|new| stamp(&new.metadata) != stamp(&old.metadata))
                {
                    change.paths.push(path.clone());
                }
            }
            change.paths.extend(
                next.entries
                    .keys()
                    .filter(|p| !self.entries.contains_key(*p))
                    .cloned(),
            );
            self = next;
            if !change.paths.is_empty() {
                report(Ok(change), false);
            }
        }
        Err(Error::generic("kqueue stopped"))
    }
}

pub(super) struct Monitor {
    stop: UnixStream,
    live: Arc<AtomicBool>,
}

impl Monitor {
    pub(super) fn start(
        root: &Path,
        single: Option<&Path>,
        report: impl Fn(Result<Event>, bool) + Send + 'static,
    ) -> Result<Self> {
        let mut budget = Budget::default();
        budget.reserve(CONTROL_FDS)?;
        let (stop, reader) = UnixStream::pair()?;
        let set = WatchSet::load(root, single, &reader, &mut budget)?;
        let root = root.to_owned();
        let single = single.map(Path::to_owned);
        let live = Arc::new(AtomicBool::new(true));
        let active = live.clone();
        std::thread::Builder::new()
            .name("plinth-kqueue".into())
            .spawn(move || {
                if let Err(error) = set.listen(&root, single.as_deref(), &reader, budget, &report)
                    && active.swap(false, Ordering::AcqRel)
                {
                    report(Err(error), true);
                }
            })?;
        Ok(Self { stop, live })
    }

    pub(super) fn live(&self) -> bool {
        self.live.load(Ordering::Acquire)
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.live.store(false, Ordering::Release);
        let _ = self.stop.shutdown(Shutdown::Both);
    }
}

#[test]
fn kqueue_is_bounded_does_not_follow_links_and_stops_cleanly() {
    use std::sync::mpsc;
    use std::time::Duration;

    let dir = std::env::temp_dir().join(format!("plinth-kqueue-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let root = dir.join("watch");
    let outside = dir.join("outside");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&outside).unwrap();
    for i in 0..MAX_ENTRIES {
        fs::write(outside.join(i.to_string()), b"").unwrap();
    }
    assert!(matches!(
        Monitor::start(&outside, None, |_, _| {}),
        Err(Error {
            kind: ErrorKind::MaxFilesWatch,
            ..
        })
    ));

    // 根目录和链接各占一个名额。链接指向超限目录，不能展开它。
    std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
    for i in 2..MAX_ENTRIES {
        fs::write(root.join(i.to_string()), b"").unwrap();
    }
    let (tx, rx) = mpsc::channel();
    let watcher = Monitor::start(&root, None, move |event, stopped| {
        tx.send((event, stopped)).unwrap();
    })
    .unwrap();
    // 即便本次还放得下第二个监视器，也必须预留第一棵树重建的名额。
    let file = outside.join("0");
    assert!(matches!(
        Monitor::start(&outside, Some(&file), |_, _| {}),
        Err(Error {
            kind: ErrorKind::MaxFilesWatch,
            ..
        })
    ));
    fs::rename(root.join("2"), root.join("renamed")).unwrap();
    let (event, stopped) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(!stopped && event.unwrap().paths.contains(&root.join("renamed")));
    fs::write(root.join("over-budget"), b"").unwrap();
    let (event, stopped) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(matches!(event.unwrap_err().kind, ErrorKind::MaxFilesWatch));
    assert!(stopped && !watcher.live());

    // 单文件不遍历兄弟文件。释放后线程应从阻塞的 kqueue 退出、释放回调。
    let (tx, rx) = mpsc::channel();
    let watcher = Monitor::start(&outside, Some(&file), move |event, _| {
        tx.send(event).unwrap();
    })
    .unwrap();
    fs::write(outside.join("neighbor"), b"other").unwrap();
    assert!(matches!(
        rx.recv_timeout(Duration::from_millis(200)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    drop(watcher);
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(5)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
    fs::remove_dir_all(dir).unwrap();
}
