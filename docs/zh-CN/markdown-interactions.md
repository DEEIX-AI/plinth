# Plinth 实时编辑交互图谱

在 Plinth 的可编辑 Markdown 预览中复现。每一节解释一个动作，也给出会迫使它走另一条路的条件。图里的箭头是可以复现的操作。只有当前原文推不出的经历，才需要写进会话。图中出现一个框，并不意味着 Rust 里要增加一个字段。

**找一个入口**　看选中与改写先读 HR 和 HRKEY。看容器归属先读 ITEM、COLUMN 和 NEST，排查撤销后多出的空行看 BOUNDARY。排查“偶尔才发生”先读 NAV、FRAME、IME、UNDO、VIEW、FOLLOW 和 TRACE。其余按动作查阅。

- `│` 是光标，`·` 是普通空格，`□` 在示例中表示画面上的任务框。`¶` 是文件中的一次换行，`¶¶` 表示中间空一行。测试中的 LF 和 CRLF 要分别保留。
- 表中选取能暴露差异的例子。每行末尾是实际的 Rust 测试名。在仓库根目录用 `cargo xtask markdown --topics` 查编号，用 `cargo xtask markdown --topic HR HRKEY` 只测选中的两张图。`cargo xtask markdown --quick` 核对并执行全部图谱用例和相关回放。详见[写作回归](markdown-editing-regressions.md)。
- D02 的方向键重访和 D13 的项内标题分别采用已选方案。其他操作记录这个开发分支的行为。与 Typora 相同或不同都要能说出理由。外部应用的观察单独记录，不能拿来推断它的源码。
- 图和文字说明预期。测试直接检查字节、选区、历史或像素，期望值独立写在测试里。改产品规则时同时更新示例和断言。末尾有维护方法。

## HR 写完分隔线再回来

从 `前文¶¶│¶¶后文` 开始。输入第三个短横线时，手还在这一行。往左挪一下，可能只是想补一个符号。真正离开再回来时，蓝色整线表示接下来可以操作整条线。D01 管同行高度，D02 管重访目标。

```mermaid
stateDiagram-v2
    state "普通字符" as Plain
    state "正在手写分隔线" as Writing
    state "已形成的横线" as Closed
    state "蓝色整线选中" as Selected
    state "逐字符修改" as Edit
    Plain --> Writing : 独立行敲到第三个短横线
    Writing --> Writing : 同行移动或修改符号和空白
    Writing --> Plain : 删到只剩两个
    Writing --> Closed : 回车或跨行离开
    Closed --> Selected : 上下键进入或单击
    Selected --> Closed : 移到另一段
    Selected --> Edit : 按 Esc 或双击
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| `---│` 左、右、再补一个 `-` | 仍能逐字符改写，手写高度和后文不跳 | `divider_draft_keeps_geometry_on_the_same_line_only` |
| 手写后在末尾、中间补空格，前删一格，再补符号 | 仍是横线就保留手写高度，离开再回来选区包含尾空格，撤销保留原字节 | `spaces_inside_a_handwritten_divider_hold_the_row_and_preserve_the_bytes` |
| 在文字或不同的符号后打一个短横线 | 未形成分隔线的行不记手写状态 | `a_negative_number_and_mixed_delimiters_have_no_divider_draft` |
| 在第一条后粘贴两个换行和另一条横线 | 后一条不继承手写状态，离开再进入时只选第二条 | `a_second_pasted_divider_does_not_inherit_the_first_lines_handwriting` |
| 重开后从下一段按 ↑，或单击横线 | 一次进入就有反馈，双击回符号末尾 | `saved_divider_is_visible_on_first_arrow_or_click_and_reopens_for_editing` |
| 一边连打、一边让解析落后，再 ↓ ↑ | 可证明是独立行时，横线两端都显示选中 | `handwritten_variants_can_return_even_with_a_busy_parser` |
| 手写横线后重新检查拼写，或从状态栏跳到首个错词 | 光标离开横线，手写阶段结束，原文与撤销位置不变 | `spell_navigation_leaves_a_handwritten_rule_without_an_edit` |
| 把符号放到缩进代码、引用或标题下方 | 避免把别人的内容当独立横线选中 | `rule_revisit_rejects_indented_code_nested_rules_and_setext` |
| 在列表、表格、代码、公式和 HTML 里找相同的横线 | 每段原文都有明确的内容类型。表格分隔行和代码里的横线不变成整线对象 | `a_rule_and_literal_dashes_keep_distinct_leaf_kinds` |
| 手写第三个短横线，故意要求第一帧已看不到符号 | 原文和光标都正确，回放仍应指出第一帧看得见三个短横线 | `an_incorrect_first_frame_fails_even_when_the_source_is_right` |

## HRKEY 选中分隔线后的下一键

整线选中时，打字、粘贴和中文上屏都替换选中的符号。想保留横线再写，按回车。这个选择便于预判下一键。它扩展了 D02，尤其需要试写时留意是否经常误替换。

```mermaid
flowchart TD
    A[蓝色整线选中] -->|不同文字或粘贴| B[替换为正文]
    A -->|粘贴完全相同的标记| F[只收起选区，光标在末尾]
    A -->|回车| C[保留横线并在下方起段]
    A -->|退格或删除| D[清掉标记并保留原换行]
    A -->|复制或剪切失败| A
    A -->|开始组字| E[只显示组字文字，保留原文与选择]
    E -->|取消| A
    E -->|上屏| B
    B -->|撤销替换| A
    C -->|撤销换行| A
    D -->|撤销删除| A
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 按 7、撤销、Esc、再按 `-` | 先是 `7│`，撤销恢复整线，最后为 `----│` | `divider_selection_is_editable_without_test_switches` |
| 回车、删除或粘贴后分别撤销，再改写 | 相邻段落完整，旧选择身份可恢复 | `rule_revisit_commands_restore_the_object_and_accept_the_next_key` |
| 中文预编辑、取消、重新输入并提交 | 候选框有落点，上屏只写一次 | `divider_ime_paints_the_candidate_anchor_and_commits_once` |
| 复制，模拟写剪贴板失败后再剪切 | 未写成功前不删字，不含行尾换行 | `divider_copy_cut_and_failure_use_the_same_verified_marker_range` |
| 手动拖选恰好三个短横线 | 普通文本选区仍按文本处理 | `rule_revisit_manual_selection_and_other_documents_are_not_objects` |
| 整线选中，粘贴或输入同样三个短横线，再打 7 | 原样替换只结束一次移动。7 加在末尾，撤销 7 后仍是行尾的文字光标 | `replacing_a_selected_rule_with_itself_finishes_one_move_and_no_edit` |
| 选中横线按回车，输入拼音、取消、再确认并撤销 | 空段、预编辑和上屏都在后文上方，取消不改原文。撤销两次恢复整线选择 | `entering_below_a_rule_keeps_the_composing_row_above_the_next_paragraph` |
| 直接在整线上输入拼音，修改拼音再取消 | 只预览要替换的文字。原文、选择与撤销历史不变。取消仍选中原线 | `composing_over_a_selected_rule_previews_only_the_replacement` |
| 刚写完横线就移走再回来组字，后台仍在读取旧树 | 首帧与稳定帧只显示同一串拼音，候选位置相差不到一个逻辑像素，上屏时后文不跳 | `composing_over_a_selected_rule_keeps_its_place_while_the_tree_is_shared` |

## TASK 一个空框，三种来历

从 `-·│` 开始，先输入或粘贴 `[·]`。手写时，方括号外的那个空格负责确认。D07 管何时画框，D03 管退格能否撤回刚才的转换。比较时，把光标放在没有正文的任务项末尾。

```mermaid
stateDiagram-v2
    state "普通列表项" as Bullet
    state "方括号可见" as Draft
    state "刚确认的新任务" as New
    state "打开文件时已有的任务" as Old
    state "独立的空行" as Empty
    state "上一个列表项的说明段" as Body
    state "上一项的正文末尾" as EndOfItem
    Bullet --> Draft : 写完方括号
    Draft --> New : 在右括号外按空格
    New --> Draft : 撤销确认
    Draft --> New : 重做确认
    New --> New : 仅移开又回来
    New --> Bullet : 快捷退格
    Draft --> Old : 保存并重开有效任务
    Old --> Empty : 顶层第一项退格
    Old --> Body : 前有可接收说明的同级项时退格
    Body --> EndOfItem : 紧邻上项正文时再退格
    Body --> Body : 上项末尾是子列表时不跨层合并
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 外侧空格、撤销、重做、退格 | 显示框、显示括号、恢复框、留下 `-·│` | `task_space_confirms_an_empty_box_and_undo_restores_the_brackets` |
| `-·[·]` 原样打开，或用任务命令创建 | 已能看见空框，不依赖再次打空格 | `task_opened_or_created_by_command_is_already_confirmed` |
| 首行新确认和已有的空任务，分别离开、回来、退格 | 新任务留下列表前缀，已有任务样本回空行 | `d03_new_and_existing_tasks_have_different_revisit_backspace_targets` |
| 在嵌套项里撤销，组字取消并保存，再重做 | 待确认和已确认能分别恢复 | `d07_nested_pending_after_undo_survives_cancel_save_and_redo` |
| 关闭或打开中文配对和简写，试全角符号 | 配对与转换分别由设置决定。按一次空格只结算一次，转换仍能单独撤销 | `task_fullwidth_pair_waits_for_the_outer_space_and_respects_settings` |
| 在普通项粘贴方括号并按空格，撤销、重做、下移 | 回放区分待确认、已确认及当前能否一键退回普通项。同文重开没有这段经历 | `replay_distinguishes_a_pending_task_from_its_confirmation_and_redo` |
| 已有空任务的上面还有一项。按退格、7、撤销两次、重做、再退格 | 保留引用、归属和后续编号。没有子项阻挡时，最后回到上一项的正文末尾 | `d03_backspacing_a_saved_task_in_a_list_uses_the_previous_content_column` |
| 在上文、空行之后的最后一项里写方括号，括号内填空格或 x | 手写符号整对留在原来的圆点或序号旁。不挪用上一段，不吞右括号 | `pending_task_after_prose_stays_on_the_marker_row` |
| 光标在文末列表项、引用或待办标记内 | 零宽正文与标记属于同一块。前段的空行不能跟进来 | `a_caret_inside_the_last_marker_uses_its_empty_body` |

**原文决定位置，经历决定退格的含义。** `-·准备¶-·[·]·│¶-·收尾` 从磁盘重开后，退格得到 `-·准备¶¶··│¶-·收尾`。敲一个字会写到「准备」的说明里。若是在同一处刚把普通项转成任务，马上退格则保留 `-·│`。可以先写同一串字，再分别撤销，检查新字归谁。

## CHECK 点击一个任务框时光标还在别处

鼠标点框只想切换勾选状态。光标可能正在另一个任务、标题、表格甚至最后一行下面。要先验证命中的框，再决定哪些编辑状态仍属于原来的位置。

```mermaid
flowchart TD
    A[点击可见任务框] --> B{仍是同一文档同一目标吗}
    B -->|版本不符| C[忽略失效点击]
    B -->|确认| D[只替换勾选标记]
    D -->|点的就是刚建的框| E[结束该框的快捷退格]
    D -->|点的是别的框| F[保留原光标和有效草稿]
    E --> G[撤销时查对应历史位置]
    F --> H{光标处还有刚生成的空段吗}
    H -->|有且未改动| I[沿用原来的生成记录]
    H -->|没有或已经离开| J[不新建撤回资格]
    I --> G
    J --> G
```

可以在[可执行样例](markdown-editing-regressions.md)里直接复现「光标在复核末尾，勾选交稿，写 7，再撤销两次」。先看勾选结果，再看 7 写到了哪里。

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 在同一偏移换掉任务后点旧画面 | 新任务不能被旧点击勾选 | `task_hit_cannot_toggle_a_new_task_at_the_same_offset` |
| 起草标题时勾选别处，再撤销 | 标题和文字落点不变 | `d04_unrelated_checkbox_keeps_the_same_heading_caret_and_draft` |
| 刚建第二个任务时勾选第一个，再退格 | 第二个的快捷退格仍有效 | `toggling_another_task_keeps_a_fresh_checkbox_retractable` |
| 正在表格尚无原文的格子里，撤销勾选再输入 | 继续写在原格子 | `task_undo_keeps_typing_in_a_table_cell_without_source_yet` |
| 整线选中时勾选和回撤 | 选择身份仍指向原横线 | `task_toggle_preserves_the_visible_divider_target_across_in_place_history` |
| 在已有说明前按回车，勾另一项，再回车 | 光标不变，原来的说明归属不变，旧分隔不多也不少 | `a_task_toggle_keeps_the_empty_paragraph_before_the_same_items_body` |
| 刚按 Tab 生成子项就点别处，或先离开临时段落再回来 | 保留刚建的空子项的反向缩进，已放弃的空段不可再收回 | `a_task_toggle_preserves_the_generated_child_but_cannot_revive_a_closed_gap` |
| 样稿只带一个框，尝试点第二个框或把标题下划线当成横线 | 目标不存在就报错，不能点到相邻对象、改文或移动选区 | `a_missing_click_target_cannot_toggle_its_neighbor_or_select_an_underline` |

## HEAD 手写标题、粘贴和离开

试写 `#·78│9`。直接回车和离开再回来拆段，右边的 `9` 都落在正文。接着按一次撤销。前者应看见小字号和井号，后者应回到大标题。原文和插入点相同，撤销还要找回当时的编辑阶段。

`#·标题` 描述保存后的结构。手写时先给正文高度，允许继续改层级。D04 以光标真正跨过原文行、或明确选中整条分隔线作为确认信号。按住 Shift 扩选仍在编辑文字。光标所在的屏幕行会受窗宽影响。D05 区分继续起草与一次导入多段内容。

`>│---` 和整条横线被选中是两种落点。前者在原文里插字，键入 `#` 再按空格会得到 `>#·---`，横线字符还在。后者执行替换，见 HRKEY。在围栏内输入相同字符时，不启动标题草稿。

遇到 `>·10.·验收¶>·····│>·····原有`，光标在里面那层引用前。紧接着输入 `#`，此时 `#>` 仍按普通文字显示。再换行，井号可以单独成为空标题。后面的缩进代码可参与排版，但不能替外侧的插入点决定能否写标题。

```mermaid
stateDiagram-v2
    state "行首井号" as Hash
    state "标题草稿" as Draft
    state "普通文字" as Plain
    state "按标题排版" as Ready
    state "左边是标题，右边是正文" as Body
    Hash --> Draft : 空格后继续写
    Hash --> Plain : 接普通字符
    Draft --> Draft : 组字或折行或扩选
    Draft --> Hash : 空标题退掉分隔空格
    Draft --> Ready : 非空标题实际离行或转到整线
    Plain --> Draft : 在空段粘贴单行标题
    Plain --> Draft : 项内刚写的井号独立成行
    Plain --> Draft : 分隔线前作为文字插入井号与空格
    Plain --> Ready : 导入含标题的多个块
    Draft --> Ready : 保存并重开非空标题
    Draft --> Body : 在标题文字中间回车
    Ready --> Body : 重访后在同一位置回车
    Body --> Draft : 撤销刚才的草稿拆段
    Body --> Ready : 撤销刚才的重访拆段
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 手写标题并中文组字 | 拼音只画一次，候选位置跟着拼音走，离开前保持正文字号 | `hand_typed_heading_stays_at_body_size_through_composition` |
| 同一原文行折行、扩选、再让光标跨到下一段 | 前两者保留草稿，最后确认 | `d04_confirm_only_when_collapsed_outside_the_logical_line` |
| 只多绘一帧，与明确跳到别处比较 | 绘制次数不确认标题 | `a_paint_cannot_confirm_a_heading_but_an_explicit_jump_can` |
| 保存、关闭再打开 | 保存时能继续起草，重开按原文排标题 | `saving_keeps_the_draft_but_reopening_shows_a_heading` |
| 粘贴单行、撤销重做，再另起历史分支粘贴多段 | 两种导入保留不同起草状态 | `d05_redo_preserves_single_line_paste_and_branch_imports_multiple_blocks` |
| 在分隔线、代码块或表格前面的空行写标题 | 标题有自己的起草阶段，下一块的控制规则不能接管它 | `heading_before_the_first_block_survives_undo_and_a_slow_parse` |
| 从标题按 ↓ 或点击选中下一条横线 | 确认非空标题，输入替换横线后撤销，返回标题也不开新草稿 | `a_whole_rule_target_confirms_the_nonempty_heading_above_it` |
| 在项内第二层引用前写井号，再按回车或 Shift+回车 | 井号独立成行后仍能起草。撤销重做和下一次中文输入保留原有子块文字 | `a_quoted_item_can_start_a_heading_before_an_inner_block` |
| 把光标放在引用前缀，再移进真正的缩进代码 | 前缀处仍能查到父项，代码内不能起草标题。长文和短文分别检查 | `a_container_prefix_can_use_the_next_leaf_for_display_but_not_protection` |
| 在引用内的分隔线前输入井号、空格和中文，再撤销重做 | 只输入井号时尚未显示标题。补空格后可起草。相邻的空格和中文按现有规则合并撤销 | `starting_a_heading_before_a_quoted_rule_keeps_the_same_draft` |
| 把相同的横线放在正文、引用、列表、围栏、公式和属性中 | 文本插入点允许起草，受保护的内容保留字面量。已更新和仍落后的解析做同样判断 | `rule_beginning_is_an_insertion_point_unless_the_container_protects_it` |
| 在手写和重访的 `#·78│9` 中间回车，再撤销、重做和输入「新」 | 两条路径右侧都接正文。撤销分别回到草稿或大标题，重做后输入得到 `新│9` | `splitting_a_draft_or_a_revisited_heading_restores_its_own_stage_on_undo` |

