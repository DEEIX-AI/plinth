//! 产品版本号。
//!
//! 版本号写在仓库根目录的 `VERSION` 文件里，编译时嵌入；发布脚本读的是同一个文件
//! （`release/common/version.mjs`）。各 crate 的包版本（`CARGO_PKG_VERSION`）不随发布变化：
//! 包版本参与编译产物的散列，一变所有 crate 都要从头重新编译，旧产物留在 `target` 里。

/// 产品版本号，例如 `0.1.592`。
pub const VERSION: &str = include_str!("../../../VERSION").trim_ascii();

/// 开发版显示构建号和短提交标识。正式版只显示产品版本号。
pub fn display_version() -> String {
    let sha = env!("PLINTH_DEV_COMMIT");
    describe(sha.get(..12).unwrap_or(sha), env!("PLINTH_DEV_BUILD"))
}

/// 诊断信息保留完整提交标识，方便准确定位开发构建。
pub fn diagnostic_version() -> String {
    describe(env!("PLINTH_DEV_COMMIT"), env!("PLINTH_DEV_BUILD"))
}

fn describe(commit: &str, number: &str) -> String {
    match (commit, number) {
        ("", _) => VERSION.to_owned(),
        (sha, "") => format!("{VERSION} ({sha})"),
        (sha, n) => format!("{VERSION} ({n} · {sha})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_identity_is_separate_from_the_release_version() {
        assert_eq!(describe("", ""), VERSION);
        assert_eq!(describe("abc", ""), format!("{VERSION} (abc)"));
        assert_eq!(describe("abc", "424"), format!("{VERSION} (424 · abc)"));
    }
}
