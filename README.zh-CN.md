# Plinth（私有开发仓库）

[English](./README.md)

本私有仓库（`Loosand/plinth`，remote `origin`）用于 Plinth **`v0.1.0+`** 闭源版本的日常开发、本地测试与构建发布。  
公开仓库 [DEEIX-AI/plinth](https://github.com/DEEIX-AI/plinth)（remote `public`）的源码已归档于 `v0.0.8`，仅继续作为对外发布 **Releases**、自动更新通道 **`update-channels`** 与用户 **Issues** 反馈入口。

---

## 本地开发与验证命令

```bash
python3 scripts/dev.py                          # macOS 热重载开发版（独立测试配置，不污染正式笔记）
cargo run --release -- <笔记目录>               # 启动 Release 版本并打开指定目录
cargo xtask test                                # 测试相对 HEAD 有变动的 crate
cargo xtask test --all                          # 运行全量 workspace 测试
cargo xtask bench                               # 运行启动、内存与滚动性能基准
cargo clippy --workspace --all-targets -- -D warnings
node release/common/check-release.mjs           # 校验 VERSION 与中英文 CHANGELOG 格式
node --test release/common/release.test.mjs     # 发布脚本单元测试
```

说明：私有仓 `.github/workflows/ci.yml` 已设为仅手动触发（`workflow_dispatch`），日常本地合入 `dev` 后直接推送即可，避免消耗私有仓库 CI 额度。

---

## 跨仓自动发版流程（`Loosand/plinth` -> `DEEIX-AI/plinth`）

向私有仓 `origin` 推送版本 Tag（如 `v0.1.0-beta.4` 或 `v0.1.0`）后，会自动触发 `.github/workflows/release.yml`，在私有仓库完成 macOS / Linux / Windows 安装包构建，并由 `release/common/publish.mjs` 跨仓把 Release 产物、`SHA256SUMS` 与 `update-channels` 更新索引直接发布到 **`DEEIX-AI/plinth`**（公开仓不会露出私有源码）。

发版前检查清单：

1. 更新根目录 `VERSION`（例如 `0.1.0-beta.4` 或 `0.1.0`）。
2. 在 `CHANGELOG.md` 与 `CHANGELOG.zh-CN.md` 添加对应版本号的分类更新日志。
3. 本地验证发布元数据与单测：
   ```bash
   node release/common/check-release.mjs
   node --test release/common/release.test.mjs
   ```
4. 提交到 `dev` 并推送 `origin/dev`，然后打附注标签并推送：
   ```bash
   git tag -a "v$(node release/common/version.mjs)" -m "Release v$(node release/common/version.mjs)"
   git push origin "v$(node release/common/version.mjs)"
   ```
5. 若为 `vX.Y.Z` 正式版，可按需手动触发 **Release · Sync website**（`workflow_dispatch`）同步官网 `Loosand/plinth-site`。

### 私有仓需配置的 Secrets（`Loosand/plinth`）

配置地址：`https://github.com/Loosand/plinth/settings/secrets/actions`

| Secret 名称 | 用途 | 配置说明 |
| --- | --- | --- |
| `PUBLIC_RELEASE_TOKEN` | 跨仓发版（必填） | Fine-grained PAT，权限范围仅选 `DEEIX-AI/plinth`，权限为 **Contents: Read and write** |
| `PLINTH_UPDATE_PRIVATE_KEY` | 更新包签名（必填） | 与原公开仓完全一致的 Ed25519 私钥，确保 `v0.0.8` / `beta` 用户可无缝自动更新 |
| `PLINTH_SITE_SYNC_TOKEN` | 同步官网（可选） | 针对 `Loosand/plinth-site` 的 **Contents: Read and write** Fine-grained PAT |
| `APPLE_*` / `SIGN_AND_NOTARIZE_*` | macOS 签名与公证（可选） | 如需发布签名版 DMG，沿用原有 Apple 证书与公证配置 |