## ITEM 列表标题后回车

D13 的关键在于标题是不是列表的第一段。`-·#·准备│` 的下一行是同级列表。`-·准备¶¶··#·说明│` 后面是同一项的说明。看起来都像标题，父项和段落位置决定下一步。

```mermaid
flowchart TD
    A[列表标题行末按回车] --> B{标题在哪一段}
    B -->|跟着列表标记| C[新建同级项]
    B -->|项内独立段| D[停在同一项的内容列]
    D -->|写了一段再回车| D
    D -->|空续段再回车| G{后面还有本项内容吗}
    G -->|没有| C
    G -->|有| H{这是刚生成的空段吗}
    H -->|是| I[收回刚补的分隔]
    H -->|否| J[只移走当前空行]
    I --> K[越过本项的说明和子项]
    J --> K
    K --> C
    D -->|刚生成时退格| E[撤回这一层分隔]
    C --> F[同级编号继续]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| `9.·#·准备│` 回车 | 下一项从 `10.·│` 继续 | `first_line_heading_is_a_draft_but_enter_still_continues_the_list` |
| 项内独立标题下写两段，再空回车 | 前两段仍属本项，空续段才开新项 | `list_heading_keeps_following_paragraphs_until_empty_enter` |
| 在子项里重复上一步 | 能开子项同级，后面的父项不改号 | `nested_heading_opens_a_child_peer_without_renumbering_the_next_parent` |
| 打开已有编号、标题和续段 | 保持原内容列与归属 | `saved_heading_and_body_stay_with_their_numbered_parent` |
| 在空段按退格 | 只撤相应边界，保留下一块 | `retract_spans_the_separator_after_the_caret_but_never_the_next_block` |
| 标题后还有说明，回车写 7，连按回车再写 8 | 7 在说明前，8 新开同级项。原稿在两处已有的分隔、子项与编号都保留 | `starting_a_sibling_after_existing_body_removes_only_the_generated_gap` |
| 相同的空段，分别来自刚回车、撤销、离开后回来和重开 | 只在仍可收回时取走编辑器补出的分隔，手写的空白不追删 | `moving_a_paragraph_uses_its_history_not_the_shape_of_the_blank_line` |
| 在项内标题或正文和原有说明之间回车，再输入、撤销一个字 | 空段、首字和撤销后都对齐本项的说明，点空段能回到缩进之后 | `an_empty_continuation_before_existing_text_starts_where_its_first_character_will_go` |
| 在列表项内的标题或正文后回车，按 ↑ 再到行末，重复一次。也试外层有引用的列表 | 后面的说明、标题或子列表保持下移。按 ↑ 再按两次 ↓ 应逐个回到两个空段。填字、撤销和重做保留后文 | `leaving_a_new_paragraph_inside_a_list_keeps_it_reachable` |
| 在列表项内的标题后建空段，移到下一段末尾按 Shift+Enter，再按两次 ↑ | 第一次回到正文，第二次回到段前空段。在空段填字、撤销和重做，正文末尾的硬换行始终保留 | `a_list_paragraph_can_have_a_blank_before_and_a_hard_break_after` |
| 在新段里多敲一至三个空格，逐个点回 | 每个手打空格都有宽度。解析追平前后，光标不应横跳 | `continuation_spaces_stay_visible_and_clickable_while_parsing` |

## COLUMN 列表里空格有几个，光标能停几次

在 `-·准备¶¶··#·标题│¶¶··说明¶¶-·验收` 处回车。下一段原文从两个空格开始，屏幕上光标应该直接对齐「说明」。再敲一个空格，这次光标才向右移动一格。用左右键往返，留心哪个位置能写字。

```mermaid
stateDiagram-v2
    state "项内标题末尾" as Title
    state "标题末，下一段还没写字" as Above
    state "标题末，下一段有手敲的空格" as Return
    state "新段起点，已越过列表缩进" as Empty
    state "手敲的空格之后" as Padded
    state "手敲的空格之前" as Before
    state "空格后面写了 7" as Filled
    Title --> Empty : 回车
    Empty --> Above : 左移一次
    Above --> Empty : 右移回到新段
    Empty --> Padded : 敲空格
    Padded --> Before : 左移一次
    Before --> Padded : 右移一次
    Before --> Return : 再向左
    Return --> Before : 右移到已有续段
    Padded --> Filled : 输入 7
    Padded --> Empty : 退格只删一个手写空格
    state "续段开头，右边是空格和 7" as StartOfText
    state "标题末，下面有空格和 7" as EndOfTitle
    state "标题和 7 合成一行，手写空格还在" as Joined
    Filled --> StartOfText : 左移两次
    StartOfText --> EndOfTitle : 再左移一次
    EndOfTitle --> Joined : Delete
    StartOfText --> Joined : 退格
```

原文中「题」和第一个能打字的位置之间，可能包含换行、引用标记、两个或更多缩进空格。这里只跨过已有结构。方向键不会删字。保存重开后，有字的说明仍能从同一位置开始。只有空白时，额外的可写段首属于本次会话。离开后回来会改变快捷退格的资格，另见 BOUNDARY。

**读图时先看光标在哪一侧。** 把 `7` 写在手敲的空格后，再把光标移到空格前。现在退格会把 `·7` 接到标题末尾，手敲的空格还在。撤销会恢复段落和原来的光标。改在上一段的「题」后按 Delete，结果应相同。在引用里，两个段落之间还有 `>`，合并后不能把它留在标题末。跨子项、代码块、表格、分隔线和另一行标题都不适用这个合段规则。

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 回车、左右移动、左右扩选，敲一个空格后跨行再回来打 7 | 一键到标题末，一键回内容列。手敲的空格单独占一格。撤销 7 后空格还在 | `horizontal_keys_cross_automatic_list_indent_but_keep_typed_spaces` |
| 刚填完正文与重新打开同一文件，分别从标题末向右 | 都到正文开头，不能多停在分隔行。嵌套引用和子列表同样检查 | `entering_a_list_continuation_has_the_same_stops_after_filling_and_reopening` |
| 对比原有空白、缩进代码、围栏、子项与相邻可写空段 | 它们有各自的编辑位置，不能把空白都当作可跳过的列表缩进 | `list_navigation_respects_literal_spaces_code_and_other_editable_rows` |
| 从标题末按 Delete，或右移再退格，接着撤销、重做、打字 | 两条路径保留相同的正文。撤销回到各自的原始落点，引用前缀不进正文 | `joining_list_paragraphs_from_either_side_keeps_the_quotes_and_user_spaces` |
| 在刚起的空段和已有正文前多写空格再退格 | 一次只退掉一个手写空格，原来的段落和缩进都在 | `backspace_after_a_typed_space_in_a_list_continuation_never_joins_the_paragraph` |
| 尝试越过父子项边界、连空两行、下划线标题、横线、代码或表格 | 只要任一侧不能确认为同一项的可合并正文，就不采用项内合段方案 | `joining_list_paragraphs_requires_two_prose_edges_with_the_same_owner` |

## JOIN 删除键遇到列表里的另一块

`-·父¶··-·子│¶¶··说明` 里的「说明」属于父项。若从「子」末尾按一次 Delete 就把它接成「子说明」，看起来只少一段，实际已经改变了归属。先在两行都能看到的地方试，再把上一行放到窗口底端试。

```mermaid
flowchart TD
    A[段末 Delete 或段首退格] --> B{在同一项内的分隔处吗}
    B -->|没有候选边界| C[按普通正文或当前控件处理]
    B -->|有共同的列表项| S{两段中间还留了什么}
    S -->|手敲空格的行| T[进入该行，保留空格]
    T -->|退格| W[一次退一个手写空格]
    W -->|空格退完后再退格| V{还有其他分隔行吗}
    V -->|只剩这一行| X[回上一段末尾，保留引用符]
    V -->|还有其他行| U[只收掉一行]
    S -->|多留的空行| U
    S -->|单个结构分隔| D{两个落点直接属于谁}
    D -->|父项与子项| E[停在原处，保留层级]
    D -->|同一项| F{相邻的是哪两块}
    F -->|标题或正文，接普通续段| G[合并正文，保留手敲的空格]
    F -->|另一行标题或保护块| H[保留原文，按对应块处理光标]
    H -->|指向表头| I[到首格，下一字写进单元格]
    E --> J[下一次键入仍在原项]
    G -->|撤销| K[恢复两段和刚才的光标]
```

**可以先试空行。** 在「子」和「说明」中间多留一行。无论从哪边删，第一次只收掉多留的那一行，说明仍属于父项。撤销会恢复空行和原来的落点。若空行里还有手敲的空格，第一次先把光标带到那里。退完这些空格后，如果只剩一行分隔，在这行退格会回到上一段末尾，按 Delete 会走到下面的正文。再按一次才根据归属决定能不能合段。

在[可执行样例](markdown-editing-regressions.md)里找「同一个 Delete」，用相同的按键对比两格、四格和引用里的表头。

这里的「停住」和「留给普通正文继续处理」要分开。前者已经有证据证明跨块会改错，后者根本没遇到这个边界。比如在引用里，退回普通的删字规则，可能只删掉一个换行，结果把原本单独一行的 `>` 留在上一段末尾。

**与 Typora 的差异**　在实测的列表中，Typora 会把子项、项内标题接为正文，隔着分隔线还可能一并删掉横线。Plinth 在这些位置优先保留结构。需要把两个不同层级合在一起时，可以显式选中分隔和前缀后替换。这里不改变普通相邻同级项的退格规则。

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 比较同项正文、父子项、第二行标题、表格与横线 | 识别两端直接归属和下行需要的前缀长度。四格缩进和引用层数分别核对 | `adjacent_blocks_agree_on_ownership_and_exact_margin` |
| 在字面代码、普通正文或两个无共同父项的列表项间检查 | 不能凭相同的空格数认定可合成一段。无效的原文位置也不能猜 | `a_literal_block_or_two_unrelated_items_make_no_internal_boundary` |
| 标题、子项、表格、围栏、公式、HTML 和分隔线两侧分别删除 | 在引用和列表里都核对整篇原文。不能留下多余的引用符，也不能只删一格缩进 | `deleting_across_list_structures_does_not_fall_back_to_plain_erasure` |
| 父项说明前退格，或从末个子项向前删，再输入 7、撤销和重做 | 第一次没有改字也没有换项，下一字仍在原来的位置。撤销只撤这次输入 | `a_parent_cannot_donate_its_description_to_its_last_child_by_deleting_the_gap` |
| 混合空行、两种粘贴、方向键和退格 | 用 `--replay blocks` 从 20 个块交界开始，逐步比较不同渲染与解析时序的结果 | `generated_list_block_paths` |
| 两段之间留两行或三行空白，分别从上下两侧删除 | 一次只收紧一行。跨引用、标题、子项和父项说明，下一字和撤销的落点都留在对应侧 | `extra_list_separators_disappear_one_at_a_time_in_both_directions` |
| 向有手敲空格的分隔行前进或回退，再写 7 | 第一次只进入那一行，在既有空格后写入。撤销回到原来的行内位置 | `list_separator_with_literal_space_remains_editable` |
| 进入手写分隔行再退格，在空行两端删除 | 一次只退一个手写空格。只有一行时移到相邻段，多行时收掉一行。引用符和下面的正文前缀不变 | `editing_inside_a_list_separator_keeps_the_neighboring_prefixes_intact` |

## NEST 列表里按 Tab 与手改标记空格

`-·甲¶··-·子项¶-·乙` 中，首项正文开头的 Tab 和选中整项后缩进是两个动作。先分清选区作用在哪些行，再决定有没有同级项可挂靠。引用深度、缩进列和编号宽度都要按原文计算。

```mermaid
flowchart TD
    A[Tab 或反向缩进] --> B{所在位置}
    I[手改标记后的空格] --> J{触及原来的标记或间隔吗}
    J -->|是| K[重新判断后续行属于哪一项]
    J -->|只改普通正文| L[符合条件时只重算这一项]
    B -->|首项文字起点| C[插入正文缩进]
    B -->|有可用父项或同级| D[计算要移动的整棵子树]
    D --> E[子项和项内表格或代码一起移动]
    B -->|刚缩进的空项| F{仍有系统加行的记录吗}
    F -->|原地或撤销重做恢复| G[只撤回本次增加的分隔]
    F -->|离开过| D
    B -->|无法确认外层| H[保留原有层级]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 在第一项文字起点 Tab 再反向缩进 | 正文缩进可还原，孩子继续属于甲 | `first_list_item_tab_preserves_children` |
| 跨列表和项内围栏或表格双向缩进 | 整个选中子树一起移动 | `tab_across_a_list_and_its_fence_or_table_moves_the_same_subtree_both_ways` |
| 新空项 Tab，马上反向缩进，再与离开后返回比较 | 离开后不沿用快速逆操作 | `list_empty_tab_inverse_is_gone_after_vertical_departure` |
| 空子项取消组字，再撤销重做 | 文档修订继续增加，历史位置和立即退层的结果恢复 | `list_empty_tab_inverse_follows_the_restored_history_position` |
| 回看窗口找不到父项 | 不能一次跳出数层 | `outdent_does_not_guess_a_hidden_parent_or_skip_a_level` |
| 在父项正文前加空格又退掉，再到子项末尾回车、撤销及重做 | 原文还原时，子项已经挂回父项。新行与子项同级 | `undoing_a_marker_space_restores_the_child_before_the_next_enter` |
| 缩短列表符号后的空白，让下一行从同级变成子项 | 按新的正文起始列判断归属。显示和隐藏标记空格都与重新打开相符 | `shrinking_a_list_prefix_can_adopt_the_following_sibling` |

## BOUNDARY 撤销以后，空行是谁加的

在 `-·计划│¶-·后续` 按回车，再按 Tab。Plinth 会在空子项前加一行，以免单独的短横线被当作上一行的标题下划线。此时按 Shift+Tab，应回到 `-·计划¶-·│¶-·后续`。如果空行原先就有，退层要保留它。

```mermaid
stateDiagram-v2
    state "原来的段落或同级项" as Before
    state "系统刚加了空行" as Fresh
    state "后续编辑" as Next
    state "普通空行" as Saved
    Before --> Fresh : 回车创建空段或 Tab 新建空子项
    Fresh --> Before : 空段退格或子项退层
    Fresh --> Next : 继续写字
    Next --> Fresh : 撤销到原位置
    Fresh --> Before : 撤销创建
    Before --> Fresh : 重做创建
    Fresh --> Saved : 离开位置或重新打开
    Saved --> Saved : 回来时保留已有间隔
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 在短横线空子项按 Shift+Tab，对照原有的空行 | 只拿走系统为这次缩进添加的分隔行 | `outdent_reverses_only_the_separator_added_by_tab` |
| 退格或写字再撤销，回到引用中的空子项后退层 | 父项、相邻项、引用深度和光标恢复，再上屏新字 | `restored_child_can_drop_only_its_generated_separator` |
| 标题后生成空段，撤销重做或退格后撤销，再退格 | 回到原始正文，不留一行，也不动后面的列表 | `restored_empty_paragraph_retracts_to_its_exact_origin` |
| 扩选又收回，或撤销后粘贴出相同文字，再写字并撤销 | 旧记录不能复活。退层保留现有的空行 | `selection_or_a_new_branch_cannot_revive_an_old_separator` |

记录只在当前文档会话内保留最近 32 次自动生成的边界。恢复时核对撤销位置、实际替换范围和原光标。缺少证据时按已有 Markdown 处理。

## PASTE 把另一张清单粘进引用

在 `>·8)·准备│` 与 `>·9)·验收` 之间回车，再粘贴两项，其中一项有子项。原来的“验收”变成 11，旧子项也应跟到 11 下面。测试要读下一项，不能只看新贴进来的内容。

