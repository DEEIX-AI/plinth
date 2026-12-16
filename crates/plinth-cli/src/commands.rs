//! `plinth-cli` 子命令实现：工作区管理、安全读写、归属追踪与 Agent Hook。

use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ignore::WalkBuilder;
use plinth_config::{
    AttributionDocument, HistoryMeta, Json, WORKSPACE_DIR, WorkspaceHistory, WorkspaceLayout,
    WorkspaceLock,
};
use plinth_core::attribution::{AttributionMap, AttributionSpan, ContributorKind};
use plinth_core::diff::line_hunks;

use crate::disk::preserve_document_format;
use crate::identity::{ExplicitIdentity, HookPayload, resolve_identity};
use crate::outline::extract_headings;
use crate::workspace_fs::{
    read_optional_regular_utf8, read_regular_utf8, resolve_workspace_dir, resolve_workspace_file,
    write_confined_bytes,
};

/// 内置 Agent 使用指南（唯一来源为仓库根目录 `skills/plinth/SKILL.md`）。
pub const GUIDE: &str = include_str!("../../../skills/plinth/SKILL.md");

/// 分类退出码：按 Agent 友好的约定区分错误类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitCode {
    /// 成功。
    Ok = 0,
    /// I/O 或内部错误。
    Other = 1,
    /// 参数用法错误。
    Usage = 2,
    /// 目标文件或工作区不存在。
    NotFound = 3,
    /// 版本冲突（`--expect-rev` 不匹配）。
    Conflict = 4,
}

/// 命令执行失败的结构化错误信息。
#[derive(Debug)]
pub struct CliError {
    pub code: &'static str,
    pub message: String,
    pub hint: Option<&'static str>,
    pub exit: ExitCode,
}

impl CliError {
    pub fn usage(message: impl Into<String>) -> Self {
        Self {
            code: "usage",
            message: message.into(),
            hint: Some("运行 `plinth-cli --help` 查看命令用法"),
            exit: ExitCode::Usage,
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self {
            code: "not_found",
            message: message.into(),
            hint: None,
            exit: ExitCode::NotFound,
        }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self {
            code: "conflict",
            message: message.into(),
            hint: Some("请重新读取文件获取最新 rev 后再重试"),
            exit: ExitCode::Conflict,
        }
    }

    pub fn io(err: std::io::Error) -> Self {
        let exit = if err.kind() == std::io::ErrorKind::NotFound {
            ExitCode::NotFound
        } else {
            ExitCode::Other
        };
        let code = if exit == ExitCode::NotFound {
            "not_found"
        } else {
            "io"
        };
        Self {
            code,
            message: err.to_string(),
            hint: None,
            exit,
        }
    }
}

pub type Result<T> = std::result::Result<T, CliError>;

/// 全局选项。
pub struct GlobalOpts {
    pub workspace: PathBuf,
    pub json: bool,
}

/// 解析全局开关并执行子命令，返回面向 stdout 的文本。
pub fn run(args: &[String]) -> Result<String> {
    let mut workspace: Option<PathBuf> = None;
    let mut json = false;
    let mut rest = Vec::new();
    let mut i = 0;

    while i < args.len() {
        let arg = &args[i];
        if arg == "--" {
            rest.extend(args[i + 1..].iter().cloned());
            break;
        }
        match arg.as_str() {
            "--json" => json = true,
            "--workspace" | "-C" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| CliError::usage("--workspace 需要目录路径"))?;
                workspace = Some(PathBuf::from(val));
            }
            s if s.starts_with("--workspace=") => {
                workspace = Some(PathBuf::from(&s["--workspace=".len()..]));
            }
            "-h" | "--help" => return Ok(help_text()),
            "-v" | "--version" => {
                return Ok(format!("plinth-cli {}\n", env!("CARGO_PKG_VERSION")));
            }
            flag if takes_subcommand_value(flag) => {
                rest.push(arg.clone());
                if let Some(val) = args.get(i + 1) {
                    i += 1;
                    rest.push(val.clone());
                }
            }
            _ => rest.push(arg.clone()),
        }
        i += 1;
    }

    let root = match workspace {
        Some(path) => path,
        None => std::env::current_dir().map_err(CliError::io)?,
    };
    if !root.is_dir() {
        return Err(CliError::not_found(format!(
            "工作区目录不存在：{}",
            root.display()
        )));
    }
    let opts = GlobalOpts {
        workspace: root,
        json,
    };

    let Some(cmd) = rest.first().map(String::as_str) else {
        return Ok(help_text());
    };
    let tail = &rest[1..];

    match cmd {
        "init" => cmd_init(&opts, tail),
        "ls" => cmd_ls(&opts, tail),
        "outline" => cmd_outline(&opts, tail),
        "read" => cmd_read(&opts, tail),
        "write" => cmd_write(&opts, tail),
        "attr" => cmd_attr(&opts, tail),
        "config" => crate::config_cmd::run(&opts, tail),
        "open" => crate::open_cmd::run(&opts, tail),
        "history" => crate::history_cmd::run(&opts, tail),
        "props" => crate::props_cmd::run(&opts, tail),
        "mv" => crate::mv_cmd::run(&opts, tail),
        "guide" => Ok(GUIDE.to_owned()),
        "help" => Ok(help_text()),
        other => Err(CliError::usage(format!("未知子命令：{other}"))),
    }
}

