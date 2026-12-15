//! `plinth-cli history`：查询工作区 `.plinth/history/` 作者日志、逐行归属、差异与一键回滚。

use plinth_config::{
    AttributionDocument, HistoryAuthorKind, HistoryEvent, HistoryMeta, HistoryOp, Json,
    RevertTarget, WorkspaceHistory, WorkspaceLayout,
};
use plinth_core::attribution::AttributionMap;
use plinth_core::diff::line_hunks;

use crate::commands::{
    CliError, GlobalOpts, Result, acquire_workspace_lock, next_value, now_utc_iso8601,
};
use crate::workspace_fs::{
    read_optional_regular_utf8, resolve_workspace_file, write_confined_bytes,
};

pub fn run(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err(CliError::usage(
            "用法：plinth-cli history <log|show|diff|blame|revert> ...",
        ));
    };
    let tail = &args[1..];
    match sub {
        "log" => cmd_log(opts, tail),
        "show" => cmd_show(opts, tail),
        "diff" => cmd_diff(opts, tail),
        "blame" => cmd_blame(opts, tail),
        "revert" => cmd_revert(opts, tail),
        other => Err(CliError::usage(format!("history 不支持子命令：{other}"))),
    }
}

fn cmd_log(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let mut file_arg: Option<String> = None;
    let mut by_filter: Option<String> = None;
    let mut batch_filter: Option<String> = None;
    let mut limit: usize = 30;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--by" => by_filter = Some(next_value(args, &mut i, "--by")?),
            "--batch" => batch_filter = Some(next_value(args, &mut i, "--batch")?),
            "--limit" => {
                let raw = next_value(args, &mut i, "--limit")?;
                limit = raw
                    .trim()
                    .parse()
                    .map_err(|_| CliError::usage(format!("--limit 需要非负整数：{raw}")))?;
            }
            s if s.starts_with('-') => {
                return Err(CliError::usage(format!("history log 不支持参数：{s}")));
            }
            pos => {
                if file_arg.is_some() {
                    return Err(CliError::usage("history log 最多指定一个文件或路径前缀"));
                }
                file_arg = Some(pos.to_owned());
            }
        }
        i += 1;
    }

    let layout = WorkspaceLayout::new(&opts.workspace);
    let mut events = if let Some(ref f) = file_arg {
        let norm = layout
            .normalize_relative(std::path::Path::new(f))
            .ok_or_else(|| CliError::usage(format!("路径不在工作区内：{f}")))?;
        let exact = WorkspaceHistory::file_events(&layout, &norm);
        if layout.root().join(&norm).is_dir() || exact.is_empty() {
            let prefix = format!("{}/", norm.trim_end_matches('/'));
            WorkspaceHistory::load_events(&layout)
                .into_iter()
                .filter(|e| e.file.starts_with(&prefix))
                .collect()
        } else {
            exact
        }
    } else {
        WorkspaceHistory::load_events(&layout)
    };

    if let Some(ref who) = by_filter {
        events.retain(|e| e.matches_author_filter(who));
    }
    if let Some(ref batch) = batch_filter {
        events.retain(|e| e.batch_id.as_deref() == Some(batch.as_str()));
    }
    if limit > 0 && events.len() > limit {
        events.truncate(limit);
    }

    if opts.json {
        let out = Json::object([(
            "events",
            Json::Array(events.iter().map(HistoryEvent::to_json).collect()),
        )]);
        Ok(format!("{}\n", out.write(0)))
    } else if events.is_empty() {
        Ok("no history events\n".to_owned())
    } else {
        let mut out = String::new();
        for ev in events {
            let who = ev.display_author("human", "external");
            let batch = ev
                .batch_id
                .as_deref()
                .map(|b| format!(" batch={b}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "{}  {}  {}  {}  +{} -{}  [{}]{}\n",
                &ev.id[..8.min(ev.id.len())],
                ev.at,
                ev.op.as_str(),
                ev.file,
                ev.lines_added,
                ev.lines_removed,
                who,
                batch,
            ));
        }
        Ok(out)
    }
}