```mermaid
flowchart TD
    A[取得原文选区与粘贴内容] --> B{当前位置}
    B -->|可确认的空列表项| C{剪贴内容}
    C -->|多段正文| D[只用一次原项目符号]
    C -->|多级清单| E[保留子项层级并接续外层编号]
    E --> F[按编号宽度平移原有孩子]
    B -->|已写字的列表续段| M[只续上项内正文前缀]
    M -->|粘贴以换行结尾| N[让右侧原有正文跟到最后一行]
    B -->|代码内容| G[保留字面字符]
    D --> H[核对后文和撤销]
    M --> H
    N --> H
    F --> H
    G --> H
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 在空项目粘贴多段文字 | 原标记只出现一次 | `multiline_prose_inside_an_empty_item_keeps_its_marker_once` |
| 在引用里的 8 和 9 之间粘贴多级清单 | 原第 9 项改成 11，孩子内容列也移动 | `ordered_paste_moves_children_when_number_width_changes` |
| 粘贴含子项和围栏的片段 | 前后的子树不改归属 | `nested_item_and_fence_paste_preserve_existing_children` |
| 连续两层引用中替换空项 | 引用深度和后续兄弟项相同 | `quote_depth_and_siblings_survive_replacing_an_empty_item` |
| 在不同解析时序定位同一个列表位置 | 归属取自同一份操作前原文 | `a_list_path_uses_the_pre_edit_source_for_all_parse_timings` |
| 在“写│作”之间粘贴带空行的三行，再试末尾换行 | 正文续上列表缩进和引用，空行只保留引用。写字前多敲的空格留在原处。撤销重做后落点相同 | `pasting_multiline_prose_inside_a_list_body_keeps_the_next_line_in_the_item` |
| 对比普通缩进、标题、代码、选区、源码与即时预览 | 只对已确认的列表正文插入点补前缀，CRLF 交给统一的换行转换 | `a_multiline_paste_only_continues_an_editable_list_body` |

## QUOTE 连按两次回车离开引用

`>·旧文│` 后按回车，Plinth 会为下一段留出引用内的间隔。如果用户原来就写了一行空引用，退出时要保留它。两条路径的原文可以完全相同，历史位置决定能否收回间隔。

```mermaid
stateDiagram-v2
    state "引用正文" as Text
    state "刚生成的空白间隔" as Auto
    state "原有的空引用" as Manual
    state "退出一层并保留手写空行" as Kept
    state "退出一层并收回自动间隔" as Gone
    Text --> Auto : 回车
    Auto --> Text : 在新段继续打字
    Auto --> Gone : 再回车
    Manual --> Kept : 回车
    Auto --> Manual : 撤销后在新分支手写相同间隔
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 连按回车，对照撤销后手动补出相同间隔 | 只收回自动生成的那份 | `quote_gap_reuse_requires_the_generated_history_version` |
| 连续处理两处引用，再撤销第二处 | 能找到第一处仍有效的记录 | `undoing_the_second_quote_restores_the_first_generated_gap` |
| 双层空引用退出 | 一次退出一层，手写间隔保留 | `empty_quote_exits_one_level_and_keeps_handwritten_gaps` |
| 在引用内输标题后换段 | 确认标题，不给后文留下多余引用标记 | `quoted_heading_waits_for_enter_and_leaves_no_trailing_quote` |
| 引用中连续两个空行，移向后面的列表 | 空行不重复计数，下面的项仍可抵达 | `navigating_across_two_empty_quote_lines_keeps_the_following_list` |
| `>··甲¶=` 逐个位置显露或组字 | 多出的缩进只算一次，汉字两端和换行仍对得上 | `quoted_setext_lookalikes_preserve_indent_utf8_and_ime_positions` |

## SPACE 空格、Tab 和行尾

普通正文和引用段首按一次 Tab 默认写入两个全角空格（U+3000）。在「编辑与写作 → 正文 Tab 缩进」中选「半角」可改为两个普通空格（U+0020）。设置对所有笔记立即生效，只影响之后的输入。再次选择「全角」即可恢复默认。半角模式下，如果缩进会让段首达到四个普通空格，Tab 会停住，避免误生成代码块。

立即退格可撤回这次缩进，移动光标后退格只删一个字符。Shift+Tab 减少一级缩进，旧笔记中单个全角空格也能退掉。列表、标题、代码和表格沿用各自的按键规则。

```mermaid
flowchart TD
    A[准备输入空白] --> B{操作与位置}
    B -->|正文起点按 Tab| C[按设置写入两个空格]
    B -->|代码中按 Tab| D[遵循代码缩进设置]
    B -->|行末输入空格| E[保留各自原文落点]
    C -->|立即退格| F[撤回本次缩进]
    E -->|点击或移动| G[继续在所选空格旁输入]
    E -->|到达视觉折行边界| H[End 先停在当前视觉行末]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 在标记后输入空格或 Tab，再退格 | 可逆，中文和组合表情不被破坏 | `leading_space_and_tab_round_trips` |
| 空段缩进后退格 | 光标位置首帧和稳定后相同 | `empty_paragraph_tab_and_backspace` |
| 点击多个连续空格中的不同位置 | 原文落点可区分 | `active_spaces_keep_distinct_click_positions_before_moving_to_the_end` |
| 在自动折行处按 End | 先到当前屏幕行末 | `end_on_a_wrapped_row_stays_at_the_visual_boundary` |
| 在代码区设置缩进，复制、保存再检查 | 代码区遵循设置，保留原字符 | `code_tabs_obey_indent_mode_and_round_trip_through_copy_and_save` |

## PARA 换段、软折行与硬换行

把窗口调窄，看到的下一行可能还是同一个原文段落。回车才会发起结构变换，具体写入内容还要看光标是否在容器中。显式硬换行要留在原容器内。

```mermaid
flowchart TD
    A[同一段正文] -->|窗宽变化| B[视觉上分行]
    B -->|上下移动| C[寻找同一段的上一行或下一行]
    A -->|段中回车| D[分开原文并安放光标]
    A -->|选中行尾回车| H{选区右端与下一行同段吗}
    H -->|同段| I[复用已有换行]
    H -->|下一行是另一个块| J[保留块前间隔]
    I --> D
    J --> D
    D -->|撤销| A
    A -->|显式硬换行| E[在原容器内继续]
    A -->|点击文末下方| F[虚拟末行]
    F -->|真正输入| G[产生可保存的正文]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 在表格前按 Delete 或在代码块后按退格，再打 x 并撤销 | 第一键只进入首格或代码正文的末尾。撤销新字时，表格和围栏完整，光标回到刚才进入的位置 | `delete_stops_at_a_table_and_backspace_stops_at_code` |
| 缩窄窗口再上下移动 | 逐个到达同一段的可见行 | `vertical_arrows_follow_wrapped_rows_in_one_source_line` |
| 连续换段再逐次撤销、重做 | 每次还原相应文字和落点 | `paragraph_breaks_undo_and_redo_one_keystroke_at_a_time` |
| 在列表内插入硬换行 | 仍是同一段，不新增独立列表段落 | `a_hard_break_does_not_create_an_independent_list_paragraph` |
| 点击末尾标题下方 | 确认标题，点击本身不插入换行 | `clicking_below_the_last_heading_confirms_without_inserting_a_line` |
| 在末尾虚拟行期间勾选任务再撤销 | 继续输入时仍在文末空行 | `task_undo_keeps_typing_on_the_empty_line_below_the_document` |
| 子项里写一个 `#`，向左，按 Shift+回车再补空格 | 原文留下硬换行，空格仍在井号之前 | `indented_hash_in_a_child_item_survives_a_hard_break` |
| 有序项开头粘两行，回车、上移、回车、向左扩选、硬换行、回车 | 空行里的三个空格各占一列。逐个比较连打后的落点和清空缓存重排后的落点 | `a_list_break_then_enter_preserves_each_space_in_the_separator` |
| 在文首空白处对照下一行的表格、引用、列表、分隔线与代码 | 空白是正文，进入非正文块后才使用该块的命令 | `a_leading_blank_never_belongs_to_a_later_table_fence_or_rule` |
| 正反选行尾最后一个字再回车，下一行分别是续行、标题 | 是否复用行尾已有换行，由选区末端在当前原文的归属决定。不能由旧段尾或选区方向决定 | `replacing_a_line_end_uses_the_current_paragraph_on_both_selection_directions` |

## INLINE 加粗闭合后，下一字写在哪里

在 `**粗体│**` 按一次 → 再写「外」，得到 `**粗体**外│`。若直接写「内」，得到 `**粗体内│**`。入口和出口有意区分。光标已经在外面，往回走仍可逐字经过两个星号。句子中看见星号也可能是在写一段代码，先确认它属于一对有效的标记。

D06 保护的是输入落点。用 `**1**│` 接着打 2，2 应在粗体外。往左回到 `**1│**2` 再打 7，粗体应变成 17。标记露出和收起会改变屏幕宽度，不能趁机改原文位置。

```mermaid
stateDiagram-v2
    state "正在写标记" as Pair
    state "格式外侧" as Outer
    state "标记内部" as Inner
    state "后续普通文字" as Body
    Pair --> Outer : 完成闭合
    Outer --> Body : 输入下一字
    Body --> Inner : 左移逐字回到文字边缘
    Inner --> Outer : 在边缘向外按方向键
    state "按原文移动一格" as Literal
    Inner --> Literal : 扩选或标记未配对
    Literal --> Literal : 源码或地址内部
    Inner --> Inner : 修改格式内文字
    Inner --> Outer : Tab 跳出
    state "跨段选中" as Span
    state "确认两端仍是正文" as Bounds
    Inner --> Span : 扩选到下一段
    Span --> Span : 缩进并保留方向
    Span --> Bounds : 用当前原文核对
    Bounds --> Body : 上屏时分别配平两端
    Body --> Span : 撤销这次替换
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 星号或波浪线闭合，向左重入再写 | 闭合只发生一次，新字在指定一侧 | `typed_delimiters_close_once_and_reenter_at_the_inner_edge` |
| 粘贴行内代码、输入、向左、Tab 再上屏 | 上屏文字在反引号外 | `pasted_code_and_typed_pairs_keep_following_text_outside` |
| 点击收起的行内代码 | 展开标记时保留刚点中的落点 | `inline_code_expands_on_click_without_changing_the_hit` |
| 隐藏语法再恢复 | 不损失原有 Markdown | `toggle_hide_syntax_hides_markers_and_preserves_lossless_markdown` |
| 从粗体、斜体或删除线中间选到下一段，Tab 后中文上屏 | 左段标记先闭合，中文在外，撤销恢复扩选方向 | `replacing_across_indented_paragraphs_closes_emphasis_before_the_new_word` |
| 长文中从后一段粗体反选到前一段删除线，缩进后立即上屏 | 保留两侧未选文字和各自的格式，输入落在二者之间 | `replacing_across_indented_paragraphs_respects_both_edges_in_long_notes` |
| 在粗体、删除线、代码或链接文字末尾刚写一字，向外一步再上屏 | 新字在格式外。撤销再重做仍在这一侧。反方向从开头离开，到标记之前 | `leaving_a_paired_style_uses_the_inner_edge_after_typing` |
| 修改链接地址内部或按住 Shift 扩选一颗星号 | 逐字访问地址与星号。收回扩选再按普通方向键才可越过闭合标记 | `moving_within_a_link_or_extending_over_a_delimiter_still_visits_one_character` |
| 在代码块、反引号内或没配对的星号旁改字 | 方向键只走一步。不能因为看见两个星号就当成粗体 | `a_fence_or_an_unpaired_token_does_not_allow_an_inline_exit` |
| 原本是粗体，未重画就变成仅一颗星号闭合、未配对或围栏代码 | 一颗星号仍可闭合内层斜体，最多跨这一颗。未配对或处在代码内不能跨越 | `paired_exit_needs_the_current_prose_and_a_complete_delimiter` |
| 在超长一段的开头或末尾越过粗体、删除线、高亮和链接 | 即使另一头还在几千个字以外，也从显示文字一步走到外侧 | `long_prose_keeps_nearby_link_and_mark_boundaries` |
| 在加粗的最后一字后输入逗号，比较后面有无空格 | 英文按真实相邻字符判断。中文全角标点沿用项目兼容规则 | `the_neighbor_of_a_long_emphasis_still_decides_if_it_closes` |
| 长行里刚贴入完整的粗体、删除线或链接，也试两侧分别加字 | 只用当前原文确认开闭位置，换行格式不改变下一步 | `editing_next_to_a_long_inline_span_keeps_the_current_syntax` |

## LINK 链接文字、地址和引用定义

`[中](文(一).md)` 有显示给人看的字，也有可能带括号的地址。`[资料]` 还能使用另一段里的定义。只有定位到整条链接的边界，Tab 才知道要跳多远。

从 `[茶│][饮品]` 右移再打 7。有有效定义时得到 `[茶][饮品]7│`。去掉定义，再做一次，得到 `[茶]7│[饮品]`。`[茶][]` 会用「茶」本身查定义。长文里的定义还没核对时，保留逐字移动。若每次修改都在同一段正文里，段落边界和引用数量仍能核实，可以按新文字和原定义判断。纯文本粘贴带来的左括号会转义，此时按普通正文处理。

一段特别长时，光标两边的文字仍可能很短。用已解析的文字位置找出完整的一组相邻格式，再按现在的原文核对。仅当修改都落在同一段显示文字里，引用定义和周围结构仍可信，才能这样做。例子见 LONG。

```mermaid
flowchart TD
    A[光标在链接文字末尾] -->|按 Tab| B{所在容器}
    B -->|普通正文且开启跳出| J{链接能确认吗}
    B -->|表格单元格| D[由表格处理换格]
    A -->|正文中向右一步| J
    J -->|有地址或有效定义| C[跨过完整链接]
    J -->|整段过长| P{能定位完整的局部格式吗}
    P -->|能核实新文字、定义和边界| C
    P -->|可能已变成代码或表格| S[按当前容器处理或逐字移动]
    O[收起的链接在行尾] -->|到行尾或点击右侧留白| C
    C -->|点击已展开的括号内侧| A
    J -->|标签未定义或无法核验| K[只过右括号]
    A -->|按住 Shift 向右| L[只选右括号]
    A -->|修改标签| E[重算链接和文字范围]
    M[在缺开头的链接前粘贴] -->|普通粘贴补齐链接| A
    M -->|纯文本粘贴保留字面量| N[右移一字或在正文缩进]
    E -->|引用式链接| F[查找文档中的首个有效定义]
    F -->|更改定义| G[更新实际跳转目标]
    F -->|在两段之间写开围栏| H[临时分段仍共用定义]
    F -->|超出局部预算| I[交回全文重算]
    G -->|点击跨文件标题链接| Q{目标使用哪个视图}
    Q -->|源码| R[在当前原文定位标题]
    Q -->|预览| T[等待标题排版]
    T -->|未继续操作| At[滚到目标标题]
    T -->|已经滚动| U
    V[从快捷搜索打开正文结果] --> W[等待定位段落]
    W -->|仍在原处| X[跳到匹配的正文]
    W -->|开始组字、滚动或另行定位| U[取消旧跳转]
    R -->|等候时已操作其他位置| U
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 标签内按 Tab、打 7，撤销重做 | 地址含嵌套或转义括号时也在外侧输入 | `tab_exits_the_entire_link_before_typing` |
| `[foo]` 的定义位于引用或列表里，前方输入中文 | 链接、字节范围、撤销重做都保持一致 | `quoted_reference_survives_typing_commit_undo_and_redo` |
| 修改定义再撤销 | 目标随原文更新 | `quoted_reference_tracks_definition_edits` |
| 引用文字与定义之间打一个开围栏，撤销再重做 | 后文仍有定义，前文仍能指向它 | `quoted_reference_still_points_across_a_half_typed_fence` |
| 两个片段各有同名定义，输入开围栏或公式 | 两侧服从全文首个有效定义 | `quoted_reference_across_a_transient_cut_keeps_the_first_definition` |
| 持续编辑引用所在段落 | 链接、图片和未定义标签与全文结果相同 | `quoted_reference_reads_unchanged_definitions_without_reparsing_the_whole_note` |
| 在大量引用的长文开头增删一个字 | 可能跨过解析器的地址展开上限时拒绝局部修补，旧树完整 | `quoted_reference_respects_the_parsers_global_expansion_limit` |
| 代码块里的方括号超出索引容量 | 仍能显示普通正文中的引用 | `quoted_reference_remains_visible_even_when_the_incremental_index_is_too_large` |
| 输入后点击引用链接 | 实际打开定义指定的本地样文 | `quoted_reference_click_opens_the_local_note_after_typing` |
| 在带中文标点的协议地址旁继续写 | 保留地址、资源段与原文边界 | `autolink_protocols_keep_the_address_resource_and_source_span` |
| 在正文和链接定义之间从两边删除，再输入数字 | 保留定义原文，数字落在原光标处 | `deleting_across_a_reference_cannot_detach_its_target` |
| 刚写出或刚刚转义定义就按删除键 | 只保护当前原文中的有效定义 | `edit_a_definition_before_background_parsing_completes` |
| 在 `[茶][Name]` 里写 7，向右或按 Tab，写「外」再撤销重做 | 引用定义在文首、文尾或引用块内都能找到。新字紧接完整链接 | `leaving_a_resolved_reference_skips_the_label_even_after_editing_its_text` |
| 引用成立、标签未定义、行内代码或转义括号，按住 Shift 再试 | 只有已解析的链接可以整体跨过。扩选始终按原文走 | `only_resolved_labels_can_be_crossed_as_a_unit` |
| 引用块里的链接文字跨两行，标签大小写和空格不同 | 沿用原文偏移。图片、转义字符、代码和未完成标记不能当作文字链接 | `paragraph_reference_queries_use_resolved_labels_and_source_offsets` |
| 文尾定义刚被改掉一个字母，或只在可见文字后连续输入中英文 | 旧目标不能替新标签作决定。可证明只追加文字才借用原定义 | `reference_exits_check_the_current_definition_before_using_the_old_index` |
| 在 `[茶][]` 内按右键，末尾再多放一对方括号 | 只跨过已被引用消费的一对空括号，后面的括号保持独立 | `a_collapsed_reference_exit_uses_the_display_label` |
| 长文的显示文字里续写标点、表情、组合字，退格或粘贴，再按右键或 Tab | 只要修改都在可见文字里，输入的字符种类不改变跳出位置 | `the_reference_exit_depends_on_the_changed_span_not_the_input_alphabet` |
| 替换链接文字，再试一篇方括号超过引用索引容量的长文 | 替换后依据当前落点。无法确认完整定义表时仍可逐字编辑 | `a_reference_edit_cannot_consume_a_definition_or_exceed_the_opening_budget` |
| 长文中 `][x]` 前贴入 `新 [茶`，补齐链接，立刻右移或 Tab，写字再撤销 | 新字在标签外面，撤销后仍在标签右边。无需等后台追平 | `completing_a_split_reference_with_a_paste_uses_the_current_paragraph` |
| 相同位置改用纯文本粘贴左括号和茶 | 括号保留为文字。右移一步只过右括号，Tab 在正文里补空格 | `pasting_a_literal_opening_bracket_does_not_create_a_reference_exit` |
| 把同一段的链接一次补完，或分两次输入 | 核对这一段的完整范围。只要定义有效，都能越过两对括号 | `reference_exits_can_follow_changes_across_a_whole_prose_line` |
| 把正文换成另一标签、行内代码、围栏或带新定义的多段 | 不从旧的链接推断当前光标可以跳出 | `a_replaced_paragraph_cannot_supply_its_old_reference_label` |
| 刚打开文件，在收起的引用链接上按 End 或 ⌘→，下一键写 7 | 一次到链接外，再按一次落点不变。简写、加粗、引用、列表、行尾空格分别查 | `end_on_a_folded_reference_link_moves_past_the_entire_label` |
| 从较长的上一段末尾按 ↓，落在末尾有链接的下一行 | 光标落在整条收起的链接之后 | `moving_down_to_the_end_of_a_folded_reference_ends_outside_it` |
| 点行尾链接右边的留白，再点已经展开的第一个右括号左侧 | 第一次停在链接外，第二次可以改里面的文字 | `clicking_after_a_folded_reference_does_not_append_to_its_text` |
| 按下鼠标后轻微移动，方向朝左或朝右，再打 7 | 不选中肉眼看不见的标签，7 写在完整链接外 | `a_small_drag_at_a_folded_reference_end_cannot_select_the_hidden_label` |
| 紧凑列表、任务或引用中的 `前·[茶][]` 按行尾键 | 下一个字写在空标签外，撤销回到两对括号之后 | `end_protects_the_empty_reference_label_in_a_tight_item` |
| `[茶][]` 后还有方括号或普通链接 | 链接和图片的起止事件都只覆盖本次解析确认的括号 | `collapsed_references_and_images_own_exactly_one_empty_label` |
| 列表正文以 `[茶][]` 和空格结束 | 可编辑的段落范围包含空标签和同行空格 | `tight_items_keep_collapsed_reference_suffixes_in_their_prose` |
| 长段落中用中文、表情或纯文本粘贴修改显示文字，右移或按 Tab 后再写 | 新字在标签外，撤销和重做都回到同一侧 | `a_link_in_one_long_paragraph_keeps_its_label_after_the_next_write` |
| 单段超过查询窗口，修改文字、改定义或插入围栏 | 只有同一段显示文字仍可验证，才能继续使用旧位置。不能判定时保留逐字移动 | `a_long_pending_paragraph_only_lends_a_verified_inline_boundary` |
| 输入的反引号和前文配对，或竖线让下一行形成表格 | 避开刚形成的行内代码和表格，不再按旧链接移动 | `a_pending_link_cannot_cross_a_code_span_or_a_new_table` |
| 在链接内的粗体、行内代码或 HTML 样式之后添一个字 | 内层标记结束时仍在链接文字内。接着右移越过整条标签 | `editing_after_a_nested_mark_in_a_long_link_stays_in_the_label` |
| 在长段落里先改链接两旁的正文，或贴入整个链接，再左移回去按 → | 越过末尾的标签，新字落在外面。撤销和重做保持这一侧 | `returning_to_inline_markup_after_a_neighbor_edit_keeps_the_next_character_outside` |
| 点向另一篇笔记第二个同名标题的链接，目标使用源码视图 | 在目标笔记当前原文中定位，包含未保存的改动。切回预览时不再重复跳转 | `cross_file_heading_in_source_follows_the_buffer_once` |
| 等候源码标题定位时滚动、切窗格、撤销或另行跳转 | 抛弃旧定位结果。旧通知先到时，新请求仍然有效 | `late_source_heading_cannot_override_a_newer_navigation` |
| 选中文字，再选中其他相同的词，此时旧的标题定位完成 | 保留主选区和所有新增选区 | `source_heading_preserves_new_secondary_selections` |
| 从快捷搜索打开正文，定位完成前先滚动 | 源码与预览均停在新阅读位置，光标不被拉走 | `quick_passage_respects_manual_scroll_in_both_markdown_views` |
| 点击跨文件标题链接或从编辑中的段落跳到大纲，排版完成前主动滚动 | 没有新操作时跳到目标。有新滚动时保留阅读位置和选区 | `links_to_headings_in_other_files_open_there` |
| 等候正文定位时再次跳到原处、选中多个词、切换文档、窗格或视图 | 旧结果作废。绘制别的窗格不取消本次搜索，先到的旧通知不消耗新结果 | `quick_passage_respects_newer_navigation_even_at_the_same_position` |
| 链接目标为 a.b，前面还有一个标题 ab | 完整锚点优先。没有完整匹配时，再按标题生成的名称查找 | `source_heading_prefers_an_exact_anchor_to_a_normalized_match` |

