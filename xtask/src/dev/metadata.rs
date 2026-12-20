//! 分层检查和增量测试共用 Cargo 声明的依赖，包含开发、构建、可选和其他平台的依赖。

use super::Member;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Deserialize)]
struct Metadata {
    workspace_root: PathBuf,
    workspace_members: BTreeSet<String>,
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    manifest_path: PathBuf,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    path: Option<PathBuf>,
}

// 只读取成员清单，不解析外部依赖树，也不根据当前平台或启用的功能裁剪依赖。
fn read_metadata(root: &Path) -> Result<Metadata, String> {
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(root)
        .args([
            "metadata",
            "--format-version=1",
            "--no-deps",
            "--offline",
            "--locked",
        ])
        .output()
        .map_err(|e| format!("无法运行 cargo metadata：{e}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata 失败：{}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("无法解析 cargo metadata 输出：{e}"))
}

/// 按目录返回工作区成员和它们对其他成员的直接依赖。
///
/// # Errors
///
/// Cargo 执行失败、元数据不完整或成员目录不在工作区内时返回原因。
pub(super) fn members(root: &Path) -> Result<Vec<Member>, String> {
    let metadata = read_metadata(root)?;
    let mut packages = BTreeMap::new();
    for package in &metadata.packages {
        if metadata.workspace_members.contains(&package.id) {
            let dir = package
                .manifest_path
                .parent()
                .ok_or_else(|| format!("无法确定 {} 的包目录", package.name))?;
            packages.insert(dir, package);
        }
    }
    if packages.len() != metadata.workspace_members.len() {
        return Err("cargo metadata 未列出所有工作区成员".into());
    }

    let mut members = Vec::with_capacity(packages.len());
    for (&path, package) in &packages {
        let dir = path
            .strip_prefix(&metadata.workspace_root)
            .map_err(|_| format!("{} 不在工作区内", path.display()))?;
        // Cargo 已将别名还原为 name。还要核对路径，避免误认同名的外部包。
        let deps = package
            .dependencies
            .iter()
            .filter(|dep| dep.name != package.name)
            .filter_map(|dep| {
                let target = packages.get(dep.path.as_deref()?)?;
                (target.name == dep.name).then(|| dep.name.clone())
            })
            .collect();
        members.push(Member {
            name: package.name.clone(),
            dir: dir.to_owned(),
            deps,
        });
    }
    Ok(members)
}
