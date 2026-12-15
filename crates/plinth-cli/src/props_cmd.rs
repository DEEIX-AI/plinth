//! `plinth-cli props`：复用 `plinth-markdown` 属性引擎无损读写 YAML Front Matter。

use plinth_config::{AttributionDocument, Json, WorkspaceHistory, WorkspaceLayout};
use plinth_core::attribution::{AttributionMap, ContributorKind};
use plinth_core::diff::line_hunks;
use plinth_preview::markdown::properties::{
    Header, Kind, convert_node, date_parts, datetime_parts, header, key_patch, list_input,
    list_items, source_range, upsert_patch, wikilink_target,
};

use crate::commands::{
    CliError, GlobalOpts, Result, acquire_workspace_lock, next_value, now_utc_iso8601,
};
use crate::identity::{ExplicitIdentity, resolve_identity};
use crate::workspace_fs::{read_regular_utf8, resolve_workspace_file, write_confined_bytes};

enum PropOp {
    Set { key: String, val: String },
    Type { key: String, kind: Kind },
    Add { key: String, items: Vec<String> },
    Remove { key: String, items: Vec<String> },
    Rename { old: String, new: String },
    Unset { key: String },
}

pub fn run(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let mut file_arg: Option<String> = None;
    let mut expect_rev: Option<String> = None;
    let mut dry_run = false;
    let mut ops: Vec<PropOp> = Vec::new();
    let mut source_arg: Option<String> = None;
    let mut agent_arg: Option<String> = None;
    let mut model_arg: Option<String> = None;
    let mut vendor_arg: Option<String> = None;
    let mut conv_arg: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--dry-run" => dry_run = true,
            "--expect-rev" => expect_rev = Some(next_value(args, &mut i, "--expect-rev")?),
            "--source" => source_arg = Some(next_value(args, &mut i, "--source")?),
            "--agent" => agent_arg = Some(next_value(args, &mut i, "--agent")?),
            "--model" => model_arg = Some(next_value(args, &mut i, "--model")?),
            "--vendor" => vendor_arg = Some(next_value(args, &mut i, "--vendor")?),
            "--conversation" => conv_arg = Some(next_value(args, &mut i, "--conversation")?),
            "--set" => {
                let raw = next_value(args, &mut i, "--set")?;
                let (k, v) = split_kv(&raw, "--set")?;
                ops.push(PropOp::Set { key: k, val: v });
            }
            "--type" => {
                let raw = next_value(args, &mut i, "--type")?;
                let (k, t) = split_kv(&raw, "--type")?;
                let kind = Kind::from_id(t.trim())
                    .ok_or_else(|| CliError::usage(format!("不支持的属性类型：{t}")))?;
                ops.push(PropOp::Type { key: k, kind });
            }
            "--add" => {
                let raw = next_value(args, &mut i, "--add")?;
                let (k, v) = split_kv(&raw, "--add")?;
                let items = split_list_items(&v);
                ops.push(PropOp::Add { key: k, items });
            }
            "--remove" => {
                let raw = next_value(args, &mut i, "--remove")?;
                let (k, v) = split_kv(&raw, "--remove")?;
                let items = split_list_items(&v);
                ops.push(PropOp::Remove { key: k, items });
            }
            "--rename" => {
                let raw = next_value(args, &mut i, "--rename")?;
                let (old, new) = split_kv(&raw, "--rename")?;
                ops.push(PropOp::Rename { old, new });
            }
            "--unset" => {
                let key = next_value(args, &mut i, "--unset")?;
                ops.push(PropOp::Unset { key });
            }
            s if s.starts_with('-') => {
                return Err(CliError::usage(format!("props 不支持参数：{s}")));
            }
            pos => {
                if file_arg.is_some() {
                    return Err(CliError::usage("props 只能指定一个目标文件"));
                }
                file_arg = Some(pos.to_owned());
            }
        }
        i += 1;
    }

    let file = file_arg.ok_or_else(|| {
        CliError::usage(
            "用法：plinth-cli props <FILE> [--set K=V]... [--type K=T]... [--add K=ITEM]... [--remove K=ITEM]... [--rename OLD=NEW]... [--unset K]... [--expect-rev REV] [--dry-run]",
        )
    })?;

    let layout = WorkspaceLayout::new(&opts.workspace);
    let _lock = if ops.is_empty() || dry_run {
        None
    } else {
        Some(acquire_workspace_lock(&layout)?)
    };
    let (norm, disk_path) = resolve_workspace_file(&layout, &file)?;
    let old_text = read_regular_utf8(&disk_path, &norm)?;
    let old_rev = AttributionMap::fingerprint(&old_text);

    if let Some(expected) = expect_rev.as_deref()
        && old_rev != expected
    {
        return Err(CliError::conflict(format!(
            "文件 {norm} 的版本不匹配：期望 {expected}，当前为 {old_rev}"
        )));
    }

    if ops.is_empty() {
        return render_props_output(opts, &norm, &old_rev, &old_text, None);
    }

    let mut next_text = old_text.clone();
    for op in &ops {
        apply_op(&mut next_text, op)?;
    }

    let hunks = line_hunks(&old_text, &next_text);
    let new_rev = AttributionMap::fingerprint(&next_text);

    if !dry_run
        && next_text != old_text
        && crate::config_cmd::attribution_enabled_for_workspace(&opts.workspace)
    {
        let explicit_source = match source_arg.as_deref() {
            None => None,
            Some("human") => Some(None),
            Some(other) => {
                let kind = ContributorKind::parse(other)
                    .ok_or_else(|| CliError::usage(format!("无效的 --source：{other}")))?;
                Some(Some(kind))
            }
        };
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

        let ai_identity = identity
            .as_ref()
            .filter(|id| explicit_source.is_some() || id.detected_ai_agent);
        let existing = AttributionDocument::load_for_file(&layout, &norm, &old_text).map(|d| d.map);
        if let Some(id) = ai_identity {
            let mut map = existing.unwrap_or_default();
            map.record_external_diff(
                &old_text,
                &next_text,
                id.contributor.clone(),
                id.conversation_id.clone(),
                Some(now_utc_iso8601()),
            );
            let _ = AttributionDocument::save_for_file(&layout, &norm, &next_text, &map);
        } else if let Some(mut map) = existing {
            map.remap_from_baseline(&old_text, &next_text);
            let _ = AttributionDocument::save_for_file(&layout, &norm, &next_text, &map);
        }

        let meta = match identity {
            Some(ref id) if explicit_source.is_some() || id.detected_ai_agent => {
                id.to_history_meta(false, None)
            }
            _ => {
                let mut m = plinth_config::HistoryMeta::human();
                m.batch_id = identity.and_then(|id| id.conversation_id);
                m
            }
        };
        let _ =
            WorkspaceHistory::record_edit(&layout, &norm, Some(&old_text), Some(&next_text), meta);
    }

    if !dry_run && next_text != old_text {
        write_confined_bytes(&layout, &file, &disk_path, &norm, next_text.as_bytes())?;
    }

    render_props_output(
        opts,
        &norm,
        &new_rev,
        &next_text,
        Some((dry_run, hunks.len())),
    )
}