fn cmd_init(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    if !args.is_empty() {
        return Err(CliError::usage("`plinth-cli init` 不接受额外位置参数"));
    }
    let layout = WorkspaceLayout::new(&opts.workspace);
    let _lock = acquire_workspace_lock(&layout)?;
    layout.ensure_initialized().map_err(CliError::io)?;

    if opts.json {
        let out = Json::object([
            (
                "workspace",
                Json::String(layout.root().display().to_string()),
            ),
            ("workspaceId", Json::String(layout.workspace_id())),
            (
                "plinthDir",
                Json::String(layout.plinth_dir().display().to_string()),
            ),
        ]);
        Ok(format!("{}\n", out.write(0)))
    } else {
        Ok(format!(
            "initialized {} (id: {})\n",
            layout.plinth_dir().display(),
            layout.workspace_id()
        ))
    }
}

fn cmd_ls(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    if args.len() > 1 {
        return Err(CliError::usage(
            "`plinth-cli ls [SUBDIR]` 最多接受一个子目录参数",
        ));
    }
    let layout = WorkspaceLayout::new(&opts.workspace);
    let base = match args.first() {
        Some(sub) => resolve_workspace_dir(&layout, sub)?.1,
        None => layout.root().to_path_buf(),
    };

    let mut entries = Vec::new();
    let walker = WalkBuilder::new(&base)
        .hidden(false)
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            name != WORKSPACE_DIR && name != ".git"
        })
        .build();

    for item in walker {
        let Ok(entry) = item else { continue };
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path();
        if !is_markdown_path(path) {
            continue;
        }
        let Some(norm) = layout.normalize_relative(path) else {
            continue;
        };
        let Ok(text) = read_regular_utf8(path, &norm) else {
            continue;
        };
        let rev = AttributionMap::fingerprint(&text);
        entries.push((norm, text.len(), text.chars().count(), rev));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    if opts.json {
        let items = entries
            .iter()
            .map(|(path, bytes, chars, rev)| {
                Json::object([
                    ("file", Json::String(path.clone())),
                    ("bytes", Json::Number(*bytes as f64)),
                    ("chars", Json::Number(*chars as f64)),
                    ("rev", Json::String(rev.clone())),
                ])
            })
            .collect();
        let out = Json::object([("files", Json::Array(items))]);
        Ok(format!("{}\n", out.write(0)))
    } else if entries.is_empty() {
        Ok(String::new())
    } else {
        let mut out = String::new();
        for (path, bytes, _, rev) in entries {
            out.push_str(&format!("{path}\trev:{rev}\t{bytes}B\n"));
        }
        Ok(out)
    }
}

fn cmd_outline(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    if args.len() != 1 {
        return Err(CliError::usage("用法：plinth-cli outline <FILE>"));
    }
    let layout = WorkspaceLayout::new(&opts.workspace);
    let (norm, disk_path) = resolve_workspace_file(&layout, &args[0])?;
    let text = read_existing_utf8(&disk_path, &norm)?;
    let rev = AttributionMap::fingerprint(&text);
    let headings = extract_headings(&text);

    if opts.json {
        let items = headings
            .iter()
            .map(|h| {
                Json::object([
                    ("level", Json::Number(f64::from(h.level))),
                    ("line", Json::Number(h.line as f64)),
                    ("text", Json::String(h.text.clone())),
                ])
            })
            .collect();
        let out = Json::object([
            ("file", Json::String(norm)),
            ("rev", Json::String(rev)),
            ("lines", Json::Number(count_lines(&text) as f64)),
            ("chars", Json::Number(text.chars().count() as f64)),
            ("headings", Json::Array(items)),
        ]);
        Ok(format!("{}\n", out.write(0)))
    } else {
        let mut out = format!(
            "{norm}\trev:{rev}\tlines:{}\tchars:{}\n",
            count_lines(&text),
            text.chars().count()
        );
        for h in headings {
            out.push_str(&format!(
                "L{}\t{} {}\n",
                h.line,
                "#".repeat(usize::from(h.level)),
                h.text
            ));
        }
        Ok(out)
    }
}

fn cmd_read(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let mut file_arg: Option<String> = None;
    let mut lines_spec: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--lines" => {
                i += 1;
                lines_spec = Some(
                    args.get(i)
                        .ok_or_else(|| CliError::usage("--lines 需要形如 START-END 的参数"))?
                        .clone(),
                );
            }
            s if s.starts_with("--lines=") => {
                lines_spec = Some(s["--lines=".len()..].to_owned());
            }
            s if s.starts_with('-') => {
                return Err(CliError::usage(format!("read 不支持参数：{s}")));
            }
            pos => {
                if file_arg.is_some() {
                    return Err(CliError::usage("read 只能指定一个目标文件"));
                }
                file_arg = Some(pos.to_owned());
            }
        }
        i += 1;
    }

    let file = file_arg
        .ok_or_else(|| CliError::usage("用法：plinth-cli read <FILE> [--lines START-END]"))?;
    let layout = WorkspaceLayout::new(&opts.workspace);
    let (norm, disk_path) = resolve_workspace_file(&layout, &file)?;
    let full_text = read_existing_utf8(&disk_path, &norm)?;
    let rev = AttributionMap::fingerprint(&full_text);

    let (shown_text, line_range) = match lines_spec.as_deref() {
        Some(spec) => {
            let (start_line, end_line) = parse_line_bounds(spec)?;
            let slice = slice_lines(&full_text, start_line, end_line);
            (slice, Some((start_line, end_line)))
        }
        None => (full_text.clone(), None),
    };

    if opts.json {
        let mut fields = vec![
            ("file", Json::String(norm)),
            ("rev", Json::String(rev)),
            ("chars", Json::Number(full_text.chars().count() as f64)),
            ("content", Json::String(shown_text)),
        ];
        if let Some((start, end)) = line_range {
            fields.push((
                "lines",
                Json::object([
                    ("start", Json::Number(start as f64)),
                    ("end", end.map_or(Json::Null, |e| Json::Number(e as f64))),
                ]),
            ));
        }
        Ok(format!("{}\n", Json::object(fields).write(0)))
    } else {
        Ok(format!("# {norm} (rev:{rev})\n{shown_text}"))
    }
}