## NOTE 脚注的引用和定义

选中「甲乙丙」的「乙」，点插入脚注。期望正文是 `甲乙[^1]丙`。文末多出单独一段 `[^1]:·│`，直接写解释。撤销时，引用和定义一起撤回，原来反向选的「乙」仍然反向选中。

```mermaid
flowchart TD
    A[正文光标或单个选区] -->|插入脚注| Q{两处都能写吗}
    Q -->|标记会被拆开或定义会进入代码| A
    Q -->|可以| B[在右端添加引用]
    B -->|同一次操作| C[页尾编号右边只有一个光标]
    D -->|撤销刚写的解释| C
    C -->|立即撤销| A
    C -->|写解释| D[脚注显示在正文后面]
    D -->|在行尾按 Delete 或在行首退格| E{两边写的是什么}
    E -->|同一脚注里的两段正文| F[允许合并普通段落]
    E -->|正文和定义或两条不同定义| G[保留原文和光标]
    E -->|多出几行空白| H[先少一行]
    H -->|再按| E
```

先别往空脚注里写字。正文里只有一个新上标，页尾有一行可以写，不能在横线上面再冒出一行 `[^1]:`。打第一个字、撤销它、重做，这行的高度和左端应该稳定。按下 `7` 后才发现字落在页尾，刚才的光标却还在「甲」前面，仍然算失败。

显示顺序和文件顺序可以不同。比如 `甲[^茶]¶¶[^茶]:·一杯茶¶¶乙` 的画面里，乙可能在茶的解释上面。在甲段末尾按 Delete，不能吞掉 `[^茶]:`，也不能从乙段开头退格把「乙」接到那杯茶后面。要去掉定义仍可以直接选中原文。普通引用链接的定义也有类似边界，见 LINK。

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 两个方向选字，插入、写字、撤销、重做 | 原字保留，撤回插入恢复选区的方向 | `adding_a_footnote_preserves_selected_words_and_undo_restores_direction` |
| 在空文件或原有换行的末尾插入 | 引用和定义分段，写字落在定义末端 | `inserting_a_footnote_at_the_end_leaves_a_writable_definition` |
| 文件有未闭标记和极大编号 | 不抢走已有引用的编号，不溢出 | `a_missing_closing_bracket_and_the_largest_number_do_not_steal_an_earlier_reference` |
| 在已有换行的左边、中间或右边插入 | 只数引用右侧的换行，保留原有空行和换行风格 | `only_the_breaks_after_the_reference_separate_the_definition` |
| 原文中间有脚注和后文 | 从源位置找到画面中的脚注和后文 | `source_lookup_finds_footnotes_in_display_order` |
| 在前文打字 | 后面的正文依然可见 | `typing_before_a_footnote_keeps_the_trailing_paragraph_in_preview` |
| 从两侧尝试合并，再打 7 | 不越过定义，字落在原光标处 | `deleting_at_a_footnote_boundary_cannot_move_its_content_into_the_body` |
| 在脚注之前刚刚写字，立即按 Delete | 解析落后时也按当前内容判断 | `editing_before_a_footnote_then_deleting_uses_the_current_document` |
| 脚注内合段，或遇到转义和没写完的标记 | 可以正常编辑 | `an_internal_footnote_paragraph_and_a_literal_marker_remain_editable` |
| 跨段有多余空行，连续按删除键 | 一次删一行，保留最后的分隔 | `extra_blank_lines_can_be_removed_without_joining_a_definition` |
| 连续插入、选择、停顿、撤销和粘贴 | 用 `--replay notes` 从 20 处开始，换解析或绘制节奏也不能改掉结果 | `generated_definition_paths` |
| 选区右端在代码、地址或另一个脚注的名字里 | 原文和选区都留下，也不在文末生成孤立定义 | `inserting_a_footnote_requires_an_editable_reference_and_a_reachable_definition` |
| 在新脚注或引用里粘贴 `---`，马上再加脚注 | 刚形成的横线不接收自动引用。后面再写 `c` 变为正文后可以继续 | `a_fresh_rule_in_a_note_or_quote_cannot_take_a_second_reference` |
| 普通段落后跟闭合代码示例或引用里的围栏 | 定义在示例之外，仍可写入、解释、撤销 | `a_closed_example_leaves_room_for_a_definition_in_the_body` |
| 刚插入，敲 `7`，撤销，重做并点回解释起点 | 只显示一行解释。光标和第一字在同一行，点回去找到同一原文位置 | `an_empty_definition_and_its_first_character_share_one_visible_line` |
| 有或没有人引用这条空定义 | 标记后有一个可写位置，返回箭头不占原文 | `empty_footnote_definitions_have_one_writable_position_after_the_marker` |
| 空脚注、空列表项或空引用恰好在文末 | 真实可写内容和页尾的装饰线在同一位置，光标仍归可写内容 | `a_trailing_empty_leaf_belongs_to_its_container_before_the_decorative_rule` |
| 长文中给一段话加注，文末紧跟示例 | 局部核对正文和末块，未闭围栏不能吞掉定义 | `in_a_long_document_check_the_actual_insertion_and_definition_blocks` |
| 长文中刚粘贴横线或代码 | 由当前原文决定能不能加注 | `after_a_local_edit_in_a_long_document_use_the_current_block` |
| 给文首加注之前刚在文末打开或关闭围栏 | 末块也要核对，旧解析不能代为放行 | `a_concurrent_edit_at_the_end_can_swallow_or_release_a_definition` |
| 光标在已有标签、地址和正文的不同边界 | 保留名字、定义及地址。允许在解释里继续写 | `a_note_command_cannot_rename_definitions_or_split_reference_labels` |
| 关闭脚注扩展 | 可编辑预览不自动生成失效的脚注，源码模式可以手写 | `disabled_footnotes_do_not_add_unusable_markers` |

## FENCE 代码围栏的开、关与中间态

写代码示例时，里面的 `#`、`-` 和 Tab 应由代码规则接管。粘贴一个开围栏和直接切到源码里粘贴是两种入口。编辑器主动补全时，闭围栏放在原有后文之前。

例如在引用里的围栏写 `>   > 茶`。第一个 `>` 是外层引用，第二个是代码。光标在「茶」后面时连按两次 Home 再输入 7，原文应为 `>   7> 茶`。同样的保护也适用于列表里的缩进代码。顶层代码沿用普通文本编辑的行首操作。

```mermaid
flowchart TD
    A[粘贴围栏] --> B{当前入口}
    B -->|源码模式| C[按字面写入]
    B -->|实时预览中可补全的开栏| D[按回车配好闭栏]
    B -->|已有成对围栏| E[保持原有配对]
    D --> F[在代码内继续输入]
    E --> F
    F -->|在引用或列表里按 Home| J[外层前缀之后，代码首字之前]
    J -->|再次按 Home| J
    J -->|输入一个字| K[代码内续写，保留缩进]
    K -->|撤销| J
    F -->|越过有效闭栏| G[回到可写正文]
    F -->|解除包裹| H[保留代码原文与光标]
    F -->|移到开栏之前，回车再写字| I[按新原文确定结构，保留文首空行]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 在正文前粘贴开栏并回车 | 原后文留在闭栏外 | `pasted_opener_then_enter_closes_before_existing_prose` |
| 源码模式下粘贴开栏 | 保留字面原文 | `source_mode_pastes_an_opener_literally` |
| 在代码里输入标题、列表和 Tab | 这些字符仍属代码 | `heading_list_and_tab_inside_a_pasted_fence_are_code` |
| 闭围栏后加 Tab，下一段是标题 | 标题不会被并入代码 | `tab_after_closing_fence_cannot_take_the_following_heading` |
| 解除代码围栏 | 代码内容与光标可恢复 | `unwrapping_a_fence_keeps_literal_content_and_restores_the_caret` |
| 在引用横线、已闭合或未闭合的围栏最后一个换行后写 `#` | 横线和已闭合围栏允许下行起草。未闭合的代码及公式保留原文 | `a_newline_ends_the_quoted_rule_but_not_an_open_code_fence` |
| 首个代码块中按两次 ↑ 到文首，回车后立即写字或粘贴 | 新空行仍可写，第一块下移，输入法框和后文位置与全新排版相同 | `an_opening_fence_moved_down_by_enter_keeps_its_new_leading_row` |
| 引用或子项里开围栏，提交一个字后连按 Home，再输入、撤销和重做 | 停在代码内容前。代码里的大于号照常保留，外层的引用和缩进也都还在 | `home_in_quoted_fences_keeps_the_container_and_literal_code` |
| 在引用或子项的多行缩进代码里按两次 Home | 停在首个非空白字符前，下一字仍在代码里，不会跳到分隔行或吃掉结构缩进 | `home_in_indented_code_keeps_all_four_structural_spaces` |
| 解析还未追上，代码的上一行从引用正文变为开围栏或反过来 | 先核对当前原文，过去能用的前缀可能已经失效 | `code_home_checks_ownership_again_when_the_parse_lags` |
| 普通引用、列表正文和顶层代码也试一次 | 容器内代码的行首操作不能接管其他位置 | `code_home_leaves_plain_quotes_and_top_level_code_to_their_own_commands` |

## MATH 美元符号、公式与保护范围

`$10` 可能在写价格。`$$` 也可能是块公式的开始。要同时看配对、上下文和当前选项。把公式里的反引号当作代码开栏，会让下面整段文字改属别处。

```mermaid
flowchart TD
    A[读到美元符号] --> B{设置与上下文允许公式吗}
    B -->|价钱或普通文字| C[保持字面内容]
    B -->|可识别的行内公式| D[编辑原 LaTeX]
    B -->|块公式| E[保护公式内部]
    E -->|遇到反引号| E
    E -->|确认闭合| F[保留下一个正文段]
    E -->|破坏闭合边界| G[重新核对上下文]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 在正文写价格与变量 | 不误触公式规则 | `m8_1_single_dollar_prices_and_vars_stay_prose` |
| 关闭单美元公式，再打开公式编辑 | 原 LaTeX 保留 | `math_popover_keeps_latex_when_single_dollars_are_disabled` |
| 在块公式中放代码围栏字符 | 下一段仍是正文 | `a_fence_token_inside_display_math_cannot_claim_the_next_paragraph` |
| 改闭合公式，再破坏闭合 | 能局部更新时结果同全文，无法证明则回退 | `closed_math_blocks_reparse_incrementally_and_fallback_when_broken` |

## TABLE 格内文字、换格与增行

D11 让末格 Tab 增加一行。表格优先于普通行内格式。编辑一个单元格时，其他格子保持排版。编辑缺省的格子时，先让用户移动，实际输入才补原文。

```mermaid
flowchart TD
    A[光标在单元格] -->|Tab| B{已经是表格最后一格吗}
    B -->|否| C[选择下一格并跳过分隔行]
    B -->|是| D[在同一容器内追加一行]
    D -->|反向 Tab| E[回上一行末格]
    A -->|回车| F[移动到下一行同列]
    A -->|Shift 加回车| G[在格内换行]
    A -->|移动至缺省格| H[暂不补管线字符]
    H -->|开始写| I[按实际需要补格]
    A -->|单格粘贴普通文字| M{能确认当前单元格吗}
    M -->|解析还没跟上| N[保留原文，提示稍后重试]
    M -->|能| J{会拆列或让整行离开表格吗}
    J -->|是| K[保留原文和选区，提示换位置]
    J -->|否| L[转义后写入同一格]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 链接标签内中文上屏、Tab、按 7 | 右格被替换，左格链接完整，撤销恢复选区 | `table_tab_after_composing_in_a_link_targets_the_next_cell` |
