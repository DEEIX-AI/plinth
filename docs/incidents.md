# 历史故障与性能退化

从[用户动作和排查线索](bug-patterns.md)进入，或搜索症状、Issue、PR 和测试名。这里收录可能丢失内容、影响持续写作或容易复发的案例。日期和短提交号对应修复合入 `dev` 的记录，发布情况另查版本标签。

每条末尾的链接指向当前测试源码。用函数名筛选测试，确认实际选中了该用例。包名取链接中 `crates/` 下的一级目录名。一般用 `--lib`，`tests/standalone_host.rs` 用 `--test standalone_host`。

```sh
cargo test --locked -p plinth-app --lib workspace_input_reuses_unchanged_list
cargo test --locked -p plinth-richtext --test standalone_host patch_edited_keeps_distant_paragraphs_incremental
```

## 输入与渲染性能

<a id="inc-001"></a>

### INC-001 设置窗口打开慢，滚动滞后

2026-12-29 · [Issue #584](https://github.com/DEEIX-AI/plinth/issues/584) · [PR #591](https://github.com/DEEIX-AI/plinth/pull/591) · `4f1813132`

常规页看不到工作区列表，鼠标移动和滚轮事件仍会通过布局调用 `sync_folder_items`。每次都遍历所有注册目录，逐项再用 `find_by_path` 线性查找。修复后只在列表可见时准备数据，内容不变就复用，滚动只计算可见行。

2026-12-14 的 [`bb492ff62`](https://github.com/DEEIX-AI/plinth/commit/bb492ff6259d62098ca7a92e16dda8a417ca193e) 把注册目录和逐项托管状态查询加入列表，[`9f3cf426e`](https://github.com/DEEIX-AI/plinth/commit/9f3cf426ecf658228e44802bf436669efeb7fb88) 又按路径查名称。[#575](https://github.com/DEEIX-AI/plinth/pull/575) 曾跳过隐藏列表，整体回退 [#579](https://github.com/DEEIX-AI/plinth/pull/579) 时一并撤销。

常规页从打开、绘制到输入，工作区列表构建次数都应为零。在工作区页加载完 1,000 个目录后，移动鼠标和滚动各 20 次，滚动位置必须改变。PR #591 记录的列表重建次数从 40 次降到 0 次。

[`general_open_paint_and_input_skip_workspace_list`](../crates/plinth-app/src/app/snapshot/settings/performance.rs) · [`workspace_input_reuses_unchanged_list`](../crates/plinth-app/src/app/snapshot/settings/performance.rs)

<a id="inc-002"></a>

### INC-002 字体列表首次预览时等待加载

2026-12-26 · [PR #508](https://github.com/DEEIX-AI/plinth/pull/508) · `50685ac52`

窗口绘制预览时同步加载字体。改为后台准备字体，同一轮内合并相同请求，清空缓存后丢弃上一轮结果。

同一字体查两个字符只排队一次。清空后旧结果不能写回，已知缺失的字体不反复排队。此测试检查请求和缓存，首次预览耗时需在真实窗口测量。

[`async_mode_queues_once_and_rejects_stale_generation`](../crates/plinth-render/src/text/preview_cache.rs)

<a id="inc-003"></a>

### INC-003 长文末尾每次输入都重新排版

2026-12-26 · [PR #536](https://github.com/DEEIX-AI/plinth/pull/536) · `5640ba6a5`

用两个很大的纵坐标相减来还原段距，浮点舍入让未变化的段距超出容差。改用初次排版的加法顺序核对下一段的位置。

远处段落等高编辑仍可局部更新，段顶、总高和光标与全量排版一致。真正折行增高时应重新排版。

[`patch_edited_keeps_distant_paragraphs_incremental`](../crates/plinth-richtext/tests/standalone_host.rs) · [`patch_edited_rebuilds_when_a_long_document_paragraph_wraps`](../crates/plinth-richtext/tests/standalone_host.rs)

<a id="inc-004"></a>

### INC-004 长文连续输入反复统计全文

2026-12-27 · [PR #562](https://github.com/DEEIX-AI/plinth/pull/562) · `26f2debd0`

每次编辑都可能发起全文计数。连续输入时按[文档大小和计数间隔](../crates/plinth-app/src/app/status/words.rs)合并请求，计时到期后读取最新的文档版本和选区。

同一等待期内输入两个词并选中它们。到期前沿用上次结果，到期时总数增加 2，选中词数为 2。此后只改变选区应立即更新。

[`large_word_counts_coalesce_edits_and_flush_the_latest_selection`](../crates/plinth-app/src/app/snapshot/status.rs)

<a id="inc-005"></a>

### INC-005 多图笔记加载时反复重排

2026-12-09 · [提案 #86](https://github.com/DEEIX-AI/plinth/issues/86) · [PR #88](https://github.com/DEEIX-AI/plinth/pull/88) · `9ebb7c454`

为获取尺寸而解码整张图，每张图加载完又单独触发重排。修复后先探测图片头，合并相邻的加载结果，打字时推迟应用。

第一张完成时短暂等待，最后一张完成后避开打字帧，下一次布局一起处理两张图。仍有图片没到时也要有等待上限。

[`image_pool_coalesces_loading_batch_and_defers_during_typing`](../crates/plinth-app/src/app/preview/markdown/tests.rs)

## 文件、冲突与恢复

<a id="inc-006"></a>

### INC-006 保留两份生成空副本或改变编码

2026-12-11 · [Issue #208](https://github.com/DEEIX-AI/plinth/issues/208) · [PR #234](https://github.com/DEEIX-AI/plinth/pull/234) · `c7ece0673`

冲突处理曾一次性取出全文，取不到就写入空串，取到也按 UTF-8 写出。改为按原编码流式写副本，在重载完成后再报告结果。

比较 UTF-16LE 副本的完整字节，重载期间继续编辑不能误报解决。此用例使用小文件。复测原报告中超过 64 MiB 的文件时，还要单独核对副本长度和内容。

[`conflict_keep_both_preserves_original_encoding_and_aborts_if_edited_mid_reload`](../crates/plinth-app/src/app/snapshot/workspace/watch.rs)

<a id="inc-007"></a>

### INC-007 外部删除文件后标签未标记，保存可能重建原路径

2026-12-11 · [Issue #211](https://github.com/DEEIX-AI/plinth/issues/211) · [PR #235](https://github.com/DEEIX-AI/plinth/pull/235) · `a6b0f9772`

文件或上级目录从磁盘消失后，标签仍像普通文档一样可保存。记录外部删除状态，提供重建和关闭两种选择。

外部删除父目录后手动保存，原路径应保持不存在。明确选择重建才写回，再次删除后也能关闭标签。

[`external_delete_marks_tab_shows_banner_and_confirms_recreate`](../crates/plinth-app/src/app/snapshot/workspace/watch.rs)

<a id="inc-008"></a>

### INC-008 大文件被原地改写后继续输入可能导致换行计数溢出

2026-12-23 · [Issue #387](https://github.com/DEEIX-AI/plinth/issues/387) · [PR #419](https://github.com/DEEIX-AI/plinth/pull/419) · `bae59ac7b`

旧索引中的换行数与磁盘片段不符，拆分时减法可能溢出。约束片段计数，检测到不一致时阻止保存。

外部程序改写换行符，保持文件长度和修改时间不变。再输入后保存应失败，磁盘保留外部字节，编辑器保留两次本地输入并进入冲突状态。

[`editing_after_an_in_place_line_change_keeps_local_text_and_blocks_save`](../crates/plinth-editor/src/document/tests/save_races.rs)

<a id="inc-009"></a>

### INC-009 更换编码的旧确认可能丢弃新输入

2026-12-27 · [PR #562](https://github.com/DEEIX-AI/plinth/pull/562) · `26f2debd0`

确认框等待期间文档还会变化。换用其他编码重新打开前，复核用户确认时的文档、路径和版本。

弹窗后再输入，旧确认应触发警告。磁盘字节不变，新增内容仍在，文档仍标为未保存。

[`an_encoding_reopen_confirmation_expires_on_further_edits`](../crates/plinth-app/src/app/snapshot/workspace/save_races.rs)

<a id="inc-010"></a>

### INC-010 保存后浏览另一篇笔记会替换编辑过的标签

2026-12-26 · [PR #542](https://github.com/DEEIX-AI/plinth/pull/542) · `8293ea1e1`

曾用当前有无未保存内容来判断标签是否可复用。改为区分浏览过的标签和实际编辑过的标签。

分别执行手动保存、空闲保存、切换时保存和撤销，再从侧栏打开另一篇笔记。原标签仍可按原文档 ID 找到。

[`writing_tab_survives_manual_save_undo_and_idle_save`](../crates/plinth-app/src/app/snapshot/workspace/notebook.rs)

## 剪贴板与 Markdown 编辑

<a id="inc-011"></a>

### INC-011 剪贴板拒绝写入时剪切仍删除原文

2026-12-26 · [PR #531](https://github.com/DEEIX-AI/plinth/pull/531) · `198e02e6a`

剪切命令未等写入成功就删除内容。先确认写入成功，失败时也要结束这次命令，避免继续触发其他删除操作。

模拟拒写，检查原文、选区、版本和已有剪贴板信息。恢复写入后重试，一次撤销应恢复原文。

[`failed_cut_preserves_text_lines_cursors_and_copy_source`](../crates/plinth-app/src/app/snapshot/preview/clipboard.rs)

<a id="inc-012"></a>

### INC-012 对齐表格清空正文或改变换行符

2026-12-26 · [PR #528](https://github.com/DEEIX-AI/plinth/pull/528) · `cd2b50bb3`

源码中只有转义竖线或行内代码竖线的行曾被补成空单元格。无法确定分列时保留原文，确定时只替换各行的内容。

含歧义的行保持文本、版本和选区不变。有效表格保留每一行的 LF 或 CRLF，一次撤销恢复原文和选区。

[`table_format_preserves_text_with_only_escaped_or_inline_code_pipes`](../crates/plinth-app/src/app/snapshot/preview/source_interactions.rs) · [`table_format_preserves_line_endings_and_undo_restores_the_original_selection`](../crates/plinth-app/src/app/snapshot/preview/source_interactions.rs)

<a id="inc-013"></a>

### INC-013 清空价格单元格时连带删除相邻列

2026-12-23 · [Issue #385](https://github.com/DEEIX-AI/plinth/issues/385) · [PR #419](https://github.com/DEEIX-AI/plinth/pull/419) · `bae59ac7b`

相邻的 `$10` 和 `20$` 曾被当作跨列公式。让预览和编辑使用相同的价格与分隔符判断。

复制左列只得到左列价格，清空后右列仍在，撤销恢复整张表。

[`clearing_prices_leaves_the_next_column_intact_and_undo_restores_both`](../crates/plinth-app/src/app/snapshot/preview/tables.rs)

<a id="inc-014"></a>

### INC-014 引用表格按 Tab 增行时丢失引用并多出一列

2026-12-23 · [Issue #388](https://github.com/DEEIX-AI/plinth/issues/388) · [PR #419](https://github.com/DEEIX-AI/plinth/pull/419) · `bae59ac7b`

计算列数和插入位置时混入引用前缀。按表头分隔行确定引用层级和列数，追加时保留前缀。

在引用内两列表格的最后一格按 Tab。新行仍在引用中且只有两列，撤销后表格和后续段落与原文一致。

[`tab_appends_a_quoted_row_and_undo_keeps_the_following_paragraph`](../crates/plinth-app/src/app/snapshot/preview/tables.rs)

<a id="inc-015"></a>

### INC-015 反选行尾文字后按回车多出空行

2026-12-28 · [复测 #359](https://github.com/DEEIX-AI/plinth/issues/359) · [PR #569](https://github.com/DEEIX-AI/plinth/pull/569) · `1d82b079b`

后台解析落后时，即使新旧文本字节数相同，段落边界也可能已经变化。替换选区前按当前正文复核下一行是否为续行。

用旧解析结果和等长的新文本做反向选择，分别核对 LF 与 CRLF 下替换后的完整文本。

[`enter_replacing_line_end_rechecks_continuation_when_parse_lags`](../crates/plinth-richtext/src/commands/tests.rs)

## 维护记录

- 修复时写清触发动作、已证实的原因和能区分修复前后的结果。只用虚构数据。引入点没有证据就留空，测试只覆盖部分场景时说明边界。
- 保留案例编号和 PR 链接。合入后用 `git log --first-parent` 在 `dev` 上核对日期和提交号，压缩合并后使用最终提交。回退或再次修复时补在原条目下。
- 改名或迁移测试时同步更新链接。只有能帮助排查其他问题的经验才补入[排查线索](bug-patterns.md)。
