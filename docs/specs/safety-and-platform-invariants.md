# Plinth 安全与平台不变量

> 类型：现行规范与契约（长期维护）

## 0. 保护对象和适用范围

| 保护对象 | 可能发生的错误 | 失败时的处理 |
| --- | --- | --- |
| 笔记、附件、工作区与远端文件 | 同名覆盖、误删、漏扫、外部编辑后写回旧版本 | 保留原件。明确哪些文件已更改、哪些跳过及原因。涉及不可逆操作时重新确认 |
| 未保存文档、热退出草稿、历史副本 | 恢复数据被当作缓存清理，历史写入失败后仍覆盖 | 分开管理恢复副本与可重建缓存。承诺可恢复的改写缺少有效副本时停止 |
| 执行权限、网络凭据、更新包 | 文档链接跳转到内网，迟到的命令输出覆盖新文档，使用了未验证的包 | 每跳、写回前或安装前复核。拒绝时保留当前内容，错误信息不得泄露凭据 |

文档、工作区配置、插件及远端响应都是外部输入。用户打开一个目录只确定了操作范围。读取范围外文件、执行命令、发送内容和永久删除各有独立的授权条件。真实路径可能经过链接、远端映射或云盘占位。验证应靠近实际操作。

工作区锁只能协调遵守相同锁协议的进程。外部编辑器、云盘同步和远端主机可独立改变文件。保留文件身份的写入可能原地执行，远端校验与最终写入间有网络往返。多文件操作允许部分完成。遇到这些边界要保留恢复途径，并向用户说明结果。

**如何验证**　「强制」指特定入口或构建检查会拒绝违规操作。「部分覆盖」指已有自动检查，仍需评审其他入口和平台。「评审目标」指设计要求，新增实现须给出对应的验证证据。

| 手段 | 实现和检查入口 | 实际范围 |
| --- | --- | --- |
| Clippy | [根配置](../../clippy.toml)与 `plinth-app`、`plinth-editor`、`plinth-preview` 的配置 | 根配置限制规范化方法。三个 crate 还限制直接读写本地文件的 API。测试及带原因的例外另行核对 |
| xtask | [开发检查](../../xtask/src/dev/tests.rs) | Cargo 依赖方向、Clippy 配置同步、Windows 安装程序校验顺序和暂存位置、AppImage 独占创建与权限 |
| xtask | [源码规则](../../xtask/src/dev/tests/source_rules.rs) | 按 Rust 语法检查绘制层引用、滚动位置写入、浮点排序回退、直接构造 curl 和自动跳转参数。跳过测试项后继续扫描，检查字符串字面量及可解析的宏参数。动态参数、宏展开和真实运行效果需另测 |
| 行为与分发 | 各 crate 的单元及快照测试、[发布手册](../../release/README.md) | 用失败样本核对最终文件、提示、授权和恢复路径。分别检查构建、公开下载、更新清单与实际升级 |

macOS 和 Linux 用 `cargo xtask test --all` 覆盖默认构建，Windows 用 `cargo test --locked --workspace --no-fail-fast`。实验模块另跑 `cargo test -p plinth-app --features experimental-modules --lib`，发布脚本用 `node --test release/common/*.test.mjs`。存储位置见[存储规范](storage-spec.md)，富文本行为见[编辑矩阵](richtext-matrix.md)。缺陷台账与每次发布的检查记录留在维护笔记。

## 1. 不变量

### SI-1 文件访问经统一后端

- **规则**：应用层不直接调用标准库文件接口。读、写、列目录、取元数据一律经 `plinth_backend::fs`，因为路径可能在远端主机上。
- **认可原语**：`plinth_backend::fs`；规范化路径用 `plinth_config::files::canonicalize`。
- **强制**　Clippy 检查已登记的方法。`crate_clippy_configs_repeat_the_root_settings` 核对配置一致性。远端连接或解析失败时返回错误，禁止退回同名本机路径。新增访问 API 或允许例外时须审查路径来源。

### SI-2 写用户笔记必须同时满足四点

写入任何用户笔记（无论该笔记是否在编辑器中打开），都要同时满足：

1. **发布方式**　常规保存先写临时文件再改名。需要保留硬链接等文件身份时，`local::save` 可对已有文件原地写入或拒绝保存。原地写入中断可能留下部分内容。
2. **防过期**：写入前确认磁盘版本仍是读取时的版本，否则放弃并提示，不覆盖外部改动。
3. **可找回**：写入前有编辑撤销栈或本地版本历史快照，用户能回到写入之前。
4. **互斥**　按目标所属目录获取工作区锁。锁只能协调遵守同一约定的写入者，外部编辑器或云盘同步造成的变化仍需通过版本检查发现。

