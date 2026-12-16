//! 一次确认对应一份文档快照和一次请求。不复用其他窗口或项目的授权。
use super::*;
use plinth_lsp::{
    self as lsp, Client, Event, InteractiveRequest as Ask, InteractiveResponse as Reply,
    PositionEncoding, Request, Response,
};
use plinth_plugin::tools::Query;
use ropey::Rope;
use std::{
    process, thread,
    time::{Duration, Instant},
};

pub(super) struct Job {
    query: Query,
    root: PathBuf,
    file: PathBuf,
    language: String,
    cursor: usize,
    tab_size: usize,
    insert_spaces: bool,
    text: Rope,
}

fn invalid() -> String {
    t!("plugin-lsp-invalid").to_owned()
}
fn unsupported() -> String {
    t!("plugin-lsp-unsupported").to_owned()
}

impl Job {
    pub(super) fn new(app: &App, query: Query, root: &Path) -> Option<Self> {
        let doc = app.editor.active()?;
        let file = doc.path.clone()?;
        let text = doc.text().rope()?.clone();
        if text.len_bytes() > PLUGIN_TEXT_LIMIT {
            return None;
        }
        Some(Self {
            query,
            root: root.to_owned(),
            language: lsp::language_id(doc.highlighter.language().id, &file).to_owned(),
            file,
            cursor: doc.selection.head,
            tab_size: doc.indent_size(app.editor.active_tab_width()),
            insert_spaces: doc.indent().unit() != "\t",
            text,
        })
    }

    fn request(&self, caps: &lsp::Capabilities) -> Result<Option<Request>, String> {
        let position = || {
            caps.encoding
                .position(&self.text, self.cursor)
                .ok_or_else(invalid)
        };
        Ok(Some(match self.query {
            Query::Hover if caps.hover => Request::Hover(position()?),
            Query::Completions if caps.completion.is_some() => Request::Completion {
                position: position()?,
                trigger: lsp::CompletionTrigger::Invoked,
            },
            Query::Format if caps.interactive.formatting => {
                Request::Interactive(Ask::Format(lsp::Formatting {
                    range: None,
                    tab_size: self.tab_size,
                    insert_spaces: self.insert_spaces,
                }))
            }
            Query::Diagnostics => {
                let Some(options) = &caps.interactive.diagnostic else {
                    return Ok(None);
                };
                Request::Interactive(Ask::Diagnostics(lsp::DiagnosticQuery {
                    identifier: options.identifier.clone(),
                    previous: None,
                }))
            }
            _ => return Err(unsupported()),
        }))
    }

    fn response(&self, response: Response, encoding: PositionEncoding) -> Result<String, String> {
        let text = match (self.query, response) {
            (Query::Hover, Response::Hover(hover)) => hover
                .into_iter()
                .flat_map(|h| h.contents)
                .map(|m| m.value)
                .collect::<Vec<_>>()
                .join("\n"),
            (Query::Completions, Response::Completion(list)) => list
                .into_iter()
                .flat_map(|l| l.items)
                .take(24)
                .map(|item| item.label)
                .collect::<Vec<_>>()
                .join("\n"),
            (
                Query::Diagnostics,
                Response::Interactive(Reply::Diagnostics(lsp::DiagnosticReport::Full {
                    items,
                    ..
                })),
            ) => diagnostics(items),
            (Query::Format, Response::Interactive(Reply::Format(edits))) => {
                return formatted(&self.text, encoding, edits);
            }
            _ => return Err(invalid()),
        };
        Ok(if text.trim().is_empty() {
            t!("plugin-lsp-empty").into()
        } else {
            text
        })
    }

