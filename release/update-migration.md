# 0.1.0 升级与更新签名兼容

## 用户如何升级

从 0.1.0 正式版起，同一份源码分别生成两组更新包。自动更新沿用已安装客户端的公钥。普通下载、官网、Scoop 和系统包管理器使用新组。两组共用应用标识、文档和设置目录。下面的升级路径以正式版已发布为前提。

| 已安装版本 | 首次获取正式版 | 安装后再次检查 |
| --- | --- | --- |
| 0.0.x，包含仅支持正式版的 0.0.9–11 | 在正式版通道检查 | 旧签名、原正式版地址 |
| 0.1.0-beta.2、beta.3 | 先选正式版，再检查 | 旧签名、原正式版地址 |
| 0.1.0-beta.4–7 | 先选测试版，等正式版同步到该通道后升级 | 新签名，可切到新的正式版地址 |
| 新组后续预发布版 | 用正式版通道，或在测试版通道收到正式版 | 新签名、新正式版地址 |

若旧版不能切换通道、测试通道已经有更高版本，或希望从旧组转到新组，请先保存文档并退出应用。从[官方正式版下载页](https://github.com/DEEIX-AI/plinth/releases/latest)选择与本机架构、安装方式匹配的普通安装包，核对同页 `SHA256SUMS` 后再安装。不要手动选择带 `-legacy` 的包。由系统包管理器安装的应用继续用原方式更新。不要删除工作区和配置。

0.0.8 和 beta.2 的旧测试地址 `releases/download/beta` 仍指向新签名的 beta.5。beta.3 又与 beta.4–7 共用 `update-channels/beta`。这些已安装的客户端无法通过一个静态清单同时验证两把公钥。发布及修复流程保留旧测试地址原样，不把旧组清单同步到新组测试通道。

## 发布规则

| 版本 | 构建及签名 | 正式版入口 | 测试版同步 |
| --- | --- | --- | --- |
| 0.0.x 维护版 | 仅 `legacy`，原文件名 | `appcast-*.xml` | 禁止 |
| 新预发布版 | 仅 `current`，原文件名 | 不改变 latest | 仅同步最高版本 |
| 0.1.0 及以上正式版 | 同一提交、两个独立构建 | 旧组 `appcast-*.xml`，新组 `current-appcast-*.xml` | 仅同步最高版本的新组清单，去掉文件名前缀 `current-`，保留签名字节 |

两组正式版入口均在 `https://github.com/DEEIX-AI/plinth/releases/latest/download/`。测试版入口在 `https://raw.githubusercontent.com/DEEIX-AI/plinth/update-channels/beta/`。新组的正式版配置用 `current-{feed}` 指定文件名，构建 macOS 应用和启动 Windows、Linux 客户端时分别展开。旧组只配置正式版。新组 0.1.0 预发布版在独立正式版入口尚不可用时，允许把旧签名的 0.0.x 显示为手动回退提示。该提示不携带可安装对象，不抢先覆盖本组成功的检查结果。0.1.0 正式版及之后终止此回退。

- `PLINTH_UPDATE_PRIVATE_KEY` 对应新组，`PLINTH_LEGACY_UPDATE_PRIVATE_KEY` 对应旧组。只在发布环境配置这两项。准备任务从所需密钥推导公钥并对照历史记录，缺失、混用或陌生密钥均中止。各平台配置步骤只用公钥，签名步骤按组选择一个密钥。
- 每个构建独立核对包内公钥、通道、架构和签名。macOS 核对最终 DMG 内的 `Info.plist`，Windows 和 Linux 检查可执行文件中的构建配置。旧组兼容包在平台名后加 `-legacy`。例如，旧清单引用 `Plinth-0.1.0-windows-x64-legacy.msi`，新组清单引用 `Plinth-0.1.0-windows-x64.msi`。旧组不重复发布 deb、rpm、Arch 包和便携包。
- 正式版应有 37 个 GitHub 文件，含 12 份清单、24 个安装文件和 `SHA256SUMS`。汇总时按固定公钥核对清单、版本、架构、URL、长度和载荷签名，拒绝重复使用同一个更新包。R2 只同步 25 个非清单文件。发布后的核验、Beta 修复和 R2 补传均使用相同的清单与文件映射。
- 保留 `SURequireSignedFeed` 和 `SUVerifyUpdateBeforeExtraction`。未来如需合并密钥，先单独规划 Developer ID 签名、公证和中间版本，参见 [Sparkle 密钥轮换说明](https://sparkle-project.org/documentation/#rotating-signing-keys)。

## 验证依据

历史清单位于 `release/common/fixtures/appcasts/`，按公开发布页的 `appcast-macos-arm64.xml` 原始字节保存。指纹取公钥 Base64 解码后的 SHA-256 前 16 位十六进制字符。清单签名只能证明该发布使用过对应密钥。检查安装包内公钥需另行核对下载文件的摘要和签名、只读挂载 DMG、读取 `SUPublicEDKey` 和通道地址。

| 签名组 | 指纹 | 已核对公开清单 | 已核对 Apple 芯片 DMG 中的公钥 |
| --- | --- | --- | --- |
| 旧组 | `ee00ed414af56892` | 0.0.1–11，beta.2–3 | 0.0.8–11，beta.2–3 |
| 新组 | `b259659f9e27ed2d` | beta.4–7 | beta.4–7 |

0.0.8、beta.3 和 beta.4 的四个平台清单曾分别通过 SHA256SUMS 和 Ed25519 验证。本轮另核对 0.0.9–11、beta.6–7 的 24 份多平台清单，以及这五个版本的 Apple 芯片 DMG 摘要、签名和包内更新配置。

2026-12-20 在本地只读核验了公开的两次发布。0.0.11 的 GitHub 资产 23 个、正式版入口 6 份清单、R2 资产 17 个均匹配。beta.7 的 GitHub 资产 21 个、测试版入口 6 份清单、R2 资产 15 个均匹配。当时 latest 为 0.0.11。此次核验未写入线上通道，也未覆盖 0.1.0 正式包的安装。

## 候选版验证

`node release/common/check-release.mjs` 核验 17 份历史清单。`node --test release/common/*.test.mjs` 用临时密钥模拟两组从历史入口获取 0.1.0、读取安装后配置并检查 0.1.1，同时验证缺包、错签、串组、清单损坏、较新 Beta 和单通道修复。`cargo xtask test --all` 检查客户端、打包工具和平台行为。

在候选提交的独立暂存目录汇集真实构建产物后，执行下列命令。它重建该目录的 `SHA256SUMS`，不会上传。

```bash
node release/common/publish.mjs --tag "v$(cat VERSION)" --sha "$(git rev-parse HEAD)" --dir release-assets --dry-run
```

上线前仍需在隔离的 Apple 芯片、Intel、Windows 和 Linux 环境中完成以下实装验证，并保存每次记录。

1. 记录源提交、平台、架构、安装类型、原公钥、所选通道、文档与草稿。先留存各入口最近可用的签名清单、关联资产及摘要。
2. 分别从两组历史版本升级，覆盖跳版、切换通道、取消、损坏包和失败后重试。Windows 同时验证 NSIS、MSI 和旧共享 UpgradeCode 的保护。失败时旧版本和数据应保持可用。
3. 重启后核对版本、文档、草稿、公钥和地址，确认同一版本不重复提示，再检查下一版。真实安装结果与模拟测试分开记录。
4. 发布后按[发布手册](README.md)核验公开入口。若发现回归，暂停同步，保留已发布资产。仅修复对应组的缺件，冲突和已发布的错误安装包用更高版本修正。

## 2026-12-17 的通道核验

北京时间 06:21，GitHub 的 [latest 接口](https://api.github.com/repos/DEEIX-AI/plinth/releases/latest) 返回 `v0.1.0-beta.5`，其中 `prerelease` 为 `false`。随后分别核验 macOS arm64、macOS x86_64、Windows 和 Linux，每个平台的稳定入口、旧测试入口和当前测试入口都返回了相同的 beta.5 清单，只有新公钥验签通过。

06:46 复查时，beta.5 已标为预发布，稳定入口恢复到 0.0.8。四个平台的稳定清单均通过旧公钥验证，均被新公钥拒绝。Apple 芯片版的两条测试入口仍返回使用新密钥签名的 beta.5。表中两列按固定版本对比，发版时应另查实际入口。