| 比较格内和格外的粗体末尾，试 Tab 和 Shift+回车 | 行内跳出让位给表格，格内换行写 `<br>` | `key_decision_prioritizes_table_navigation_over_inline_escape` |
| 末格 Tab、撤销重做、输入中文再逐次撤销 | 新行和输入各有来路，保留引用和换行 | `table_last_cell_tab_history_and_first_character_keep_the_container` |
| 追加一行再反向 Tab，按回车 | 返回上一行末格，再到同列下一格 | `tables_are_edited_cell_by_cell` |
| 走到没有写出管线的格子 | 仅导航不改原文 | `navigating_omitted_cells_is_read_only_until_the_first_input` |
| 从表格离开 | 有无现成空行都能到达表外段落 | `table_exit_reserves_the_same_paragraph_with_or_without_empty_row` |
| 在表头第一根竖线前加字使表格失效，立即粘贴两行 | 保留笔记行尾，撤销只收回粘贴 | `a_former_table_header_cannot_rewrite_an_ordinary_paste` |
| 旧表格正在被借用，分别在失效表头和有效格中粘贴两行 | 前者保留换行，后者用 `<br>`，均可一次撤回 | `shared_parse_must_verify_the_current_table_before_escaping_a_paste` |
| 粘贴会拆开转义的竖线，或让没有外框的一行变成标题 | 原文、选区和历史不变。提示另选位置，不回退到普通粘贴 | `a_cell_paste_cannot_change_the_neighbor_or_detach_its_row` |
| 修改分隔行或在远处加开围栏，旧表格范围仍覆盖光标 | 原文已不能证明这里是格子，停止自动改表 | `only_a_verified_table_can_own_an_edit_while_parsing_is_behind` |
| 选中格中的「左」，加 `*` 或 `~` 再写 `7` | 两端符号仍在，撤销回到标记内原选区，重做只替换格内文字 | `replacing_a_selected_word_just_wrapped_in_a_cell_keeps_the_markers` |
| 在表头前打字后退格，再把首根竖线换成 `#` 并按 ↑ | 表头恢复期间不产生标题草稿，上键回到「前」字之前，下一字写在这里 | `heading_replacing_a_table_header_moves_up_from_its_first_column` |
| 刚补齐表头分隔行，立即选择表头里的粗体字 | 向后核对分隔行，保留选区外的星号 | `stale_table_header_keeps_literal_selection_in_a_long_note` |

## GRID 从编辑文字到选择一片单元格

拖过几个格子，选择单位就变成区域。把表格缩窄、折叠上一级标题或切到只读，原来的格子可能已经不再可见或可写。旧操作不应落到旁边的文字。

```mermaid
flowchart TD
    A[点一个格子] -->|拖到另一格| B[矩形选择]
    B -->|复制| C[按行列取所选内容]
    B -->|退格| D[清空选中格]
    D -->|撤销| E[恢复原有格值]
    B -->|上级标题折叠| F[清除被隐藏的选择]
    B -->|命中已失效或只读| G[拒绝改表]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 在格间拖动、复制、退格、撤销 | 保持矩形范围，撤销找回原值 | `dragging_across_cells_creates_table_selection_and_supports_copy_backspace_escape` |
| 改窗宽、编辑、撤销再点格子 | 点击仍落在对应列 | `container_table_hit_grid_survives_resize_edit_and_undo` |
| 折叠包含表格的标题 | 只清除被折叠隐藏的选择 | `folding_clears_only_the_table_selection_hidden_by_the_heading` |
| 用旧操作柄或在只读表格中尝试修改 | 不写入另一个格子 | `stale_or_readonly_table_handle_rejects_mutations` |

## IMAGE 图片外侧和图片源码

阅读时，一张图片是一个对象。打开源码后，光标可以进入图片说明和地址。引用标记、列表前缀和旁边另一张图片均不属于这段地址。

```mermaid
stateDiagram-v2
    state "图片对象" as Image
    state "只编辑这一张的源码" as Source
    state "旁边的正文" as Prose
    state "整张被删除" as Removed
    Image --> Source : 打开源码
    Source --> Source : 在边界内改说明或地址
    Source --> Prose : 关闭后继续打字
    Image --> Removed : 在对象边界执行整图删除
    Removed --> Image : 撤销删除
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 列表中切换两张图的源码 | 第二张及相邻正文不受第一张编辑影响 | `switching_image_drawers_keeps_the_other_image_and_surrounding_text` |
| 从图片源码里删到行首 | 列表前缀保留 | `image_source_delete_to_line_start_preserves_list_prefix` |
| 从图左侧按 Delete，或从右侧按退格，打字后撤销两次 | 首次只删整张图，周围空格和段落不变。第二次撤销恢复原图和发起删除的那一侧 | `editing_next_to_an_image_deletes_one_object_and_undo_restores_the_original_edge` |
| 在图的前后分别删除，再对照选中文字 | 区分整图命令和文本替换 | `key_decision_deletes_whole_images_in_both_directions_and_respects_selections` |
| 先输入多字节文字再立刻操作图片边缘 | 使用位移后的真实地址范围 | `key_decision_maps_stale_image_boundaries_after_multibyte_input` |
| 粘贴图片时取消、旧提示返回、文件重名 | 不误写文件或目标位置 | `image_paste_prompt_cancel_invalid_stale_and_colliding_names` |

## DRAWER 图表预览和它的源码

以 Mermaid 为例。写到一半时图可能暂时不合法。要继续保留可编辑的原文，并明确画面里的图是否对应这一版文字。其他对象也可以有源码入口，各自保留展示约定。

```mermaid
stateDiagram-v2
    state "阅读图表" as Preview
    state "编辑源码" as Source
    state "显示旧预览提示" as Stale
    state "新图已就绪" as Ready
    Preview --> Source : 打开源码面板
    Source --> Stale : 已有图被改成无效输入
    Stale --> Ready : 修好并重新渲染
    Source --> Ready : 有效改动
    Ready --> Preview : 关闭面板
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 把已有图改坏再改好 | 旧图提示出现后及时清除 | `invalid_mermaid_edit_shows_stale_preview_notice_and_clears_when_replaced` |
| 展开高图、修改、收起 | 收起控件和后续章节保持可定位 | `collapsing_tall_mermaid_keeps_toggle_button_and_next_section_in_place` |
| 在并排图表和其他对象间切换 | 图表的并排偏好不迁移到其他对象 | `side_by_side_mermaid_preference_does_not_leak_to_other_block_drawers` |
| 分别打开公式、图表、提示块、表格、折叠块和 HTML | 入口随对象变化，普通引用不误开面板 | `source_drawer_covers_math_mermaid_callout_table_details_html_and_excludes_plain_quote` |

## META 文件开头的横线和标题下划线

同样一行 `---`，要先辨认结构再决定是否允许整条选中。下面是阅读顺序的简化图。引用、列表、缩进代码和未完成的语法还要看上下文与解析设置。

```mermaid
flowchart TD
    A[一行短横线] --> B{属于有效的文件属性区吗}
    B -->|是| C[按元数据处理]
    B -->|否| D{接在可形成标题的段落下面吗}
    D -->|是| E[归入上方标题]
    D -->|否| F{能确认独立顶层分隔线吗}
    F -->|是| G[按分隔线处理]
    F -->|否或未知| H[保留原文和容器边界]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 修改属性字段并保存 | 保持可重开的 YAML | `notebook_properties_panel_edits_one_field_and_saves_portable_yaml` |
| 在属性头下输入正文分隔线 | 正文不会变成第二份属性头 | `body_rules_after_front_matter_survive_incremental_edits` |
| 从上一帧看到的线前删掉空行，再点旧位置 | 变成标题下划线后不再整条选中 | `removing_a_blank_row_never_selects_the_setext_underline_from_an_old_frame` |
| 在 Setext 标题中按回车 | 下划线仍跟着对应标题 | `setext_enter_keeps_the_underline_attached_to_its_heading` |
| 改动目录后的段落和真正列表后的间隔 | 目录外观像列表，两者拥有的间隔不同 | `editing_prose_after_a_generated_toc_stays_local` |
| 正文下方打两个 `-`，对照文末、中间和三个 `-` | 一两个符号在本次输入时仍可逐字修改，达到三个就成为标题。重开文件按完整语法解释 | `short_setext_underlines_depend_on_the_edit_not_on_a_following_newline` |
| 先写文末再写标题下划线，对照相反次序 | 只让最后一处内容修改决定临时语法。画面更新前移动光标也不改那次输入 | `only_the_last_change_can_keep_a_short_setext_underline_in_progress` |
| 两个 `-` 之间移动，再对照从三个删回两个 | 文末和中间的原文字节、光标、重新排版结果一致 | `a_partial_underline_retains_its_source_range_after_navigation` |
| 删除属性头后的全部正文，空格后输入方括号和汉字 | 保留原有字段，撤销只收回刚输入的字 | `the_first_word_after_clearing_a_note_does_not_touch_properties` |
| 只剩属性头，空白后第一次写入 | 允许回退全文解析，不把不存在的正文当成可替换块 | `first_body_after_properties_does_not_require_an_old_body_range` |

## BODY 属性面板下方从哪里开始写

有些笔记只有一个 YAML 属性头。切回即时预览以后，源码光标原先所在的那行可能已经折叠。全选、退格和粘贴必须对同一个正文起点达成一致。后台还在解析时也要守住这个起点。

```mermaid
flowchart TD
    A[原光标在属性字段内] -->|留在源码模式| B[直接编辑字段]
    A -->|回到正文输入| C{还有正文或额外空行吗}
    C -->|有| D[把跨界选区裁到正文内]
    C -->|没有| E[在文末等待第一次输入]
    D -->|选字后粘贴网址| F[只有正文文字被包成链接]
    D -->|一个光标在正文开头退格| G[整笔删除不执行]
    E -->|全选或退格| E
    E -->|输入首字| H[补齐缺的换行并写入正文]
    H -->|撤销一次| E
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 在折叠的字段处输入成对标记再组字 | 两个符号都写在正文，汉字在符号之间，撤销不改属性 | `typing_from_a_collapsed_property_moves_into_the_body_before_pairing` |
| 只有属性头，分别保留零、一、两个行尾再全选、写首字 | 属性不会被选中，补换行和首字一起撤销 | `select_all_and_the_first_keystroke_preserve_a_properties_only_note` |
| 额外留两个空白行，替换后切回源码 | 额外空行可以全选，源码仍可主动改字段 | `extra_blank_lines_belong_to_the_body_and_source_can_edit_the_fields` |
| 在旧解析下移动到正文开头退格 | 分隔空行不消失，原文修订号不增加 | `a_late_parse_never_exposes_the_header_to_body_backspace` |
| 正向或反向跨过面板选字，再粘贴网址 | 链接文字不含属性，撤销恢复原文 | `pasting_a_url_uses_only_the_selected_body_even_when_the_anchor_is_hidden` |
| 多光标输入后撤销，再从正文开头和别处一起退格 | 越界的光标移到开头，不能只做一半删除 | `extra_carets_never_write_to_collapsed_metadata` |
| 属性下方连续换行，再退格到只剩一个分隔行 | 解析仍在队列里时提交汉字，也会写在分隔行下方 | `returning_to_a_single_separator_recomputes_the_first_editable_position` |
| 第一次插入带属性的模板，后台未返回就退格、写字、撤销和重做 | 正文首字前的退格不写历史。新字留在分隔行下方，撤销模板后旧属性不能继续拦截 | `a_just_added_header_is_protected_before_the_parser_returns` |
| 分隔线开头、没写完的属性、显式空映射，以及刚好到达和超过 64 KiB 的文首 | 逐一对照完整解析和慢解析的正文起点，覆盖 LF 与 CRLF。合法属性的长度预算不挤占正文分隔行 | `delayed_headers_follow_the_same_delimiters_and_limit_as_a_full_read` |

## TEMPLATE 插入模板时选中的字去了哪里

**先看模板展开后有没有正文。** 在 `甲乙丙` 里从右往左选中 `乙`。只改作者名，`乙` 仍要被选中。有插入正文时才允许用它替换 `乙`。展开后什么都没有，文档和历史都不动。

```mermaid
flowchart TD
    A[记住原文与选区方向] --> B{模板展开后有什么}
    B -->|只有占位符或空白| C[原文和历史不变]
    B -->|只有新属性| D[改属性并移动原选区]
    D --> Next[下一键回到正文]
    B -->|有正文| Start[确定原文中受保护的文件头范围]
    Start -->|即使属性内容完全相同| E{正文插入点属于哪里}
    E -->|普通文字或整条分隔线| F[确定正文范围和光标]
    E -->|同一格或缺格| G[转义竖线和换行并计算光标]
    E -->|跨格、无法核验或合并不安全| C
    G --> Verify{保留整行和分隔位置吗}
    Verify -->|是| F
    Verify -->|否或无法确认| C
    F --> H[一次写入属性和正文]
    H --> Next
    H -->|撤销| I[恢复原文和原选区]
    D -->|撤销| I
    I -->|重做正文插入| H
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 选中字后插入只有光标占位符的模板 | 不删字，选区、修订和历史不变 | `empty_template_preserves_revision_history_and_selection` |
| 反选后只补作者字段 | 选中的字和方向不变，撤销只还原文首 | `template_with_only_properties_preserves_selected_prose` |
| 从侧栏插入只有属性的模板，再插入完全相同的补丁 | 有修改时选区方向不变，下一键回到正文。没有修改时保留侧栏焦点，不增加撤销步骤 | `plugin_template_properties_only_preserve_selected_text_and_direction` |
| 反选两字后插入带光标的中文正文 | 光标停在两字之间，撤销恢复整个反向选区 | `template_with_text_undo_restores_a_reverse_selection` |
| 用模板替换整条分隔线 | 一次收尾，撤销后仍是可操作的一整条线 | `template_replaces_a_selected_rule_once_and_undo_recovers_the_kind` |
| 光标从源码留在已折叠字段里 | 内容写在正文开头，字段不变 | `template_never_pastes_a_body_into_folded_yaml` |
| 在只有属性的笔记里插入正文 | 补齐必要换行，撤销回到原来的行尾 | `a_template_in_a_properties_only_note_starts_a_real_body` |
| 单元格内插入竖线、换行和中文 | 列数不变，光标按转义后的文字定位 | `template_in_a_table_encodes_the_cell_and_relocates_the_unicode_cursor` |
| 在转义竖线中间插入，或反选反斜杠再插入 | 不拆列，也不先写属性。换到格内普通文字处再插入，撤销和重做各一步 | `a_template_keeps_an_escaped_pipe_and_its_neighbor_in_their_cells` |
| 无外框的首格开头插入标题 | 不把整行变成标题，邻格仍在原处 | `a_template_cannot_turn_an_unframed_cell_into_a_heading` |
| 模板里的反引号可能和表头配成跨行代码 | 保护公式里的竖线，拒绝可能使整张表失效的插入 | `a_template_cannot_close_code_that_changes_a_table_header` |
| 在没有外框的第一格前或最后一格后补上空格和文字 | 只要真实的分隔位置没有变化，保留首尾空格和模板指定的光标 | `a_template_allows_outer_spacing_in_a_table_without_borders` |
| 补齐一格并插入属性与文字 | 只补一次，撤销同时还原原行和属性 | `a_template_in_a_missing_cell_fills_once_and_undo_restores_the_row` |
| 跨两个单元格插入带作者的模板 | 整笔拒绝，两格与作者字段均不改 | `template_cannot_overwrite_two_cells_and_change_the_header_on_failure` |
| 有两个独立选区，插入只能放一个光标的模板 | 不丢第二个选区，属性也不改 | `a_template_with_one_cursor_must_not_drop_another_selection` |
| 删掉表头分隔行上的错字，未重画就插入带竖线的模板 | 在刚生效的表格内转义竖线。光标仍在模板指定的字后 | `a_template_checks_the_current_table_even_without_a_painted_table` |
| 长表格末行刚打字就插入带竖线和换行的模板 | 解析追平前后都留在原单元格，撤销只去掉模板，重做恢复光标 | `a_template_after_typing_in_a_long_table_keeps_the_same_cell_while_parsing` |
| 长表格中连续改两格，立即插入模板或粘贴文字 | 无法确认单元格时不改属性和正文。解析完成后重试，两种操作均可一次撤销 | `a_template_leaves_both_yaml_and_cells_alone_when_table_ownership_is_unknown` |
| 源码模式反选文件头，插入属性相同、带有正文的模板 | 保留文件头，只替换正文部分。仅插入相同属性不会消耗重做机会 | `plugin_template_preserves_unchanged_yaml_across_a_source_selection` |

