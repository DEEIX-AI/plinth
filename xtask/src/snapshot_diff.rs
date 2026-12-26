//! 离屏快照逐字节对比工具（`cargo xtask snapshot-diff [--base 提交] [--filter 模式] [--include-ignored] [--report-dir 目录]`）。
//!
//! 在 `target/snapshot-diff-base-wt` 复用基线提交的分离工作树，配合独立的 `target/snapshot-diff-base`
//! 编译目录，与当前工作树分别运行 `plinth-app` 的离屏快照测试，
//! 逐字节比较导出的 PNG；存在差异时用 `png` crate 解码并报告不同像素数与包围框。
//! 指定 `--report-dir` 时，导出包含差异高亮 PNG 与并排对比的离线 `index.html` 报告。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

use crate::root;

/// 仓库内提交的已知不确定快照排除清单（相对 workspace 根目录）。
const IGNORE_FILE: &str = "xtask/snapshot-diff-ignore.json";

/// 差异像素在 diff PNG 中的高亮色（RGBA）。
const DIFF_PIXEL_RGBA: [u8; 4] = [235, 38, 66, 255];

/// 差异包围框在 diff PNG 中的描边色（RGBA）。
const BBOX_BORDER_RGBA: [u8; 4] = [245, 158, 11, 255];

#[derive(Debug, Clone, Deserialize)]
struct IgnoreEntry {
    file: String,
    reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PixelDiff {
    width: u32,
    height: u32,
    changed_pixels: usize,
    min_x: u32,
    min_y: u32,
    max_x: u32,
    max_y: u32,
}

struct DiffSummary {
    diffs: Vec<(String, FileDiff)>,
    skipped_entries: Vec<(String, String)>,
    total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FileDiff {
    Added,
    Removed,
    DimensionMismatch { base: (u32, u32), head: (u32, u32) },
    Pixels(PixelDiff),
    BytesOnly,
}

#[derive(Debug, PartialEq, Eq)]
struct Options {
    base: String,
    filter: String,
    include_ignored: bool,
    report_dir: Option<PathBuf>,
}

fn resolve_commit(repo_root: &Path, rev: &str) -> Result<String, String> {
    let spec = format!("{rev}^{{commit}}");
    let output = Command::new("git")
        .args(["rev-parse", "--verify", &spec])
        .current_dir(repo_root)
        .output()
        .map_err(|e| format!("无法启动 git rev-parse：{e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("无法解析基线提交 {rev}：{}", stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn prepare_base_worktree(repo_root: &Path, wt_path: &Path, target_sha: &str) -> Result<(), String> {
    let refuse = || {
        format!(
            "基线目录不是本工具创建的干净分离工作树，已保留内容：{}。可用独立的 CARGO_TARGET_DIR 重试。",
            wt_path.display()
        )
    };
    let created = !wt_path.try_exists().map_err(|e| e.to_string())?;
    if created {
        if let Some(parent) = wt_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let status = Command::new("git")
            .args(["worktree", "add", "--detach"])
            .arg(wt_path)
            .arg(target_sha)
            .current_dir(repo_root)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("git worktree add 失败（{status}）"));
        }
    }
    if wt_path.is_symlink() || !wt_path.join(".git").is_file() {
        return Err(refuse());
    }
    // Keep ownership in Git's private worktree metadata, outside the checked-out tree.
    let git_path = |root: &Path, arg: &str| -> Result<PathBuf, String> {
        let out = Command::new("git")
            .args(["rev-parse", "--path-format=absolute", arg])
            .current_dir(root)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(refuse());
        }
        let path = Path::new(
            std::str::from_utf8(&out.stdout)
                .map_err(|_| refuse())?
                .trim_end(),
        );
        plinth_config::files::canonicalize(path).map_err(|e| e.to_string())
    };
    let admin = git_path(wt_path, "--git-dir")?;
    let common = git_path(repo_root, "--git-common-dir")?;
    if admin.parent() != Some(common.join("worktrees").as_path()) {
        return Err(refuse());
    }
    let marker = admin.join("plinth-snapshot-base");
    if created {
        std::fs::File::create_new(marker).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let inspect = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .current_dir(wt_path)
            .output()
            .map_err(|e| e.to_string())
    };
    if !marker.is_file() || inspect(&["symbolic-ref", "-q", "HEAD"])?.status.code() != Some(1) {
        return Err(refuse());
    }
    let status = inspect(&[
        "status",
        "--porcelain",
        "--ignored",
        "--untracked-files=all",
    ])?;
    if !status.status.success() || !status.stdout.is_empty() {
        return Err(refuse());
    }
    if resolve_commit(wt_path, "HEAD")? != target_sha {
        let result = inspect(&["checkout", "--detach", "--no-overwrite-ignore", target_sha])?;
        if !result.status.success() {
            return Err(format!(
                "切换基线失败：{}",
                String::from_utf8_lossy(&result.stderr)
            ));
        }
    }
    Ok(())
}

/// 运行 `cargo xtask snapshot-diff`。
///
/// # Errors
///
/// 参数不认识、基线工作树操作失败、快照测试失败、读取清单失败或写入报告失败时返回错误描述。
pub fn run(args: &[String]) -> Result<bool, String> {
    let opts = parse_args(args)?;
    let repo_root = root();
    let ignore = if opts.include_ignored {
        BTreeMap::new()
    } else {
        load_ignore_list(&repo_root.join(IGNORE_FILE))?
    };

    let tmp = tempfile::tempdir().map_err(|e| format!("无法创建临时目录：{e}"))?;
    let shots_base = tmp.path().join("shots-base");
    let shots_head = tmp.path().join("shots-head");
    std::fs::create_dir_all(&shots_base).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&shots_head).map_err(|e| e.to_string())?;