fn render_props_output(
    opts: &GlobalOpts,
    norm: &str,
    rev: &str,
    text: &str,
    write_info: Option<(bool, usize)>,
) -> Result<String> {
    let parsed = header(text);
    let fields = match &parsed {
        Header::Absent => Vec::new(),
        Header::Valid { fields, .. } => fields.clone(),
        Header::Unsupported => {
            return Err(CliError::usage(format!(
                "文件 {norm} 顶部的 YAML Front Matter 格式不受支持或已损坏"
            )));
        }
    };

    if opts.json {
        let prop_items = fields
            .iter()
            .map(|f| {
                let val_json = match f.kind {
                    Kind::List | Kind::MultiSelect => {
                        let items = list_items(&f.input).unwrap_or_default();
                        Json::Array(items.into_iter().map(Json::String).collect())
                    }
                    Kind::Checkbox => match f.input.as_str() {
                        "true" => Json::Bool(true),
                        "false" => Json::Bool(false),
                        _ => Json::String(f.input.clone()),
                    },
                    Kind::Number => f
                        .input
                        .parse::<f64>()
                        .ok()
                        .filter(|n| n.is_finite())
                        .map_or_else(|| Json::String(f.input.clone()), Json::Number),
                    _ if f.input.is_empty()
                        && matches!(
                            f.value,
                            plinth_preview::markdown::properties::YamlNode::Null
                        ) =>
                    {
                        Json::Null
                    }
                    _ => Json::String(f.input.clone()),
                };
                Json::object([
                    ("name", Json::String(f.name.clone())),
                    ("type", Json::String(f.kind.id().to_owned())),
                    ("value", val_json),
                    ("editable", Json::Bool(f.editable)),
                ])
            })
            .collect();
        let mut pairs = vec![
            ("file", Json::String(norm.to_owned())),
            ("rev", Json::String(rev.to_owned())),
            ("properties", Json::Array(prop_items)),
        ];
        if let Some((dry_run, hunks)) = write_info {
            pairs.push(("dryRun", Json::Bool(dry_run)));
            pairs.push(("hunks", Json::Number(hunks as f64)));
        }
        Ok(format!("{}\n", Json::object(pairs).write(0)))
    } else {
        let mut out = match write_info {
            Some((true, h)) => format!("{norm} (dry-run, {h} hunk(s), rev:{rev})\n"),
            Some((false, h)) => format!("{norm} (saved, {h} hunk(s), rev:{rev})\n"),
            None => format!("{norm}\trev:{rev}\n"),
        };
        if fields.is_empty() {
            out.push_str("  <no properties>\n");
        } else {
            for f in fields {
                out.push_str(&format!("  {} ({}): {}\n", f.name, f.kind.id(), f.display));
            }
        }
        Ok(out)
    }
}