## FIELD 改完作者名再接着写

文首改了一个字段，正文里的字没变。把作者从一个汉字改成两个汉字，正文光标的字符位置要加一，Markdown 记录的字节位置要加三。要移动的是已有记录，不能从相似的原文猜出一段新经历。

```mermaid
flowchart TD
    A[写了一半的正文] --> B{这次实际改了什么}
    B -->|未写入| A
    B -->|正文也变了| C[按实际正文命令收尾]
    B -->|只改文首属性| D[映射主选区和其他光标]
    D --> E{之前在做什么}
    E -->|标题或任务框| F[保留起草或确认阶段]
    E -->|新空段或子项| G[只移动自动生成的那段范围]
    E -->|分隔线或表格| H[仍然选中原来的对象或缺格]
    F --> I[接着写或撤销属性]
    G --> I
    H --> I
    I -->|已离开或已确认| J[不重新打开旧手势]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 正文保留反选和第二个光标，删除一个字段 | 全部位置按字符移动，撤销重做不丢主次和方向 | `editing_a_field_keeps_a_second_caret_and_both_directions` |
| 标题写了一半，删字段再撤销和重做 | 显露井号的位置按 UTF-8 字节移动 | `editing_metadata_preserves_the_current_heading_draft` |
| 刚确认任务框，改属性再退格 | 回到普通列表项，属性的修改保留 | `editing_metadata_preserves_task_stage_and_next_backspace` |
| 待确认任务和已离开标题分别往返历史 | 任务仍等空格，已结束的标题不重新起草 | `a_prefix_edit_does_not_confirm_pending_tasks_or_reopen_old_headings` |
| 在新空段、空子项或引用后改长中文属性值 | 还能准确退回、提升或退出，重做与直接操作一致 | `editing_a_longer_field_does_not_consume_a_paragraph_or_empty_child` |
| 分别选中整线和相同的三个字符，再改属性 | 整线身份保留，普通选区不会变成整线 | `a_shifted_rule_is_still_a_rule_but_a_matching_text_selection_is_not` |
| Tab 进入表格缺格，改属性，撤销重做再写字 | 选中的仍是原格，输入时才补分隔符 | `a_missing_cell_is_preserved_across_property_history_and_filled_only_on_input` |
| 刚手写横线就改属性，撤销重做后退格 | 保留手写位置并退成两个短横线 | `a_typed_rule_keeps_its_own_height_after_changing_a_field` |
| 井号在第一个字节，文首首次插入属性 | 井号和光标都随正文移动，撤销重做后接着写 | `adding_attributes_above_a_heading_moves_the_first_hash_even_at_byte_zero` |

## SELECT 选字、选块和修改跨段内容

切换选择单位会改变下一键。按住 Shift 跨过段间分隔时，要保留最初的锚点。反向选区撤销后，光标端也要回到原来那边。拖选看起来覆盖整个符号，不自动取得对象命令。

```mermaid
flowchart TD
    A[当前光标] -->|按住 Shift 移动| B[有方向的文字选区]
    B -->|中文上屏| C[只替换选区]
    B -->|跨格式替换| D[保留未选文字的有效标记]
    C -->|撤销| B
    A -->|正文中首次全选| E[当前块]
    E -->|再全选| F[整篇文档]
    A -->|从块边缘框选| G[多个块]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 在刚输入的块内连续全选 | 从当前块扩大到全文 | `select_all_after_typing_expands_from_block_to_document` |
| Shift 跨分隔，再输入中文 | 只替换被选中的部分 | `shift_arrows_cross_a_separator_and_ime_replaces_only_the_selection` |
| 从后往前选择，按回车再撤销 | 选区方向恢复 | `entering_over_a_reversed_selection_restores_its_direction_on_undo` |
| 跨段替换一部分粗体 | 剩余强调标记仍然配平 | `replacing_across_blocks_keeps_the_unselected_emphasis_balanced` |
| 从边缘框选多个块、剪切再撤销 | 恢复原块和内容 | `margin_marquee_selects_multiple_blocks_for_copy_cut_and_undo` |
| 在跨行强调中选一个星号、成对加波浪线再替换 | 只替换选中符号和它的外层波浪线，旁边的星号保留 | `replacing_a_wrapped_character_inside_a_multiline_span_preserves_the_next_asterisk` |

## COPY 复制与剪切失败时保护原文

D09 沿用当前测试配置下的普通复制。若选中了渲染中的粗体“重点”，普通复制保留 `**重点**`。显式排版复制同时给纯文字和 HTML。不同宿主最终选用哪个格式，要另做跨应用实测。

在列表的代码块里按一次全选，复制的是代码。`··第一行¶······第二行` 搬到程序中应为 `第一行¶····第二行`，不带列表的两格，保留程序的四格。第二次全选整篇，围栏与缩进都保留。这里的 `·` 是空格，`¶` 是文件换行。

```mermaid
flowchart TD
    A[取当前选区] --> B{用户发出哪种命令}
    B -->|普通复制| J{恰好选中容器内的整段代码正文吗}
    J -->|是| K[只去掉容器前缀]
    J -->|否| C[准备 Markdown]
    B -->|排版复制| I{当前位置可确认是正文吗}
    I -->|是| D[准备文字和富文本]
    I -->|代码| J
    I -->|公式或无法确认的长文片段| C
    B -->|剪切| E[尝试写入剪贴板]
    E -->|失败| F[保留选区和原文]
    E -->|成功| G[仅删除原目标]
    G -->|撤销| H[恢复内容]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 对同一粗体试普通复制、排版复制和 Markdown 复制 | 核对字符和 HTML 两份载荷 | `copy_in_a_note_offers_text_and_html_or_explicit_markdown` |
| 复制代码片段和普通段落 | 不把代码错误转换成样式 | `plan_copy_generates_formatted_html_for_prose_and_plain_for_code_or_markdown` |
| 模拟文字剪切失败 | 内容、选区和已有剪贴信息保留 | `failed_cut_preserves_text_lines_cursors_and_copy_source` |
| 模拟整块剪切失败 | 不删除章节或光标所在行 | `failed_block_cut_consumes_the_action_without_deleting_the_section_or_current_line` |
| 模拟表格行列剪切失败 | 被选的行列仍在 | `failed_table_handle_cut_preserves_rows_and_columns` |
| 在刚改成代码、公式或 HTML 的块中复制带成对星号的字 | 即使后台尚未追平，复制文本中的星号也一个不少 | `copying_literal_stars_during_reparse_preserves_every_character` |
| 在远处加开围栏，选中其内的星号文字 | 无法确认结构时沿用原始选区，不插入推断的闭合符号 | `distant_opening_fence_never_authorizes_emphasis_repair_in_a_partial_window` |
| 列表、引用和引用中的列表内全选代码并复制，再试整篇或反选一部分 | 完整代码只去掉容器前缀。部分反选和全文保留前缀。原文、选区和历史不动 | `copying_all_code_uses_the_same_bounds_as_the_first_select_all` |
| 长文里只选列表代码正文，再把复制预算减少一个字节 | 确认容器属于当前原文才去掉外层前缀。上文不明时按原样复制，预算不足则拒绝 | `a_code_copy_in_a_long_note_needs_a_verified_container` |

## IME 拼音、候选字与真正写入

预编辑是输入法正在组织的内容。光标要有可见位置，但候选字尚未写入原文。部分平台会先送一次空预编辑，再送上屏事件，所以看到清空不能假定下一步一定取消。如果一直停在原选区，仍可以接收上屏。即使只离开一个字再回来，原候选也已失效。换笔记、切源码、在查找框与正文间换焦点也要检查归属。多个光标一起编辑时，每一处选区都是输入目标的一部分。只去掉副光标，或者改一个副选区的端点，都会结束旧候选。保存时编辑器自己整理行尾，组字可随这次整理映射到新落点。

```mermaid
stateDiagram-v2
    state "可以开始新输入" as Base
    state "候选字显示中" as Compose
    state "显示已清，等待提交" as Cleared
    state "提交一次" as Written
    state "旧候选失效" as Next
    Base --> Compose : 开始组字并取消等待中的标题或搜索定位
    Compose --> Compose : 修改候选
    Compose --> Cleared : 收到空预编辑或在正文按 Esc
    Cleared --> Cleared : 按键没有挪动落点
    Compose --> Compose : 保存整理安全映射全部选区
    Cleared --> Base : 重启输入法
    Cleared --> Written : 一直留在原处且收到上屏
    Compose --> Written : 直接上屏
    Compose --> Next : 主副选区任一处改换目标
    Compose --> Next : 属性框有候选时按 Esc
    Cleared --> Next : 上屏前改换目标
    Next --> Next : 回到原位仍失效
    Next --> Base : 丢弃一次迟到提交或重启
    Next --> Base : 直接键入新的可打印字符
    Next --> Compose : 发起新组字
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 反向选中两个字，组字时按箭头，提交再撤销 | 保留原来的活动端，再按 Shift 左键仍从左端扩选 | `arrows_while_composing_do_not_steal_the_candidate_or_collapse_a_selection` |
| 已经显示拼音时，宿主同时送来空格或字母键 | 正文里没有多出来的空格或字母，提交一次、撤销一次 | `raw_space_and_character_while_composing_cannot_write_a_second_copy` |
| 斜线命令建议已打开，组字中按回车或 Esc，候选消失后再按一次 | 第一键留给输入法。第二键只接受或关闭命令建议，正文没有多余换行 | `suggestions_defer_to_ime_then_take_enter_or_escape_once` |
| 组字期间按结构键 | 上屏前原文保持不变 | `structural_keys_leave_the_source_intact_until_ime_commit` |
| 在选中分隔线时组字、取消、撤销 | 恢复对象后还能继续导航 | `rule_revisit_preedit_cancel_and_undo_preserve_a_navigable_rule` |
| 在滚动后的单元格中输入 | 候选与文字留在所点的格子 | `scrolled_table_click_and_composition_stay_in_the_clicked_cell` |
| 切文档后送旧提交，再发起新输入 | 旧候选不串文档，新输入可用 | `stale_commit_cannot_cross_a_document_and_fresh_input_still_works` |
| 先清空候选显示，换篇后才收到上屏 | 另一篇的原文、光标、历史不变，下一次直接输入可用 | `cleared_preedit_cannot_send_the_next_commit_to_another_note` |
| 用快捷键切换到源码再切回 | 两个方向都终止旧组字，新组字可以写入和撤销 | `source_shortcut_discards_only_the_old_composition_in_both_directions` |
| 组字期间点到另一个段落 | 新光标不接收旧候选 | `clicking_new_prose_never_transfers_an_old_candidate_to_the_hit` |
| 正文与查找框互换焦点 | 候选不串入另一处 | `a_candidate_cannot_move_between_the_find_field_and_a_note` |
| 清空候选后粘贴再撤销到相同文字 | 旧提交不能凭相同文字和光标复活 | `returning_to_the_same_text_after_a_replacement_does_not_reuse_a_candidate` |
| 原地清空候选显示再上屏 | 写入一次，随后切文档也不吞掉下个字 | `clearing_a_candidate_alone_is_not_a_document_switch` |
| 在属性值中组字，按 Esc 后又收到刚才的上屏事件 | 字段仍是原值，下一次组字可以正常确认。再按 Esc 依次关闭输入框和属性面板 | `polish_property_escape_cancels_composition_then_field_then_panel` |
| 源码视图等候标题跳转时已经开始拼音输入 | 即使系统先清空候选显示再提交，文字也只写到开始组字的位置。撤销一次恢复原文 | `source_heading_yields_to_a_pending_ime_commit` |
| 快捷搜索跳到笔记，刚开始拼音输入时才找到目标段落 | 源码和预览都在原位写入一次，清空候选后再提交也一样。一次撤销恢复 | `quick_passage_yields_to_markdown_ime_before_commit` |
| 保存给末行补换行 | 候选随光标留在换行之前，上屏后再保存，文件字节正确 | `save_tidy_keeps_live_typing_on_the_same_line_during_ime_composition` |
| 在有大量引用定义的稿件和嵌套列表中组字 | 对照首次绘制和追平后的落点，引用文字与目标仍逐一对应 | `ime_keeps_the_same_target_among_references_and_nested_items` |
| 比较输入法定位和稳定帧 | 候选锚点与排版位置一致 | `ime_caret_matches_the_settled_frame` |
| 展开和收起链接后分别选中文字，用中文输入法替换 | 展开时保留地址，收起时整条替换。候选框期间绘制零、一或三次不改变结果 | `replacing_a_link_label_follows_the_reveal_before_preedit` |
| 移动再折返，或扩选再收回 | 同一份原文、同一光标、同一历史位置，旧候选仍然失效。下一次明确上屏只写一次 | `a_cleared_candidate_cannot_return_with_the_caret_or_a_collapsed_selection` |
| 切到源码再开始组字，清空后按左再按右 | 光标返回原位置，迟来的文字不产生新修订 | `a_cleared_candidate_cannot_return_to_the_same_offset_in_source_mode` |
| 在文末按右键，实际光标没动 | 源码和预览都允许原提交。撤销只撤上屏的字 | `an_ineffective_arrow_does_not_take_the_pending_candidate_away` |
| 鼠标点到下一段再点回原字 | 不论候选在第一次点击之前还是之后清空，都不能复用 | `a_cleared_candidate_cannot_return_with_a_second_click` |
| 拖选两字再拖回，松手时没有选区 | 不能靠最终选区判断一直没动，后续组字正常 | `dragging_a_selection_out_and_back_never_restores_a_cleared_candidate` |
| 查找跳到下一处匹配再回来 | 两种视图都保留原文和选区，只有新一轮组字可以替换 | `a_match_revisited_by_find_does_not_own_its_previous_candidate` |
| 组字和上屏后的字面文本相同 | 复用排版时保留组字标记，普通文字不能继承候选状态 | `reusing_a_paragraph_distinguishes_composition_from_identical_literal_text` |
| 拆开代码围栏，粘贴标题后连续组字 | 相邻的拼音只排一次，缓存重排后候选位置不动 | `a_draft_after_splitting_a_fence_places_the_same_preedit_on_a_cache_hit` |
| 组字中只删副光标，或清空候选显示后再删 | 原来的“拼”不落在剩余光标处。新输入仍能写进去 | `changing_only_secondary_cursors_rejects_the_old_composition` |
| 副光标数量没变，将其中一处改成反向选区 | 旧提交不替换文字，新提交按新的所有选区处理 | `changing_one_range_with_the_same_number_of_cursors_cannot_take_a_commit` |
| 移除副光标又用光标撤销恢复 | 即使全部落点与开始时相同，迟到的字也不出现 | `toggling_a_secondary_caret_off_and_back_does_not_restore_a_candidate` |
| 保持两个光标，输入拼音、清空候选、上屏、撤销 | 两个光标各写一个字，一次撤销恢复两处原文和两个位置 | `unchanged_secondary_cursors_receive_one_commit_and_undo_together` |
| 组字中保存，整理行尾把后一光标向前移动 | 由保存映射全部位置，继续接受刚才的候选 | `explicit_save_can_map_all_composing_carets_past_trimmed_whitespace` |

## POPOVER 在链接和公式编辑框里输入中文

隐藏 Markdown 标记后，把光标点到链接文字里，调用编辑链接。用 Tab 从地址切到文字，试着把“文档”改成“值”。第一次回车是选字，第二次回车才把整条链接写进文档。输入法候选消失后，若先改成编辑地址，之前那个“值”不能写进地址栏。切回文字时也不会捡回它。

