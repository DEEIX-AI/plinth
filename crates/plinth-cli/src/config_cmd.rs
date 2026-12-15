//! `plinth-cli config`：查询 Schema、读取和修改全局用户配置（支持 `--dry-run` 与热重载）。

use std::path::PathBuf;

use plinth_config::{
    Config, ConfigEditError, ConfigFieldMeta, ConfigValueKind, Json, WorkspaceLayout,
    config_json_schema, config_path, config_schema_entries,
};

use crate::commands::{CliError, GlobalOpts, Result, next_value};

pub fn run(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err(CliError::usage(
            "用法：plinth-cli config <path|schema|get|set|unset> ...",
        ));
    };
    let tail = &args[1..];
    match sub {
        "path" => cmd_path(opts, tail),
        "schema" => cmd_schema(opts, tail),
        "get" => cmd_get(opts, tail),
        "set" => cmd_set(opts, tail),
        "unset" => cmd_unset(opts, tail),
        other => Err(CliError::usage(format!("config 不支持子命令：{other}"))),
    }
}

pub(crate) fn resolved_config_path() -> Result<PathBuf> {
    if let Ok(over) = std::env::var("PLINTH_CONFIG_PATH") {
        let clean = over.trim();
        if !clean.is_empty() {
            return Ok(PathBuf::from(clean));
        }
    }
    config_path().ok_or_else(|| {
        CliError::io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "无法确定当前用户的 Plinth 配置目录",
        ))
    })
}

/// 读取当前命令可见的全局与工作区配置，判断 AI 内容归属与 `.plinth/history/` 记录是否已启用。
pub(crate) fn attribution_enabled_for_workspace(workspace: &std::path::Path) -> bool {
    let global = resolved_config_path().ok();
    Config::effective_attribution_enabled(workspace, global.as_deref())
}

fn cmd_path(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    if !args.is_empty() {
        return Err(CliError::usage("用法：plinth-cli config path"));
    }
    let user_path = resolved_config_path()?;
    let ws_layout = WorkspaceLayout::new(&opts.workspace);
    let ws_path = ws_layout.config_path();
    let ws_exists = ws_path.is_file();

    if opts.json {
        let mut pairs = vec![
            ("configPath", Json::String(user_path.display().to_string())),
            ("exists", Json::Bool(user_path.is_file())),
        ];
        if ws_exists {
            pairs.push((
                "workspaceConfigPath",
                Json::String(ws_path.display().to_string()),
            ));
        }
        Ok(format!("{}\n", Json::object(pairs).write(0)))
    } else {
        let mut out = format!("{}\n", user_path.display());
        if ws_exists {
            out.push_str(&format!("workspace: {}\n", ws_path.display()));
        }
        Ok(out)
    }
}

fn cmd_schema(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let mut section: Option<String> = None;
    let mut query: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--section" => section = Some(next_value(args, &mut i, "--section")?),
            "--query" => query = Some(next_value(args, &mut i, "--query")?),
            other => {
                return Err(CliError::usage(format!(
                    "config schema 不支持参数：{other}"
                )));
            }
        }
        i += 1;
    }

    if section.is_none() && query.is_none() {
        let schema = config_json_schema();
        return Ok(format!("{}\n", schema.write(0)));
    }

    let sec_filter = section.as_deref().map(str::trim);
    let q_filter = query.as_deref().map(|q| q.trim().to_ascii_lowercase());
    let entries: Vec<ConfigFieldMeta> = config_schema_entries()
        .into_iter()
        .filter(|m| !m.deprecated)
        .filter(|m| {
            sec_filter.is_none_or(|sec| {
                m.section.is_some_and(|s| s.eq_ignore_ascii_case(sec))
                    || (sec.eq_ignore_ascii_case("top") && m.section.is_none())
            })
        })
        .filter(|m| {
            q_filter.as_deref().is_none_or(|q| {
                m.path.to_ascii_lowercase().contains(q)
                    || m.description.to_ascii_lowercase().contains(q)
                    || m.enum_values
                        .iter()
                        .any(|v| v.to_ascii_lowercase().contains(q))
            })
        })
        .collect();

    if opts.json {
        let out = Json::object([(
            "settings",
            Json::Array(
                entries
                    .iter()
                    .map(ConfigFieldMeta::to_summary_json)
                    .collect(),
            ),
        )]);
        Ok(format!("{}\n", out.write(0)))
    } else if entries.is_empty() {
        Ok("no matching settings\n".to_owned())
    } else {
        let mut out = String::new();
        for item in entries {
            out.push_str(&format_meta_line(&item));
        }
        Ok(out)
    }
}

