//! 将遍历、解码、匹配留在远端。未保存的正文只在本机参与匹配。
use plinth_backend::remote::{self, Exec, Stopper};
use plinth_search::host::{self, Mode, Record, Request};
use std::io::{self, BufReader};

use super::*;

#[derive(Default)]
pub(in crate::workspace::project_search) struct RemoteRun {
    current: Mutex<Option<Stopper>>,
    pub(in crate::workspace::project_search) failed: AtomicBool,
    pub(in crate::workspace::project_search) gave_up: AtomicBool,
}

impl RemoteRun {
    pub(in crate::workspace::project_search) fn stop(&self) {
        if let Some(stop) = self
            .current
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            stop.stop();
        }
    }
}

impl Worker<'_> {
    pub(super) fn search_remote(&mut self) {
        let walk = self.walk;
        for root in std::iter::once(&walk.root).chain(walk.extra.iter().map(|(_, dir)| dir)) {
            if !plinth_backend::is_remote(root) {
                continue;
            }
            if walk.cancel.load(Relaxed) || self.remaining().is_none() {
                break;
            }
            if self.receive(root).is_err() && !walk.cancel.load(Relaxed) {
                walk.remote.failed.store(true, Relaxed);
            }
            walk.remote
                .current
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
        }
    }

    fn receive(&mut self, root: &Path) -> io::Result<()> {
        let walk = self.walk;
        let at = plinth_backend::locate(root).ok_or(io::ErrorKind::InvalidInput)?;
        let (mode, paths) = match &walk.source {
            Source::Tree(_, ignored) => (Mode::Tree { ignored: *ignored }, vec![at.path.clone()]),
            Source::Dependencies => (Mode::Dependencies, vec![at.path.clone()]),
            Source::Files(files) => {
                let paths: Vec<_> = files
                    .iter()
                    .filter(|p| p.starts_with(root))
                    .filter_map(|path| plinth_backend::locate(path).map(|at| at.path))
                    .collect();
                if paths.is_empty() {
                    return Ok(());
                }
                (Mode::Files, paths)
            }
        };
        let (skip, skipped): (Vec<_>, Vec<_>) = walk
            .dirty
            .keys()
            .filter(|p| p.starts_with(root))
            .filter_map(|path| Some((plinth_backend::locate(path)?.path, path)))
            .unzip();
        let q = &walk.query;
        let query = plinth_search::Query {
            text: q.text.clone(),
            case_sensitive: q.case_sensitive,
            whole_word: q.whole_word,
            regex: q.regex,
            include: q.include.clone(),
            include_ignored: q.include_ignored,
            exclude: q.exclude.clone(),
            required: q.required.clone(),
        };
        let mut exclude = host::Exclusion::of(root);
        if !q.workspace_exclude.is_empty() {
            exclude.root = at.path.clone();
            let mut rules = plinth_search::DEFAULT_EXCLUDE
                .iter()
                .map(|s| (*s).to_owned())
                .collect::<Vec<_>>();
            rules.extend(q.workspace_exclude.iter().cloned());
            exclude.patterns = Some(rules);
        }
        let request = Request {
            query,
            region: plinth_search::text::region().map(str::to_owned),
            limit: self.remaining().unwrap_or_default(),
            mode,
            root: at.path,
            paths,
            skip,
            exclude,
        };
        let command = if walk.file_names {
            host::NAMES
        } else if walk.hybrid {
            host::HYBRID
        } else {
            host::SEARCH
        };
        let cmd = Exec::this_server().arg(command).stdin(request.encode());
        let running = remote::spawn(root, &cmd)?;
        *walk
            .remote
            .current
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(running.stopper());
        let mut input = BufReader::new(running);
        while !walk.cancel.load(Relaxed) {
            let file = match host::read_record(&mut input)?.ok_or(io::ErrorKind::UnexpectedEof)? {
                Record::End { truncated, gave_up } => {
                    if truncated {
                        walk.truncated.store(true, Relaxed);
                    }
                    if gave_up {
                        walk.remote.gave_up.store(true, Relaxed);
                    }
                    return Ok(());
                }
                Record::Skipped(i) => {
                    let path = *skipped.get(i).ok_or(io::ErrorKind::InvalidData)?;
                    if self.visit(path) == WalkState::Quit {
                        break;
                    }
                    continue;
                }
                Record::File {
                    path,
                    matches,
                    lossy,
                } => {
                    let path = crate::workspace::listing::checked_path(root, &at.target, &path)
                        .ok_or(io::ErrorKind::InvalidData)?;
                    let matches = matches
                        .into_iter()
                        .map(|m| LineMatch {
                            line: m.line,
                            cols: m.cols,
                            preview: m.preview,
                            highlight: m.highlight,
                        })
                        .collect();
                    FileResult {
                        relative: crate::workspace::tree::labelled_path(
                            &walk.root,
                            &walk.extra,
                            &path,
                        ),
                        path,
                        matches,
                        lossy,
                        open_document: None,
                    }
                }
            };
            if self.emit(Some(file)) == WalkState::Quit {
                break;
            }
        }
        Ok(())
    }
}