fn cmd_show(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    if args.len() != 1 {
        return Err(CliError::usage(
            "用法：plinth-cli history show <EVENT_ID|@0>",
        ));
    }
    let layout = WorkspaceLayout::new(&opts.workspace);
    let events = WorkspaceHistory::load_events(&layout);
    let target = resolve_single_event(&events, &args[0])?;

    let before = target
        .before_blob
        .as_deref()
        .and_then(|h| WorkspaceHistory::read_blob(&layout, h))
        .unwrap_or_default();
    let after = target
        .after_blob
        .as_deref()
        .and_then(|h| WorkspaceHistory::read_blob(&layout, h))
        .unwrap_or_default();
    let diff = format_unified_hunks(&before, &after);

    if opts.json {
        let out = Json::object([("event", target.to_json()), ("diff", Json::String(diff))]);
        Ok(format!("{}\n", out.write(0)))
    } else {
        let who = target.display_author("human", "external");
        let mut out = format!(
            "event {}  {}  {}  {}  [{}]\n",
            target.id,
            target.at,
            target.op.as_str(),
            target.file,
            who
        );
        if let Some(ref b) = target.batch_id {
            out.push_str(&format!("batch: {b}\n"));
        }
        out.push_str(&diff);
        Ok(out)
    }
}

fn cmd_diff(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    if args.is_empty() || args.len() > 3 {
        return Err(CliError::usage(
            "用法：plinth-cli history diff <FILE> [FROM_EVENT] [TO_EVENT]",
        ));
    }
    let layout = WorkspaceLayout::new(&opts.workspace);
    let (norm, disk_path) = resolve_workspace_file(&layout, &args[0])?;
    let events = WorkspaceHistory::file_events(&layout, &norm);

    let current_text = read_optional_regular_utf8(&disk_path, &norm)?.unwrap_or_default();
    let (from_label, from_text) = match args.get(1) {
        Some(spec) => {
            let ev = resolve_single_event(&events, spec)?;
            let text = ev
                .before_blob
                .as_deref()
                .and_then(|h| WorkspaceHistory::read_blob(&layout, h))
                .unwrap_or_default();
            (ev.id.clone(), text)
        }
        None => match events.first() {
            Some(ev) => {
                let text = ev
                    .before_blob
                    .as_deref()
                    .and_then(|h| WorkspaceHistory::read_blob(&layout, h))
                    .unwrap_or_default();
                (ev.id.clone(), text)
            }
            None => return Err(CliError::not_found(format!("文件 {norm} 尚无历史记录"))),
        },
    };
    let (to_label, to_text) = match args.get(2) {
        Some(spec) => {
            let ev = resolve_single_event(&events, spec)?;
            let text = ev
                .after_blob
                .as_deref()
                .and_then(|h| WorkspaceHistory::read_blob(&layout, h))
                .unwrap_or_default();
            (ev.id.clone(), text)
        }
        None => ("working-tree".to_owned(), current_text),
    };

    let diff = format_unified_hunks(&from_text, &to_text);
    if opts.json {
        let out = Json::object([
            ("file", Json::String(norm)),
            ("from", Json::String(from_label)),
            ("to", Json::String(to_label)),
            ("diff", Json::String(diff)),
        ]);
        Ok(format!("{}\n", out.write(0)))
    } else if diff.is_empty() {
        Ok(format!("no diff for {norm} ({from_label}..{to_label})\n"))
    } else {
        Ok(format!(
            "--- {norm} ({from_label})\n+++ {norm} ({to_label})\n{diff}"
        ))
    }
}

