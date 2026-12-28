//! 无 GUI 批量导入子命令：`cargo xtask import <source> --to <dest> [--format ...] [--dry-run] [--localize-images] [--json]`。

use std::path::PathBuf;
use std::process::Command;

use plinth_config::{WorkspaceLayout, files};
use plinth_preview::import::{ImportOptions, ImportSource, prepare_import};
use serde_json::json;

use crate::commands::{CliError, ExitCode, Result};

pub(crate) fn run(args: &[&str], json_output: bool) -> Result<(String, ExitCode)> {
    if args.is_empty() || matches!(args, ["-h" | "--help"]) {
        return Ok((
            "cargo xtask import <SOURCE> --to <DEST> [--format auto|notion|feishu|docx|markdown|html|epub] [--dry-run] [--localize-images] [--json]\n\
             --dry-run 仅离线预检，列出计划，不创建目录、加锁或下载图片。\n\
             --json 输出逐项输入、目标路径、报告相对路径、文件大小与警告。\n\
             默认保留远程链接。仅在信任来源并允许联网时使用 --localize-images。\n\
             已有目标会改用同级新目录。失败时按报错位置核对暂存文件，重试会重新扫描。\n"
                .to_owned(),
            ExitCode::Ok,
        ));
    }

    let mut source: Option<PathBuf> = None;
    let mut dest: Option<PathBuf> = None;
    let mut format = ImportSource::Auto;
    let mut dry_run = false;
    let mut localize_images = false;
    let mut i = 0;

    while i < args.len() {
        let arg = args[i];
        match arg {
            "--to" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| CliError::usage("--to 需要目标目录路径"))?;
                dest = Some(PathBuf::from(val));
            }
            s if s.starts_with("--to=") => {
                dest = Some(PathBuf::from(&s["--to=".len()..]));
            }
            "--format" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| CliError::usage("--format 需要来源格式名"))?;
                format = parse_source(val)?;
            }
            s if s.starts_with("--format=") => {
                format = parse_source(&s["--format=".len()..])?;
            }
            "--dry-run" => dry_run = true,
            "--localize-images" => localize_images = true,
            flag if flag.starts_with('-') => {
                return Err(CliError::usage(format!("未知参数：{flag}")));
            }
            pos => {
                if source.is_some() {
                    return Err(CliError::usage(format!("多余的位置参数：{pos}")));
                }
                source = Some(PathBuf::from(pos));
            }
        }
        i += 1;
    }

    let source = source.ok_or_else(|| CliError::usage("缺少源路径 <SOURCE>"))?;
    let dest = dest.ok_or_else(|| CliError::usage("缺少目标目录 --to <DEST>"))?;
    if !source.exists() {
        return Err(CliError::not_found(format!(
            "源路径不存在：{}",
            source.display()
        )));
    }

    let options = ImportOptions {
        source: format,
        assets_dir: "assets".to_owned(),
        localize_images,
        normalize_wikilinks: false,
    };
    let fetcher = (localize_images && !dry_run)
        .then_some(&curl_fetch as &dyn Fn(&str) -> std::result::Result<Vec<u8>, String>);
    let failure = |message: String| CliError {
        code: "import_failed",
        message,
        hint: None,
        exit: ExitCode::Other,
    };
    let prepared = prepare_import(&source, &dest, &options, fetcher).map_err(failure)?;
    let planned = prepared.report();
    let mut output = prepared.manifest().clone();
    let report = if dry_run {
        planned.clone()
    } else {
        let parent = planned
            .output_dir
            .parent()
            .ok_or_else(|| failure("No destination parent".into()))?;
        // Preparing runtime locks creates files. Never do this inside an
        // input tree, even when the caller has overridden the lock location.
        if let Some(locks) = files::locks_dir() {
            let original = files::canonicalize(&source).map_err(|e| failure(e.to_string()))?;
            if locks
                .ancestors()
                .find_map(|p| files::canonicalize(p).ok())
                .is_some_and(|p| p.starts_with(&original))
            {
                return Err(failure(
                    "Lock directory inside source; choose a separate PLINTH_LOCK_DIR".into(),
                ));
            }
        }
        let _locks = WorkspaceLayout::try_write_locks([parent, planned.output_dir.as_path()])
            .map_err(|e| failure(format!("Cannot lock destination: {e}")))?;
        prepared.publish().map_err(failure)?
    };
    let out = if json_output {
        output["dry_run"] = json!(dry_run);
        output["status"] = json!(if dry_run { "planned" } else { "published" });
        output["remote_images_deferred"] = json!(dry_run && localize_images);
        output["source_kind"] = json!(report.source_kind.as_str());
        output["output_dir"] = json!(report.output_dir);
        output["documents_planned"] = json!(report.documents_imported);
        output["assets_planned"] = json!(report.assets_copied);
        output["documents_imported"] = json!(if dry_run {
            0
        } else {
            report.documents_imported
        });
        output["assets_copied"] = json!(if dry_run { 0 } else { report.assets_copied });
        output["remote_images_localized"] = json!(report.remote_images_localized);
        output["links_rewritten"] = json!(report.links_rewritten);
        output["front_matter_injected"] = json!(report.front_matter_injected);
        output["warnings"] = json!(
            report
                .warnings
                .iter()
                .map(|w| json!({"path":w.path,"message":w.message}))
                .collect::<Vec<_>>()
        );
        format!("{output:#}\n")
    } else {
        let verb = if dry_run {
            "planned (offline)"
        } else {
            "imported"
        };
        let mut out = format!(
            "{verb} {} documents, {} assets, {} links into {} ({} warnings)\n",
            report.documents_imported,
            report.assets_copied,
            report.links_rewritten,
            report.output_dir.display(),
            report.warnings.len()
        );
        for w in &report.warnings {
            out.push_str(&format!("{}: {}\n", w.path, w.message));
        }
        out
    };
    Ok((out, ExitCode::Ok))
}