fn cmd_write(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let mut file_arg: Option<String> = None;
    let mut text_arg: Option<String> = None;
    let mut from_path: Option<String> = None;
    let mut use_stdin = false;
    let mut expect_rev: Option<String> = None;
    let mut dry_run = false;
    let mut source_arg: Option<String> = None;
    let mut agent_arg: Option<String> = None;
    let mut model_arg: Option<String> = None;
    let mut vendor_arg: Option<String> = None;
    let mut conv_arg: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--stdin" => use_stdin = true,
            "--dry-run" => dry_run = true,
            "--text" => text_arg = Some(next_value(args, &mut i, "--text")?),
            "--from" => from_path = Some(next_value(args, &mut i, "--from")?),
            "--expect-rev" => expect_rev = Some(next_value(args, &mut i, "--expect-rev")?),
            "--source" => source_arg = Some(next_value(args, &mut i, "--source")?),
            "--agent" => agent_arg = Some(next_value(args, &mut i, "--agent")?),
            "--model" => model_arg = Some(next_value(args, &mut i, "--model")?),
            "--vendor" => vendor_arg = Some(next_value(args, &mut i, "--vendor")?),
            "--conversation" => conv_arg = Some(next_value(args, &mut i, "--conversation")?),
            s if s.starts_with('-') => {
                return Err(CliError::usage(format!("write 不支持参数：{s}")));
            }
            pos => {
                if file_arg.is_some() {
                    return Err(CliError::usage("write 只能指定一个目标文件"));
                }
                file_arg = Some(pos.to_owned());
            }
        }
        i += 1;
    }

    let file = file_arg.ok_or_else(|| {
        CliError::usage(
            "用法：plinth-cli write <FILE> (--text STR | --stdin | --from PATH) [--expect-rev REV] [--dry-run]",
        )
    })?;
    let explicit_source = match source_arg.as_deref() {
        None => None,
        Some("human") => Some(None),
        Some(other) => {
            let kind = ContributorKind::parse(other)
                .ok_or_else(|| CliError::usage(format!("无效的 --source：{other}")))?;
            Some(Some(kind))
        }
    };
    let new_text = load_input_text(text_arg, use_stdin, from_path)?;

    let layout = WorkspaceLayout::new(&opts.workspace);
    let _ = resolve_workspace_file(&layout, &file)?;

    let _lock = acquire_workspace_lock(&layout)?;
    let (norm, disk_path) = resolve_workspace_file(&layout, &file)?;
    let old_text = read_optional_regular_utf8(&disk_path, &norm)?;
    let old_rev = old_text.as_deref().map(AttributionMap::fingerprint);
    if let Some(expected) = expect_rev.as_deref()
        && old_rev.as_deref() != Some(expected)
    {
        return Err(CliError::conflict(format!(
            "文件 {norm} 的版本不匹配：期望 {expected}，当前为 {}",
            old_rev.as_deref().unwrap_or("<missing>")
        )));
    }

    let old_str = old_text.as_deref().unwrap_or("");
    let final_text = preserve_document_format(old_text.as_deref(), &new_text);
    let hunks = line_hunks(old_str, &final_text);
    let new_rev = AttributionMap::fingerprint(&final_text);

    if dry_run {
        if opts.json {
            let hunk_items = hunks
                .iter()
                .map(|h| {
                    Json::object([
                        ("oldStart", Json::Number((h.old.start + 1) as f64)),
                        ("oldEnd", Json::Number(h.old.end as f64)),
                        ("newStart", Json::Number((h.new.start + 1) as f64)),
                        ("newEnd", Json::Number(h.new.end as f64)),
                    ])
                })
                .collect();
            let out = Json::object([
                ("file", Json::String(norm)),
                ("dryRun", Json::Bool(true)),
                ("rev", Json::String(new_rev)),
                ("hunks", Json::Array(hunk_items)),
            ]);
            return Ok(format!("{}\n", out.write(0)));
        }
        return Ok(format!(
            "dry-run {norm}: {} hunk(s), new rev:{new_rev}\n",
            hunks.len()
        ));
    }

    write_confined_bytes(&layout, &file, &disk_path, &norm, final_text.as_bytes())?;

    let track_attribution = crate::config_cmd::attribution_enabled_for_workspace(&opts.workspace);
    let identity = explicit_source
        .unwrap_or(Some(ContributorKind::Ai))
        .map(|kind| {
            resolve_identity(
                kind,
                ExplicitIdentity {
                    agent: agent_arg.as_deref(),
                    model: model_arg.as_deref(),
                    vendor: vendor_arg.as_deref(),
                    conversation_id: conv_arg.as_deref(),
                    harness: None,
                },
                None,
            )
        });
    let tracked_spans = if track_attribution {
        let ai_identity = identity
            .as_ref()
            .filter(|id| explicit_source.is_some() || id.detected_ai_agent);
        let existing =
            AttributionDocument::load_for_file(&layout, &norm, old_str).map(|doc| doc.map);
        let updated = if let Some(identity) = ai_identity {
            let mut map = existing.unwrap_or_default();
            map.record_external_diff(
                old_str,
                &final_text,
                identity.contributor.clone(),
                identity.conversation_id.clone(),
                Some(now_utc_iso8601()),
            );
            Some(map)
        } else {
            existing.map(|mut map| {
                map.remap_from_baseline(old_str, &final_text);
                map
            })
        };
        let spans = if let Some(map) = updated {
            AttributionDocument::save_for_file(&layout, &norm, &final_text, &map).map_err(
                |error| {
                    let mut failure = CliError::io(error);
                    failure.message = format!(
                        "文件 {norm} 已写入（rev:{new_rev}），但归属记录保存失败：{}",
                        failure.message
                    );
                    failure
                },
            )?;
            map.spans().len()
        } else {
            0
        };

        let hist_meta = match identity {
            Some(ref id) if explicit_source.is_some() || id.detected_ai_agent => {
                id.to_history_meta(false, None)
            }
            _ => {
                let mut m = HistoryMeta::human();
                m.batch_id = identity.and_then(|id| id.conversation_id);
                m
            }
        };
        let _ = WorkspaceHistory::record_edit(
            &layout,
            &norm,
            old_text.as_deref(),
            Some(&final_text),
            hist_meta,
        );
        spans
    } else {
        0
    };

    if opts.json {
        let out = Json::object([
            ("file", Json::String(norm)),
            ("rev", Json::String(new_rev)),
            ("hunks", Json::Number(hunks.len() as f64)),
            ("spans", Json::Number(tracked_spans as f64)),
        ]);
        Ok(format!("{}\n", out.write(0)))
    } else {
        Ok(format!(
            "wrote {norm} (rev:{new_rev}, hunks:{}, spans:{tracked_spans})\n",
            hunks.len()
        ))
    }
}