fn cmd_blame(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    if args.len() != 1 {
        return Err(CliError::usage("用法：plinth-cli history blame <FILE>"));
    }
    let layout = WorkspaceLayout::new(&opts.workspace);
    let (norm, disk_path) = resolve_workspace_file(&layout, &args[0])?;
    let current = read_optional_regular_utf8(&disk_path, &norm)?
        .ok_or_else(|| CliError::not_found(format!("文件不存在：{norm}")))?;
    let lines = WorkspaceHistory::blame_lines(&layout, &norm, &current);

    if opts.json {
        let items = lines
            .iter()
            .map(|l| {
                let mut pairs = vec![
                    ("line", Json::Number(l.line as f64)),
                    ("text", Json::String(l.text.clone())),
                    ("author", Json::String(l.author.as_str().to_owned())),
                ];
                if let Some(ref id) = l.event_id {
                    pairs.push(("eventId", Json::String(id.clone())));
                }
                if let Some(ref agent) = l.agent {
                    pairs.push(("agent", Json::String(agent.clone())));
                }
                if let Some(ref model) = l.model {
                    pairs.push(("model", Json::String(model.clone())));
                }
                if let Some(ref at) = l.at {
                    pairs.push(("at", Json::String(at.clone())));
                }
                Json::object(pairs)
            })
            .collect();
        let out = Json::object([("file", Json::String(norm)), ("lines", Json::Array(items))]);
        Ok(format!("{}\n", out.write(0)))
    } else {
        let mut out = String::new();
        for l in lines {
            let who = match l.author {
                HistoryAuthorKind::Human => "human".to_owned(),
                HistoryAuthorKind::External => "external".to_owned(),
                HistoryAuthorKind::Ai => match (&l.agent, &l.model) {
                    (Some(a), Some(m)) => format!("{a}/{m}"),
                    (Some(a), None) => a.clone(),
                    (None, Some(m)) => m.clone(),
                    (None, None) => "ai".to_owned(),
                },
            };
            let ev_short = l
                .event_id
                .as_deref()
                .map(|id| &id[..8.min(id.len())])
                .unwrap_or("--------");
            out.push_str(&format!(
                "{ev_short} ({who:<20}) {:>4} | {}\n",
                l.line, l.text
            ));
        }
        Ok(out)
    }
}