fn apply_op(text: &mut String, op: &PropOp) -> Result<()> {
    match op {
        PropOp::Set { key, val } => {
            let parsed = header(text);
            let existing = match &parsed {
                Header::Valid { fields, .. } => fields.iter().find(|f| f.name == *key),
                Header::Absent => None,
                Header::Unsupported => {
                    return Err(CliError::usage("当前 YAML Front Matter 无法安全解析"));
                }
            };
            let kind = existing
                .map(|f| f.kind)
                .unwrap_or_else(|| infer_kind(key, val));
            let formatted = if matches!(kind, Kind::List | Kind::MultiSelect)
                && !val.trim_start().starts_with('[')
            {
                list_input(&split_list_items(val))
            } else {
                val.clone()
            };
            let (range, repl) = upsert_patch(text, key, kind, &formatted).ok_or_else(|| {
                CliError::usage(format!("无法写入属性 {key}={val}（类型 {}）", kind.id()))
            })?;
            text.replace_range(range, &repl);
        }
        PropOp::Type { key, kind } => {
            let parsed = header(text);
            let Header::Valid { fields, .. } = parsed else {
                return Err(CliError::not_found(format!("属性 {key} 不存在")));
            };
            let field = fields
                .iter()
                .find(|f| f.name == *key)
                .ok_or_else(|| CliError::not_found(format!("属性 {key} 不存在")))?;
            let new_val = match convert_node(&field.value, *kind) {
                plinth_preview::markdown::properties::Conversion::Lossless(v)
                | plinth_preview::markdown::properties::Conversion::Reset(v) => v,
            };
            let (range, repl) = upsert_patch(text, key, *kind, &new_val)
                .ok_or_else(|| CliError::usage(format!("无法转换属性 {key} 的类型")))?;
            text.replace_range(range, &repl);
        }
        PropOp::Add { key, items } => {
            let mut current_items = current_list_items(text, key)?;
            for item in items {
                if !current_items.iter().any(|existing| existing == item) {
                    current_items.push(item.clone());
                }
            }
            let (range, repl) = upsert_patch(text, key, Kind::List, &list_input(&current_items))
                .ok_or_else(|| CliError::usage(format!("无法向列表属性 {key} 添加元素")))?;
            text.replace_range(range, &repl);
        }
        PropOp::Remove { key, items } => {
            let mut current_items = current_list_items(text, key)?;
            current_items.retain(|existing| !items.iter().any(|r| r == existing));
            let (range, repl) = upsert_patch(text, key, Kind::List, &list_input(&current_items))
                .ok_or_else(|| CliError::usage(format!("无法从列表属性 {key} 移除元素")))?;
            text.replace_range(range, &repl);
        }
        PropOp::Rename { old, new } => {
            let (range, repl) = key_patch(text, old, Some(new))
                .ok_or_else(|| CliError::usage(format!("无法重命名属性 {old} -> {new}")))?;
            text.replace_range(range, &repl);
        }
        PropOp::Unset { key } => {
            let Some((range, repl)) = key_patch(text, key, None) else {
                return Err(CliError::not_found(format!("属性不存在或无法移除：{key}")));
            };
            text.replace_range(range, &repl);
            strip_empty_front_matter(text);
        }
    }
    Ok(())
}