fn format_meta_line(item: &ConfigFieldMeta) -> String {
    let mut meta = vec![item.kind.schema_type().to_owned()];
    if let (Some(min), Some(max)) = (item.minimum, item.maximum) {
        meta.push(format!("{min}..={max}"));
    }
    if !item.enum_values.is_empty() {
        meta.push(format!("enum:[{}]", item.enum_values.join("|")));
    }
    if let Some(def) = &item.default_value {
        meta.push(format!("default={}", def.compact()));
    }
    format!(
        "{}\t({})\t{}\n",
        item.path,
        meta.join(", "),
        item.description
    )
}

fn cmd_get(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    if args.len() > 1 {
        return Err(CliError::usage("用法：plinth-cli config get [KEY]"));
    }
    let path = resolved_config_path()?;
    let (config, problems) = Config::load_from(&path);
    if let Some(key) = args.first() {
        if key == "$schema" {
            let schema_val = read_raw_schema(&path);
            if opts.json {
                let out = Json::object([
                    ("key", Json::String(key.clone())),
                    ("value", schema_val.unwrap_or(Json::Null)),
                ]);
                return Ok(format!("{}\n", out.write(0)));
            }
            return Ok(match schema_val {
                Some(v) => format!("{key} = {}\n", v.compact()),
                None => format!("{key} = <unset>\n"),
            });
        }
        let val = config.get_value_at(key).map_err(CliError::usage)?;
        let default_val = config_schema_entries()
            .into_iter()
            .find(|e| e.path == *key)
            .and_then(|e| e.default_value);
        if opts.json {
            let out = Json::object([
                ("key", Json::String(key.clone())),
                ("configured", Json::Bool(val.is_some())),
                ("value", val.unwrap_or(Json::Null)),
                ("default", default_val.unwrap_or(Json::Null)),
            ]);
            Ok(format!("{}\n", out.write(0)))
        } else {
            let shown = val
                .as_ref()
                .map(Json::compact)
                .unwrap_or_else(|| "<default>".to_owned());
            let def = default_val
                .as_ref()
                .map(Json::compact)
                .unwrap_or_else(|| "-".to_owned());
            Ok(format!("{key} = {shown} (default: {def})\n"))
        }
    } else if opts.json {
        let mut raw_obj = Json::parse_jsonc(&std::fs::read_to_string(&path).unwrap_or_default())
            .and_then(|(j, _)| j.as_object().cloned())
            .unwrap_or_default();
        if raw_obj.is_empty() && !problems.is_empty() {
            return Err(CliError::io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                problems.join("; "),
            )));
        }
        // 确保输出包含路径和当前配置。
        let out = Json::object([
            ("path", Json::String(path.display().to_string())),
            ("config", Json::Object(std::mem::take(&mut raw_obj))),
            (
                "problems",
                Json::Array(problems.into_iter().map(Json::String).collect()),
            ),
        ]);
        Ok(format!("{}\n", out.write(0)))
    } else {
        Ok(config.to_json())
    }
}

fn cmd_set(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let mut dry_run = false;
    let mut pos: Vec<String> = Vec::new();
    for arg in args {
        if arg == "--dry-run" {
            dry_run = true;
        } else if arg.starts_with('-') && pos.len() < 2 {
            return Err(CliError::usage(format!("config set 不支持参数：{arg}")));
        } else {
            pos.push(arg.clone());
        }
    }
    if pos.len() != 2 {
        return Err(CliError::usage(
            "用法：plinth-cli config set <KEY> <VALUE> [--dry-run]",
        ));
    }
    let key = &pos[0];
    let raw_val = &pos[1];
    let parsed_val = parse_cli_value(key, raw_val)?;
    let path = resolved_config_path()?;
    let res = Config::set_value_in_file(&path, key, Some(parsed_val), dry_run)
        .map_err(map_config_edit_err)?;

    if opts.json {
        let out = Json::object([
            ("path", Json::String(path.display().to_string())),
            ("key", Json::String(res.path)),
            ("oldValue", res.old_value.unwrap_or(Json::Null)),
            ("newValue", res.new_value.unwrap_or(Json::Null)),
            ("dryRun", Json::Bool(res.dry_run)),
        ]);
        Ok(format!("{}\n", out.write(0)))
    } else if dry_run {
        Ok(format!(
            "dry-run {}: {} -> {}\n",
            res.path,
            res.old_value
                .as_ref()
                .map_or("<unset>".into(), Json::compact),
            res.new_value
                .as_ref()
                .map_or("<unset>".into(), Json::compact)
        ))
    } else {
        Ok(format!(
            "updated {}: {} -> {}\n",
            res.path,
            res.old_value
                .as_ref()
                .map_or("<unset>".into(), Json::compact),
            res.new_value
                .as_ref()
                .map_or("<unset>".into(), Json::compact)
        ))
    }
}