fn cmd_revert(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let mut batch: Option<String> = None;
    let mut event_spec: Option<String> = None;
    let mut take_files: Vec<String> = Vec::new();
    let mut dry_run = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dry-run" => dry_run = true,
            "--batch" => batch = Some(next_value(args, &mut i, "--batch")?),
            "--take" => take_files.push(next_value(args, &mut i, "--take")?),
            s if s.starts_with('-') => {
                return Err(CliError::usage(format!("history revert 不支持参数：{s}")));
            }
            pos => {
                if event_spec.is_some() {
                    return Err(CliError::usage("history revert 只能指定一个事件 ID"));
                }
                event_spec = Some(pos.to_owned());
            }
        }
        i += 1;
    }

    let target = match (batch, event_spec) {
        (Some(b), None) => RevertTarget::Batch(b),
        (None, Some(e)) => RevertTarget::Event(e),
        _ => {
            return Err(CliError::usage(
                "用法：plinth-cli history revert (<EVENT_ID|@0> | --batch <BATCH_ID>) [--take FILE]... [--dry-run]",
            ));
        }
    };

    let layout = WorkspaceLayout::new(&opts.workspace);
    let mut normalized_takes = Vec::with_capacity(take_files.len());
    for raw in take_files {
        let (norm, _) = resolve_workspace_file(&layout, &raw)?;
        normalized_takes.push(norm);
    }

    let _lock = acquire_workspace_lock(&layout)?;
    let plan = WorkspaceHistory::plan_revert(&layout, &target, &normalized_takes)
        .map_err(CliError::not_found)?;

    let mut applied_files = Vec::new();
    let mut conflict_files = Vec::new();
    if !dry_run {
        let batch_id = format!("revert-{}", now_utc_iso8601());
        for action in &plan.files {
            if action.skipped_conflict {
                conflict_files.push(action.file.clone());
                continue;
            }
            let (norm, disk_path) = resolve_workspace_file(&layout, &action.file)?;
            let before_str = action.current_text.as_deref().unwrap_or("");
            match &action.next_text {
                Some(next_text) => {
                    write_confined_bytes(&layout, &norm, &disk_path, &norm, next_text.as_bytes())?;
                    if let Some(mut map) =
                        AttributionDocument::load_for_file(&layout, &norm, before_str)
                            .map(|d| d.map)
                    {
                        map.remap_from_baseline(before_str, next_text);
                        let _ = AttributionDocument::save_for_file(&layout, &norm, next_text, &map);
                    }
                }
                None => {
                    if disk_path.exists() {
                        std::fs::remove_file(&disk_path).map_err(CliError::io)?;
                    }
                    let _ = AttributionDocument::save_for_file(
                        &layout,
                        &norm,
                        "",
                        &AttributionMap::default(),
                    );
                }
            }
            let mut meta = HistoryMeta::human();
            meta.op = Some(HistoryOp::Revert);
            meta.batch_id = Some(batch_id.clone());
            let _ = WorkspaceHistory::record_edit(
                &layout,
                &norm,
                action.current_text.as_deref(),
                action.next_text.as_deref(),
                meta,
            );
            applied_files.push(norm);
        }
    } else {
        for action in &plan.files {
            if action.skipped_conflict {
                conflict_files.push(action.file.clone());
            } else {
                applied_files.push(action.file.clone());
            }
        }
    }

    if opts.json {
        let items = plan
            .files
            .iter()
            .map(|a| {
                let diff = match (&a.current_text, &a.next_text) {
                    (Some(cur), Some(next)) if !a.skipped_conflict => {
                        format_unified_hunks(cur, next)
                    }
                    _ => String::new(),
                };
                Json::object([
                    ("file", Json::String(a.file.clone())),
                    ("applied", Json::Bool(!a.skipped_conflict && !dry_run)),
                    ("skippedConflict", Json::Bool(a.skipped_conflict)),
                    ("forced", Json::Bool(a.forced)),
                    ("conflictCount", Json::Number(a.conflict_count as f64)),
                    ("diff", Json::String(diff)),
                ])
            })
            .collect();
        let out = Json::object([
            ("dryRun", Json::Bool(dry_run)),
            (
                "matchedEvents",
                Json::Number(plan.matched_events.len() as f64),
            ),
            ("files", Json::Array(items)),
        ]);
        Ok(format!("{}\n", out.write(0)))
    } else {
        let verb = if dry_run {
            "dry-run revert"
        } else {
            "reverted"
        };
        let mut out = format!(
            "{verb}: {} file(s), {} conflict(s) skipped\n",
            applied_files.len(),
            conflict_files.len()
        );
        for f in &applied_files {
            out.push_str(&format!("  applied: {f}\n"));
        }
        for f in &conflict_files {
            out.push_str(&format!("  conflict (use --take {f} to force): {f}\n"));
        }
        Ok(out)
    }
}

fn resolve_single_event<'a>(events: &'a [HistoryEvent], spec: &str) -> Result<&'a HistoryEvent> {
    if let Some(idx_str) = spec.strip_prefix('@')
        && let Ok(idx) = idx_str.parse::<usize>()
    {
        return events
            .get(idx)
            .ok_or_else(|| CliError::not_found(format!("历史索引超出范围：@{idx}")));
    }
    let matches: Vec<&HistoryEvent> = events.iter().filter(|e| e.id.starts_with(spec)).collect();
    match matches.as_slice() {
        [] => Err(CliError::not_found(format!("未找到历史事件：{spec}"))),
        [one] => Ok(*one),
        many => Err(CliError::usage(format!(
            "事件前缀 {spec} 不唯一（匹配到 {} 条）",
            many.len()
        ))),
    }
}

fn format_unified_hunks(before: &str, after: &str) -> String {
    let before_lines: Vec<&str> = before.lines().collect();
    let after_lines: Vec<&str> = after.lines().collect();
    let hunks = line_hunks(before, after);
    if hunks.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for h in hunks {
        out.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            h.old.start + 1,
            h.old.len(),
            h.new.start + 1,
            h.new.len()
        ));
        for line in before_lines.get(h.old.clone()).unwrap_or(&[]) {
            out.push_str(&format!("-{line}\n"));
        }
        for line in after_lines.get(h.new.clone()).unwrap_or(&[]) {
            out.push_str(&format!("+{line}\n"));
        }
    }
    out
}