fn parse_source(raw: &str) -> Result<ImportSource> {
    match raw.to_ascii_lowercase().as_str() {
        "auto" => Ok(ImportSource::Auto),
        "markdown" | "md" => Ok(ImportSource::Markdown),
        "notion" => Ok(ImportSource::Notion),
        "feishu" | "lark" | "docxml" | "quiet" => Ok(ImportSource::Feishu),
        "docx" | "word" => Ok(ImportSource::Docx),
        "html" | "htm" => Ok(ImportSource::Html),
        "epub" => Ok(ImportSource::Epub),
        other => Err(CliError::usage(format!("不支持的导入格式：{other}"))),
    }
}

fn curl_fetch(url: &str) -> std::result::Result<Vec<u8>, String> {
    plinth_preview::import::validate_remote_image_url_with_dns(url)?;
    let output = Command::new("curl")
        .args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            "5",
            "--max-time",
            "15",
            "--max-filesize",
            "20971520",
            "--proto",
            "=http,https",
            "--proto-redir",
            "=http,https",
            "--",
            url,
        ])
        .output()
        .map_err(|e| format!("Failed to invoke curl: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_config::Json;

    #[test]
    fn cli_import_writes_json_report_for_markdown_folder() {
        let dir = std::env::temp_dir().join(format!("plinth-xtask-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = dir.join("src");
        let dest = dir.join("dest");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("note.md"), "# Note\n\nBody\n").unwrap();

        let src_s = src.display().to_string();
        let dest_s = dest.display().to_string();
        let (out, code) = run(
            &[
                src_s.as_str(),
                "--to",
                dest_s.as_str(),
                "--format",
                "markdown",
            ],
            true,
        )
        .unwrap();
        assert_eq!(code, ExitCode::Ok);
        let parsed = Json::parse(&out).expect("valid json report");
        let obj = parsed.as_object().expect("json object");
        assert_eq!(
            obj.get("documents_imported").and_then(Json::as_number),
            Some(1.0)
        );
        assert_eq!(
            obj.get("source_kind").and_then(Json::as_str),
            Some("markdown")
        );
        assert!(dest.join("note.md").is_file());
        assert!(dest.join("import-report.md").is_file());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod preflight {
    use super::*;
    use std::fs;

    #[test]
    fn destination_lock_blocks_writes_but_not_preflight() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("note.md");
        fs::write(&source, b"note").unwrap();
        let dest = root.path().join("out");
        let args = [source.to_str().unwrap(), "--to", dest.to_str().unwrap()];
        let _lock = WorkspaceLayout::new(root.path()).try_write_lock().unwrap();
        let error = run(&args, true).unwrap_err();
        assert!(error.message.contains("lock destination"));
        assert!(!dest.exists());
        let mut dry = args.to_vec();
        dry.push("--dry-run");
        assert!(run(&dry, true).is_ok());
    }

    #[test]
    fn offline_even_when_localization_requested() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("a.md");
        let dest = root.path().join("missing/out");
        let text = "![pic](https://example.invalid/private?token=secret)";
        fs::write(&source, text).unwrap();
        let args = [
            "--dry-run",
            source.to_str().unwrap(),
            "--to",
            dest.to_str().unwrap(),
            "--localize-images",
        ];
        let (first, code) = run(&args, true).unwrap();
        assert_eq!(code, ExitCode::Ok);
        assert_eq!(first, run(&args, true).unwrap().0);
        assert!(!first.contains("secret"));
        let plan: serde_json::Value = serde_json::from_str(&first).unwrap();
        assert_eq!(plan["documents_imported"], 0);
        assert_eq!(plan["documents_planned"], 1);
        assert_eq!(plan["remote_images_deferred"], true);
        assert_eq!(plan["outputs"][1]["path"], "import-report.md");
        assert!(!dest.parent().unwrap().exists());
        assert_eq!(fs::read_to_string(source).unwrap(), text);
    }
}