fn cmd_attr(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err(CliError::usage(
            "用法：plinth-cli attr <status|mark|record|clear|hook> ...",
        ));
    };
    let tail = &args[1..];
    match sub {
        "status" => cmd_attr_status(opts, tail),
        "mark" => cmd_attr_mark(opts, tail),
        "record" => cmd_attr_record(opts, tail),
        "clear" => cmd_attr_clear(opts, tail),
        "hook" => cmd_attr_hook(opts, tail),
        other => Err(CliError::usage(format!("未知 attr 子命令：{other}"))),
    }
}

fn cmd_attr_status(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    if args.len() != 1 {
        return Err(CliError::usage("用法：plinth-cli attr status <FILE>"));
    }
    let layout = WorkspaceLayout::new(&opts.workspace);
    let (norm, disk_path) = resolve_workspace_file(&layout, &args[0])?;
    let text = read_existing_utf8(&disk_path, &norm)?;
    let total_chars = text.chars().count();
    let doc = AttributionDocument::load_for_file(&layout, &norm, &text).unwrap_or_else(|| {
        AttributionDocument::new(norm.clone(), &text, AttributionMap::default())
    });
    let stats = doc.map.stats(total_chars);

    if opts.json {
        let sidecar_json = doc.to_json();
        let mut root = sidecar_json.as_object().cloned().unwrap_or_default();
        root.insert(
            "stats".to_owned(),
            Json::object([
                ("aiChars", Json::Number(stats.ai_chars as f64)),
                ("quoteChars", Json::Number(stats.quote_chars as f64)),
                ("mixedChars", Json::Number(stats.mixed_chars as f64)),
                ("humanChars", Json::Number(stats.human_chars as f64)),
                ("totalChars", Json::Number(stats.total_chars as f64)),
                ("spanCount", Json::Number(stats.span_count as f64)),
            ]),
        );
        Ok(format!("{}\n", Json::Object(root).write(0)))
    } else {
        let mut out = format!(
            "{norm}\ttotal:{}\tai:{}\tquote:{}\thuman:{}\tspans:{}\n",
            stats.total_chars,
            stats.ai_chars,
            stats.quote_chars,
            stats.human_chars,
            stats.span_count
        );
        for span in doc.map.spans() {
            out.push_str(&format!("  {}\n", format_span_summary(span)));
        }
        Ok(out)
    }
}