- **认可原语**：`plinth_backend::fs::save` 与 `SaveOptions::before_publish`（原子与防过期）；`FileRevision`（版本比对）；`WorkspaceLayout::try_acquire_lock`（互斥）；本地历史见 `plinth_config::local_history`。
- **边界**：笔记以外的应用自有文件（配置、缓存）按 `storage-spec.md` 的规则，不适用第 3、4 点。
- **部分覆盖**　已打开文档经 `plinth-editor` 保存。远端 `fs::save` 在本机发送最终请求前调用 `before_publish`，不支持 `before_replace`。新写入入口须评审恢复方式、锁的归属与持有期限。后端回归见 `a_failed_write_leaves_the_file_and_the_folder_untouched`、`hard_linked_files_are_written_in_place_or_refused`。

**批量覆盖前的恢复副本**　未打开的笔记由 `note_io::record_pre_write_snapshot` 核对解码后的原文。日常保存的 2 MiB 快照上限不适用于改链和替换。批量修改的原文上限为 `plinth_editor::LARGE_FILE`，只有成功写入并读回，或已有逐字节相同的版本，才能继续。历史不可用或超限时保留该文件，报告跳过原因。扫描未覆盖的条目应单独提示。已移动的笔记若有引用更新失败，CLI 返回失败并说明文件已移动。

**多目录写入**　主目录和附加目录分别持锁。保存和另存为按最终目标取锁，后台保存持锁到写入结束。移动前按固定顺序锁住来源和目标，跨窗口剪切保留原窗口的来源目录。批量替换和删除按目录分组，单个目录被锁不影响其他目录。改链只扫描移动发生的目录，确认后复核该目录和全部改写目标的归属。Base 编辑未打开的笔记时也须保留原编码、核对磁盘版本并验证历史副本。

**全部替换**　确认时记录搜索版本、完整查询和选项、替换文本、搜索目录、目标路径、匹配位置和已打开文档的身份与版本。等待中的搜索、刷新、截断、扫描失败或范围变化均使旧确认失效。单行和批量替换均需复核文件当前预览和匹配范围。已打开的文档保留在撤销栈中，未打开的文件单独验证、备份并写回。

[批量替换](../../crates/plinth-app/src/app/workspace/global/replace.rs)与[笔记写回](../../crates/plinth-app/src/app/workspace/note_io.rs)的回归包括 `attached_save_and_save_as_use_the_destination_lock`、`attached_replace_row_and_batch_respect_each_root_independently`、`replace_preview_expires_even_if_the_match_count_does_not_change` 和 `closed_replace_keeps_large_and_non_utf8_originals_recoverable`。

### SI-3 扫描与读取笔记正文

- **规则**：遍历工作区并读取笔记内容的代码必须：
  1. 跳过云盘未下载的占位文件（`cloud_placeholder`），避免触发整库下载；
  2. 对单个文件设读取上限，后台笔记扫描采用 `note_io::MAX_NOTE_SCAN_BYTES`（4 MiB）；
  3. 经统一解码读入，GBK、UTF-16 等编码的笔记不得被静默丢弃；
  4. 命中数量上限或体积上限时，向用户给出可见提示，而不是只截断。
- **认可原语**：`plinth_backend::fs` 的元数据字段 `cloud_placeholder`；`Document::open` 的解码；`plinth_editor::LARGE_FILE`。
- **部分覆盖**　`note_io` 和 `App::confirm_unused_images` 分别处理读取和清理前复核。用 `incomplete_search_never_confirms_replace_all`、`incomplete_backlinks_remain_unknown_until_the_omitted_note_is_read` 和 `cleanup_rechecks_late_references_and_cancels_on_incomplete_notes` 核对消费者对缺失结果的处理。

**扫描结果**　按策略排除的路径不计为读取失败。目录枚举失败、权限不足、云端占位、超大文件和解码失败均须保留原因及示例路径。Base 对整棵目录树最多收集 4000 篇候选笔记，发现下一篇才报告截断。反向链接索引不完整或正在刷新时不报告零引用。清理图片前检查所有附加目录中的引用，只允许从当前目录选取图片。扫描不完整、目录集合变化或复核失败时停止清理。

### SI-4 网络与外部进程