fn cmd_unset(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let mut dry_run = false;
    let mut key: Option<String> = None;
    for arg in args {
        if arg == "--dry-run" {
            dry_run = true;
        } else if arg.starts_with('-') {
            return Err(CliError::usage(format!("config unset 不支持参数：{arg}")));
        } else if key.is_none() {
            key = Some(arg.clone());
        } else {
            return Err(CliError::usage(
                "用法：plinth-cli config unset <KEY> [--dry-run]",
            ));
        }
    }
    let key =
        key.ok_or_else(|| CliError::usage("用法：plinth-cli config unset <KEY> [--dry-run]"))?;
    let path = resolved_config_path()?;
    let res = Config::set_value_in_file(&path, &key, None, dry_run).map_err(map_config_edit_err)?;

    if opts.json {
        let out = Json::object([
            ("path", Json::String(path.display().to_string())),
            ("key", Json::String(res.path)),
            ("oldValue", res.old_value.unwrap_or(Json::Null)),
            ("newValue", Json::Null),
            ("dryRun", Json::Bool(res.dry_run)),
        ]);
        Ok(format!("{}\n", out.write(0)))
    } else if dry_run {
        Ok(format!("dry-run unset {}\n", res.path))
    } else {
        Ok(format!("unset {}\n", res.path))
    }
}

fn parse_cli_value(key: &str, raw: &str) -> Result<Json> {
    let meta = config_schema_entries()
        .into_iter()
        .find(|m| m.path == key)
        .ok_or_else(|| CliError::usage(format!("未知配置项：{key}")))?;
    match meta.kind {
        ConfigValueKind::Boolean => match raw.trim() {
            "true" => Ok(Json::Bool(true)),
            "false" => Ok(Json::Bool(false)),
            _ => Err(CliError::usage(format!("{key} 需要布尔值 true 或 false"))),
        },
        ConfigValueKind::Integer | ConfigValueKind::Number => raw
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map(Json::Number)
            .ok_or_else(|| CliError::usage(format!("{key} 需要数值，收到：{raw}"))),
        ConfigValueKind::String => {
            if raw.starts_with('"')
                && let Some(Json::String(s)) = Json::parse(raw)
            {
                return Ok(Json::String(s));
            }
            Ok(Json::String(raw.to_owned()))
        }
        ConfigValueKind::StringArray => {
            if let Some(json @ Json::Array(_)) = Json::parse(raw) {
                return Ok(json);
            }
            let items: Vec<Json> = raw
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| Json::String(s.to_owned()))
                .collect();
            Ok(Json::Array(items))
        }
        ConfigValueKind::StringMap | ConfigValueKind::ShortcutsMap => Json::parse(raw)
            .filter(|j| j.as_object().is_some())
            .ok_or_else(|| CliError::usage(format!("{key} 需要合法 JSON 对象"))),
    }
}

fn map_config_edit_err(err: ConfigEditError) -> CliError {
    match err {
        ConfigEditError::UnknownKey(k) => CliError::usage(format!(
            "未知配置项：{k}（运行 `plinth-cli config schema` 查看全部支持的配置）"
        )),
        ConfigEditError::InvalidValue(msg) => CliError::usage(msg),
        ConfigEditError::Io(msg) => CliError::io(std::io::Error::other(msg)),
    }
}

fn read_raw_schema(path: &PathBuf) -> Option<Json> {
    let text = std::fs::read_to_string(path).ok()?;
    let (json, _) = Json::parse_jsonc(&text)?;
    json.as_object()?.get("$schema").cloned()
}