    let target_dir = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo_root.join("target"));
    let base_target_dir = target_dir.join("snapshot-diff-base");
    let base_wt_path = target_dir.join("snapshot-diff-base-wt");
    let base_sha = resolve_commit(&repo_root, &opts.base)?;

    println!(
        "准备基线工作树（{} -> {}），筛选条件：`{}`……",
        opts.base,
        &base_sha[..base_sha.len().min(9)],
        opts.filter
    );
    prepare_base_worktree(&repo_root, &base_wt_path, &base_sha)?;

    println!("运行基线快照测试……");
    run_snapshots(&base_wt_path, &shots_base, &base_target_dir, &opts.filter)?;

    println!("运行当前工作树快照测试……");
    run_snapshots(&repo_root, &shots_head, &target_dir, &opts.filter)?;

    let summary = compare_dirs(&shots_base, &shots_head, &ignore)?;
    if let Some(ref report_dir) = opts.report_dir {
        let index_path = write_report(report_dir, &opts, &shots_base, &shots_head, &summary)?;
        println!("已生成对比报告：{}", index_path.display());
    }
    if !summary.skipped_entries.is_empty() {
        println!(
            "已按排除清单跳过 {} 个已知不确定快照。",
            summary.skipped_entries.len()
        );
    }
    if summary.diffs.is_empty() {
        println!(
            "snapshot-diff：0 / {} 张不同（排除清单外无差异）。",
            summary.total
        );
        return Ok(true);
    }

    eprintln!(
        "snapshot-diff：{} / {} 张不同：",
        summary.diffs.len(),
        summary.total
    );
    for (name, diff) in &summary.diffs {
        match diff {
            FileDiff::Added => eprintln!("  + {name}（仅当前分支有）"),
            FileDiff::Removed => eprintln!("  - {name}（仅基线有）"),
            FileDiff::DimensionMismatch { base, head } => eprintln!(
                "  ! {name}：尺寸不同（基线 {}x{}，当前 {}x{}）",
                base.0, base.1, head.0, head.1
            ),
            FileDiff::Pixels(p) => eprintln!(
                "  ! {name}：{} 个像素不同（{}x{}，包围框 ({}, {})..=({}, {})）",
                p.changed_pixels, p.width, p.height, p.min_x, p.min_y, p.max_x, p.max_y
            ),
            FileDiff::BytesOnly => eprintln!("  ! {name}：字节不同（PNG 解码结构一致）"),
        }
    }
    Ok(false)
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut base = "dev".to_owned();
    let mut filter = "snapshot::".to_owned();
    let mut include_ignored = false;
    let mut report_dir = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--base" => {
                base = it.next().ok_or("--base 后面要跟提交或分支名")?.to_owned();
            }
            "--filter" => {
                filter = it
                    .next()
                    .ok_or("--filter 后面要跟测试过滤字符串")?
                    .to_owned();
            }
            "--report-dir" => {
                report_dir = Some(PathBuf::from(
                    it.next().ok_or("--report-dir 后面要跟输出目录路径")?,
                ));
            }
            "--include-ignored" => include_ignored = true,
            other => {
                return Err(format!(
                    "snapshot-diff 不认识参数 {other}；用法：cargo xtask snapshot-diff [--base 提交] [--filter 模式] [--include-ignored] [--report-dir 目录]"
                ));
            }
        }
    }
    Ok(Options {
        base,
        filter,
        include_ignored,
        report_dir,
    })
}

fn load_ignore_list(path: &Path) -> Result<BTreeMap<String, String>, String> {
    if !path.is_file() {
        return Ok(BTreeMap::new());
    }
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("无法读取 {}：{e}", path.display()))?;
    let entries: Vec<IgnoreEntry> =
        serde_json::from_str(&text).map_err(|e| format!("解析 {} 失败：{e}", path.display()))?;
    Ok(entries.into_iter().map(|e| (e.file, e.reason)).collect())
}

fn run_snapshots(
    workdir: &Path,
    out_dir: &Path,
    target_dir: &Path,
    filter: &str,
) -> Result<(), String> {
    let status = Command::new(env!("CARGO"))
        .args(["test", "--locked", "-p", "plinth-app", "--lib", filter])
        .env("PLINTH_SNAPSHOT_DIR", out_dir)
        .env("CARGO_TARGET_DIR", target_dir)
        .current_dir(workdir)
        .status()
        .map_err(|e| format!("无法运行 cargo test：{e}"))?;
    if !status.success() {
        return Err(format!(
            "{} 中的快照测试失败（{status}）",
            workdir.display()
        ));
    }
    Ok(())
}