- **规则**：
  1. 调用 `curl` 一律经 `crate::web::curl()`，它统一应用软件代理设置，并在 Windows 上附带 `CREATE_NO_WINDOW`。其他外部程序在 Windows 上也要附带同样的无窗口标志。
  2. 抓取用户文档里出现的远程 URL，必须先经 `validate_remote_image_url_with_dns` 校验目标不在本机或私有网络。**每一跳重定向都要重新校验**，不得把「请求前检查一次」当作安全边界。
  3. 含用户内容的临时文件不得放在世界可读目录（如 `/tmp`），应放在应用的运行时或缓存目录，权限 `0600`（见 `storage-spec.md`）。
  4. 下载更新包、字体包等可执行或可安装内容，要求 HTTPS、校验哈希、有总超时与大小上限。
- **强制**　[文档下载](../../crates/plinth-app/src/web.rs)逐跳验证并限制体积和时间，只有独占创建成功的临时文件才能在失败时清理。同步请求经 `app::sync::curl` 传递认证头，拒绝自动跳转。回归见 `fetch_public_revalidates_redirect_before_contacting_target`、`download_never_unlinks_an_existing_destination` 和 `authenticated_upload_never_follows_redirects`。
- **部分覆盖**　`production_source_obeys_project_rules` 检查应用层直接启动 curl 的常见写法，以及业务模块、公共下载和共享命令构造器的重定向参数。预设更新源和字体源的下载策略单独评审。本机 DNS 查询失败时允许代理解析，校验与实际连接之间不固定解析结果。

### SI-5 本地资源路径不得越出边界

- **规则**：导出、复制、内联本地资源（图片、附件）时，解析出的真实路径必须位于工作区根目录之内，或是用户在对话框里明确选择的位置。绝对路径和 `../` 都要经规范化后再比较。注释里写「拒绝越权」不等于实现了拒绝，要有测试覆盖。
- **认可原语**：`plinth_config::files::canonicalize` 加 `starts_with` 工作区根。
- **部分覆盖**　解析失败或越界时拒绝嵌入资源。`plinth-preview` 的 `export_blocks_absolute_paths_parent_traversal_and_symlink_escapes` 和 `svg_image_rejects_file_urls_absolute_paths_and_parent_traversal` 分别验证导出与 SVG。新增渲染入口需复核同一边界。

### SI-6 时间与数值

- **规则**：
  1. 展示给用户的时间一律用本机时区（`system::local_time_from_secs`）。
  2. 协议要求 UTC 的时间（云存储签名日期、HTTP 日期头）一律用 UTC，且不得把本地时间直接拼上 `Z`。
  3. 对浮点数排序或比较时用 `total_cmp`。禁止 `partial_cmp(..).unwrap_or(Ordering::Equal)`，它在遇到 `NaN` 时违反全序，标准库排序可能 panic。
  4. 来自文件或公式的数值先视作不可信，可能是 `NaN` 或 `inf`。
- **部分覆盖**　`test_items_do_not_hide_later_production_code` 检查跨行和尾部生产代码，规则拒绝直接对 `partial_cmp` 结果调用 `unwrap_or` 等回退。不能比较的公式值应显式处理。`local_datetime_formatters_match_local_time_components` 覆盖显示时间，协议时间需独立验证。

### SI-7 平台差异

- **规则**：
  1. 用户主目录读取要覆盖 Windows 的 `USERPROFILE`，不只读 `HOME`。
  2. `file://` URL 转本地路径时，Windows 盘符前不保留前导 `/`。
  3. 更新器下载安装包到当前用户私有目录。在以更高权限启动安装前，重新校验包的哈希或签名，避免校验与使用之间被替换。
  4. Unix 上创建应用自有文件用 `create_new`，不跟随已存在的符号链接，权限不得被 `mode | 0o755` 之类放宽。
  5. 自动更新仅信任安装包内的公钥。正常更新的清单、安装包和重启后地址属于同一签名组。仅 0.1.0 正式版的 Windows 和 AppImage 过渡清单允许旧密钥为已通过 C 验签的相同安装包另签一次。重启后只用 C。Mac 旧版需手动覆盖安装。旧签名的 0.0.x 仅在 beta.4–7 中可产生手动回退提示。见[升级矩阵](../../release/update-migration.md)。
- **部分覆盖**　`updater_security_invariants_hold` 检查 PowerShell 脚本的校验顺序，`production_source_obeys_project_rules` 检查更新器的 Rust 调用。摘要不符时必须中止启动。`file_url_strips_windows_drive_leading_slash_and_keeps_unix_root` 覆盖路径转换。Windows 运行 `a_verified_installer_is_kept_for_exit`，Unix 运行 `a_verified_download_replaces_the_appimage`。提权、签名安装和重启仍需在目标系统验证。