fn cmd_attr_mark(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let mut file_arg: Option<String> = None;
    let mut lines_spec: Option<String> = None;
    let mut chars_spec: Option<String> = None;
    let mut all = false;
    let mut source_arg = "ai".to_owned();
    let mut agent_arg: Option<String> = None;
    let mut model_arg: Option<String> = None;
    let mut vendor_arg: Option<String> = None;
    let mut conv_arg: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--all" => all = true,
            "--lines" => lines_spec = Some(next_value(args, &mut i, "--lines")?),
            "--chars" => chars_spec = Some(next_value(args, &mut i, "--chars")?),
            "--source" => source_arg = next_value(args, &mut i, "--source")?,
            "--agent" => agent_arg = Some(next_value(args, &mut i, "--agent")?),
            "--model" => model_arg = Some(next_value(args, &mut i, "--model")?),
            "--vendor" => vendor_arg = Some(next_value(args, &mut i, "--vendor")?),
            "--conversation" => conv_arg = Some(next_value(args, &mut i, "--conversation")?),
            s if s.starts_with('-') => {
                return Err(CliError::usage(format!("attr mark 不支持参数：{s}")));
            }
            pos => {
                if file_arg.is_some() {
                    return Err(CliError::usage("attr mark 只能指定一个文件"));
                }
                file_arg = Some(pos.to_owned());
            }
        }
        i += 1;
    }

    let file = file_arg.ok_or_else(|| {
        CliError::usage(
            "用法：plinth-cli attr mark <FILE> (--lines START-END | --chars START-END | --all)",
        )
    })?;
    let kind = ContributorKind::parse(&source_arg)
        .ok_or_else(|| CliError::usage(format!("无效的 --source：{source_arg}")))?;

    let layout = WorkspaceLayout::new(&opts.workspace);
    let (norm, disk_path) = resolve_workspace_file(&layout, &file)?;
    let _lock = acquire_workspace_lock(&layout)?;
    let text = read_existing_utf8(&disk_path, &norm)?;
    let range = resolve_char_range(&text, lines_spec.as_deref(), chars_spec.as_deref(), all)?;

    let id = resolve_identity(
        kind,
        ExplicitIdentity {
            agent: agent_arg.as_deref(),
            model: model_arg.as_deref(),
            vendor: vendor_arg.as_deref(),
            conversation_id: conv_arg.as_deref(),
            harness: None,
        },
        None,
    );
    let mut map = AttributionDocument::load_for_file(&layout, &norm, &text)
        .map_or_else(AttributionMap::default, |d| d.map);
    map.mark_range(
        range.clone(),
        id.contributor,
        id.conversation_id,
        Some(now_utc_iso8601()),
        Some(&text),
    );
    AttributionDocument::save_for_file(&layout, &norm, &text, &map).map_err(CliError::io)?;

    if opts.json {
        let out = Json::object([
            ("file", Json::String(norm)),
            ("markedStart", Json::Number(range.start as f64)),
            ("markedEnd", Json::Number(range.end as f64)),
            ("spans", Json::Number(map.spans().len() as f64)),
        ]);
        Ok(format!("{}\n", out.write(0)))
    } else {
        Ok(format!(
            "marked {norm} [{}..{}) (spans:{})\n",
            range.start,
            range.end,
            map.spans().len()
        ))
    }
}

fn cmd_attr_record(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let mut file_arg: Option<String> = None;
    let mut before_path: Option<String> = None;
    let mut source_arg = "ai".to_owned();
    let mut agent_arg: Option<String> = None;
    let mut model_arg: Option<String> = None;
    let mut vendor_arg: Option<String> = None;
    let mut conv_arg: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--before" => before_path = Some(next_value(args, &mut i, "--before")?),
            "--source" => source_arg = next_value(args, &mut i, "--source")?,
            "--agent" => agent_arg = Some(next_value(args, &mut i, "--agent")?),
            "--model" => model_arg = Some(next_value(args, &mut i, "--model")?),
            "--vendor" => vendor_arg = Some(next_value(args, &mut i, "--vendor")?),
            "--conversation" => conv_arg = Some(next_value(args, &mut i, "--conversation")?),
            s if s.starts_with('-') => {
                return Err(CliError::usage(format!("attr record 不支持参数：{s}")));
            }
            pos => {
                if file_arg.is_some() {
                    return Err(CliError::usage("attr record 只能指定一个文件"));
                }
                file_arg = Some(pos.to_owned());
            }
        }
        i += 1;
    }

    let file = file_arg.ok_or_else(|| {
        CliError::usage(
            "用法：plinth-cli attr record <FILE> [--before PATH] [--source ai|quote|mixed]",
        )
    })?;
    let kind = ContributorKind::parse(&source_arg)
        .ok_or_else(|| CliError::usage(format!("无效的 --source：{source_arg}")))?;

    let layout = WorkspaceLayout::new(&opts.workspace);
    let (norm, disk_path) = resolve_workspace_file(&layout, &file)?;
    let _lock = acquire_workspace_lock(&layout)?;
    let current_text = read_existing_utf8(&disk_path, &norm)?;

    let baseline = match before_path {
        Some(path) => std::fs::read_to_string(path).map_err(CliError::io)?,
        None => AttributionDocument::load_baseline(&layout, &norm).unwrap_or_default(),
    };

    let id = resolve_identity(
        kind,
        ExplicitIdentity {
            agent: agent_arg.as_deref(),
            model: model_arg.as_deref(),
            vendor: vendor_arg.as_deref(),
            conversation_id: conv_arg.as_deref(),
            harness: None,
        },
        None,
    );

    let mut map = AttributionDocument::load_for_file(&layout, &norm, &baseline)
        .map_or_else(AttributionMap::default, |d| d.map);
    map.record_external_diff(
        &baseline,
        &current_text,
        id.contributor,
        id.conversation_id,
        Some(now_utc_iso8601()),
    );
    AttributionDocument::save_for_file(&layout, &norm, &current_text, &map)
        .map_err(CliError::io)?;

    if opts.json {
        let out = Json::object([
            ("file", Json::String(norm)),
            ("spans", Json::Number(map.spans().len() as f64)),
        ]);
        Ok(format!("{}\n", out.write(0)))
    } else {
        Ok(format!("recorded {norm} (spans:{})\n", map.spans().len()))
    }
}

