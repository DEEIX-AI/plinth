//! `plinth-cli mv`：移动/重命名文档，同时自动更新全库 `[[WikiLink]]` 与相对链接并迁移归属/历史。

use std::path::PathBuf;

use ignore::WalkBuilder;
use plinth_config::{
    AttributionDocument, HistoryMeta, Json, WORKSPACE_DIR, WorkspaceHistory, WorkspaceLayout,
};
use plinth_core::attribution::ContributorKind;
use plinth_preview::relocate::rewrite_relocated_note_text;

use crate::commands::{
    CliError, GlobalOpts, Result, acquire_workspace_lock, is_markdown_path, next_value,
    now_utc_iso8601,
};
use crate::identity::{ExplicitIdentity, resolve_identity};
use crate::workspace_fs::{read_regular_utf8, resolve_workspace_file, rewrite_confined_note};

pub fn run(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let mut update_links = true;
    let mut dry_run = false;
    let mut pos: Vec<String> = Vec::new();
    let mut source_arg: Option<String> = None;
    let mut agent_arg: Option<String> = None;
    let mut model_arg: Option<String> = None;
    let mut vendor_arg: Option<String> = None;
    let mut conv_arg: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--no-update-links" => update_links = false,
            "--dry-run" => dry_run = true,
            "--source" => source_arg = Some(next_value(args, &mut i, "--source")?),
            "--agent" => agent_arg = Some(next_value(args, &mut i, "--agent")?),
            "--model" => model_arg = Some(next_value(args, &mut i, "--model")?),
            "--vendor" => vendor_arg = Some(next_value(args, &mut i, "--vendor")?),
            "--conversation" => conv_arg = Some(next_value(args, &mut i, "--conversation")?),
            s if s.starts_with('-') => {
                return Err(CliError::usage(format!("mv 不支持参数：{s}")));
            }
            arg => pos.push(arg.to_owned()),
        }
        i += 1;
    }

    if pos.len() != 2 {
        return Err(CliError::usage(
            "用法：plinth-cli mv <SRC> <DST> [--no-update-links] [--dry-run]",
        ));
    }

    let layout = WorkspaceLayout::new(&opts.workspace);
    let _lock = (!dry_run)
        .then(|| acquire_workspace_lock(&layout))
        .transpose()?;

    let (from_norm, from_disk) = resolve_workspace_file(&layout, &pos[0])?;
    if !from_disk.is_file() {
        return Err(CliError::not_found(format!("源文件不存在：{from_norm}")));
    }

    // 若目标路径指向已存在的目录，自动保留原文件名放在该目录下。
    let raw_dst = {
        let candidate = layout.root().join(&pos[1]);
        if candidate.is_dir() {
            let fname = from_disk
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("{}/{}", pos[1].trim_end_matches('/'), fname)
        } else {
            pos[1].clone()
        }
    };
    let (to_norm, to_disk) = resolve_workspace_file(&layout, &raw_dst)?;
    if from_norm == to_norm {
        return Err(CliError::usage("源路径与目标路径相同"));
    }
    if to_disk.exists() {
        return Err(CliError::usage(format!("目标文件已存在：{to_norm}")));
    }

    let root_canon = plinth_config::files::canonicalize(layout.root())
        .unwrap_or_else(|_| layout.root().to_path_buf());
    let from_canon = root_canon.join(&from_norm);
    let to_canon = root_canon.join(&to_norm);
    let moving_markdown = is_markdown_path(&to_canon);

    let mut link_edits: Vec<(String, PathBuf, String, String, usize)> = Vec::new();
    if update_links {
        let md_files = collect_markdown_notes(&layout);
        for (note_norm, note_disk) in md_files {
            let Ok(text) = read_regular_utf8(&note_disk, &note_norm) else {
                continue;
            };
            let current_canon = if note_norm == from_norm {
                to_canon.clone()
            } else {
                root_canon.join(&note_norm)
            };
            if let Some((next_text, count)) = rewrite_relocated_note_text(
                &text,
                &root_canon,
                &current_canon,
                &from_canon,
                &to_canon,
                moving_markdown,
                false,
            ) {
                link_edits.push((note_norm, note_disk, text, next_text, count));
            }
        }
    }

    let explicit_source = match source_arg.as_deref() {
        None => None,
        Some("human") => Some(None),
        Some(other) => {
            let kind = ContributorKind::parse(other)
                .ok_or_else(|| CliError::usage(format!("无效的 --source：{other}")))?;
            Some(Some(kind))
        }
    };
    let mut skipped = std::collections::BTreeSet::new();
    if !dry_run {
        let source = plinth_config::files::canonicalize(&from_disk).map_err(CliError::io)?;
        let track_history = crate::config_cmd::attribution_enabled_for_workspace(&opts.workspace);
        let moved_content = if track_history {
            read_regular_utf8(&from_disk, &from_norm).ok()
        } else {
            None
        };
        if let Some(parent) = to_disk.parent() {
            std::fs::create_dir_all(parent).map_err(CliError::io)?;
        }
        std::fs::rename(&from_disk, &to_disk).map_err(CliError::io)?;
        if let Some(root) = plinth_config::files::local_history_dir()
            && !to_disk.is_symlink()
            && let Err(error) = plinth_config::files::canonicalize(&to_disk)
                .and_then(|dest| plinth_config::local_history::relocate(&root, &source, &dest))
        {
            eprintln!("文件已移动，本机历史迁移失败：{error}");
        }
        if track_history || layout.attribution_dir().is_dir() {
            let _ = AttributionDocument::relocate_path(&layout, &from_norm, &to_norm);
        }

        let batch_id = conv_arg
            .clone()
            .unwrap_or_else(|| format!("mv-{}", now_utc_iso8601()));
        let identity = explicit_source
            .unwrap_or(Some(ContributorKind::Ai))
            .map(|kind| {
                resolve_identity(
                    kind,
                    ExplicitIdentity {
                        agent: agent_arg.as_deref(),
                        model: model_arg.as_deref(),
                        vendor: vendor_arg.as_deref(),
                        conversation_id: Some(&batch_id),
                        harness: None,
                    },
                    None,
                )
            });

        let hist_meta = |is_rename: bool| -> HistoryMeta {
            let mut m = match identity {
                Some(ref id) if explicit_source.is_some() || id.detected_ai_agent => {
                    id.to_history_meta(false, Some(batch_id.clone()))
                }
                _ => {
                    let mut h = HistoryMeta::human();
                    h.batch_id = Some(batch_id.clone());
                    h
                }
            };
            if is_rename {
                m.op = Some(plinth_config::HistoryOp::Rename);
            }
            m
        };
        if track_history
            && let Err(error) = WorkspaceHistory::record_rename(
                &layout,
                &from_norm,
                &to_norm,
                moved_content.as_deref(),
                hist_meta(true),
            )
        {
            eprintln!("文件已移动，工作区历史记录失败：{error}");
        }

        for (note_norm, note_disk, old_text, next_text, _) in &link_edits {
            let (target_norm, target_disk) = if note_norm == &from_norm {
                (to_norm.as_str(), to_disk.as_path())
            } else {
                (note_norm.as_str(), note_disk.as_path())
            };
            if !rewrite_confined_note(&layout, target_norm, target_disk, old_text, next_text)? {
                skipped.insert(target_norm.to_owned());
                continue;
            }
            if track_history {
                if let Some(mut map) =
                    AttributionDocument::load_for_file(&layout, target_norm, old_text)
                        .map(|d| d.map)
                {
                    map.remap_from_baseline(old_text, next_text);
                    let _ =
                        AttributionDocument::save_for_file(&layout, target_norm, next_text, &map);
                }
                let _ = WorkspaceHistory::record_edit(
                    &layout,
                    target_norm,
                    Some(old_text),
                    Some(next_text),
                    hist_meta(false),
                );
            }
        }
    }

    link_edits
        .retain(|(name, ..)| !skipped.contains(if name == &from_norm { &to_norm } else { name }));
    let total_links: usize = link_edits.iter().map(|e| e.4).sum();
    if opts.json {
        let updated = link_edits
            .iter()
            .map(|(n, _, _, _, c)| {
                let display_name = if n == &from_norm { &to_norm } else { n };
                Json::object([
                    ("file", Json::String(display_name.clone())),
                    ("links", Json::Number(*c as f64)),
                ])
            })
            .collect();
        let out = Json::object([
            ("from", Json::String(from_norm)),
            ("to", Json::String(to_norm)),
            ("dryRun", Json::Bool(dry_run)),
            ("updatedLinks", Json::Number(total_links as f64)),
            ("updatedFiles", Json::Array(updated)),
            (
                "skippedFiles",
                Json::Array(skipped.into_iter().map(Json::String).collect()),
            ),
        ]);
        Ok(format!("{}\n", out.write(0)))
    } else if dry_run {
        Ok(format!(
            "dry-run mv {from_norm} -> {to_norm} ({} link(s) in {} file(s) would update)\n",
            total_links,
            link_edits.len()
        ))
    } else {
        let mut message = format!(
            "moved {from_norm} -> {to_norm} (updated {total_links} link(s) in {} file(s))\n",
            link_edits.len()
        );
        for name in skipped {
            message.push_str(&format!("Skipped changed or unavailable note {name}\n"));
        }
        Ok(message)
    }
}

fn collect_markdown_notes(layout: &WorkspaceLayout) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let walker = WalkBuilder::new(layout.root())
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
        if let Some(norm) = layout.normalize_relative(path) {
            out.push((norm, path.to_path_buf()));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}