### SI-8 构造网络请求要编码

- **规则**：把用户路径或对象名放进 URL 时，按 RFC 3986 对每一段编码，且签名时使用的规范路径与实际发送的一致。多级目录的远端存储（WebDAV 等）要逐级创建父目录。云存储返回的版本标识（ETag、`sha`）要取协议规定的字段，不要用 HTTP 头代替 JSON 字段。
- **评审目标**　分别审查 `app/sync/{s3,webdav,github}.rs` 的路径、条件请求和响应解析。`rejects_invalid_s3_endpoints` 只覆盖端点校验。带空格、保留字符、多级目录及版本冲突的真实协议行为还须单独验证。无法确定版本时应停止条件覆盖。

### SI-9 外部协议能力的准出

- **规则**：同步、更新、导入这类依赖外部协议的能力，除单元测试外还必须具备：
  1. **协议测试向量**：用服务方公开的测试向量或官方示例核对签名、编码（例如 AWS SigV4 官方测试套件）；
  2. **跨时区测试**：在非 UTC+0 时区运行，防止本地时间与 UTC 混淆；
  3. **真机记录**：在手册对应主题写明版本、平台、现象。没有真机记录，该能力不得出现在默认界面。
- **部分覆盖**　`release/common/main-release.mjs` 要求公开正式版使用同一提交的完整 CI 记录。`published.test.mjs` 验证错版、缺件、两组连续升级、错误签名、镜像冲突与通道回退。已公开的安装包禁止重传，先按[发布手册](../../release/README.md)只读核验，再按需单独补同步。跨时区、权限和旧版升级依赖真机记录。

### SI-10 删除和移动用户文件

- 文件树的 `DeletePlan` 在确认前固定所属目录和去向。永久删除每次都必须确认，包含默认永久删除和从工作区 `.trash/` 再删除。免确认选项只作用于可恢复操作。普通删除同时选中两种去向时，保留全部条目，提示分开处理。
- 移动到新名字、发布副本、重名重试和恢复旧名字都使用 `plinth_backend::fs::rename_no_replace`。预先查询目标只能改善提示。平台或远端不支持排他移动时返回错误。主动保存替换旧版本仍走 `fs::save`。
- 跨卷复制先核对相对路径、类型、文件摘要和链接目标，发布后复核副本和源版本。仅把通过核对的原件送入系统回收站。发布后失败应保留副本，提示用户检查两处路径。
- **部分覆盖**　`permanent_delete_requires_confirmation_inside_trash_and_by_default` 检查确认范围。`exclusive_move_preserves_late_files_directories_and_dangling_links` 与 `cross_volume_move_only_retires_verified_originals` 检查目标冲突和源文件保留。系统回收站与跨设备故障还需实机验证。

### SI-11 异步授权与过期结果

- 创建后台任务时记录授权范围、对象身份、内容版本和操作参数。回到前台时重新核对。文档切换后又切回、工作区卸载、插件包变化或撤权都可能使旧请求失效。不得把旧结果套用到当前光标、同名文件或复用的列表序号上。
- 结果失效时丢弃待应用的输出或要求重新预览。已经开始的外部进程可能产生独立副作用，撤销写回权限不能撤回已发送的内容。
- **部分覆盖**　[插件命令](../../crates/plinth-app/src/app/plugins.rs)、`ReplacePlan` 和 `CleanupPlan` 各自在应用结果前复核。回归见 `changed_package_and_revoked_permission_invalidate_pending_results`、`switch_away_and_back_invalidates_the_original_call`、`replace_preview_context_menu_cannot_retarget_the_same_match_index`、`attached_cleanup_scans_cross_folder_references_and_rechecks_scope`。前两项需要 Unix 和 `experimental-modules`。

---

## 2. 例外的写法

确需绕过时，在代码旁写 `#[allow(clippy::disallowed_methods, reason = "…")]` 或等价注释，原因要说明**为什么这里不会触发该条不变量要防的问题**，例如「只访问本机应用数据目录，不涉及远端路径」。没有原因的例外不被接受。

## 3. 修改本文

新增不变量须写明可复现的风险、实现入口、失败策略和保障范围。优先用 Clippy、xtask 或行为测试验证，并在对应条目中记录检查位置和测试名称。仍需人工验证的部分保留为评审目标。