fn cmd_attr_clear(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let mut file_arg: Option<String> = None;
    let mut lines_spec: Option<String> = None;
    let mut chars_spec: Option<String> = None;
    let mut all = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--all" => all = true,
            "--lines" => lines_spec = Some(next_value(args, &mut i, "--lines")?),
            "--chars" => chars_spec = Some(next_value(args, &mut i, "--chars")?),
            s if s.starts_with('-') => {
                return Err(CliError::usage(format!("attr clear 不支持参数：{s}")));
            }
            pos => {
                if file_arg.is_some() {
                    return Err(CliError::usage("attr clear 只能指定一个文件"));
                }
                file_arg = Some(pos.to_owned());
            }
        }
        i += 1;
    }

    let file = file_arg.ok_or_else(|| {
        CliError::usage(
            "用法：plinth-cli attr clear <FILE> (--lines START-END | --chars START-END | --all)",
        )
    })?;

    let layout = WorkspaceLayout::new(&opts.workspace);
    let (norm, disk_path) = resolve_workspace_file(&layout, &file)?;
    let _lock = acquire_workspace_lock(&layout)?;
    let text = read_existing_utf8(&disk_path, &norm)?;

    let mut map = AttributionDocument::load_for_file(&layout, &norm, &text)
        .map_or_else(AttributionMap::default, |d| d.map);

    if all && lines_spec.is_none() && chars_spec.is_none() {
        map.clear();
    } else {
        let range = resolve_char_range(&text, lines_spec.as_deref(), chars_spec.as_deref(), all)?;
        map.clear_range(range);
    }

    AttributionDocument::save_for_file(&layout, &norm, &text, &map).map_err(CliError::io)?;

    if opts.json {
        let out = Json::object([
            ("file", Json::String(norm)),
            ("spans", Json::Number(map.spans().len() as f64)),
        ]);
        Ok(format!("{}\n", out.write(0)))
    } else {
        Ok(format!("cleared {norm} (spans:{})\n", map.spans().len()))
    }
}

fn cmd_attr_hook(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let mut harness: Option<String> = None;
    let mut event: Option<String> = None;
    let mut i = 0;

    while i < args.len() {
        match args[i].as_str() {
            "--harness" => harness = Some(next_value(args, &mut i, "--harness")?),
            "--event" => event = Some(next_value(args, &mut i, "--event")?),
            s => return Err(CliError::usage(format!("attr hook 不支持参数：{s}"))),
        }
        i += 1;
    }

    let harness = harness
        .map(|h| h.trim().to_owned())
        .filter(|h| !h.is_empty())
        .ok_or_else(|| {
            CliError::usage(
                "用法：plinth-cli attr hook --harness <claude|codex|cursor|NAME> [--event pre|post]",
            )
        })?;

    let mut stdin_buf = String::new();
    std::io::stdin()
        .read_to_string(&mut stdin_buf)
        .map_err(CliError::io)?;
    let Some(payload) = HookPayload::parse_json(&stdin_buf) else {
        return Ok(String::new());
    };

    let phase = match event.as_deref().or(payload.event_name.as_deref()) {
        Some("pre" | "PreToolUse" | "BeforeFileEdit") => HookPhase::Pre,
        Some("post" | "PostToolUse" | "AfterFileEdit") => HookPhase::Post,
        Some(other) => {
            return Err(CliError::usage(format!("无法识别的 hook 事件：{other}")));
        }
        None => {
            return Err(CliError::usage(
                "请指定 --event pre|post 或在 stdin JSON 提供 hook_event_name",
            ));
        }
    };

    let Some(raw_file) = payload.file_path.as_deref() else {
        return Ok(String::new());
    };
    let layout = WorkspaceLayout::new(&opts.workspace);
    if !crate::config_cmd::attribution_enabled_for_workspace(&opts.workspace) {
        return Ok(String::new());
    }
    let Ok((norm, disk_path)) = resolve_workspace_file(&layout, raw_file) else {
        // 工作区外部文件直接安静跳过，绝不报错打断 Agent。
        return Ok(String::new());
    };
    if !is_markdown_path(&disk_path) {
        return Ok(String::new());
    }

    let _lock = match acquire_workspace_lock_with_timeout(&layout, hook_lock_timeout()) {
        Ok(lock) => lock,
        Err(_) => return Ok(String::new()),
    };
    match phase {
        HookPhase::Pre => {
            let Ok(text) = read_optional_regular_utf8(&disk_path, &norm) else {
                return Ok(String::new());
            };
            let text = text.unwrap_or_default();
            AttributionDocument::save_baseline(&layout, &norm, &text).map_err(CliError::io)?;
            if opts.json {
                let out = Json::object([
                    ("event", Json::String("pre".into())),
                    ("file", Json::String(norm)),
                ]);
                Ok(format!("{}\n", out.write(0)))
            } else {
                Ok(String::new())
            }
        }
        HookPhase::Post => {
            let Ok(Some(current_text)) = read_optional_regular_utf8(&disk_path, &norm) else {
                return Ok(String::new());
            };
            let baseline = AttributionDocument::load_baseline(&layout, &norm).unwrap_or_default();
            let id = resolve_identity(
                ContributorKind::Ai,
                ExplicitIdentity {
                    harness: Some(&harness),
                    ..ExplicitIdentity::default()
                },
                Some(&payload),
            );
            let mut map = AttributionDocument::load_for_file(&layout, &norm, &baseline)
                .map_or_else(AttributionMap::default, |d| d.map);
            map.record_external_diff(
                &baseline,
                &current_text,
                id.contributor.clone(),
                id.conversation_id.clone(),
                Some(now_utc_iso8601()),
            );
            AttributionDocument::save_for_file(&layout, &norm, &current_text, &map)
                .map_err(CliError::io)?;
            let _ = WorkspaceHistory::record_edit(
                &layout,
                &norm,
                (!baseline.is_empty()).then_some(baseline.as_str()),
                Some(&current_text),
                id.to_history_meta(false, None),
            );

            if opts.json {
                let out = Json::object([
                    ("event", Json::String("post".into())),
                    ("file", Json::String(norm)),
                    ("spans", Json::Number(map.spans().len() as f64)),
                ]);
                Ok(format!("{}\n", out.write(0)))
            } else {
                Ok(String::new())
            }
        }
    }
}