```mermaid
stateDiagram-v2
    state "正文" as Doc
    state "编辑框内" as Field
    state "输入法候选" as Candidate
    state "等待上屏" as Pending
    state "另一处输入位置" as Other
    Doc --> Field : 打开链接或公式
    Field --> Candidate : 开始拼音
    Candidate --> Candidate : 选字键不改正文
    Candidate --> Field : 只提交到当前框
    Candidate --> Pending : 收到空预编辑
    Pending --> Field : 在原位上屏
    Pending --> Other : 点击或换输入框
    Other --> Other : 忽略迟到的字
    Other --> Candidate : 重新组字
    Field --> Doc : 回车应用或 Esc 关闭
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 在链接文字或公式里组字，按 Tab、退格、删除、方向键和回车 | 候选仍在期间不移动输入框、不改选择。上屏只更新框内文字，应用可撤销 | `popover_keeps_candidate_keys_out_of_the_field_and_note` |
| 候选可见时按 Esc，取消拼音后再按 Esc | 编辑框第二次才关闭。迟到的上屏不能进正文 | `popover_escape_during_composition_does_not_also_close_the_editor` |
| 预编辑刚清空，按一到两次 Tab | 无论停在地址栏还是回到标签文字，都不接收上一轮的字 | `popover_late_candidate_does_not_move_from_label_to_url_or_back` |
| Tab 事件同时携带制表符 | 换栏后地址仍完整选中，旧字不能写进去 | `a_tab_carrying_control_text_cannot_redirect_a_pending_link_label` |
| 从链接文字点到网址栏 | 旧候选立即清除，新一轮输入在新位置生效 | `a_click_in_the_url_clears_the_previous_fields_candidate_before_paint` |
| 刚清空候选时编辑输入框再撤销 | 字和选区复原，旧候选不会复活 | `link_field_undo_does_not_restore_an_old_candidate` |
| 关掉链接编辑框，立即重开同一个 | 同一个链接的新编辑框不收旧提交 | `reopening_the_same_link_popover_does_not_reuse_a_cleared_candidate` |

## NAV 刚换段，马上往回走

在引用的子列表里，停在 `工具│` 之后，按回车，马上按 ↑，再打一个「界」。如果看到 `界工具`，说明光标回到了上一项的正文开头。落在父项、缩进或 `>` 前面都会改变下一字的含义。把按键慢慢重复一遍，再连打一次，中途无须等画面更新。

再把「工具」换成 `**工具**` 或有定义的 `[工具][x]`。到行首时，光标应该越过行内标记，仍在清单的短横和空格之后。到行尾时也要能越过闭合标记。若一段折成多行，先确定是哪一个显示行。

按住 Shift 选到行首或行尾时，先检查哪一端没动。替换之后撤销，选区方向和范围都应回来。`--replay edges` 从 20 个落点混合这些操作。五种时序都一致之后，再按下表检查独立预期。

```mermaid
stateDiagram-v2
    state "子项末尾" as Tail
    state "新建空子项" as Empty
    state "上一项的正文开头" as Body
    state "写成界工具" as Typed
    Tail --> Empty : 回车
    Empty --> Empty : 显示或收到旧结果
    Empty --> Body : 上键
    Body --> Typed : 输入界
    Typed --> Body : 撤销这一字
    Body --> Typed : 重做
    state "格式外，列表内" as Outside
    state "本显示行开头" as Wrapped
    Tail --> Outside : 首行按 Home
    Outside --> Tail : 在同一短行按 End
    Tail --> Wrapped : 后续折行按 Home
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 引用中的子列表回车、上键、上屏、撤销、重做 | 输入点回到「工具」前，退出任务项和新建引用各有自己的落点 | `a_new_quote_or_item_is_navigable_before_the_background_result` |
| 长文开头同样操作，后台已经排队 | 不等整篇回来，当前区段足以定位，旧回复不能改回去 | `navigation_in_a_long_note_can_use_a_small_window_while_a_parse_is_pending` |
| 项内粘贴标题，立即下、上 | 按已经显露的正文计算横坐标，验证下一字 | `moving_to_a_different_leaf_before_paint_uses_the_new_reveal_position` |
| 删空子项、拆段、回到上一段 | 保留原缩进，回到续段开头 | `queued_navigation_after_a_multi_range_command_uses_the_final_source` |
| 在短横线后连建空行，上下移动 | 临时空行有独立位置，上一段的原文范围不变长 | `navigating_between_created_rows_keeps_the_current_source_range` |
| 表格内连续输入后用回车或 Shift+Tab 选格再上移 | 选格前的标记显隐决定横坐标，首个落点、下一字和撤销不依赖绘制次数 | `a_new_table_selection_keeps_the_previous_typing_anchor_before_paint` |
| 在引用中给首行加标题，移到行尾再输入 `>` 按 ↓ | 落在「第二段」末尾，接着输入、撤销和重做仍在该位置 | `a_quote_heading_never_shifts_the_source_of_the_next_line` |
| 普通方向键、Home 和 End，再切换平台和修饰键 | macOS 的 ⌘←、⌘→ 对应行首行尾。其他平台的 Ctrl 组合键、Option 和普通方向键各走原有路径 | `display_line_shortcuts_preserve_platform_and_modifier_boundaries` |
| 刚打开含粗体、代码或引用链接的第一行，按 Home，再按一次 | 两次都停在行内标记外，普通文字也能正常回行首 | `home_at_the_first_visible_word_stops_outside_inline_markers` |
| 标题、列表、引用或引用里的清单以链接开头，按 Home 再打 7 | 7 在链接外，仍是本条清单、标题或引用的正文 | `home_keeps_the_heading_quote_and_list_margins_before_inline_syntax` |
| 同一粗体段已经折成多行。在第二显示行内按 Home 再写 | 原文只多一个字，位置在第二显示行的开头 | `home_stays_on_the_current_display_row_inside_a_long_span` |
| 从列表项内链接末尾按 Shift+Home，替换，再撤销 | 只选整条链接，前缀不动。撤销后保留原来的反向选区 | `shift_home_preserves_the_anchor_and_selects_the_whole_link` |
| 在子项和多层续段的末尾连按两次 Home，再打 7、撤销 | 光标留在本行的正文开头，7 在格式外，缩进不变 | `home_in_a_nested_item_stays_in_front_of_its_hidden_inline_markers` |
| 在四格或更深的合法续段里按 End，再打 7、撤销 | 识别列表缩进，7 在闭合符号外，撤销回到符号后 | `end_after_deeply_indented_list_prose_respects_the_actual_paragraph` |
| 混合行首尾、Shift 选择、输入和撤销 | 每组第一步就是行首尾移动或选择。用 --replay edges 和原编号核对各步结果与最终画面 | `generated_line_edge_paths` |

## FRAME 画面还没刷新就点击

如果看到 `**甲中z乙**`，其中 `z` 还是候选，重新拖选三个汉字再写「新」，应留下 `**新**`。如果先选好一条收起地址的链接，再开始打拼音，候选期间临时露出的符号不应把原来的替换范围缩成链接文字。先选好和重新拖选的差别在于，这次操作依据的是哪一帧。

屏幕上的坐标来自刚才真正显示的那一帧。上面插入一个“新”会让后续文字的 UTF-8 位置向后移三个字节。先按旧画面找到对象，再查这段内容从当时到现在有没有被动过。

```mermaid
flowchart TD
    A[点击屏幕上的字] --> B[从实际显示帧找到旧字节位置]
    B --> C{文档和显示条件仍一致吗}
    C -->|否| D[不沿用旧目标]
    C -->|是| E{能映射整个操作范围吗}
    E -->|途中被修改或缺记录| D
    E -->|范围完整未碰过| F[换算到当前原文]
    F -->|普通文字| G[放置光标或选区]
    G -->|对选区开始组字| I[保留起选时的替换范围]
    I -->|直接上屏| J[按保留的范围替换]
    I -->|改用鼠标重新拖选| K[按最新显示的标记重新确定范围]
    F -->|对象动作| H[另验当前结构和权限]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 先用方向键测量，再点尚未刷新的屏幕 | 只使用真正显示过的几何 | `navigation_measurement_cannot_replace_the_pixels_used_for_a_click` |
| 前面插字或撤销，直接点原先的位置 | 未改动的目标正确平移 | `prior_pixel_tracks_unchanged_prose_and_list_after_insert_or_undo` |
| 拖选两端没变，中间被替换 | 拒绝跨过未知内容的旧拖选 | `a_drag_cannot_span_an_unseen_replacement_between_unchanged_ends` |
| 在横线上方输入中文再立即点击 | 第一帧高亮正确，打字只替换横线 | `editing_above_a_saved_divider_keeps_the_first_arrow_and_click_consistent` |
| 在横线下方输入后立即进入 | 方向键和点击一致 | `editing_below_a_saved_divider_keeps_the_first_arrow_and_click_consistent` |
| 保留短横线但改动前方结构 | 单靠字符相同不足以授予对象操作 | `retained_rule_requires_more_than_unchanged_dashes` |
| 方向键移动后只量一次新行高，再模拟点击前的画面 | 键盘测量不会提前更新指针看到的标记位置 | `keyboard_measurement_does_not_move_the_pointer_reveal_anchor` |
| 从键盘改用鼠标扩选 | 鼠标使用已呈现的起点，其他文档、修订号不会继承这个位置 | `keyboard_selection_does_not_impersonate_a_painted_pointer_target` |
| 给最终画面一次和两次测量的预算 | 一次测量必须报告证据不足，追平后需连续两次相同才能验收 | `final_frame_requires_two_current_observations_and_reports_exhaustion` |
| 用空格加 LF 替换同样长的 CRLF 空行 | 两行占的字节数相同，光标却应多出一列。即使是折叠的空行也不能复用旧宽度 | `equal_blank_row_counts_and_byte_spans_can_hide_a_changed_column` |
| 给相同画面的锚点逐个方向加 0.25、0.5 个逻辑像素，再移除文末位置 | 重排次数可不同。测试应放过四分之一像素的误差，拒绝半像素漂移和落点消失 | `view_comparison_separates_pixel_drift_from_background_counters` |
| 打完「中」马上开始下个拼音，再反向拖选粗体中的汉字 | 若星号已经画出，只替换三个汉字，撤销后星号和原字仍在 | `dragging_visible_emphasis_during_composition_keeps_the_visible_markers` |
| 已有选区先组字再开始新拖选 | 原操作沿用起选时的判断，新拖选读取屏幕上最新的标记 | `composition_protects_the_old_selection_while_a_new_drag_reads_the_latest_frame` |
| 按 ↓，原文和选区预期都对，但故意要求光标不换行 | 回放在第二步的稳定画面报错。去掉画面检查会漏过这个反例 | `a_matching_file_alone_cannot_satisfy_a_view_check` |

## MENU 右键按下和选择菜单命令

在菜单里点“粘贴”要核对两次。第一次定位鼠标下面的字。第二次确认打开菜单时选中的位置仍是同一个。比如你右键点中“乙”，在菜单弹出之前，输入法刚好把一行字提交到了文章开头。这时旧屏幕上的“乙”应该随文字后移。

```mermaid
flowchart TD
    A[用户在已显示的画面右键] --> B{能确认目标吗}
    B -->|普通文字仍在原处或可以追踪| C{点在选区内吗}
    B -->|当前版本的链接或控件| D[保留对象身份]
    B -->|文字被改过或对象已过期| X[结束本次操作]
    C -->|是| E[保留选区和方向]
    C -->|否| F[把光标移到点中的字]
    E --> G[打开菜单]
    F --> G
    D --> G
    G -->|用户选择命令| H{版本和操作目标还一致吗}
    H -->|是| I[执行一次命令]
    H -->|否| X
    B -->|确认命中分栏左侧| J[清除右栏选区并回到源码]
    J --> C
    Key[在编辑区用键盘打开菜单] -->|取当前选区，忽略旧链接| G
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 在前面插入中文和表情，立即右键后文再输入 | 旧画面上的落点随前文移动，文字插在原先指向的字之前 | `a_context_click_on_a_prior_row_maps_the_next_edit_to_the_visible_character` |
| 替换整段后立即右键原来的位置 | 不移动选区，不打开源码菜单，下一字仍在更新后的位置 | `a_context_click_on_replaced_text_never_falls_through_to_source_commands` |
| 链接文字不变，只改地址，再右键旧画面 | 不拿旧地址生成菜单。更新画面后再点能取得新地址 | `a_stale_link_cannot_supply_a_context_menu_for_its_old_address` |
| 在错词前插入汉字和表情，拼写检查先于画面完成，再右键旧位置 | 按原画面定位，不给旧画面附上新建议。重绘后右键错词才提供当前建议 | `a_fresh_spell_scan_cannot_offer_a_correction_on_a_prior_frame` |
| 反向选字并在选区内右键粘贴 | 保留完整范围，撤销恢复原来的选取方向 | `a_context_click_preserves_a_reversed_selection_in_reading_order` |
| 右击链接后移到正文，再用键盘打开菜单 | 不沿用刚才的链接。菜单打开后若移动了光标，旧菜单不能往新位置粘贴。重新打开后可以粘贴并撤销 | `keyboard_menu_uses_the_live_selection_and_forgets_old_link_hits` |
| 弹出菜单后换选区、增加光标、改字、撤销或切模式 | 即使原文已撤回，旧菜单也不再代替用户粘贴。目标不变时照常执行 | `an_open_menu_cannot_paste_at_a_different_selection_or_revision` |
| 右栏选文字，在左栏已有选区内右键全选、复制或剪切 | 作用于左栏 Markdown。复制保留符号，撤销剪切恢复反向选区，只读时可复制不可剪切 | `a_split_source_context_menu_takes_selection_back_from_the_preview` |

## UNDO 离开再回来，撤销该撤多少

D12 的样文是 `前文¶¶abc│¶¶后文`。迅速按 ↓、↑、7、撤销，剩 `abc│`。按方向键后原文没有变化，却有必要记住一次真正的离开。按键之间多画一帧不能替代这个事件。

```mermaid
stateDiagram-v2
    state "连续输入 abc" as First
    state "离开原文行" as Away
    state "回到 abc 末尾" as Back
    state "开始另一组输入" as Next
    state "撤销后保留 abc" as Kept
    First --> Away : 跨到后文
    Away --> Back : 返回原位
    Back --> Next : 输入 7
    Next --> Kept : 撤销一次
    Kept --> Next : 重做一次
    state "新的历史分支" as Fork
    Kept --> Fork : 接着写别的内容
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| `abc│` 跨段再回，打 7，撤销重做 | 移动不占历史，撤销 7 后仍有 abc | `crossing_a_paragraph_separates_typing_without_a_new_undo_step` |
| 撤销确认后，在新分支造出相同字节 | 不继承旧分支的退格资格 | `d03_identical_bytes_on_a_new_branch_do_not_inherit_confirmation` |
| 两份文档碰巧有同一个历史版本号 | 不能借用另一份的对象身份 | `rule_revisit_same_history_numbers_in_two_tabs_do_not_share_an_object` |
| 连续创建超过 32 个整线编辑记录 | 最旧的临时身份有界淘汰，正文仍能撤销 | `rule_revisit_evicts_only_the_oldest_of_33_object_edits` |
| 连续输入 abc 和 7，相隔 0、999、1000 或 1001 毫秒 | 普通连写在 1000 毫秒内可合并。实际离行后立刻返回，即使同一时刻输入，也只撤 7 | `navigation_seal_separates_even_simultaneous_typing_without_marking_it_saved` |
| 保存后紧接着打字，再撤销 | 撤回到已保存的文字和干净状态 | `typing_merges_and_seals_after_save` |
| 故意把撤销、重做中的一个字写错，或把选择放进换行符中间 | 五种时序即使全部一致，也应在反向或正向读回记录时发现错误 | `history_audit_rejects_corrupted_bytes_in_both_directions_and_invalid_carets` |
| 停在一次撤销后，检查剩下的重做记录 | 还没有按下的重做也要核对，检查完仍能从原来的位置重做 | `history_audit_checks_redo_tail_and_preserves_the_stopping_point` |

## MODE 保存、暂时失焦和换笔记

D10 区分临时失焦和离开当前编辑会话。保存原文不等于重新读盘。新文档通常能从原文推导出标题、列表和任务框，却无法知道刚才那一步是不是手写简写。

```mermaid
flowchart TD
    A[实时预览中的草稿] -->|只保存或短暂失焦| B[保持当前起草状态]
    A -->|切到源码| C[结束当前连续输入]
    A -->|切到别的笔记| D[清理当前视图的临时状态]
    A -->|关闭再重开| E[从文件原文恢复结构]
    C -->|回来| F[按有效的原文位置继续]
    D -->|回来| F
    B -->|收到外部修改| G[按冲突处理路径保护未提交内容]
    F -->|修改默认写作视图| H[当前标签保持原视图]
    H -->|新开一篇| I[按新默认值显示]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 短暂失焦再重绘 | 不因画面变化确认草稿 | `d10_focus_flag_and_redraw_preserve_active_drafts` |
| 切到源码立即切回来，没有中间帧 | 旧标题草稿结束 | `d10_switch_to_source_and_back_without_frame_ends_heading` |
| 在两份可编辑笔记间切换 | 上一份的预编辑不能带到下一份 | `d10_switch_between_two_editable_notes_cancels_the_old_preedit` |
| 正在组字时遇到外部改动 | 保存保护并保留外部内容 | `live_input_waits_for_ime_and_preserves_a_concurrent_disk_edit` |
| 从源码模式回来继续写 | 以源码实际光标为准 | `source_round_trip_resumes_typing_at_the_source_caret` |
| 快速切到源码又回来打字 | 另起一组，撤销时保留切换前的输入 | `d10_switch_to_source_and_back_does_not_extend_prior_typing` |
| 首次键入、粘贴或右移，先不画下一帧 | 本次动作结束就已进入编辑态，补画不会再次改变文档或选区 | `first_direct_edit_activates_the_caret_before_any_paint` |
| 宿主恢复阅读位置，量行高、重绘后再按左键 | 前两步仍然阅读，移动时才进入编辑态 | `restoring_a_source_position_while_reading_does_not_start_typing_on_repaint` |
| 通过查找选中一段，立即输入中文并撤销 | 查找本身不写历史，撤销恢复选中的原文 | `revealing_a_search_match_is_an_explicit_selection_before_paint` |
| 在独立设置窗口改默认写作视图，再打开另一篇笔记 | 已打开的标签保持原视图。普通打开采用新默认值，两种方向都生效 | `markdown_default_view_reaches_the_existing_editor_window` |