    pub(super) fn run(self, process: process::Command, cancel: &Cancel) -> Result<String, String> {
        let uri = lsp::file_uri(&self.file).ok_or_else(invalid)?;
        let mut setup = lsp::Setup::local(self.root.clone(), None).ok_or_else(invalid)?;
        setup.watch = false;
        let worker = thread::current();
        let mut client = Client::start(
            setup,
            move || Ok(lsp::Launch::Command(process)),
            move || worker.unpark(),
        )
        .map_err(|e| e.to_string())?;
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut pending = None;
        let mut push = false;
        loop {
            if cancel.is_cancelled() {
                return Err(t!("plugin-stale").into());
            }
            if Instant::now() >= deadline {
                return Err(t!("plugin-lsp-timeout").into());
            }
            for event in client.drain() {
                match event {
                    Event::Ready(caps) => {
                        let request = self.request(&caps)?;
                        client.did_open(uri.clone(), self.language.clone(), 1, self.text.clone());
                        if let Some(request) = request {
                            let id = client
                                .request(uri.clone(), 1, request, Duration::from_secs(15))
                                .ok_or_else(invalid)?;
                            pending = Some((id, caps.encoding));
                        } else {
                            push = true
                        }
                    }
                    Event::Diagnostics(report)
                        if push && report.uri == uri && report.version.is_none_or(|v| v == 1) =>
                    {
                        client.did_close(uri.clone());
                        return Ok(diagnostics(report.items));
                    }
                    Event::Response {
                        id,
                        uri: target,
                        revision: 1,
                        result,
                    } if target == uri => {
                        let Some((expected, encoding)) = pending else {
                            continue;
                        };
                        if expected == id {
                            client.did_close(uri.clone());
                            return self.response(
                                result.map_err(|e| format!("{} {e:?}", invalid()))?,
                                encoding,
                            );
                        }
                    }
                    Event::ApplyEdit { id, .. } => client.reply_edit(id, Err(unsupported())),
                    Event::ShowDocument { id, .. } => client.reply_show_document(id, false),
                    Event::Stopped { error } => return Err(error.unwrap_or_else(invalid)),
                    _ => {}
                }
            }
            thread::park_timeout(Duration::from_millis(100));
        }
    }
}

fn diagnostics(items: Vec<lsp::Diagnostic>) -> String {
    if items.is_empty() {
        return t!("plugin-lsp-clean").into();
    }
    items
        .into_iter()
        .take(16)
        .map(|d| {
            format!(
                "{}:{}  {}",
                d.range.start.line.saturating_add(1),
                d.range.start.character.saturating_add(1),
                d.message
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// 先按协商编码将所有范围换算到原文，再从后向前应用。拒绝错位、重叠和过大输出。
fn formatted(
    text: &Rope,
    encoding: PositionEncoding,
    edits: Vec<lsp::TextEdit>,
) -> Result<String, String> {
    let mut changes = Vec::new();
    for edit in edits {
        let r = encoding.char_range(text, edit.range).ok_or_else(invalid)?;
        if encoding.position(text, r.start) != Some(edit.range.start)
            || edit.new_text.contains('\0')
            || (encoding.position(text, r.end) != Some(edit.range.end)
                && !(edit.range.end.line == text.len_lines() && edit.range.end.character == 0))
        {
            return Err(invalid());
        }
        changes.push((r, edit.new_text));
    }
    changes.sort_by_key(|(r, _)| (r.start, r.end));
    let mut result = text.clone();
    let mut boundary = text.len_chars();
    for (r, replacement) in changes.into_iter().rev() {
        if r.end > boundary {
            return Err(invalid());
        }
        boundary = r.start;
        result.remove(r);
        if result.len_bytes().saturating_add(replacement.len()) > PLUGIN_TEXT_LIMIT {
            return Err(invalid());
        }
        result.insert(boundary, &replacement);
    }
    Ok(result.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_uses_snapshot_offsets_and_rejects_invalid_ranges() {
        let text = Rope::from_str("A😀B");
        let edit = |a, b, s: &str| lsp::TextEdit {
            range: lsp::Range {
                start: lsp::Position {
                    line: 0,
                    character: a,
                },
                end: lsp::Position {
                    line: 0,
                    character: b,
                },
            },
            new_text: s.into(),
        };
        let apply = |edits| formatted(&text, PositionEncoding::Utf16, edits);
        assert_eq!(
            apply(vec![edit(3, 4, "!"), edit(1, 3, "你好")]).unwrap(),
            "A你好!"
        );
        for edits in [
            vec![edit(1, 3, "x"), edit(0, 3, "y")],
            vec![edit(2, 3, "")],
            vec![edit(3, 1, "")],
            vec![edit(0, 99, "")],
            vec![edit(0, 0, "\0")],
        ] {
            assert!(apply(edits).is_err());
        }
    }
}