#[derive(Clone, Copy)]
enum HookPhase {
    Pre,
    Post,
}

fn takes_subcommand_value(flag: &str) -> bool {
    matches!(
        flag,
        "--lines"
            | "--chars"
            | "--text"
            | "--from"
            | "--expect-rev"
            | "--source"
            | "--agent"
            | "--model"
            | "--vendor"
            | "--conversation"
            | "--before"
            | "--harness"
            | "--event"
            | "--section"
            | "--query"
            | "--line"
            | "--col"
            | "--heading"
            | "--match"
            | "--by"
            | "--batch"
            | "--limit"
            | "--take"
            | "--set"
            | "--add"
            | "--remove"
            | "--rename"
            | "--unset"
            | "--type"
    )
}

const DEFAULT_LOCK_TIMEOUT: Duration = Duration::from_secs(10);
const HOOK_LOCK_TIMEOUT: Duration = Duration::from_secs(2);

fn configured_lock_timeout(default: Duration) -> Duration {
    std::env::var("PLINTH_LOCK_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_millis)
        .unwrap_or(default)
}

fn hook_lock_timeout() -> Duration {
    configured_lock_timeout(HOOK_LOCK_TIMEOUT)
}

pub(crate) fn acquire_workspace_lock(layout: &WorkspaceLayout) -> Result<WorkspaceLock> {
    acquire_workspace_lock_with_timeout(layout, configured_lock_timeout(DEFAULT_LOCK_TIMEOUT))
}

fn acquire_workspace_lock_with_timeout(
    layout: &WorkspaceLayout,
    timeout: Duration,
) -> Result<WorkspaceLock> {
    let deadline = Instant::now() + timeout;
    let mut delay = Duration::from_millis(5);
    loop {
        match layout.try_acquire_lock().map_err(CliError::io)? {
            Some(lock) => return Ok(lock),
            None => {
                let now = Instant::now();
                if now >= deadline {
                    return Err(CliError::io(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "timed out waiting for workspace lock",
                    )));
                }
                std::thread::sleep(delay.min(deadline - now));
                delay = (delay * 2).min(Duration::from_millis(50));
            }
        }
    }
}

fn read_existing_utf8(path: &Path, norm: &str) -> Result<String> {
    read_regular_utf8(path, norm)
}

fn load_input_text(
    text_arg: Option<String>,
    use_stdin: bool,
    from_path: Option<String>,
) -> Result<String> {
    let sources =
        usize::from(text_arg.is_some()) + usize::from(use_stdin) + usize::from(from_path.is_some());
    if sources != 1 {
        return Err(CliError::usage(
            "请在 `--text`、`--stdin` 和 `--from` 中恰好选择一种输入来源",
        ));
    }
    if let Some(text) = text_arg {
        if text == "-" {
            return read_stdin();
        }
        return Ok(text);
    }
    if use_stdin {
        return read_stdin();
    }
    let path = from_path.unwrap_or_default();
    std::fs::read_to_string(path).map_err(CliError::io)
}

fn read_stdin() -> Result<String> {
    let mut buf = String::new();
    std::io::stdin()
        .read_to_string(&mut buf)
        .map_err(CliError::io)?;
    Ok(buf)
}

pub(crate) fn next_value(args: &[String], index: &mut usize, flag: &str) -> Result<String> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| CliError::usage(format!("{flag} 需要参数值")))
}

pub(crate) fn is_markdown_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "md" | "markdown"))
}

fn count_lines(text: &str) -> usize {
    if text.is_empty() {
        0
    } else {
        text.lines().count()
    }
}

fn parse_line_bounds(spec: &str) -> Result<(usize, Option<usize>)> {
    if let Some((a, b)) = spec.split_once('-') {
        let start: usize = a
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("非法的起始行号：{spec}")))?;
        if start == 0 {
            return Err(CliError::usage("行号从 1 起"));
        }
        let trimmed_b = b.trim();
        let end = if trimmed_b.is_empty() {
            None
        } else {
            let e: usize = trimmed_b
                .parse()
                .map_err(|_| CliError::usage(format!("非法的结束行号：{spec}")))?;
            if e < start {
                return Err(CliError::usage("结束行号不能小于起始行号"));
            }
            Some(e)
        };
        Ok((start, end))
    } else {
        let line: usize = spec
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("非法的行范围：{spec}")))?;
        if line == 0 {
            return Err(CliError::usage("行号从 1 起"));
        }
        Ok((line, Some(line)))
    }
}

fn slice_lines(text: &str, start_line: usize, end_line: Option<usize>) -> String {
    let mut out = String::new();
    for (idx, line) in text.split_inclusive('\n').enumerate() {
        let no = idx + 1;
        if no < start_line {
            continue;
        }
        if end_line.is_some_and(|end| no > end) {
            break;
        }
        out.push_str(line);
    }
    out
}

