//! 无 GUI 批量导入子命令：`plinth-cli import <source> --to <dest> [--format ...] [--localize-images] [--json]`。

use std::path::PathBuf;
use std::process::Command;

use plinth_config::Json;
use plinth_preview::import::{ImportOptions, ImportReport, ImportSource, import_path};

use crate::commands::{CliError, ExitCode, Result};

pub(crate) fn arguments(args: &[String]) -> Option<Vec<&str>> {
    let mut iter = args.iter().map(String::as_str).filter(|a| *a != "--json");
    (iter.next() == Some("import")).then(|| iter.collect())
}

pub(crate) fn run(args: &[&str], json_output: bool) -> Result<(String, ExitCode)> {
    if args.is_empty() || matches!(args, ["-h" | "--help"]) {
        return Ok((
            "plinth-cli import <SOURCE> --to <DEST> [--format auto|notion|feishu|docx|markdown|html|epub] [--localize-images] [--json]\n"
                .to_owned(),
            ExitCode::Ok,
        ));
    }

    let mut source: Option<PathBuf> = None;
    let mut dest: Option<PathBuf> = None;
    let mut format = ImportSource::Auto;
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
    let fetcher = localize_images
        .then_some(&curl_fetch as &dyn Fn(&str) -> std::result::Result<Vec<u8>, String>);
    let report = import_path(&source, &dest, &options, fetcher).map_err(|msg| CliError {
        code: "import_failed",
        message: msg,
        hint: None,
        exit: ExitCode::Other,
    })?;

    let out = if json_output {
        format!("{}\n", report_json(&report).write(0))
    } else {
        format!(
            "imported {} documents, {} assets, {} remote images, {} links into {} ({} warnings)\n",
            report.documents_imported,
            report.assets_copied,
            report.remote_images_localized,
            report.links_rewritten,
            report.output_dir.display(),
            report.warnings.len()
        )
    };
    Ok((out, ExitCode::Ok))
}

fn parse_source(raw: &str) -> Result<ImportSource> {
    match raw.to_ascii_lowercase().as_str() {
        "auto" => Ok(ImportSource::Auto),
        "markdown" | "md" => Ok(ImportSource::Markdown),
        "notion" => Ok(ImportSource::Notion),
        "feishu" | "lark" => Ok(ImportSource::Feishu),
        "docx" | "word" => Ok(ImportSource::Docx),
        "html" | "htm" => Ok(ImportSource::Html),
        "epub" => Ok(ImportSource::Epub),
        other => Err(CliError::usage(format!("不支持的导入格式：{other}"))),
    }
}

fn report_json(report: &ImportReport) -> Json {
    let warnings = report
        .warnings
        .iter()
        .map(|w| {
            Json::object([
                ("path", Json::String(w.path.clone())),
                ("message", Json::String(w.message.clone())),
            ])
        })
        .collect();
    Json::object([
        (
            "source_kind",
            Json::String(report.source_kind.as_str().to_owned()),
        ),
        (
            "output_dir",
            Json::String(report.output_dir.display().to_string()),
        ),
        (
            "documents_imported",
            Json::Number(report.documents_imported as f64),
        ),
        ("assets_copied", Json::Number(report.assets_copied as f64)),
        (
            "remote_images_localized",
            Json::Number(report.remote_images_localized as f64),
        ),
        (
            "links_rewritten",
            Json::Number(report.links_rewritten as f64),
        ),
        (
            "front_matter_injected",
            Json::Number(report.front_matter_injected as f64),
        ),
        ("warnings", Json::Array(warnings)),
    ])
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

    #[test]
    fn cli_import_writes_json_report_for_markdown_folder() {
        let dir = std::env::temp_dir().join(format!("plinth-cli-import-{}", std::process::id()));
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
