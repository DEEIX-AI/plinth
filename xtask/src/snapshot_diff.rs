//! 离屏快照逐字节对比工具（`cargo xtask snapshot-diff [--base 提交] [--filter 模式] [--include-ignored]`）。
//!
//! 在临时目录建立基线提交的分离工作树，与当前工作树分别运行 `plinth-app` 的离屏快照测试，
//! 逐字节比较导出的 PNG；存在差异时用 `png` crate 解码并报告不同像素数与包围框。

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

use crate::root;

/// 仓库内提交的已知不确定快照排除清单（相对 workspace 根目录）。
const IGNORE_FILE: &str = "xtask/snapshot-diff-ignore.json";

#[derive(Debug, Clone, Deserialize)]
struct IgnoreEntry {
    file: String,
    #[expect(
        dead_code,
        reason = "reason field in the ignore manifest is for human review"
    )]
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
    skipped: usize,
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

struct Options {
    base: String,
    filter: String,
    include_ignored: bool,
}

struct TempWorktree {
    repo_root: PathBuf,
    path: PathBuf,
    active: bool,
}

impl TempWorktree {
    fn add(repo_root: &Path, path: &Path, rev: &str) -> Result<Self, String> {
        let status = Command::new("git")
            .args(["worktree", "add", "--detach"])
            .arg(path)
            .arg(rev)
            .current_dir(repo_root)
            .status()
            .map_err(|e| format!("无法启动 git worktree add：{e}"))?;
        if !status.success() {
            return Err(format!("git worktree add 失败（{status}）"));
        }
        Ok(Self {
            repo_root: repo_root.to_path_buf(),
            path: path.to_path_buf(),
            active: true,
        })
    }
}

impl Drop for TempWorktree {
    fn drop(&mut self) {
        if self.active {
            let _ = Command::new("git")
                .args(["worktree", "remove", "--force"])
                .arg(&self.path)
                .current_dir(&self.repo_root)
                .status();
            self.active = false;
        }
    }
}

/// 运行 `cargo xtask snapshot-diff`。
///
/// # Errors
///
/// 参数不认识、临时工作树操作失败、快照测试失败或读取清单失败时返回错误描述。
pub fn run(args: &[String]) -> Result<bool, String> {
    let opts = parse_args(args)?;
    let repo_root = root();
    let ignore = if opts.include_ignored {
        BTreeSet::new()
    } else {
        load_ignore_list(&repo_root.join(IGNORE_FILE))?
    };

    let tmp = tempfile::tempdir().map_err(|e| format!("无法创建临时目录：{e}"))?;
    let base_wt_path = tmp.path().join("base-wt");
    let shots_base = tmp.path().join("shots-base");
    let shots_head = tmp.path().join("shots-head");
    std::fs::create_dir_all(&shots_base).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&shots_head).map_err(|e| e.to_string())?;

    let target_dir = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo_root.join("target"));

    println!(
        "准备基线工作树（{}），筛选条件：`{}`……",
        opts.base, opts.filter
    );
    let _wt = TempWorktree::add(&repo_root, &base_wt_path, &opts.base)?;

    println!("运行基线快照测试……");
    run_snapshots(&base_wt_path, &shots_base, &target_dir, &opts.filter)?;

    println!("运行当前工作树快照测试……");
    run_snapshots(&repo_root, &shots_head, &target_dir, &opts.filter)?;

    let summary = compare_dirs(&shots_base, &shots_head, &ignore)?;
    if summary.skipped > 0 {
        println!("已按排除清单跳过 {} 个已知不确定快照。", summary.skipped);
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
    for (name, diff) in summary.diffs {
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
            "--include-ignored" => include_ignored = true,
            other => {
                return Err(format!(
                    "snapshot-diff 不认识参数 {other}；用法：cargo xtask snapshot-diff [--base 提交] [--filter 模式] [--include-ignored]"
                ));
            }
        }
    }
    Ok(Options {
        base,
        filter,
        include_ignored,
    })
}

fn load_ignore_list(path: &Path) -> Result<BTreeSet<String>, String> {
    if !path.is_file() {
        return Ok(BTreeSet::new());
    }
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("无法读取 {}：{e}", path.display()))?;
    let entries: Vec<IgnoreEntry> =
        serde_json::from_str(&text).map_err(|e| format!("解析 {} 失败：{e}", path.display()))?;
    Ok(entries.into_iter().map(|e| e.file).collect())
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
    ignore: &BTreeSet<String>,
) -> Result<DiffSummary, String> {
    let base_files = list_pngs(base_dir)?;
    let head_files = list_pngs(head_dir)?;
    let all_names: BTreeSet<String> = base_files
        .keys()
        .chain(head_files.keys())
        .cloned()
        .collect();
    let total = all_names.len();
    let mut skipped = 0;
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
            if ignore.contains(&name) {
                skipped += 1;
            } else {
                diffs.push((name, d));
            }
        }
    }
    Ok(DiffSummary {
        diffs,
        skipped,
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

        let summary = compare_dirs(base_dir.path(), head_dir.path(), &BTreeSet::new()).unwrap();
        assert_eq!(summary.total, 2);
        assert_eq!(summary.skipped, 0);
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

        let ignore = BTreeSet::from(["ignored.png".to_owned()]);
        let summary = compare_dirs(base_dir.path(), head_dir.path(), &ignore).unwrap();
        assert_eq!(summary.total, 4);
        assert_eq!(summary.skipped, 1);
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
}