fn resolve_char_range(
    text: &str,
    lines_spec: Option<&str>,
    chars_spec: Option<&str>,
    all: bool,
) -> Result<Range<usize>> {
    let total_chars = text.chars().count();
    let mode_count =
        usize::from(lines_spec.is_some()) + usize::from(chars_spec.is_some()) + usize::from(all);
    if mode_count != 1 {
        return Err(CliError::usage(
            "请在 `--lines`、`--chars` 和 `--all` 中恰好选择一种范围",
        ));
    }
    if all {
        return Ok(0..total_chars);
    }
    if let Some(spec) = chars_spec {
        let (a, b) = spec
            .split_once('-')
            .ok_or_else(|| CliError::usage("`--chars` 应写为 START-END（从 0 起左闭右开）"))?;
        let start: usize = a
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("非法的起始字符偏移：{spec}")))?;
        let end: usize = b
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("非法的结束字符偏移：{spec}")))?;
        if start >= end || end > total_chars {
            return Err(CliError::usage(format!(
                "字符偏移超出范围（0..={total_chars}）：{spec}"
            )));
        }
        return Ok(start..end);
    }

    let (start_line, end_line) = parse_line_bounds(lines_spec.unwrap_or_default())?;
    let mut start_char = None;
    let mut end_char = 0usize;
    let mut acc = 0usize;
    for (idx, line) in text.split_inclusive('\n').enumerate() {
        let no = idx + 1;
        let len = line.chars().count();
        if no == start_line {
            start_char = Some(acc);
        }
        if no >= start_line && end_line.is_none_or(|end| no <= end) {
            end_char = acc + len;
        }
        acc += len;
    }
    let start = start_char.ok_or_else(|| CliError::usage("起始行超出文件总行数"))?;
    if start >= end_char {
        return Err(CliError::usage("所选行范围为空"));
    }
    Ok(start..end_char)
}

fn format_span_summary(span: &AttributionSpan) -> String {
    let kind = span.contributor.kind.as_str();
    let agent = span.contributor.agent.as_deref().unwrap_or("-");
    let model = span.contributor.model.as_deref().unwrap_or("-");
    let vendor = span.contributor.vendor.as_deref().unwrap_or("-");
    format!(
        "[{}..{}) {kind} agent={agent} model={model} vendor={vendor}",
        span.start, span.end
    )
}

pub(crate) fn now_utc_iso8601() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}Z")
}

/// Howard Hinnant 算法：将自 1970-01-01 起的天数转为公历年月日。
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + i64::from(m <= 2), m, d)
}

fn help_text() -> String {
    "\
plinth-cli — Plinth 本地 Markdown 工作区与 AI 归属命令行工具

用法:
  plinth-cli [--workspace DIR] [--json] <COMMAND>

命令:
  init                                初始化工作区 `.plinth/` 与默认 `.gitignore`
  ls [SUBDIR]                         列出工作区内的 Markdown 文件及 rev
  outline <FILE>                      提取文档标题大纲与行号
  read <FILE> [--lines START-END]     读取文档正文（或行切片）与 rev
  write <FILE> (--text STR|--stdin|--from PATH)
        [--expect-rev REV] [--dry-run]
        [--source human|ai|quote|mixed] [--agent NAME] [--model ID] [--vendor NAME]
  config path                         输出全局与工作区配置文件路径
  config schema [--section S] [--query KW]
                                      输出或检索 config.json JSON Schema
  config get [KEY]                    读取配置项当前值与默认值
  config set <KEY> <VAL> [--dry-run]  校验并修改配置项（桌面端热重载生效）
  config unset <KEY> [--dry-run]      移除配置项恢复默认值
  open <FILE>[:LINE[:COL]] [--line N] [--col N] [--heading TEXT] [--match TEXT] [--dry-run]
                                      拉起桌面端打开文件并跳转到指定位置
  history log [FILE] [--by WHO] [--batch ID] [--limit N]
                                      查看工作区轻量版本历史（含作者与批次）
  history show <EVENT_ID|@0>          查看某次历史改动的行级差异
  history diff <FILE> [FROM [TO]]     比较文件两个历史版本或当前工作区差异
  history blame <FILE>                查看文件逐行最后修改者与模型
  history revert (<EVENT_ID|@0> | --batch ID) [--take FILE]... [--dry-run]
                                      按事件或 Agent 批次撤回改动（自动三方合并）
  props <FILE> [--set K=V]... [--type K=T]... [--add K=ITEM]... [--remove K=ITEM]... [--rename OLD=NEW]... [--unset K]... [--expect-rev REV] [--dry-run]
                                      无损读写 YAML Front Matter 属性
  mv <SRC> <DST> [--no-update-links] [--dry-run]
                                      移动/重命名文档并自动修补全库双链与相对链接
  attr status <FILE>                  查看文档 AI 归属统计与区间
  attr mark <FILE> (--lines|--chars|--all) [--source ai|quote|mixed] [--agent ...] [--model ...]
  attr record <FILE> [--before PATH] [--source ai|quote|mixed] [--agent ...] [--model ...]
  attr clear <FILE> (--lines|--chars|--all)
  attr hook --harness <claude|codex|cursor|NAME> [--event pre|post]
  plugin --help                       创建、校验、打包、安装、列出和移除本地插件
  theme check DIR                     校验主题清单、对比度与字体文件
  theme init DIR --id ID --name NAME [--scheme light|dark|auto]
  theme list                          列出内置和已安装的主题
  import <SOURCE> --to <DEST> [--format auto|notion|feishu|docx|markdown|html|epub] [--localize-images]
                                      批量迁移文档到新目录并生成 import-report.md
  guide                               输出面向外部 Agent 的使用指南 (SKILL.md)

退出码:
  0 成功  1 I/O或内部错误  2 用法错误  3 找不到目标  4 版本冲突 (--expect-rev)
"
    .to_owned()
}