fn current_list_items(text: &str, key: &str) -> Result<Vec<String>> {
    match header(text) {
        Header::Absent => Ok(Vec::new()),
        Header::Unsupported => Err(CliError::usage("当前 YAML Front Matter 无法安全解析")),
        Header::Valid { fields, .. } => {
            let Some(field) = fields.iter().find(|f| f.name == key) else {
                return Ok(Vec::new());
            };
            if matches!(field.kind, Kind::List | Kind::MultiSelect) {
                Ok(list_items(&field.input).unwrap_or_default())
            } else if field.input.trim().is_empty() {
                Ok(Vec::new())
            } else {
                Ok(vec![field.input.clone()])
            }
        }
    }
}

fn strip_empty_front_matter(text: &mut String) {
    if let Header::Valid { end, fields } = header(text)
        && fields.is_empty()
        && let Some(range) = source_range(text)
        && text[range].trim().is_empty()
    {
        let bom_len = usize::from(text.starts_with('\u{feff}')) * '\u{feff}'.len_utf8();
        let mut cut_end = end;
        while cut_end < text.len() && matches!(text.as_bytes()[cut_end], b'\r' | b'\n') {
            cut_end += 1;
        }
        text.replace_range(bom_len..cut_end, "");
    }
}

fn infer_kind(key: &str, val: &str) -> Kind {
    let trimmed = val.trim();
    if matches!(key, "tags" | "aliases" | "cssclasses") || trimmed.starts_with('[') {
        return Kind::List;
    }
    if matches!(trimmed, "true" | "false") {
        return Kind::Checkbox;
    }
    if trimmed.parse::<f64>().is_ok_and(|n| n.is_finite()) {
        return Kind::Number;
    }
    if date_parts(trimmed).is_some() || datetime_parts(trimmed).is_some() {
        return Kind::Date;
    }
    if wikilink_target(trimmed).is_some() {
        return Kind::Link;
    }
    if (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
        && !trimmed.contains(char::is_whitespace)
    {
        return Kind::Url;
    }
    Kind::Text
}

fn split_kv(raw: &str, flag: &str) -> Result<(String, String)> {
    let (k, v) = raw
        .split_once('=')
        .ok_or_else(|| CliError::usage(format!("{flag} 参数格式应为 KEY=VALUE：{raw}")))?;
    let key = k.trim();
    if key.is_empty() {
        return Err(CliError::usage(format!("{flag} 键名不能为空")));
    }
    Ok((key.to_owned(), v.to_owned()))
}

fn split_list_items(raw: &str) -> Vec<String> {
    raw.split([',', '，'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