fn list_pngs(dir: &Path) -> Result<BTreeMap<String, PathBuf>, String> {
    let mut map = BTreeMap::new();
    for entry in
        std::fs::read_dir(dir).map_err(|e| format!("无法读取目录 {}：{e}", dir.display()))?
    {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("png")
            && let Some(name) = path.file_name().and_then(|s| s.to_str())
        {
            map.insert(name.to_owned(), path);
        }
    }
    Ok(map)
}

fn compare_dirs(
    base_dir: &Path,
    head_dir: &Path,
    ignore: &BTreeMap<String, String>,
) -> Result<DiffSummary, String> {
    let base_files = list_pngs(base_dir)?;
    let head_files = list_pngs(head_dir)?;
    let all_names: BTreeSet<String> = base_files
        .keys()
        .chain(head_files.keys())
        .cloned()
        .collect();
    if !all_names.iter().any(|name| !ignore.contains_key(name)) {
        return Err("没有可比较的快照，请检查筛选条件和排除清单".to_owned());
    }
    let total = all_names.len();
    let mut skipped_entries = Vec::new();
    let mut diffs = Vec::new();

    for name in all_names {
        let diff = match (base_files.get(&name), head_files.get(&name)) {
            (None, Some(_)) => Some(FileDiff::Added),
            (Some(_), None) => Some(FileDiff::Removed),
            (Some(b), Some(h)) => {
                let base_bytes =
                    std::fs::read(b).map_err(|e| format!("读取 {} 失败：{e}", b.display()))?;
                let head_bytes =
                    std::fs::read(h).map_err(|e| format!("读取 {} 失败：{e}", h.display()))?;
                if base_bytes == head_bytes {
                    None
                } else {
                    Some(diff_png_bytes(&base_bytes, &head_bytes)?)
                }
            }
            (None, None) => None,
        };
        if let Some(d) = diff {
            if let Some(reason) = ignore.get(&name) {
                skipped_entries.push((name, reason.clone()));
            } else {
                diffs.push((name, d));
            }
        }
    }
    Ok(DiffSummary {
        diffs,
        skipped_entries,
        total,
    })
}

fn decode_png(bytes: &[u8]) -> Result<(u32, u32, usize, Vec<u8>), String> {
    let decoder = png::Decoder::new(Cursor::new(bytes));
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("PNG 解析头失败：{e}"))?;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| "PNG 缓冲区大小未知".to_owned())?;
    let mut buf = vec![0u8; buf_size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("PNG 解码帧失败：{e}"))?;
    buf.truncate(info.buffer_size());
    let bpp = info.line_size / info.width.max(1) as usize;
    Ok((info.width, info.height, bpp.max(1), buf))
}

