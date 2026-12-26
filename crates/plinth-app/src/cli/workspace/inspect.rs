//! Read-only inventory. Never open files or print user-provided names.
use plinth_backend::{WORKSPACE_DIR, fs};
use plinth_i18n::t;
use std::io::ErrorKind;
use std::path::Path;

const MAX_ENTRIES: usize = 50_000;
const MAX_DEPTH: usize = 32;

#[derive(Default)]
struct Count {
    files: usize,
    bytes: u128,
}

#[derive(Default)]
struct Inventory {
    settings: Count,
    history: Count,
    attribution: Count,
    baselines: Count,
    backups: Count,
    other: Count,
    visited: usize,
    incomplete: bool,
}

impl Inventory {
    fn category(&mut self, relative: &Path) -> &mut Count {
        if relative == Path::new("config.json") || relative == Path::new(".gitignore") {
            &mut self.settings
        } else if relative == Path::new("config.json.bak") {
            &mut self.backups
        } else if relative.starts_with("history") {
            &mut self.history
        } else if relative.starts_with("attribution") {
            &mut self.attribution
        } else if relative.starts_with("cache/baselines") {
            &mut self.baselines
        } else {
            &mut self.other
        }
    }

    fn scan(&mut self, path: &Path, depth: usize) {
        let meta = match fs::symlink_metadata(path) {
            Err(e) if depth == 0 && e.kind() == ErrorKind::NotFound => return,
            Ok(meta) if !meta.cloud_placeholder => meta,
            _ => {
                self.incomplete = true;
                return;
            }
        };
        if depth > 0 && meta.is_file() && meta.unix.is_none_or(|u| u.nlink == 1) {
            let count = self.category(path.strip_prefix(WORKSPACE_DIR).unwrap_or(path));
            count.files += 1;
            count.bytes += u128::from(meta.len);
            return;
        }
        if !meta.is_dir() || depth >= MAX_DEPTH {
            self.incomplete = true;
            return;
        }
        let Ok(entries) = fs::read_dir(path) else {
            self.incomplete = true;
            return;
        };
        for entry in entries {
            if self.visited >= MAX_ENTRIES {
                self.incomplete = true;
                break;
            }
            self.visited += 1;
            match entry {
                Ok(entry) => self.scan(&entry.path(), depth + 1),
                Err(_) => self.incomplete = true,
            }
        }
    }
}

pub(super) fn run() -> Result<(), String> {
    let mut report = Inventory::default();
    report.scan(Path::new(WORKSPACE_DIR), 0);

    let mut total = Count::default();
    println!("kind\tfiles\tbytes");
    for (kind, count) in [
        ("settings", &report.settings),
        ("history", &report.history),
        ("attribution", &report.attribution),
        ("baselines", &report.baselines),
        ("backups", &report.backups),
        ("other", &report.other),
    ] {
        println!("{kind}\t{}\t{}", count.files, count.bytes);
        total.files += count.files;
        total.bytes += count.bytes;
    }
    println!("total\t{}\t{}", total.files, total.bytes);
    if report.incomplete {
        return Err(t!("cmd-cli-inspect-incomplete").to_owned());
    }
    if total.files > report.settings.files {
        eprintln!("{}", t!("cmd-cli-inspect-review"));
    }
    Ok(())
}
