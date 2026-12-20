# <img src="./docs/brand/mark.svg" width="38" align="center" alt=""> Plinth（私有开发仓库）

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

### 查看滚动和输入性能

在桌面版的 **设置 → 通用 → 应用程序** 中打开 **开发者模式**（`ui.developerMode`，默认关闭）。打开文档后，编辑器右上角会显示本地性能面板。建议使用 Release 构建测试。

- **帧率与帧间隔** 来自应用提交的时间戳。静止 300 ms 后显示「空闲」并保留最后一组读数。按需绘制时，低 FPS 也可能只是输入稀疏。实际显示帧数还取决于系统合成器。
- **长间隔** 显示连续纵向滚动时，提交间隔超过 1.5 个刷新周期的次数和总间隔数。120 Hz 下阈值约为 12.5 ms。**滚动复用** 是实际搬移已有像素的滚动帧占比。
- **渲染** 柱状图记录最近 60 帧，横线代表一个刷新周期。红色表示渲染超时，橙色表示滚动提交间隔过长但渲染未超时。面板列出上次慢帧的主要阶段和总耗时。跳帧比例仅统计因呈现缓冲不可用而跳过的绘制尝试。
- **输入延迟** 从应用收到引起编辑的按键或输入法提交事件算到下一次画面提交。同一帧包含多次编辑时取最早的事件。输入 P95 独立保留最近 60 次有编辑的提交。

P95 是第 95 百分位。面板逐帧采样，每 100 ms 更新一次读数，空闲时补上最后一帧。数据只保留在内存中，切换文档、切换源码与 Markdown 预览或关闭面板时重置。绘制面板仍有开销，默认基准关闭面板。对照测量时，可在 `PLINTH_BENCH=wheel-preview` 的命令中加上 `PLINTH_BENCH_HUD=1`。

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
| `PLINTH_UPDATE_PRIVATE_KEY` | 新组更新签名 | 签署预发布版及 0.1.0 起的默认安装包与清单 |
| `PLINTH_LEGACY_UPDATE_PRIVATE_KEY` | 旧组更新签名 | 签署 0.0.x 维护版和后续正式版的[兼容更新包及清单](release/update-migration.md) |
| `PLINTH_SITE_SYNC_TOKEN` | 同步官网（可选） | 针对 `Loosand/plinth-site` 的 **Contents: Read and write** Fine-grained PAT |
| `APPLE_*` / `SIGN_AND_NOTARIZE_*` | macOS 签名与公证（可选） | 如需发布签名版 DMG，沿用原有 Apple 证书与公证配置 |
