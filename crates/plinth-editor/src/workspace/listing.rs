//! 由远端服务进程按工作区的忽略规则列出路径。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use plinth_backend::remote::Exec;
use plinth_search::Probe;
use plinth_search::host::{self, Listing};

/// 由远端的服务进程查看根目录 `root` 下的各个路径（见 [`plinth_search::probe`]），一次往返；任务
/// 被取消、无法启动或连接中断时返回 `None`。
pub(super) fn probe_remote(
    root: &Path,
    paths: &[String],
    layers: Option<usize>,
    cancel: &AtomicBool,
) -> Option<Vec<Probe>> {
    let at = plinth_backend::locate(root)?;
    let listing = Listing {
        root: at.path,
        paths: paths.to_vec(),
        layers,
        exclude: host::Exclusion::of(root),
    };
    let exec = Exec::this_server().arg(host::FILES).stdin(listing.encode());
    let mut input = std::io::BufReader::new(plinth_backend::remote::spawn(root, &exec).ok()?);
    let mut found = Vec::with_capacity(paths.len());
    while found.len() < paths.len() {
        // 放弃读取时远端的进程随之结束。
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let mut probe = host::read_probe(&mut input).ok()??;
        if let Probe::Dir { files, dirs } = &mut probe {
            if files
                .iter()
                .chain(dirs.iter())
                .any(|name| !safe_relative(name))
            {
                return None;
            }
            // 即便旧版远端服务返回元数据，也不加入本机索引。
            files.retain(|name| !plinth_backend::is_workspace_metadata(Path::new(name)));
            dirs.retain(|name| !plinth_backend::is_workspace_metadata(Path::new(name)));
        }
        found.push(probe);
    }
    Some(found)
}

/// 远端服务返回的相对路径不得逃出请求目录。
fn safe_relative(name: &str) -> bool {
    Path::new(name)
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
}

/// 目录、搜索和监视返回的主机路径必须在请求的根目录中。
pub(super) fn checked_path(
    root: &Path,
    target: &plinth_backend::Target,
    raw: &[u8],
) -> Option<std::path::PathBuf> {
    if !raw.starts_with(b"/") || raw.contains(&0) || raw.split(|&b| b == b'/').any(|s| s == b"..") {
        return None;
    }
    let path = plinth_backend::virtual_path(target, raw);
    path.starts_with(root).then_some(path)
}
pub(super) fn descend(path: &Path, dirs: usize, entries: usize) -> (Vec<PathBuf>, bool) {
    let Some(at) = plinth_backend::locate(path) else {
        return plinth_search::descend(path, dirs, entries);
    };
    let descent = host::Descent {
        path: at.path,
        dirs,
        entries,
        exclude: host::Exclusion::of(path),
    };
    let exec = Exec::this_server().arg(host::DIRS).stdin(descent.encode());
    let found = plinth_backend::remote::spawn(path, &exec)
        .and_then(|running| host::read_dirs(&mut std::io::BufReader::new(running)));
    match found {
        Ok((found, limited)) => {
            let found = found
                .iter()
                .filter_map(|dir| checked_path(path, &at.target, dir));
            (found.collect(), limited)
        }
        Err(_) => (Vec::new(), false),
    }
}
