//! 各模块测试共用的辅助函数：在系统临时目录下为每个测试创建互不干扰的目录。

use std::cell::RefCell;
use std::path::PathBuf;

struct ScratchDirs(Vec<PathBuf>);

impl Drop for ScratchDirs {
    fn drop(&mut self) {
        for dir in self.0.drain(..) {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

std::thread_local! {
    static SCRATCH_DIRS: RefCell<ScratchDirs> = const { RefCell::new(ScratchDirs(Vec::new())) };
}

/// 在系统临时目录下新建一个空目录（已有的先清空），返回规范化后的路径（macOS 的临时目录位于
/// `/private` 之下，打开的文件记录的是真实路径）。
///
/// 目录名带调用处的源文件、`name` 和进程号，不同模块的测试用同一个 `name` 也不会撞在一起。
/// 测试线程结束时自动删除，失败时也会清理。
///
/// # Panics
///
/// 创建目录或规范化路径失败（例如临时目录不可写）时 panic。
#[track_caller]
pub(crate) fn scratch(name: &str) -> PathBuf {
    let file = std::panic::Location::caller().file();
    let module = file
        .rsplit_once("src/")
        .map_or(file, |(_, rest)| rest)
        .trim_end_matches(".rs")
        .replace(['/', '\\'], "-");
    let dir = std::env::temp_dir().join(format!(
        "plinth-editor-{module}-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let canonical = plinth_config::files::canonicalize(&dir).unwrap();
    SCRATCH_DIRS.with(|dirs| dirs.borrow_mut().0.push(dir));
    canonical
}