fn decode_png_rgba(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("PNG 解析头失败：{e}"))?;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| "PNG 缓冲区大小未知".to_owned())?;
    let mut buf = vec![0u8; buf_size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("PNG 解码帧失败：{e}"))?;
    buf.truncate(info.buffer_size());

    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width as usize) * (info.height as usize) * 4);
            for &[r, g, b] in buf.as_chunks::<3>().0 {
                out.extend_from_slice(&[r, g, b, 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((info.width as usize) * (info.height as usize) * 4);
            for &g in &buf {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((info.width as usize) * (info.height as usize) * 4);
            for &[g, a] in buf.as_chunks::<2>().0 {
                out.extend_from_slice(&[g, g, g, a]);
            }
            out
        }
        png::ColorType::Indexed => {
            return Err("PNG 索引色未展开为 RGBA".to_owned());
        }
    };
    Ok((info.width, info.height, rgba))
}

fn diff_png_bytes(base: &[u8], head: &[u8]) -> Result<FileDiff, String> {
    let (bw, bh, bbpp, bbuf) = decode_png(base)?;
    let (hw, hh, hbpp, hbuf) = decode_png(head)?;
    if (bw, bh) != (hw, hh) {
        return Ok(FileDiff::DimensionMismatch {
            base: (bw, bh),
            head: (hw, hh),
        });
    }
    if bbpp != hbpp || bbuf.len() != hbuf.len() {
        return Ok(FileDiff::BytesOnly);
    }
    let mut changed = 0usize;
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;

    let row_bytes = bw as usize * bbpp;
    for y in 0..bh {
        let row_start = y as usize * row_bytes;
        for x in 0..bw {
            let px = row_start + x as usize * bbpp;
            if bbuf[px..px + bbpp] != hbuf[px..px + bbpp] {
                changed += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if changed == 0 {
        return Ok(FileDiff::BytesOnly);
    }
    Ok(FileDiff::Pixels(PixelDiff {
        width: bw,
        height: bh,
        changed_pixels: changed,
        min_x,
        min_y,
        max_x,
        max_y,
    }))
}

fn render_diff_png(base: &[u8], head: &[u8], diff: &PixelDiff) -> Result<Vec<u8>, String> {
    let (bw, bh, bbuf) = decode_png_rgba(base)?;
    let (hw, hh, hbuf) = decode_png_rgba(head)?;
    if (bw, bh) != (diff.width, diff.height) || (hw, hh) != (diff.width, diff.height) {
        return Err("生成差异图时 PNG 尺寸与差异摘要不一致".to_owned());
    }
    if diff.width == 0 || diff.height == 0 {
        return Err("无法为尺寸为 0 的 PNG 生成差异图".to_owned());
    }

    let width = diff.width;
    let height = diff.height;
    let bx0 = diff.min_x.saturating_sub(2);
    let by0 = diff.min_y.saturating_sub(2);
    let bx1 = diff.max_x.saturating_add(2).min(width.saturating_sub(1));
    let by1 = diff.max_y.saturating_add(2).min(height.saturating_sub(1));

    let mut out = vec![0u8; (width as usize) * (height as usize) * 4];
    for y in 0..height {
        let row_start = y as usize * width as usize * 4;
        for x in 0..width {
            let off = row_start + x as usize * 4;
            let bp = &bbuf[off..off + 4];
            let hp = &hbuf[off..off + 4];
            let pixel = if bp != hp {
                DIFF_PIXEL_RGBA
            } else if ((x == bx0 || x == bx1) && y >= by0 && y <= by1)
                || ((y == by0 || y == by1) && x >= bx0 && x <= bx1)
            {
                BBOX_BORDER_RGBA
            } else {
                let luma =
                    (77 * u32::from(hp[0]) + 150 * u32::from(hp[1]) + 29 * u32::from(hp[2])) >> 8;
                let g = u8::try_from((luma / 2 + 120).min(255)).unwrap_or(255);
                [g, g, g, 255]
            };
            out[off..off + 4].copy_from_slice(&pixel);
        }
    }

    let mut encoded = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut encoded, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("差异 PNG 写入头失败：{e}"))?;
        writer
            .write_image_data(&out)
            .map_err(|e| format!("差异 PNG 写入像素失败：{e}"))?;
    }
    Ok(encoded)
}

fn write_report(
    report_dir: &Path,
    opts: &Options,
    base_dir: &Path,
    head_dir: &Path,
    summary: &DiffSummary,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(report_dir)
        .map_err(|e| format!("无法创建报告目录 {}：{e}", report_dir.display()))?;

    if !summary.diffs.is_empty() {
        let images_dir = report_dir.join("images");
        std::fs::create_dir_all(&images_dir)
            .map_err(|e| format!("无法创建图片目录 {}：{e}", images_dir.display()))?;

        for (name, diff) in &summary.diffs {
            let base_src = base_dir.join(name);
            let head_src = head_dir.join(name);
            if base_src.is_file() {
                std::fs::copy(&base_src, images_dir.join(format!("base-{name}")))
                    .map_err(|e| format!("复制基线图片 {name} 失败：{e}"))?;
            }
            if head_src.is_file() {
                std::fs::copy(&head_src, images_dir.join(format!("head-{name}")))
                    .map_err(|e| format!("复制当前图片 {name} 失败：{e}"))?;
            }
            if let FileDiff::Pixels(pixel_diff) = diff {
                let base_bytes = std::fs::read(&base_src)
                    .map_err(|e| format!("读取基线图片 {name} 失败：{e}"))?;
                let head_bytes = std::fs::read(&head_src)
                    .map_err(|e| format!("读取当前图片 {name} 失败：{e}"))?;
                let diff_png = render_diff_png(&base_bytes, &head_bytes, pixel_diff)?;
                std::fs::write(images_dir.join(format!("diff-{name}")), diff_png)
                    .map_err(|e| format!("写入差异图片 {name} 失败：{e}"))?;
            }
        }
    }

    let html = build_report_html(opts, summary);
    let index_path = report_dir.join("index.html");
    std::fs::write(&index_path, html)
        .map_err(|e| format!("无法写入报告 {}：{e}", index_path.display()))?;
    Ok(index_path)
}

fn build_report_html(opts: &Options, summary: &DiffSummary) -> String {
    let mut html = String::new();
    let _ = writeln!(
        html,
        r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Plinth Snapshot Diff</title>
<style>
  :root {{ color-scheme: light dark; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }}
  body {{ margin: 0; padding: 24px; background: #f6f7f9; color: #1f2328; line-height: 1.5; }}
  @media (prefers-color-scheme: dark) {{
    body {{ background: #14171a; color: #e6edf3; }}
    .panel, .card, table {{ background: #1c2128; border-color: #30363d; }}
    th, td {{ border-color: #30363d; }}
    .meta {{ color: #8b949e; }}
    a {{ color: #58a6ff; }}
    .ok {{ background: #12261e; border-color: #2ea043; color: #7ee787; }}
    figure {{ background: #0d1117; border-color: #30363d; }}
  }}
  h1 {{ margin: 0 0 8px; font-size: 20px; }}
  h2 {{ margin: 24px 0 12px; font-size: 16px; }}
  .meta {{ margin: 0 0 16px; color: #57606a; font-size: 13px; }}
  .meta code {{ padding: 1px 5px; border-radius: 4px; background: rgba(128,128,128,0.14); }}
  .panel {{ padding: 12px 16px; border: 1px solid #d0d7de; border-radius: 8px; background: #fff; margin-bottom: 16px; }}
  .ok {{ background: #dafbe1; border-color: #2da44e; color: #116329; }}
  table {{ width: 100%; border-collapse: collapse; background: #fff; border: 1px solid #d0d7de; border-radius: 8px; overflow: hidden; font-size: 13px; }}
  th, td {{ padding: 8px 10px; border-bottom: 1px solid #d0d7de; text-align: left; vertical-align: top; }}
  tr:last-child td {{ border-bottom: none; }}
  .card {{ margin: 16px 0; padding: 14px; border: 1px solid #d0d7de; border-radius: 8px; background: #fff; }}
  .card-head {{ display: flex; flex-wrap: wrap; align-items: baseline; justify-content: space-between; gap: 8px; margin-bottom: 10px; }}
  .card-title {{ font-weight: 600; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 13px; word-break: break-all; }}
  .badge {{ font-size: 12px; color: #cf222e; font-weight: 600; }}
  .grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(260px, 1fr)); gap: 10px; }}
  figure {{ margin: 0; padding: 8px; border: 1px solid #d0d7de; border-radius: 6px; background: #f6f8fa; }}
  figcaption {{ margin-bottom: 6px; font-size: 12px; font-weight: 600; }}
  img {{ display: block; max-width: 100%; height: auto; border-radius: 3px; }}
  details {{ margin-top: 20px; }}
  summary {{ cursor: pointer; font-weight: 600; font-size: 14px; }}
  a {{ color: #0969da; text-decoration: none; }}
  a:hover {{ text-decoration: underline; }}
</style>
</head>
<body>
<h1>Plinth Snapshot Diff</h1>
<p class="meta">基线 <code>{}</code> · 筛选 <code>{}</code> · 差异 <strong>{}</strong> / {} 张 · 跳过 {} 张</p>"#,
        escape_html(&opts.base),
        escape_html(&opts.filter),
        summary.diffs.len(),
        summary.total,
        summary.skipped_entries.len(),
    );

    if summary.diffs.is_empty() {
        let _ = writeln!(
            html,
            r#"<div class="panel ok">0 / {} 张不同（排除清单外无差异）。</div>"#,
            summary.total
        );
    } else {
        let _ = writeln!(
            html,
            "<table><thead><tr><th>快照</th><th>类型</th><th>摘要</th></tr></thead><tbody>"
        );
        for (idx, (name, diff)) in summary.diffs.iter().enumerate() {
            let (kind, desc) = diff_label(diff);
            let _ = writeln!(
                html,
                r##"<tr><td><a href="#diff-{idx}">{}</a></td><td>{}</td><td>{}</td></tr>"##,
                escape_html(name),
                escape_html(kind),
                escape_html(&desc),
            );
        }
        let _ = writeln!(html, "</tbody></table>");

        for (idx, (name, diff)) in summary.diffs.iter().enumerate() {
            let (kind, desc) = diff_label(diff);
            let _ = writeln!(
                html,
                r#"<section class="card" id="diff-{idx}"><div class="card-head"><span class="card-title">{}</span><span class="badge">{} · {}</span></div><div class="grid">"#,
                escape_html(name),
                escape_html(kind),
                escape_html(&desc),
            );
            match diff {
                FileDiff::Pixels(_) => {
                    write_figure(&mut html, "基线 Base", &format!("base-{name}"));
                    write_figure(&mut html, "当前 Head", &format!("head-{name}"));
                    write_figure(&mut html, "差异高亮 Diff", &format!("diff-{name}"));
                }
                FileDiff::DimensionMismatch { .. } | FileDiff::BytesOnly => {
                    write_figure(&mut html, "基线 Base", &format!("base-{name}"));
                    write_figure(&mut html, "当前 Head", &format!("head-{name}"));
                }
                FileDiff::Added => {
                    write_figure(&mut html, "当前 Head", &format!("head-{name}"));
                }
                FileDiff::Removed => {
                    write_figure(&mut html, "基线 Base", &format!("base-{name}"));
                }
            }
            let _ = writeln!(html, "</div></section>");
        }
    }

    if !summary.skipped_entries.is_empty() {
        let _ = writeln!(
            html,
            "<details><summary>已按排除清单跳过 {} 张</summary><table><thead><tr><th>快照</th><th>原因</th></tr></thead><tbody>",
            summary.skipped_entries.len()
        );
        for (file, reason) in &summary.skipped_entries {
            let _ = writeln!(
                html,
                "<tr><td><code>{}</code></td><td>{}</td></tr>",
                escape_html(file),
                escape_html(reason),
            );
        }
        let _ = writeln!(html, "</tbody></table></details>");
    }

    let _ = writeln!(html, "</body>\n</html>");
    html
}

fn write_figure(html: &mut String, label: &str, filename: &str) {
    let encoded = encode_uri_component(filename);
    let _ = writeln!(
        html,
        r#"<figure><figcaption>{}</figcaption><a href="images/{encoded}" target="_blank" rel="noopener"><img src="images/{encoded}" alt="{}"></a></figure>"#,
        escape_html(label),
        escape_html(filename),
    );
}

fn diff_label(diff: &FileDiff) -> (&'static str, String) {
    match diff {
        FileDiff::Added => ("新增", "仅当前分支有".to_owned()),
        FileDiff::Removed => ("移除", "仅基线有".to_owned()),
        FileDiff::DimensionMismatch { base, head } => (
            "尺寸不同",
            format!("基线 {}x{}，当前 {}x{}", base.0, base.1, head.0, head.1),
        ),
        FileDiff::Pixels(p) => {
            let total = (p.width as usize) * (p.height as usize);
            let pct = if total > 0 {
                (p.changed_pixels as f64) * 100.0 / (total as f64)
            } else {
                0.0
            };
            (
                "像素不同",
                format!(
                    "{} 个像素（{pct:.3}%，{}x{}，包围框 ({}, {})..=({}, {})）",
                    p.changed_pixels, p.width, p.height, p.min_x, p.min_y, p.max_x, p.max_y
                ),
            )
        }
        FileDiff::BytesOnly => ("字节不同", "PNG 解码结构一致".to_owned()),
    }
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn encode_uri_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_rgba(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, w, h);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(rgba).unwrap();
        }
        out
    }

    fn encode_rgb(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, w, h);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(rgb).unwrap();
        }
        out
    }

    #[test]
    fn parse_args_supports_report_dir_and_rejects_missing_value() {
        let opts = parse_args(&[
            "--base".to_owned(),
            "main".to_owned(),
            "--filter".to_owned(),
            "preview::".to_owned(),
            "--include-ignored".to_owned(),
            "--report-dir".to_owned(),
            "target/diff-report".to_owned(),
        ])
        .unwrap();
        assert_eq!(
            opts,
            Options {
                base: "main".to_owned(),
                filter: "preview::".to_owned(),
                include_ignored: true,
                report_dir: Some(PathBuf::from("target/diff-report")),
            }
        );
        let err = parse_args(&["--report-dir".to_owned()]).unwrap_err();
        assert!(err.contains("--report-dir"));
    }

    #[test]
    fn identical_and_single_pixel_diff_report_exact_bbox() {
        let base_dir = tempfile::tempdir().unwrap();
        let head_dir = tempfile::tempdir().unwrap();
        let img = vec![0u8; 4 * 3 * 4];
        let mut changed = img.clone();
        // (x=2, y=1) 处的像素
        let off = (4 + 2) * 4;
        changed[off] = 255;
        changed[off + 3] = 255;

        let same_png = encode_rgba(4, 3, &img);
        let diff_png = encode_rgba(4, 3, &changed);

        std::fs::write(base_dir.path().join("same.png"), &same_png).unwrap();
        std::fs::write(head_dir.path().join("same.png"), &same_png).unwrap();
        std::fs::write(base_dir.path().join("one.png"), &same_png).unwrap();
        std::fs::write(head_dir.path().join("one.png"), &diff_png).unwrap();

        let summary = compare_dirs(base_dir.path(), head_dir.path(), &BTreeMap::new()).unwrap();
        assert_eq!(summary.total, 2);
        assert!(summary.skipped_entries.is_empty());
        assert_eq!(
            summary.diffs,
            vec![(
                "one.png".to_owned(),
                FileDiff::Pixels(PixelDiff {
                    width: 4,
                    height: 3,
                    changed_pixels: 1,
                    min_x: 2,
                    min_y: 1,
                    max_x: 2,
                    max_y: 1,
                })
            )]
        );
    }

    #[test]
    fn dimension_mismatch_added_removed_and_ignore_list() {
        let base_dir = tempfile::tempdir().unwrap();
        let head_dir = tempfile::tempdir().unwrap();
        let a = encode_rgba(2, 2, &[0u8; 16]);
        let b = encode_rgba(3, 2, &[0u8; 24]);

        std::fs::write(base_dir.path().join("size.png"), &a).unwrap();
        std::fs::write(head_dir.path().join("size.png"), &b).unwrap();
        std::fs::write(base_dir.path().join("ignored.png"), &a).unwrap();
        std::fs::write(head_dir.path().join("ignored.png"), &b).unwrap();
        std::fs::write(base_dir.path().join("gone.png"), &a).unwrap();
        std::fs::write(head_dir.path().join("new.png"), &a).unwrap();

        let ignore = BTreeMap::from([("ignored.png".to_owned(), "font timing".to_owned())]);
        let summary = compare_dirs(base_dir.path(), head_dir.path(), &ignore).unwrap();
        assert_eq!(summary.total, 4);
        assert_eq!(
            summary.skipped_entries,
            vec![("ignored.png".to_owned(), "font timing".to_owned())]
        );
        assert_eq!(
            summary.diffs,
            vec![
                ("gone.png".to_owned(), FileDiff::Removed),
                ("new.png".to_owned(), FileDiff::Added),
                (
                    "size.png".to_owned(),
                    FileDiff::DimensionMismatch {
                        base: (2, 2),
                        head: (3, 2),
                    }
                ),
            ]
        );
    }

    #[test]
    fn render_diff_png_highlights_changed_pixel_bbox_and_dimmed_context() {
        let w = 10u32;
        let h = 10u32;
        // RGBA 输入：背景纯白 (255, 255, 255, 255)
        let base_rgba = vec![255u8; (w * h * 4) as usize];
        let mut head_rgba = base_rgba.clone();
        // (x=5, y=5) 改成蓝色
        let changed_off = (5 * w as usize + 5) * 4;
        head_rgba[changed_off..changed_off + 4].copy_from_slice(&[0, 0, 255, 255]);

        let diff = PixelDiff {
            width: w,
            height: h,
            changed_pixels: 1,
            min_x: 5,
            min_y: 5,
            max_x: 5,
            max_y: 5,
        };
        let rendered = render_diff_png(
            &encode_rgba(w, h, &base_rgba),
            &encode_rgba(w, h, &head_rgba),
            &diff,
        )
        .unwrap();
        let (rw, rh, rgba) = decode_png_rgba(&rendered).unwrap();
        assert_eq!((rw, rh), (w, h));
        let px = |x: usize, y: usize| -> [u8; 4] {
            let off = (y * w as usize + x) * 4;
            [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]]
        };
        // 变动像素标红
        assert_eq!(px(5, 5), DIFF_PIXEL_RGBA);
        // 包围框外扩 2px 后为 (3..=7, 3..=7)，边框标琥珀色
        assert_eq!(px(3, 3), BBOX_BORDER_RGBA);
        assert_eq!(px(7, 5), BBOX_BORDER_RGBA);
        // 边框外背景变为变暗灰度（纯白 luma=254 -> 247）
        let expected_gray = 247u8;
        assert_eq!(px(0, 0), [expected_gray, expected_gray, expected_gray, 255]);

        // RGB 输入也应正常解码并生成高亮像素
        let base_rgb = vec![100u8; (w * h * 3) as usize];
        let mut head_rgb = base_rgb.clone();
        let rgb_off = (5 * w as usize + 5) * 3;
        head_rgb[rgb_off..rgb_off + 3].copy_from_slice(&[200, 10, 10]);
        let rendered_rgb = render_diff_png(
            &encode_rgb(w, h, &base_rgb),
            &encode_rgb(w, h, &head_rgb),
            &diff,
        )
        .unwrap();
        let (_, _, rgba_from_rgb) = decode_png_rgba(&rendered_rgb).unwrap();
        assert_eq!(
            &rgba_from_rgb[changed_off..changed_off + 4],
            &DIFF_PIXEL_RGBA
        );
    }

    #[test]
    fn write_report_covers_all_diff_kinds_escapes_html_and_skips_images_when_clean() {
        let base_dir = tempfile::tempdir().unwrap();
        let head_dir = tempfile::tempdir().unwrap();
        let report_dir = tempfile::tempdir().unwrap();

        let a = encode_rgba(4, 4, &[255u8; 4 * 4 * 4]);
        let mut b_buf = vec![255u8; 4 * 4 * 4];
        b_buf[0] = 0;
        let b = encode_rgba(4, 4, &b_buf);
        let c = encode_rgba(5, 4, &[255u8; 5 * 4 * 4]);

        std::fs::write(base_dir.path().join("px.png"), &a).unwrap();
        std::fs::write(head_dir.path().join("px.png"), &b).unwrap();
        std::fs::write(base_dir.path().join("size.png"), &a).unwrap();
        std::fs::write(head_dir.path().join("size.png"), &c).unwrap();
        std::fs::write(base_dir.path().join("gone.png"), &a).unwrap();
        std::fs::write(head_dir.path().join("new.png"), &a).unwrap();
        std::fs::write(base_dir.path().join("bytes.png"), &a).unwrap();
        std::fs::write(head_dir.path().join("bytes.png"), &a).unwrap();

        let summary = DiffSummary {
            diffs: vec![
                (
                    "px.png".to_owned(),
                    FileDiff::Pixels(PixelDiff {
                        width: 4,
                        height: 4,
                        changed_pixels: 1,
                        min_x: 0,
                        min_y: 0,
                        max_x: 0,
                        max_y: 0,
                    }),
                ),
                (
                    "size.png".to_owned(),
                    FileDiff::DimensionMismatch {
                        base: (4, 4),
                        head: (5, 4),
                    },
                ),
                ("gone.png".to_owned(), FileDiff::Removed),
                ("new.png".to_owned(), FileDiff::Added),
                ("bytes.png".to_owned(), FileDiff::BytesOnly),
            ],
            skipped_entries: vec![("ignored.png".to_owned(), "font <jitter>".to_owned())],
            total: 6,
        };
        let opts = Options {
            base: "dev<tag>".to_owned(),
            filter: "snap&\"test\"".to_owned(),
            include_ignored: false,
            report_dir: Some(report_dir.path().to_path_buf()),
        };

        let index_path = write_report(
            report_dir.path(),
            &opts,
            base_dir.path(),
            head_dir.path(),
            &summary,
        )
        .unwrap();
        assert!(index_path.is_file());
        let html = std::fs::read_to_string(&index_path).unwrap();
        assert!(html.contains("dev&lt;tag&gt;"));
        assert!(html.contains("snap&amp;&quot;test&quot;"));
        assert!(html.contains("font &lt;jitter&gt;"));

        let images = report_dir.path().join("images");
        for expected in [
            "base-px.png",
            "head-px.png",
            "diff-px.png",
            "base-size.png",
            "head-size.png",
            "base-gone.png",
            "head-new.png",
            "base-bytes.png",
            "head-bytes.png",
        ] {
            assert!(images.join(expected).is_file(), "missing {expected}");
        }

        // 无差异时不创建 images/ 目录
        let clean_report = tempfile::tempdir().unwrap();
        let clean_summary = DiffSummary {
            diffs: Vec::new(),
            skipped_entries: Vec::new(),
            total: 3,
        };
        let clean_index = write_report(
            clean_report.path(),
            &opts,
            base_dir.path(),
            head_dir.path(),
            &clean_summary,
        )
        .unwrap();
        assert!(clean_index.is_file());
        assert!(!clean_report.path().join("images").exists());
        let clean_html = std::fs::read_to_string(&clean_index).unwrap();
        assert!(clean_html.contains("0 / 3 张不同"));
    }

    #[test]
    fn snapshot_comparison_needs_at_least_one_non_ignored_example() {
        let base = tempfile::tempdir().unwrap();
        let head = tempfile::tempdir().unwrap();
        assert!(compare_dirs(base.path(), head.path(), &BTreeMap::new()).is_err());
        let ignore = BTreeMap::from([("ignored.png".to_owned(), "unstable".to_owned())]);
        std::fs::write(base.path().join("ignored.png"), b"same").unwrap();
        std::fs::write(head.path().join("ignored.png"), b"same").unwrap();
        assert!(compare_dirs(base.path(), head.path(), &ignore).is_err());
    }

    #[test]
    fn prepare_base_worktree_reuses_clean_head_and_updates_on_new_commit() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let wt = tmp.path().join("base-wt");
        std::fs::create_dir_all(&repo).unwrap();

        let git = |cwd: &Path, args: &[&str]| {
            let status = Command::new("git")
                .args(args)
                .current_dir(cwd)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed in {}", cwd.display());
        };
        let commit = |msg: &str| {
            git(
                &repo,
                &[
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.com",
                    "commit",
                    "-m",
                    msg,
                ],
            );
        };

        git(&repo, &["init", "-b", "dev"]);
        std::fs::write(repo.join("sample.txt"), "v1\n").unwrap();
        git(&repo, &["add", "sample.txt"]);
        commit("first");
        let rev1 = resolve_commit(&repo, "HEAD").unwrap();

        std::fs::write(repo.join("sample.txt"), "v2\n").unwrap();
        git(&repo, &["add", "sample.txt"]);
        commit("second");
        let rev2 = resolve_commit(&repo, "HEAD").unwrap();

        let foreign = tmp.path().join("foreign");
        std::fs::create_dir(&foreign).unwrap();
        std::fs::write(foreign.join("notes.md"), b"keep").unwrap();
        assert!(prepare_base_worktree(&repo, &foreign, &rev1).is_err());
        assert_eq!(std::fs::read(foreign.join("notes.md")).unwrap(), b"keep");

        // 首次创建在 rev1
        prepare_base_worktree(&repo, &wt, &rev1).unwrap();
        assert_eq!(
            std::fs::read_to_string(wt.join("sample.txt")).unwrap(),
            "v1\n"
        );
        let mtime_before = std::fs::metadata(wt.join("sample.txt"))
            .unwrap()
            .modified()
            .unwrap();

        // 再次调用同一提交且工作树干净：保持文件不变（不触发重写）
        prepare_base_worktree(&repo, &wt, &rev1).unwrap();
        let mtime_after = std::fs::metadata(wt.join("sample.txt"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(mtime_before, mtime_after);

        // A dirty checkout does not belong to the benchmark. Never discard its files.
        std::fs::write(wt.join("stray.txt"), "temp\n").unwrap();
        assert!(prepare_base_worktree(&repo, &wt, &rev2).is_err());
        assert_eq!(std::fs::read(wt.join("stray.txt")).unwrap(), b"temp\n");
        assert_eq!(resolve_commit(&wt, "HEAD").unwrap(), rev1);
        std::fs::remove_file(wt.join("stray.txt")).unwrap();
        prepare_base_worktree(&repo, &wt, &rev2).unwrap();
        assert_eq!(
            std::fs::read_to_string(wt.join("sample.txt")).unwrap(),
            "v2\n"
        );
        assert!(!wt.join("stray.txt").exists());
        assert_eq!(resolve_commit(&wt, "HEAD").unwrap(), rev2);

        let _ = Command::new("git")
            .args(["worktree", "remove", "--force"])
            .arg(&wt)
            .current_dir(&repo)
            .status();
    }
}