## VIEW 长文里继续写，还是滚回去读

在长文末尾连续按几次回车，写下一个字，立刻往上滚，看开头的一段。后台结果晚到时，开头的段落应该还在眼前。再输入一个字，才回到输入处。文件中本来就有的多条空白分隔行可能折叠，试写时要亲手按回车，才能造出有独立行高的空段。

```mermaid
stateDiagram-v2
    state "当前阅读位置" as Reading
    state "临时排版，保留跟随目标" as Provisional
    state "按真实行高核对落点" as Check
    state "编辑位置可见" as Visible
    state "等待显示本次操作" as Queued
    Reading --> Queued : 输入或键盘移动，记住目标
    Queued --> Reading : 首帧前主动滚动
    Queued --> Provisional : 显示时仍在解析
    Queued --> Check : 已有排版，或覆盖前能核对
    Visible --> Queued : 再次输入
    Provisional --> Provisional : 再显示一帧，仍不保存估高
    Provisional --> Reading : 主动滚动，取消自动跟随
    Provisional --> Check : 最新解析到达，输入位置仍相同
    Check --> Visible : 只补足让光标可见的距离
    Visible --> Reading : 主动滚离
    Visible --> Visible : 同一落点可见时抵消前文重排
    Visible --> Check : 移到另一行只检查是否需要滚动

    state "滚轮还有余量" as Moving
    state "按当前时刻补足上一格" as Advance
    Reading --> Moving : 鼠标滚一格
    Moving --> Moving : 绘制，更新位置
    Moving --> Advance : 滚动中又滚一格
    Advance --> Moving : 同向保留余量，反向先扣掉越界距离
    Moving --> Reading : 到时停稳，切篇则丢弃余量
    state "详情离开保留区" as Far
    Reading --> Far : 滚远，释放绘制内容
    Far --> Reading : 滚回，沿用原来的开关编号和高度
    state "宽表格停在右侧列" as Scrolled
    Reading --> Scrolled : 横向滚动，清除旧的链接提示
    Scrolled --> Scrolled : 拆分表格下方正文，仍显示原来那一列
```

**两块内容一样，滚回来还认得哪一块吗？** 在两节中各放一份完全相同的详情。折起第一节的标题，打开第二节的详情。滚远再返回，第二份应保持展开。再展开第一节，第一份仍是关闭的。隐藏标题下的内容只改变可见范围，不能给后面的开关重新编号。

**连续滚动时，上一格还剩多少？** 图中的滚轮指鼠标在正文里的竖直滚动。已经到达文首，反向滚一格应该完整返回一格。切到另一篇笔记时，上一页的滚动不能跟过来。触控板另有处理。

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 末尾输入后，连续显示两次未完成的排版 | 两次都看到输入，解析追平后按真实行高跟随 | `a_provisional_view_follows_typing_without_saving_estimated_height` |
| 输入后立刻滚回上文 | 解析追平不再追赶光标，原文、历史和选区不变 | `scrolling_away_cancels_a_provisional_caret_follow` |
| 连滚两格，在第二格到来前分别插入一帧或不绘制 | 到达同一时刻时走过的距离一致，反向滚动也保留已完成的位移 | `successive_notches_keep_elapsed_motion_between_frames` |
| 折起含相同详情的第一节，打开第二份，滚远再回来 | 详情下方的正文不跳动，再展开第一节也不会串用开合状态 | `scrolling_keeps_open_details_after_a_folded_duplicate` |
| 悬停宽表格里的链接，横向滚动，再把表格后的正文拆成两段 | 链接提示消失，表格保留横向滚动位置 | `horizontal_table_scroll_dismisses_link_hover` |
| 靠近文首或文末时向外滚一格，再立即反向一格 | 旧动画只能滚到边界，越界余量不会抵消返回的那一格 | `reversing_a_notch_only_carries_motion_that_fits_in_the_document` |
| 第一篇还没滚完就切到第二篇，先绘制或直接继续滚动 | 上一篇未走完的距离不会带进新标签 | `wheel_motion_cannot_follow_another_markdown_tab` |
| 先显示估算画面，按方向键扩选，再继续输入 | 多出来的临时画面不能把估高差累加进滚动位置 | `mixed_keys` |
| 从段间空白输入、退格并撤销 | 重新排版后每个原文空行都能定位，即使多个位置共用同一高度 | `a_preview_drawn_before_parsing_does_not_lose_blank_rows_after_undo` |
| 在嵌套项里右移到续段或回车新起一段，再打字和粘贴 | 两种落点逐步检查，第二行都对齐原项。新落点可见时不挪页首，覆盖短文和十段后文 | `moving_onto_a_new_row_does_not_anchor_it_to_the_old_frame` |
| 在页尾分别用普通和纯文本粘贴，继续编辑，回到上一行打波浪号 | 普通粘贴续上列表前缀，纯文本粘贴保留换行后的原始空格。各自连打和停顿时视口一致 | `returning_from_a_pasted_paragraph_does_not_lift_the_page` |
| 原文没有变化时先移动光标，再让上一段变高 | 只有同一篇、同一修订和同一位置才允许用旧坐标抵消重排 | `a_reflow_anchor_belongs_to_the_same_visible_caret` |
| 回车后立即退格或撤销，多行粘贴后撤销 | 恢复原文和光标，页尾仍可见时保留刚才的阅读位置 | `a_line_break_follow_is_independent_of_paint_before_backspace_or_undo` |
| 菜单粘贴四行，紧接着按 ↑ | 落点回到第三行，滚动边距按粘贴时的输入方式计算 | `a_keyboard_move_after_menu_paste_keeps_the_paste_margin` |
| 表格末格按 Tab 新建行后立即按 Shift+Tab | 回到上一行，不删除新行，不重复挪动页面 | `moving_back_from_a_new_table_row_keeps_the_origin_visible` |
| 回车后还没画出第一帧就主动滚开，再输入一个字 | 等到解析完成仍停在手动位置，下一次输入才重新跟随 | `manual_scroll_after_input_wins_even_before_the_first_frame` |
| 在末尾空子项的星号前按 Shift＋→、Shift＋↑、↓ | 光标在星号后。首屏不滚，文尾留在扩选后的位置。两种换行符都检查 | `ending_a_selection_at_a_list_marker_does_not_scroll_a_visible_page` |

## FOLLOW 扩选后立刻覆盖，标题短暂改变行高

在长文底部按 Shift+↓ 选中下一段，再打一个字。慢按时，能看到选区先向下延伸。连按时，选区可能来不及显示就被替换。只要能核对当时的排版，两次操作最后应该停在同一个地方。主动滚轮滚开属于另一种意图，见 VIEW。

```mermaid
flowchart TD
    Move[键盘移动或扩选] --> Target{这次看哪里？}
    Type[连续输入] --> Merge{可能短暂形成标题吗？}
    Merge -->|否| Last[普通正文可以合并跟随]
    Merge -->|是| Text
    Target -->|正在组字| Text[当前文字落点]
    Target -->|整条分隔线| Rule[高亮线的中心]
    Target -->|普通选区| Text
    Text --> Ready{排版已核对？}
    Rule --> Ready
    Ready -->|还没看清| Wait[暂留目标，不保存估高]
    Wait -->|解析追平| Ready
    Ready -->|是| Reveal[让目标可见，保留边距]
    Reveal --> Next[覆盖、换段或撤销]
    Next --> Shown{新落点仍可见？}
    Shown -->|是| Stay[保持阅读位置]
    Shown -->|否| Scroll[补足缺少的距离]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 页尾按 Shift+↓，接着输入、确认中文或粘贴 | 活动端经过整段换行到下一段，覆盖后页面不跳回。LF 和 CRLF 的原文分别核对 | `replacing_a_selection_at_the_bottom_keeps_the_moving_end_in_view` |
| 在分隔线前一段按 ↓，再按 ↑ 或 Shift+↑ | 整条线在视口内，两端都有高亮。返回上一段后，原文不变，视口保持在这里 | `rule_revisit_scrolls_the_highlight_into_view_before_the_next_key` |
| 选中横线前的两个换行，用星号包住，接着按减号 | 临时帧还定位不到活动端时，不能丢掉跟随。下一键只替换换行，外侧星号留下 | `wrapping_a_paragraph_gap_reveals_the_new_selection_even_after_a_stale_paint` |
| 粘贴两行后向前删除，再退到星号开头，输入井号 | 独占行首的星号改变列表归属，输入井号后暂时生成的列表消失。页面不跟着回弹 | `closing_an_empty_list_after_a_multi_line_paste_keeps_the_last_row_visible` |
| 打一个字后下移一段，立刻撤销 | 原文和光标回到输入前，视口保留刚才移到下一段时的高度 | `undo_after_moving_down_retains_the_destination_margin` |
| 回车后直接粘贴分隔线 | 新空行变矮，仍能看到它，页面不来回抬落 | `pasting_a_rule_does_not_forget_the_new_empty_line_height` |
| 选中横线后紧接着按 Esc、左键或右键 | 回到原文左侧或右侧，沿用上一键为高亮保留的边距，不依赖中途显示 | `leaving_an_unpainted_rule_selection_keeps_the_last_visible_margin` |
| 光标不在首屏，连续输入数字、中文和英文 | 按键间未强制把页面拉走，下一帧一次定位到最后一个字 | `consecutive_text_input_can_wait_for_a_single_frame` |
| 在行首一到三个空格之后、现有空格前输入井号，再输入 a | 标题短暂变高再失效。页面已能看见正文就保持位置，原来的空格仍在 | `typing_through_a_temporary_heading_keeps_the_same_viewport` |
| 在正文、引用、列表下一行输入等号或短横，再输入 a | 上一行短暂成为 Setext 标题。逐键与连打停在相同位置 | `typing_through_a_setext_underline_keeps_the_same_viewport` |
| 在长文底部起一项，方括号内连续输入两个空格 | 无论第一格有没有先显示，任务草稿和它变回普通文字时都停在同一行 | `typing_inside_the_last_task_marker_never_adds_a_row` |

## LONG 长文、局部解析和失效边界

一段正文后的空行，可能影响前一个列表的原文范围。能只处理附近几段时要验证得到的结果和重新打开一致。影响扩散到窗口外时，保留输入，等待能确定语义的解析结果。

```mermaid
flowchart TD
    A[输入已经写入原文] --> B{能确认局部更新边界吗}
    B -->|能| C[在预算内替换相关块]
    B -->|不能| D[保留原文并请求完整解析]
    D --> E{结果仍属于当前文档和版本吗}
    E -->|否| F[丢弃旧结果]
    E -->|是| G[安装新结构]
    C --> G
    G --> H[重新排版并核对光标]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 在含自动目录、列表、表格和脚注的长文里输入 | 普通输入在下一帧内完成局部更新 | `invariant_12_long_doc_edits_stay_synchronous_via_incremental_reparse` |
| 改变列表后的空白 | 刷新前一块的结束位置 | `changes_to_the_gap_after_a_list_cannot_leave_a_stale_block_end` |
| 删除或修改跨段 HTML | 下一段不遗留旧样式 | `removing_or_editing_inside_cross_block_html_does_not_keep_stale_styles` |
| 在刚打出的保护区里回车 | 过期正文解析不能创建列表项 | `stale_prose_cannot_create_a_list_item_inside_a_new_protected_block` |
| 在很长的普通正文尾部执行结构键 | 已确认归属时不反复扫描整篇前缀 | `resolved_prose_does_not_rescan_the_entire_prefix_for_a_structural_key` |
| 处理超出当前编辑预算的文档 | 拒绝继续实时排版时保留输入和撤销 | `large_markdown_rejection_preserves_edits_undo_and_view_preference` |
| 在引用子列表里粘贴跨行文字，再删字、回车、按 Tab | 新空段只占一行，解析追平后与丢弃缓存重排的后文同高 | `a_pending_nested_paragraph_is_measured_once_after_parsing` |
| 链接旁有相邻样式、层叠加粗或引用列表 | 定位到完整的格式片段。范围不够时放弃，不能在两个相邻标记之间截断 | `a_formatted_fragment_includes_adjacent_marks_but_stops_at_plain_text` |
| 同一段在 16 KiB 边界增写一字，分别保留 LF 和 CRLF | 刚写完与解析追平后，右移都能越过完整引用标签 | `a_single_keystroke_near_the_inline_budget_keeps_the_same_exit` |
| 改动在标记外，刚变成代码、表格，或同一轮修改了定义 | 不从旧的正文位置猜测链接终点 | `neighboring_edits_cannot_reuse_a_definition_or_escape_a_protected_block` |

## TRACE 记录现场，检查的仍是编辑结果

在桌面版「通用 → 高级与诊断」同时开启开发者模式和 Markdown 操作记录。右下角显示最近四个操作的类别、原文或选区变化和动作后的可见状态。顶部的“原文”和“解析”是此刻的版本号。按快捷键时显示可识别的组合键。桌面主菜单中的撤销、重做、复制、剪切、粘贴、全选、保存和几类 Markdown 复制粘贴显示命令名。录屏时把编辑区和记录一起保留。基准测速时关掉面板。

```mermaid
flowchart TD
    A[收到编辑区输入] --> B{开启操作记录且窗口放得下吗}
    B -->|否| C[照常处理]
    B -->|是| D[记下操作前位置]
    D --> E[正常处理键盘、组字、点击或菜单命令]
    E --> F[比对原文版本和主选区]
    F --> G[保留最近四步类别与结果]
    G -->|仅重绘| G
    G -->|切换文档或关闭记录| H[清空]
    H -->|关闭后重开| I[各窗格从空记录开始]
```

| 操作 | 观察点 | 回归用例 |
| --- | --- | --- |
| 输入、预编辑、取消、提交再点击 | 不记录字符、剪贴内容或候选字，超出四条时丢最早一条 | `input_trace_only_keeps_four_redacted_results_in_the_current_view` |
| 开关各一次，选横线、打 6、快捷键撤销 | 面板能画出来，原文、选区、历史和排版相同 | `input_trace_paints_without_changing_geometry_or_divider_history` |
| 焦点在搜索框，随后换文档 | 不收录输入框动作，不带出旧会话的记录 | `input_trace_does_not_follow_a_switch_or_record_a_field` |
| 中文旧项之后写空任务 | 用字节位置识别待确认区间 | `input_trace_uses_source_bytes_for_a_task_after_chinese_prose` |
| 负号、旧横线、缩进代码和属性中的短横线 | 不把单个减号当横线，候选也不授予删除权限 | `input_trace_only_calls_a_complete_marker_a_handwritten_rule` |
| 让同一组合经历逐键绘制、连打和解析延迟 | 比较每步原文和选区，末尾重建布局。用 `cargo xtask markdown --replay 233729 20 16` 看其中一组 | `generated_edit_paths` |
| 让长文、跨行选取和组合字符经历五种时序 | 用 view 和 unicode 两套样本复现。复现命令保留场景名，旧编号含义不变 | `generated_view_and_unicode_paths` |
| 打断组字，停在候选显示或清空后 | 用 `--replay ime` 比较上屏归属、选择、可见标记和最后的输入位置 | `generated_composition_paths` |
| 在系统菜单里依次撤销、重做、再次重做、全选 | 每次派发只记一行。第二次重做没有改字，全选后显示选区，不把菜单操作伪装成快捷键 | `desktop_menu_history_updates_the_trace_once_without_inventing_a_keystroke` |
| 同一笔记分成上下两窗格，关闭再开启操作记录，切回原窗格 | 旧记录全部清空，新按键从第一条开始 | `disabling_input_trace_clears_other_panes_of_the_same_note` |

### 怎样改这份图谱

1. 先写最短原文、起始选区、输入方式和下一键。能改变判断的条件各留一例。只涉及字号、颜色或文案的变化不必新增状态图。
2. 先把旧行为跑出来。新预期要独立说明该写哪些字、光标在哪里、撤销回到哪一步。仅仅几种时序结果相同还不够。
3. 每节保留一个稳定的英文编号、一张带箭头的 Mermaid 图和一张三列表。每行最后一格只放一个可运行且唯一的 Rust 单元测试名。名称过于通用时使用完整模块路径。稳定后在 `xtask/scripts/markdown-interactions.awk` 更新该节最低用例数。
4. 提交前先用 `cargo xtask markdown --check-topics HEAD` 复核上次提交中的主题与测试名。新增一行并删掉另一行，总数相同也要检查原操作由谁覆盖。再执行 `cargo xtask markdown --quick`。测试改名、被忽略或图中节点无法排出都要调查。快检只验证文档与测试的连接和已写出的断言，无法替代实际键盘、输入法候选窗或跨应用剪贴板。
5. 再读[回归与实机验收](markdown-editing-regressions.md)，按风险选择需要在桌面复测的组合。给外部参照记下版本、设置、初始原文和观察到的步骤。不要把某次屏幕观察当作所有平台的通用规则。
