# Markdown 写作回归与实机验收

从出问题的**第一步**开始定位。口头描述可以用 `¶` 表示换行，`│` 表示光标。写可执行样例时用 `\n` 换行，普通竖线 `|` 仍是正文。记录选区时分别记锚点和活动端。光标使用字符偏移，解析和排版使用 UTF-8 字节偏移。复现材料只用虚构内容。

先按操作查[交互图谱](markdown-interactions.md)。例如，方向键回到横线先看 HR，选中后下一键看 HRKEY，组字跨文档看 IME 和 MODE。图中每个动作都配了观察点和可执行用例。

## 快速复现

忘了参数时，`cargo xtask markdown --help` 列出入口。想查一条规则可以先用 `--topics` 看编号和用例数。`--topic` 接受一个或多个编号，不区分大小写，合并后每个用例只跑一次。只查按键重访、覆盖和撤销时，选 `HR HRKEY UNDO`。排查滚动和行间跳动时，选 `VIEW FOLLOW NAV FRAME`。命令会列出完整测试名，拒绝未知编号、歧义、被忽略的用例和漏跑。修改共享逻辑后再跑 `--quick`。

```sh
cargo xtask markdown --topics
cargo xtask markdown --check-topics HEAD
cargo xtask markdown --check-cases HEAD
cargo xtask markdown --topic HR HRKEY UNDO
cargo xtask markdown --topic VIEW FOLLOW NAV FRAME
cargo xtask markdown --quick
cargo test --locked -p plinth-app --lib preview::replay::headings:: -- --nocapture
cargo test --locked -p plinth-app --lib preview::replay::containers::quote_depth_and_siblings_survive_replacing_an_empty_item -- --nocapture
cargo test --locked -p plinth-app --lib seeded_indent_edits_preserve_neighbors_and_caret -- --nocapture
cargo test --locked -p plinth-app --lib preview::replay::inline:: -- --nocapture
python3 -B xtask/scripts/test-markdown-editor.py
```

[快检](../../xtask/scripts/check-markdown-editor.sh) 执行按键回放组、Markdown 专项和图谱中的每个用例。`cargo xtask markdown` 再检查七个相关包的格式、测试与 Clippy。Linux CI 在全工作区或包含 plinth-app 的测试任务中先由 nextest 执行用例，再用 `--check-groups` 核对可运行的名字。单独修改图谱也会触发对应的测试。

[图谱检查](../../xtask/scripts/markdown-interactions.awk) 会拒绝整节或整图丢失、低于该节约定的用例数、名字有歧义、被忽略或找不到的用例。改名时同步修改图谱和受保护的路径。增加长期约定时提高该节的最低用例数。排版测试还会在 420 和 720 逻辑像素下逐图检查节点文字与连线数。这些检查只看当前版本。

**同样多的测试，可能已经换掉了一个。** 提交前用 `cargo xtask markdown --check-topics HEAD` 比较上次提交和工作区。审查多次提交时，把 `HEAD` 换成改动前已有图谱的本地提交。命令读取那次提交的图谱，按「主题编号、测试名」逐对核对。没有原图会报错，不会拿空表当作成功。这个命令独立运行，不修改文件，也不执行编辑器用例。

- `Missing binding` 会让命令失败。删除、改名、移入另一节都会出现。先查原操作谁在保护。确实要换规则时，说明旧结果、替代用例、改判理由和撤销后下一键，再由评审者核对。
- `Updated row` 提醒同一对名称的表格行变了。新增行、修改说明可以通过。这项对照不检查图中的每条箭头或 Rust 断言的含义。还要跑 `--topic`、`--quick`，并用原操作和反例复验。

**同样多的操作，也可能已经改了结果。** 用 `cargo xtask markdown --check-cases HEAD` 比较本篇和[样稿目录](../../crates/plinth-app/testdata/markdown-cases/)里的 `plinth-case`。按唯一标题查找样稿，先核对初稿，再报告每例第一处变化的步号和代码块所在行，不输出正文。改标题、改按键、删除步骤、移动光标预期、去掉画面检查都会让本地命令失败。文件间搬移、JSON 换行、末尾加步骤和新增样稿可以通过。它只对照已写下来的字段。检查格式和实际手感仍要运行回放。

已有图谱或样稿时，非草稿 PR 的代码检查会对照基准提交，发现缺失或旧预期变化时给出提醒。主动改规则时，评审要看改判理由和新旧例子。当前版本的用例与图谱完整性检查仍须通过。

[回放器](../../crates/plinth-app/src/app/snapshot/preview/replay.rs) 的 `compare` 用同一份初稿跑五遍。不同节奏改变两次按键之间允许发生的工作。

| 节奏 | 两键之间 | 要排查的问题 |
| --- | --- | --- |
| `Frame` | 等解析追平，画一帧 | 普通逐键输入是否符合独立预期 |
| `Burst` | 不主动推进队列或绘制 | 下一键能否直接利用新原文 |
| `Background` | 按慢解析路径推进队列，不等任务完成 | 旧语法树会不会错认容器 |
| `PendingFrame` | 推进后台队列后直接绘制，不先等待 | 未追平的预览会不会改写下一键 |
| `Interrupted` | 四步循环，先不等就画、连打、只推进队列、等追平再画两帧 | 连打与停顿交替时能否稳定恢复 |

每次单篇回放还数实际生效的提交与移动。修订变化时应有一次提交，纯选区或文末虚拟位置变化时应有一次移动，两者都没变时应为零。按真实结果核对。例如把选中的分隔线替换成同样的三个短横线会收起选择，但不改原文。自动把全角任务转换成方括号可有两步撤销，仍只对这一次按键收尾一次。测试计数不会出现在产品构建里。

这些是逻辑时序，不代表固定毫秒数。命令本身仍有权按需解析或测量当前位置。每步比较原文、选区、段首和[影响下一键的编辑经历](../../crates/plinth-app/src/app/preview/markdown/test_evidence.rs)，结束后比较排版与输入法位置。修订号和撤销位置只在同一步跨调度对照。撤销前后即使文字和光标相同，修订号仍会前进。回放还会核对绘制、推进后台解析和强制重建排版没有改写这些经历。不同调度可能一起出错，必须再写独立期望。视觉问题还要比较该键之前、首次绘制和稳定后的标记、光标高度与位置。输入法组字和取消期间检查原文不变。

输入入口也属于复现条件。自动配对、跳过已有右括号、空格简写用 `Character` 派发逻辑字符和键码。`Type` 从文本输入层开始，跳过前面的 Markdown 按键规则。`Clipboard` 经剪贴板路径粘贴，`Commit` 模拟输入法组字后上屏。逐字键入和整段粘贴的测试分开写。

### 如果五遍都错在同一处

一次替换把「甲」变成「乙」。如果历史误把删掉的字记成「丙」，五次输入都会显示「乙」，直到撤销才发现出错。回放器会记下每个到过的历史位置及其原文。移动光标后还在同一个位置，文字就不能跟着变。

完成画面检查后，回放器在原文副本上执行这份文档实际留下的撤销和重做记录。先回到初稿，再重做到头，最后回到用例结束时的位置。这样即使用例恰好停在一次撤销之后，也查得到剩余的重做记录。每次重访都核对原文，同时检查记录里的选择端点不能越界或插入 CRLF 的两个字符之间。

这道检查允许多次键入合成一笔，也允许一次自动转换分两次撤销。哪些字应该一起撤、撤销后整条线是否仍选中、下一个字写在哪里，仍用明确的例子判断。已经被分叉丢弃的记录不能靠最后的历史栈恢复，分叉前后要分别检查。

### 什么时候可以读最终画面

先用 `paint_once` 留下首帧，单独核对用户马上会看到的原文、选择和落点。对最终画面调用 [`assert_live_settled`](../../crates/plinth-app/src/app/snapshot/settlement.rs)。关闭动画后，回放结束和清空排版缓存重建都要通过同一检查。

- 最多八轮，连续两轮都没有相关后台任务或待更新的布局，解析、已画出的命中区与文档修订一致。等待中改变原文、选区、撤销版本或虚拟尾段，立即失败。
- 连续两轮的视口、块顶、内容高度、滚动、图像版本、输入法光标矩形、原文落点、文末和标记显隐保持一致。超出上限就报告原因，几何不一致会报告相邻测量值。相同落点持续为空仍可能是缺陷，具体用例须独立断言应该存在的光标、文字、链接或选中状态。
- 通用 `settle` 保留给非实时视图和中间阶段。它尝试等几轮，不负责证明稳定。可交互首帧和最终画面都要过关，耗时另用性能基准测量。
- 跨调度与清空缓存重排的比较只允许坐标相差小于 0.5 个逻辑像素。核对视口、滚动、块顶、正文底部、光标、文末和输入法锚点矩形的四个分量。语义位置和标记显隐精确对照。解析和图像计数器只需在同一路径停止变化，不要求各路径的更新次数相同。

### 复现连打才出现的差异

运行 `cargo xtask markdown --replay 233729 20 16`。初稿里有一个表格，最后三步是向左选一个字符、用星号包住它、按右方括号。旧实现会在解析较慢时连同两侧星号一起替换。这里先核对五种时序是否一致，单元格应该保留星号的独立预期写在 `replacing_a_selected_word_just_wrapped_in_a_cell_keeps_the_markers` 里。

- 数字依次是种子、从零开始的场景编号、每组操作数（1 到 512）。可再加组数。`cargo xtask markdown --replay 233729 0 16 2100` 从 0 连跑到 2099。单组按步骤打印初稿、动作、原文、选区锚点和活动端、修订、撤销位置及相关的编辑经历，均为合成样例。例如“任务已确认”描述历史，“任务可退回普通项”还要求此刻光标恰好在标记后。
- [生成器](../../crates/plinth-app/src/app/snapshot/preview/replay/paths.rs) 的样例顺序和按键表会影响编号。保留原分支提交和失败命令。省略场景名时保留原来的 30 份初稿和编号。快检跑普通、长文、多语言三类共 76 组，每组 16 步。另有 30 组中文组字，每组 21 步。延迟通过控制应用层解析队列模拟，不测系统输入法或硬件延迟。
- `cargo xtask markdown --replay view 233729 0 16 30` 给同样的场景加前后文，在不同滚动位置跨行选取、撤销、重做。开头的元数据仍在文首。对照光标、正文和滚动是否一起稳定。
- `cargo xtask markdown --replay unicode 233729 0 16 16` 从 16 份混合文字开始，包含组合音标、肤色、家庭表情、国旗、中英混排和双向文字。两组都可能先预编辑再停用、启用输入法，检查不提交文字时下一键的行为。相同操作在五种时序下一致，仍需用有独立答案的短例判断一个表情该选多长，也需要在实机看字体和方向。
- `cargo xtask markdown --replay notes 233729 0 16 20` 从 20 个正文、脚注与链接定义的交界处开始，混合插入脚注、粘贴、不同输入间隔、选择和原文编辑。
- `cargo xtask markdown --replay edges 233729 0 20 20` 从 20 个位置开始，每组先按 Home、End、Shift+Home 或 Shift+End，再混入输入、粘贴、选择、撤销和重做。重点看引用、列表、容器里的代码、表格和跨行的格式。单跑 `cargo xtask markdown --replay edges 233729 0 20` 可以看到每一步。其余场景的初稿和按键序列保留原编号。
- `cargo xtask markdown --replay blocks 233729 0 16 20` 从项内标题、引用、父子项、分隔线、表格、围栏、公式和多余空行两侧开始，混合普通粘贴、纯文本粘贴、移动与删除。固定每步的目标行为另查图谱 JOIN、COLUMN 和 PASTE。
- `cargo xtask markdown --replay ime 233729 0 21 30` 在相同的 30 份初稿里穿插拼音更新、清空、上屏和打断。有时在清空候选后才收到提交，中间还可能移过光标或重启输入法。缩短操作数可以单独停在仍有拼音的画面。单组 `cargo xtask markdown --replay ime 233729 0 21` 用来看每步的原文、选区与输入状态。
- 用 `cargo xtask markdown --replay view 233729 3 16` 可以复查长文中的横线。旧版方向键选中后，能在原文中找到完整选区，画面却可能根本看不到横线。现在滚动和绘制共用高亮位置，测试独立从排版块顶和窗口边距换算位置，再核对两端颜色。另一个曾失败的短例是从上一段结尾按 Shift+↓、`*`。只有临时帧时可能还找不到刚出现的选区末端，解析追平后仍要让它可见。
- [失败诊断](../../crates/plinth-app/src/app/snapshot/preview/replay/checks.rs) 先报告第一处偏差，再尝试缩短操作。逐键失败保留相同按键和不同的字段，最终画面与清空缓存重排分别按位置、滚动、输入法框或块几何等分类。删掉几步后如果出现了另一种错误，就换一种删法。缩短结果能提供线索，不能保证全局最短或同一根因。先试短的结尾，再删相互重叠的区间。缩减循环最多试 512 次，超时、崩溃或未分类的断言仍需按原编号排查。
- 例如 `cargo xtask markdown --replay 96305 462 34` 的原始故障在第 11 步，旧实现能缩到 5 步。在 `> 层│¶> 第二段¶¶结束` 按 ↑，粘贴 `# 标题`，按 →，输入 `>`，按 ↓。首行标题变长后，下一行的第一个字也得跟着移动。`a_quote_heading_never_shifts_the_source_of_the_next_line` 独立要求光标到「第二段」末尾，继续输入、撤销、重做还要留在末尾。`--replay 96305 459 34` 则是另一类，旧画面把引用子项里的空段多排了一次，缩成了 7 步。每次修复都要重跑原组。
- `cargo xtask markdown --replay 203196 458 48` 曾经在原文恢复后留下错误的列表层级。只在隔离副本中去掉旧正文起点的保护，可以把同类失败从 48 步缩到 3 步。在 `- 一¶- 二│¶  - 子¶- 三` 中按 ←、空格、退格，下一行又该归“二”。`undoing_a_marker_space_restores_the_child_before_the_next_enter` 独立检查这次归属和下一步。回放用[完整解析](../../crates/plinth-app/src/app/snapshot/preview/reparse.rs)比对整棵树，包括私有索引。失败后只打印首处不一致的块、区间或索引，保留整段操作供复现。

另一类失败只在查询光标位置时暴露。`cargo xtask markdown --replay 96305 2188 34` 曾在相同原文、选区和空行数量下，给出差一列的横坐标。缩到七步后，`a_list_break_then_enter_preserves_each_space_in_the_separator` 既对照增量和全新排版，也要求三个空格都能让光标独立向右移动一列。`equal_blank_row_counts_and_byte_spans_can_hide_a_changed_column` 另外检查等长的 CRLF 与空格加 LF。

如果看到 `- should panic ... ok`，这是故意写错预期的反例。测试会检查回放是否在指定的地方报错。误把错例判成通过、或只因别的原因失败，都不能通过这项检查。

### 改了回放器，怎么确认它还能抓住旧问题

先用 `cargo xtask markdown --quick` 检查工作区。要检查未提交的改动，先把相关源码和新文件一起暂存，再运行 `cargo xtask markdown --check-regressions --staged`。去掉 `--staged` 就检查当前提交。两种方式都不读取未暂存的改动作为测试对象。

这项[独立检查](../../xtask/scripts/markdown_regressions.py)在临时副本里先跑通七项测试，再分别模拟整线替换时仍显示横线、排版缓存丢失组字标记、长段落内移出链接失败。每次都要由指定用例报出对应的错误。编译失败、漏跑或其他原因引起的失败都会中止检查。若提示注入位置已变，核对新代码中对应的行为再更新检查。它需要多次编译，日常快检不会触发。

## 直接在 Markdown 里写验收样例

把下面任意一个完整代码块复制到临时文件 `试写.md`，改成自己的虚构例子。在仓库根目录运行 `cargo xtask markdown --case 试写.md`。也可以运行 `cargo xtask markdown --case docs/zh-CN/markdown-editing-regressions.md` 检查本篇。快检和普通测试会自动运行仓库里的这些样例。

**把新问题留给下一版。** 本文已有 29 例、128 步。把新例子写入 `crates/plinth-app/testdata/markdown-cases/` 目录下的普通 `.md` 文件。每个文件单独计算上限，标题在本篇和所有样稿中要唯一。直接放在这一层即可，无需注册。可参考[行首尾与格式](../../crates/plinth-app/testdata/markdown-cases/inline-navigation.md)和[离开再回来](../../crates/plinth-app/testdata/markdown-cases/leave-and-return.md)。

- **调一个场景。** `cargo xtask markdown --case crates/plinth-app/testdata/markdown-cases/inline-navigation.md` 只重放指定文件。
- **查全部样稿。** `cargo test --locked -p plinth-app --lib writing_examples_match_every_step -- --nocapture`。先验证全部样稿，按手册和文件名顺序重放。`cargo xtask markdown --quick` 也会执行这组检查。请只用虚构内容。

先看下面两段。它们都有一刻显示 `- [ ] │`。为什么按退格后，一个留下短横线，一个回到空行？第一个刚确认过，作者还可以退一步改成普通列表。第二个从磁盘打开，编辑器没有那段经历。下面把这个差别写成可以重复检查的约定。

```plinth-case
{
  "title": "TASK 新建任务可以退回普通项",
  "initial": "- │\n- 后文",
  "steps": [
    {"paste": "[ ]", "expect": "- [ ]│\n- 后文", "task": "pending"},
    {"key": "Space", "expect": "- [ ] │\n- 后文", "task": "confirmed"},
    {"key": "Undo", "expect": "- [ ]│\n- 后文", "task": "pending"},
    {"key": "Redo", "expect": "- [ ] │\n- 后文", "task": "confirmed"},
    {"key": "Backspace", "expect": "- │\n- 后文", "task": "none"}
  ]
}
```

```plinth-case
{
  "title": "TASK 打开已有的空任务",
  "initial": "- [ ] │\n- 后文",
  "steps": [
    {"key": "Backspace", "expect": "│\n- 后文", "task": "none"},
    {"key": "Undo", "expect": "- [ ] │\n- 后文", "task": "none"}
  ]
}
```

**读法。** `initial` 是按键前的完整原文，`expect` 是这一步之后的完整原文。`│` 标光标。`⟦` 是选区起点，`⟧` 是活动端，向左选字时顺序会反过来。三个标记均不会写入文件。表格里的半角竖线 `|` 仍然是正文。`\n` 表示一次换行。每份示例都用 LF 和 CRLF 分别回放。已有换行时检查读入的行尾风格。空文件和单行文字则直接设定首次回车的风格。

```plinth-case
{
  "title": "HRKEY 选中横线，替换，再撤销",
  "initial": "前文\n\n---\n\n后文│",
  "steps": [
    {"key": "ArrowUp", "expect": "前文\n\n⟦---⟧\n\n后文", "ruleSelected": true},
    {"key": "7", "expect": "前文\n\n7│\n\n后文", "ruleSelected": false},
    {"key": "Undo", "expect": "前文\n\n⟦---⟧\n\n后文", "ruleSelected": true},
    {"key": "Escape", "expect": "前文\n\n---│\n\n后文", "ruleSelected": false}
  ]
}
```

```plinth-case
{
  "title": "HEAD 起草标题时向左移动",
  "initial": "序言\n\n│",
  "steps": [
    {"key": "#", "expect": "序言\n\n#│", "headingDraft": true},
    {"key": "Space", "expect": "序言\n\n# │", "headingDraft": true},
    {"commit": "小节", "expect": "序言\n\n# 小节│", "headingDraft": true},
    {"key": "ArrowLeft", "expect": "序言\n\n# 小│节", "headingDraft": true}
  ]
}
```

```plinth-case
{
  "title": "PASTE 引用里插入两项，保留原来的后一项",
  "initial": "> - 准备\n> - │\n> - 验收",
  "steps": [
    {"paste": "- 甲\n- 乙", "expect": "> - 准备\n> - 甲\n> - 乙│\n> - 验收"},
    {"key": "Undo", "expect": "> - 准备\n> - │\n> - 验收"}
  ]
}
```

```plinth-case
{
  "title": "SELECT 反向选一个字后用中文输入法替换",
  "initial": "😀乙│丙",
  "steps": [
    {"key": "Shift+ArrowLeft", "expect": "😀⟧乙⟦丙"},
    {"commit": "甲", "expect": "😀甲│丙"},
    {"key": "Undo", "expect": "😀⟧乙⟦丙"}
  ]
}
```

### 勾选上面一项，接着写下面一项

把光标留在「复核」后面，点击「交稿」的方框，敲 7。第一次撤销应该只去掉 7，第二次才取消勾选。把下面的 `1` 换成 `2`，预期也要改成只取消「复核」的勾选。先猜下一字的落点，再运行样例。

```plinth-case
{
  "title": "CHECK 点上面，继续写下面",
  "initial": "- [ ] 交稿\n- [x] 复核│\n",
  "steps": [
    {"click": {"task": 1}, "expect": "- [x] 交稿\n- [x] 复核│\n"},
    {"key": "7", "expect": "- [x] 交稿\n- [x] 复核7│\n"},
    {"key": "Undo", "expect": "- [x] 交稿\n- [x] 复核│\n"},
    {"key": "Undo", "expect": "- [ ] 交稿\n- [x] 复核│\n"},
    {"key": "Redo", "expect": "- [x] 交稿\n- [x] 复核│\n"},
    {"key": "Redo", "expect": "- [x] 交稿\n- [x] 复核7│\n"}
  ]
}
```

`click` 先等离屏窗口稳定，再按原文顺序数当前能看到中心点的同类目标，序号从 1 开始。它在真实排版位置派发鼠标移动、按下和抬起。每一次点击都是明确的停顿，按键之间仍比较五种时序。框取自绘制登记的命中区。横线只计顶层分隔线，Setext 标题的下划线不在其中。找不到目标就报错，不会改点附近文字，也不滚屏找目标。

```plinth-case
{
  "title": "HRKEY 点击分隔线，预览中文，确认后撤销",
  "initial": "前文\n\n---\n\n后文│",
  "steps": [
    {"click": {"rule": 1}, "expect": "前文\n\n⟦---⟧\n\n后文", "ruleSelected": true},
    {"preedit": "zhong", "expect": "前文\n\n⟦---⟧\n\n后文", "ruleSelected": true, "composing": true},
    {"imeCommit": "中", "expect": "前文\n\n中│\n\n后文", "ruleSelected": false, "composing": false},
    {"key": "Undo", "expect": "前文\n\n⟦---⟧\n\n后文", "ruleSelected": true}
  ]
}
```

```plinth-case
{
  "title": "HRKEY 只双击第二条横线编辑标记",
  "initial": "甲\n\n***\n\n乙\n\n---\n\n丙│",
  "steps": [
    {"click": {"rule": 2}, "expect": "甲\n\n***\n\n乙\n\n⟦---⟧\n\n丙", "ruleSelected": true},
    {"click": {"doubleRule": 2}, "expect": "甲\n\n***\n\n乙\n\n---│\n\n丙", "ruleSelected": false},
    {"key": "7", "expect": "甲\n\n***\n\n乙\n\n---7│\n\n丙", "ruleSelected": false}
  ]
}
```

### 在旧说明前面写两行

第三次回车是分界。光标要到说明之后，原稿在标题与说明之间的两次换行要留给新段与说明。撤销新项后，回到说明前的空段。

```plinth-case
{
  "title": "ITEM 在已有说明前连按回车",
  "initial": "- 准备\n\n  # 标题│\n\n  说明\n\n- 验收\n",
  "steps": [
    {"key": "Enter", "expect": "- 准备\n\n  # 标题\n\n  │\n\n  说明\n\n- 验收\n"},
    {"key": "7", "expect": "- 准备\n\n  # 标题\n\n  7│\n\n  说明\n\n- 验收\n"},
    {"key": "Enter", "expect": "- 准备\n\n  # 标题\n\n  7\n\n  │\n\n  说明\n\n- 验收\n"},
    {"key": "Enter", "expect": "- 准备\n\n  # 标题\n\n  7\n\n  说明\n- │\n\n- 验收\n"},
    {"key": "8", "expect": "- 准备\n\n  # 标题\n\n  7\n\n  说明\n- 8│\n\n- 验收\n"},
    {"key": "Undo", "expect": "- 准备\n\n  # 标题\n\n  7\n\n  说明\n- │\n\n- 验收\n"},
    {"key": "Undo", "expect": "- 准备\n\n  # 标题\n\n  7\n\n  │\n\n  说明\n\n- 验收\n"}
  ]
}
```

### 三个空格，只有一个亲手敲的

从标题末开始。按回车后，第一次往左直接回到「题」后面。多敲一个空格再往左，应该还能停在同一段。最后一行的 `7` 前是三个半角空格。

```plinth-case
{
  "title": "COLUMN 一键跨过缩进，保留手敲的空格",
  "initial": "- 准备\n\n  # 标题│\n\n  说明\n\n- 验收\n",
  "steps": [
    {"key": "Enter", "expect": "- 准备\n\n  # 标题\n\n  │\n\n  说明\n\n- 验收\n"},
    {"key": "ArrowLeft", "expect": "- 准备\n\n  # 标题│\n\n  \n\n  说明\n\n- 验收\n"},
    {"key": "ArrowRight", "expect": "- 准备\n\n  # 标题\n\n  │\n\n  说明\n\n- 验收\n"},
    {"key": "Space", "expect": "- 准备\n\n  # 标题\n\n   │\n\n  说明\n\n- 验收\n"},
    {"key": "ArrowLeft", "expect": "- 准备\n\n  # 标题\n\n  │ \n\n  说明\n\n- 验收\n"},
    {"key": "ArrowRight", "expect": "- 准备\n\n  # 标题\n\n   │\n\n  说明\n\n- 验收\n"},
    {"key": "7", "expect": "- 准备\n\n  # 标题\n\n   7│\n\n  说明\n\n- 验收\n"}
  ]
}
```

保存上面的结果并重开。从「题」后面按一次 →，再按 Shift+→，只选中亲手输入的一个空格。退格与撤销都要检查选区，防止原文恢复了，光标却还在错误的段落。

```plinth-case
{
  "title": "COLUMN 重新打开后只选并删除作者多敲的那一个空格",
  "initial": "- 准备\n\n  # 标题│\n\n   7\n\n  说明\n\n- 验收\n",
  "steps": [
    {"key": "ArrowRight", "expect": "- 准备\n\n  # 标题\n\n  │ 7\n\n  说明\n\n- 验收\n"},
    {"key": "Shift+ArrowRight", "expect": "- 准备\n\n  # 标题\n\n  ⟦ ⟧7\n\n  说明\n\n- 验收\n"},
    {"key": "Backspace", "expect": "- 准备\n\n  # 标题\n\n  │7\n\n  说明\n\n- 验收\n"},
    {"key": "Undo", "expect": "- 准备\n\n  # 标题\n\n  ⟦ ⟧7\n\n  说明\n\n- 验收\n"}
  ]
}
```

### 同一个 Delete，为什么有时合段，有时不动

两份原文只差「说明」前的两个空格。先看两格的版本，「说明」属于父项。敲 7 确认光标仍在「子」后，撤销只应撤掉这一次输入。

```plinth-case
{
  "title": "从子项末尾向后删，保留父项的说明",
  "initial": "- 父\n  - 子│\n\n  说明",
  "steps": [
    {"key": "Delete", "expect": "- 父\n  - 子│\n\n  说明"},
    {"key": "7", "expect": "- 父\n  - 子7│\n\n  说明"},
    {"key": "Undo", "expect": "- 父\n  - 子│\n\n  说明"}
  ]
}
```

改成四格，「说明」属于子项。现在删除的是同一项内的段落间隔。撤销要带回原有缩进。

```plinth-case
{
  "title": "从子项末尾向后删，合入子项自己的说明",
  "initial": "- 父\n  - 子│\n\n    说明",
  "steps": [
    {"key": "Delete", "expect": "- 父\n  - 子│说明"},
    {"key": "Undo", "expect": "- 父\n  - 子│\n\n    说明"}
  ]
}
```

### 下一块是引用里的表格

即使表格属于同一项，也不能把竖线接到上一行。用 7 检查落点，确认第一格能继续写，撤销后表头和光标一起还原。

```plinth-case
{
  "title": "列表里的表头接住下一次输入",
  "initial": "> - 父│\n>\n>   | 名称 |\n>   | --- |\n>   | 甲 |",
  "steps": [
    {"key": "Delete", "expect": "> - 父\n>\n>   | │名称 |\n>   | --- |\n>   | 甲 |"},
    {"key": "7", "expect": "> - 父\n>\n>   | 7│名称 |\n>   | --- |\n>   | 甲 |"},
    {"key": "Undo", "expect": "> - 父\n>\n>   | │名称 |\n>   | --- |\n>   | 甲 |"}
  ]
}
```

### 列表续段里粘贴两行

把光标放在「写」和「作」之间。普通粘贴给第二行续上两格列表缩进。撤销后在同一处改用纯文本粘贴，第二行不补空格。手敲的额外空格只留在「写」之前。两种粘贴都应能独立撤销。

```plinth-case
{
  "title": "相同的两段中文走两种粘贴命令",
  "initial": "- 准备\n\n   写│作\n\n尾",
  "steps": [
    {"paste": "一\n二", "expect": "- 准备\n\n   写一\n  二│作\n\n尾"},
    {"key": "Undo", "expect": "- 准备\n\n   写│作\n\n尾"},
    {"pastePlain": "一\n二", "expect": "- 准备\n\n   写一\n二│作\n\n尾"},
    {"key": "Undo", "expect": "- 准备\n\n   写│作\n\n尾"}
  ]
}
```

### 撤销时，写得快和停了一下有何区别

`afterMs` 是距上一步的间隔，单位是毫秒，填非负的 32 位整数，省略为 0。它只推进这份文档的连续键入计时。它不会让电脑真的等一秒，也不推进动画、输入法或后台任务。五种解析和绘制节奏使用同样的键入间隔。未改动原文也未移动光标的删除键不主动打断连续输入。

```plinth-case
{
  "title": "UNDO 一秒以内合成一个词，再多一毫秒就另起一次",
  "initial": "│",
  "steps": [
    {"key": "a", "expect": "a│"},
    {"afterMs": 999, "key": "b", "expect": "ab│"},
    {"afterMs": 1000, "key": "c", "expect": "abc│"},
    {"afterMs": 1001, "key": "d", "expect": "abcd│"},
    {"key": "Undo", "expect": "abc│"},
    {"key": "Undo", "expect": "│"},
    {"key": "Redo", "expect": "abc│"},
    {"key": "Redo", "expect": "abcd│"}
  ]
}
```

### 插入脚注和保护定义

`InsertFootnote` 和 `Undo` 一样表示指定的编辑动作。它只调用应用里的脚注插入命令。测试文件不能调用任意菜单或外部程序。下面的空文件会各试一次 LF 和 CRLF，写入第一条换行时就能看出差异。

```plinth-case
{
  "title": "NOTE 在空文件加入脚注",
  "initial": "│",
  "steps": [
    {"key": "InsertFootnote", "expect": "[^1]\n\n[^1]: │"},
    {"commit": "解释", "expect": "[^1]\n\n[^1]: 解释│"},
    {"key": "Undo", "expect": "[^1]\n\n[^1]: │"},
    {"key": "Undo", "expect": "│"}
  ]
}
```

```plinth-case
{
  "title": "NOTE 反选乙，撤销时仍反选乙",
  "initial": "甲乙│丙\n\n尾",
  "steps": [
    {"key": "Shift+ArrowLeft", "expect": "甲⟧乙⟦丙\n\n尾"},
    {"key": "InsertFootnote", "expect": "甲乙[^1]丙\n\n尾\n\n[^1]: │"},
    {"key": "Undo", "expect": "甲⟧乙⟦丙\n\n尾"},
    {"key": "Redo", "expect": "甲乙[^1]丙\n\n尾\n\n[^1]: │"}
  ]
}
```

```plinth-case
{
  "title": "NOTE 光标留在正文一侧",
  "initial": "甲[^茶]正文│\n\n[^茶]: 注\n\n乙",
  "steps": [
    {"commit": "新", "expect": "甲[^茶]正文新│\n\n[^茶]: 注\n\n乙"},
    {"key": "Delete", "expect": "甲[^茶]正文新│\n\n[^茶]: 注\n\n乙"},
    {"key": "7", "expect": "甲[^茶]正文新7│\n\n[^茶]: 注\n\n乙"},
    {"key": "Undo", "expect": "甲[^茶]正文│\n\n[^茶]: 注\n\n乙"},
    {"key": "Redo", "expect": "甲[^茶]正文新7│\n\n[^茶]: 注\n\n乙"}
  ]
}
```

```plinth-case
{
  "title": "NOTE 手写横线和正常正文的分界",
  "initial": "乙│",
  "steps": [
    {"key": "InsertFootnote", "expect": "乙[^1]\n\n[^1]: │"},
    {"paste": "---", "expect": "乙[^1]\n\n[^1]: ---│"},
    {"key": "InsertFootnote", "expect": "乙[^1]\n\n[^1]: ---│"},
    {"commit": "c", "expect": "乙[^1]\n\n[^1]: ---c│"},
    {"key": "InsertFootnote", "expect": "乙[^1]\n\n[^1]: ---c[^2]\n\n[^2]: │"}
  ]
}
```

### 把画面也写进样例

给「乙」加注时，正确的文件也可能显示错光标。下面要求**第一帧**就没有重复的标签，**排版稳定后**能在光标处点回原来的插入点。写下第一个字和撤销它时，光标都留在那一行。

```plinth-case
{
  "title": "NOTE 空脚注从第一帧就能接着写",
  "initial": "甲乙│丙\n\n后文\n",
  "steps": [
    {"key": "Shift+ArrowLeft", "expect": "甲⟧乙⟦丙\n\n后文\n"},
    {
      "key": "InsertFootnote",
      "expect": "甲乙[^1]丙\n\n后文\n\n[^1]: │",
      "firstView": {"hides": "[^1]:", "caret": "hit"},
      "view": {"shows": "后文", "hides": "[^1]:", "caret": "hit"}
    },
    {
      "key": "7",
      "expect": "甲乙[^1]丙\n\n后文\n\n[^1]: 7│",
      "view": {"shows": "7", "caret": "sameLine"}
    },
    {
      "key": "Undo",
      "expect": "甲乙[^1]丙\n\n后文\n\n[^1]: │",
      "view": {"hides": "[^1]:", "caret": "sameLine"}
    }
  ]
}
```

用方向键就能检查光标。在文件开头再向左应该不动，随后向下再向上，光标应该准确回来。

```plinth-case
{
  "title": "FRAME 换行往返的落点",
  "initial": "│甲\n乙",
  "steps": [
    {"key": "ArrowLeft", "expect": "│甲\n乙", "firstView": {"caret": "samePoint"}},
    {"key": "ArrowDown", "expect": "甲\n│乙", "view": {"caret": "below"}},
    {"key": "ArrowUp", "expect": "│甲\n乙", "view": {"caret": "above"}}
  ]
}
```

| 想检查的事情 | 写法和边界 |
| --- | --- |
| 第一帧与稳定画面 | `firstView` 在动作后立即画一次。`view` 等同一修订连续两次得到稳定布局。可以只用一个，也可以都用 |
| 文字出现或消失 | `shows` 和 `hides` 接受一个非空片段，在整篇排版的可查找文字里匹配。也能查到视口外的内容。颜色、控件、装饰线和有没有被遮住仍需专门检查 |
| 点回光标 | `caret` 设为 `hit`。取实际输入光标的中心高度，在排版里反查原文字节。需要单一插入点、没有正在组的字，且标记没有歧义 |
| 检查位置变化 | `sameLine` 看纵向中心，`samePoint` 加上横坐标。`above` 和 `below` 分别看中心上移和下移。和上一步稳定画面比较，第一步和初始画面比较，扣除滚动。差值小于 0.5 逻辑像素视作相同。四项都要求两步有可测量的插入点，同时检查当前命中 |

想验证这组检查真的有用，可以把上例第二步的 `below` 改成 `sameLine`。文件和选区都对，回放仍应指出第二步的稳定画面有误。省略不检查的字段，不填 `null`。

五种时序照常执行。只有写了画面预期的样例，才额外做一次有焦点、关闭动画的离屏回放。它只运行到最后一个画面检查点。这样不会为连打路径增加额外绘制。这里测的是手工指定的显示约定，真实输入法候选窗、屏幕合成和硬件延迟另做桌面对照。

### 拼音还没上屏时

候选框消失，可能只是系统准备提交文字。下面先模拟同一落点正常提交，再模拟清空后换了落点。前三例在清空后都收到同一个“中”。只有第一例可以写入。

```plinth-case
{
  "title": "IME 选中横线后，先清空候选再提交",
  "initial": "前文\n\n---\n\n后文│",
  "steps": [
    {"key": "ArrowUp", "expect": "前文\n\n⟦---⟧\n\n后文", "ruleSelected": true},
    {"preedit": "z", "expect": "前文\n\n⟦---⟧\n\n后文", "ruleSelected": true, "composing": true},
    {"preedit": "zhong", "expect": "前文\n\n⟦---⟧\n\n后文", "ruleSelected": true, "composing": true},
    {"preedit": "", "expect": "前文\n\n⟦---⟧\n\n后文", "ruleSelected": true, "composing": false},
    {"imeCommit": "中", "expect": "前文\n\n中│\n\n后文", "ruleSelected": false, "composing": false},
    {"key": "Undo", "expect": "前文\n\n⟦---⟧\n\n后文", "ruleSelected": true}
  ]
}
```

```plinth-case
{
  "title": "IME 候选消失后已挪动光标，拒绝上一处的提交",
  "initial": "甲│乙",
  "steps": [
    {"preedit": "zhong", "expect": "甲│乙", "composing": true},
    {"preedit": "", "expect": "甲│乙", "composing": false},
    {"key": "ArrowRight", "expect": "甲乙│"},
    {"imeCommit": "中", "expect": "甲乙│", "composing": false},
    {"commit": "新", "expect": "甲乙新│"},
    {"key": "Undo", "expect": "甲乙│"}
  ]
}
```

把上一步稍微改一下，来回按两下方向键。即使原文、光标和撤销位置都与刚才相同，编辑器仍然需要记住光标离开过。旧的“中”不应写入，后来的“新”仍可直接上屏。

```plinth-case
{
  "title": "IME 回到原位也不能让旧候选复活",
  "initial": "甲│乙",
  "steps": [
    {"preedit": "zhong", "expect": "甲│乙", "composing": true},
    {"preedit": "", "expect": "甲│乙", "composing": false},
    {"key": "ArrowLeft", "expect": "│甲乙"},
    {"key": "ArrowRight", "expect": "甲│乙"},
    {"imeCommit": "中", "expect": "甲│乙"},
    {"imeCommit": "新", "expect": "甲新│乙"},
    {"key": "Undo", "expect": "甲│乙"}
  ]
}
```

```plinth-case
{
  "title": "IME 输入法停用后再启用，已选的横线仍可退出",
  "initial": "前文\n\n---\n\n后文│",
  "steps": [
    {"key": "ArrowUp", "expect": "前文\n\n⟦---⟧\n\n后文", "ruleSelected": true},
    {"preedit": "pin", "expect": "前文\n\n⟦---⟧\n\n后文", "composing": true},
    {"ime": "restart", "expect": "前文\n\n⟦---⟧\n\n后文", "ruleSelected": true, "composing": false},
    {"key": "Escape", "expect": "前文\n\n---│\n\n后文", "ruleSelected": false}
  ]
}
```

### 到行尾继续写

也可以把示例里的 `End` 换成 `Shift+End`。起点是 `前│ [茶][]` 且有对应定义，预期为 `前⟦ [茶][]⟧`。反向的 `Shift+Home` 以 `⟧` 标记左侧终点，`⟦` 留在右侧起点。替换后撤销，核对选区方向和原文是否一起恢复。

`End` 和 `Home` 表示到当前显示行的末尾和开头。macOS 的 ⌘→ 和 ⌘← 也会走这条路径。这个样例从编辑中开始。刚打开文件时标记还没展开，另用 `LINK` 的离屏排版测试核对。

```plinth-case
{
  "title": "LINK 从行尾回到行首，保留原文",
  "initial": "前│ [茶][x]\n\n[x]: /tea",
  "steps": [
    {"key": "End", "expect": "前 [茶][x]│\n\n[x]: /tea"},
    {"key": "Home", "expect": "│前 [茶][x]\n\n[x]: /tea"}
  ]
}
```

### 一个表情到底选几个字符

这里的程序员表情含有肤色和连接符。按一次向右扩选，用户看到的整个表情都应被选中。再往左扩选，锚点和活动端方向相反。

```plinth-case
{
  "title": "SELECT 一次选中整个组合表情，覆盖与撤销保留方向",
  "initial": "甲│👩🏽‍💻乙",
  "steps": [
    {"key": "Shift+ArrowRight", "expect": "甲⟦👩🏽‍💻⟧乙"},
    {"commit": "中", "expect": "甲中│乙"},
    {"key": "Undo", "expect": "甲⟦👩🏽‍💻⟧乙"},
    {"key": "ArrowRight", "expect": "甲👩🏽‍💻│乙"},
    {"key": "Shift+ArrowLeft", "expect": "甲⟧👩🏽‍💻⟦乙"},
    {"key": "Backspace", "expect": "甲│乙"},
    {"key": "Undo", "expect": "甲⟧👩🏽‍💻⟦乙"}
  ]
}
```

**怎么扩展。** 每个顶层 `plinth-case` 围栏包一份 JSON，标题唯一，初稿只放一个光标。每步写 `expect` 和一项操作，可额外检查 `ruleSelected`、`headingDraft`、`composing` 或 `task`。`composing` 只表示编辑区有候选文字，不说明系统最终会提交还是取消。省略的阶段不做产品断言。`task` 记录本次会话对任务的操作经历，已有的任务可以显示为复选框，同时阶段为 `none`。

| 操作 | 可填的值 |
| --- | --- |
| `key` | 单个可打印 ASCII 字符、`Space`、`ArrowLeft`、`ArrowRight`、`ArrowUp`、`ArrowDown`、`Home`、`End`、`Enter`、`Backspace`、`Delete`、`Tab`、`Escape`、`Shift+Enter`、`Shift+Tab`、`Shift+Home`、`Shift+End`、`Shift+方向键`（如 `Shift+ArrowLeft`）、`Undo`、`Redo`、`InsertFootnote` |
| `paste` | 非空文本，经测试剪贴板走普通粘贴路径 |
| `pastePlain` | 非空文本，粘贴为纯文本。正文里的 Markdown 记号可能被转义，列表续段不自动补缩进 |
| `commit` | 非空文本，便利写法。先发一次模拟组字，再提交这串文字 |
| `preedit` | 候选文字，不含控制字符。空串清除显示，保留待提交的归属 |
| `imeCommit` | 非空文本，只发送一次提交。需要检查迟到的提交时使用 |
| `click` | `{"task": 1}` 单击任务框，`{"rule": 1}` 单击顶层分隔线，`{"doubleRule": 1}` 双击分隔线。只填其中一项 |
| `ime` | 只接受 `restart`，模拟停用和重新启用输入法，清掉本轮组字 |

每份文件限 UTF-8、64 KiB、合计 128 步。代码围栏用三个反引号，独占一行，顶格写。只用虚构内容，错误报告会显示原文。第一次练习可以把副本中的 `7│` 改成 `8│`，看看报告是否准确指到第二步。拖选、点击已过期画面、系统候选窗位置、耗时和像素仍用专项测试或实机观察。

## 从实机问题找测试

以下为验收编号。函数名可直接作为 `cargo test` 的过滤词。表内的历史编号用于复现同一条路径，不能据此推算日常故障率。

| 容器问题 | [固定回放](../../crates/plinth-app/src/app/snapshot/preview/replay/containers.rs) | 关键判据 |
| --- | --- | --- |
| A2、A3、A4、D1–D4 | `typed_item_paragraphs_keep_siblings_and_pasted_structure` | 手打 1–3 格后回车，再粘贴普通行、两段、有序或任务项。验收仍为第 2 项 |
| B1、B2、B4、B5 | `existing_item_paragraphs_keep_the_parent_content_column` | 已存续段、两位编号、两层引用按父项内容列继续 |
| C1、C2、C3、C5、C6 | `quote_depth_and_siblings_survive_replacing_an_empty_item` | 引用深度不变，沿用目的编号，任务状态随粘贴内容 |
| E3、E4 | `hard_break_keeps_both_pasted_items_inside_the_quote` | 行末两个空格保留，两项均在原引用和列表项中 |
| 单列探针 A5 | 首行同组及 `saved_quote_retains_two_ordered_items_and_their_original_children` | 额外 4 格仍是缩进代码，后接的子列表属于父项。重开后解析验证 |
| 已有改善 A1、E1、E2、L2、T3 | 首行同组及 `nested_item_and_fence_paste_preserve_existing_children` | 原子树和孙项不变，围栏内代码留在围栏 |
| 后续补例 | `ordered_paste_moves_children_when_number_width_changes`、`multiline_prose_inside_an_empty_item_keeps_its_marker_once`、`explicit_hard_break_is_not_incidental_whitespace` | 9 到 10 的子项缩进、空项多段粘贴、无引用硬换行 |

前四行合计 18 条。粘贴回放还检查两次撤销和两次重做。保存重开另有代表样本，未给每种组合单独做磁盘测试。

| 写作路径 | 自动检查入口 | 范围 |
| --- | --- | --- |
| 空文档首字、列表符号、4 格和 9 格后回车 | [markers](../../crates/plinth-app/src/app/snapshot/preview/replay/markers.rs) | 慢解析下的首帧、标记、正文位置和下一项分隔符 |
| 标题草稿 H01、H02、H03、H05、H07、H09–H12、H15、H17–H19、H20、IME01 | [headings](../../crates/plinth-app/src/app/snapshot/preview/replay/headings.rs) | 手打 H1–H6、组字及取消、改级、拆行与历史。另有保存重开与切焦用例 |
| 前文后的井号、跨段确认 | [transitions](../../crates/plinth-app/src/app/snapshot/preview/replay/headings/transitions.rs) | 对比输入井号前后的纵坐标和行高。跨段首帧的 H1–H6 和后文应与重新打开原稿的排版一致。下一段组字、上屏、撤销都不应再改变标题 |
| 列表内的标题与续段 | [lists](../../crates/plinth-app/src/app/snapshot/preview/replay/headings/lists.rs) | 逐键检查井号、组字、行高和光标。标题及后续说明段留在原项，在空段再次回车才新增同级项。在引用中给第 9 项的子项加标题和两段说明，再新增同级子项。保存重开后第 10 项和它原来的子项不动 |
| 任务框 L04–L06 | `deleting_task_separator_keeps_the_outer_bullet` 及 markers 中的 `task_` | 手打、粘贴、空格确认、撤销分叉、已有任务和相邻项。比较首帧和稳定帧的方框、可见字符与光标 |
| 行末空格 | [line_end](../../crates/plinth-app/src/app/snapshot/preview/replay/markers/line_end.rs) | 预存空格再跳到行末、跨空白选取、点击非活动行右侧、逐格命中与保存 |
| 行内 I01–I03 | [inline](../../crates/plinth-app/src/app/snapshot/preview/replay/inline.rs) | 星号、删除线、反引号分别验证自动补对、半闭合、移回内部插字。检查原文和光标，半闭合时的显示另看实机 |
| 行内代码 I04 | [排版](../../crates/plinth-typeset/src/code/tests.rs) 和 [点击回放](../../crates/plinth-app/src/app/snapshot/preview/replay/inline/visual.rs) | 隐藏的反引号不占宽，保留底色内边距和实际空格。单、双反引号显露时按字宽展开，点入下一段代码仍能在目标字间插入和撤销 |
| 样式 I01–I03、标题与标签 H06/H08/H09/H11/H13/H14/H16/H21、全选 S02、列表 L01–L03 | [visual](../../crates/plinth-app/src/app/snapshot/preview/replay/inline/visual.rs) | 粗体、斜体、删除线和代码范围，标题输入后保存与再进入，分级全选，标记撤回及小数转列表 |
| 引用 Q01、Q02 | [quoted](../../crates/plinth-app/src/app/snapshot/preview/replay/headings/quoted.rs) | 一至三层引用内标题、组字、退格与逐层退出。保留手写空行 |
| 围栏 F01 与切焦 | [fences](../../crates/plinth-app/src/app/snapshot/preview/replay/markers/fences.rs) 和 `heading_list_and_tab_inside_a_pasted_fence_are_code` | 分开测逐键输入、只粘贴开头、已有闭合行和源码模式，核对后文归属和撤销 |
| 分隔线方向键与单击 | [rule_revisit](../../crates/plinth-app/src/app/snapshot/preview/replay/rule_revisit.rs) | 手写时在本行移动仍能改字符。真正离开后用上下键回来，或者第一次进入文件里已有的顶层横线，选中整条。核对相邻横线、原文范围、高亮及下一键，延迟解析另测全文 16384、16385、32768 字节。替换与退出见图谱 HRKEY。 |
| 分隔线 R01、R02 与已有横线 | `rule_preview_tracks_typing_without_jumping`、`clicking_an_existing_rule_keeps_following_prose_in_place`、`rule_fourth_dash_and_backspace_keep_the_same_row` | 同步和后台解析时都检查手打光标的高度与纵向中心。点击已有横线、增删第四个符号时检查下段位置 |
| 链接文字末尾按 Tab | `tab_exits_the_entire_link_before_typing`、`inline_tab_target_uses_only_the_current_link_span` | 嵌套括号、转义、链接标题、图片和同一行多个目标。核对完整地址与后文 |
| 切换文档或移动光标 | `pending_marks_expire_on_document_revision_or_selection_changes`、`navigation_window_clears_position_bound_state_but_keeps_table_edits` | 待输入格式不能跟随旧选区，按位置记录的逆操作失效，表格滚动标记仍按版本保留 |
| 已有标题、空标题、引用、列表首项、选区、独立段落 | [tabs](../../crates/plinth-app/src/app/snapshot/preview/replay/tabs.rs) | 查看 `leading_space_and_tab_round_trips`、`click_then_tab_on_empty_heading`、`outdent_reverses_only_the_separator_added_by_tab` 及同组用例 |
| 引用内多行缩进、续段和空项退层 | [列表缩进回放](../../crates/plinth-app/src/app/snapshot/preview/replay/tabs/lists.rs) | 从列表项选到围栏或表格时，两种方向都只移动一次子树。从说明段开始只缩进正文，保留空引用行和保护块。慢解析的 Tab、Shift+Tab 不吞结构空格。[`list_indent_` 用例](../../crates/plinth-richtext/src/commands/tests.rs)检查旧表格范围不会误收新正文，缺少表头或父项证据时不猜测缩进。空项升到外层时，原同级项留在原父项，跨 9 到 10 还要核对后文编号 |
| 引用正文开头的 Tab | `typed_indent_survives_focus_changes_and_reopen` | 在 `> \|中文` 和 `> > \|中文` 连按三次 Tab。每次检查原位置不偏移、光标向右、插入一个全角空格。切到下一段和保存重开后检查位置 |
| 混用全角与半角空格、中文提交和左右移动 | `seeded_indent_edits_preserve_neighbors_and_caret` | 4 个固定种子分别配正文、引用、带子项的列表及引用列表，每条用 LF、CRLF 重放。失败报告种子、步号、操作前缀 |
| 代码内已有 Tab 和手按 Tab | `code_tabs_follow_document_stops_without_expanding_source`、`code_tabs_obey_indent_mode_and_round_trip_through_copy_and_save` | 真正的 U+0009、中文宽度、复制、保存和缩进配置 |
| YAML 与正文分隔线 | 两个包中的 `body_rules_` | [解析和搜索](../../crates/plinth-markdown/src/math_source.rs)、[增量编辑](../../crates/plinth-markdown/src/incremental.rs)、[HTML 导出](../../crates/plinth-preview/src/export/tests.rs) |

## 在哪里定位

| 第一次不一致 | 优先检查 | 处理边界 |
| --- | --- | --- |
| 键入、粘贴或撤销后原文已错 | `plinth-richtext` 的 [KeyContext](../../crates/plinth-richtext/src/commands/decision.rs)、[缩进决策](../../crates/plinth-richtext/src/commands/decision/indentation.rs) 和 [宿主提交](../../crates/plinth-app/src/app/preview/markdown/live_edit.rs) | 先看选择了哪个计划，再看提交是否只发生一次。保留表格、围栏、列表、正文之间的优先级 |
| 只有快速连打或跨行时错 | [SourceBridge](../../crates/plinth-richtext/src/mapping.rs) 和 [解析流水线](../../crates/plinth-app/src/app/preview/markdown/pipeline.rs) | 分开测当前、旧版、无解析。行内标记可读原文，祖先列表续段只信当前版本。用 `navigation_window_requires_current_parse_for_list_continuations_only` 复查 |
| 立即反缩进正确，换文档或移动后误删空行 | [编辑会话](../../crates/plinth-richtext/src/session.rs) 的 `nested_empty_outdent` | 必须同时匹配文档、版本和选区。仅撤回本次生成的分隔行，保留原有松列表 |
| 原文正确但看不见、提前放大或点错位 | 回放首帧、活动行的布局和命中测试 | 同时比较标记、行高、光标、实际插字。分别测手打、粘贴、读文件 |
| 仅搜索或导出丢段 | 文首判定、增量解析、搜索源行号和导出 | 对同一份输入比对，含 BOM、引用、围栏和文首空行 |

## 长文输入的可比测量

先让两版通过相同用例，再在同一台空闲机器上轮流运行 `cargo xtask markdown --latency`。14 组各预热一次并记录 300 帧。前 8 组覆盖正文、图片、列表和表格的源码与实时编辑。后 6 组覆盖带 600 条定义的普通段落、同样有 600 条定义的引用段落、160 组嵌套列表中的说明。后三类分别让解析正常跟进和故意落后，检查追平后光标漂移与全文重算结果。引用文稿还逐项核对目标。

`input_p95_ms` 是处理输入用时。`frame_p95_ms` 包含输入和首次离屏绘制。`commit_p95_ms` 从其中单独取 60 次真正上屏的帧。两列帧耗时均不用再加输入耗时。`pending` 是首帧时解析仍落后的次数，不等于卡顿次数。`over_120hz` 和 `over_60hz` 分别统计超过对应帧预算的次数。实际候选窗、屏幕显示和真人感受另验。

需要追查某一帧时，在命令前加 `PLINTH_MARKDOWN_FRAME_TIMES=1`，将标准错误和标准输出一起保存。每行 `markdown_frame` 依次记录样本、视图、是否推迟解析、组内从零开始的帧号、处理纳秒和首次绘制完成纳秒。每五帧为一轮，依次模拟三次拼音更新、清空预编辑和一次上屏。记录在各组测量结束后才输出。

## 发版前实际写一遍

验收者使用隔离配置、独立锁和全新临时文件。记录构建、系统、文档换行、显示模式、字体、Tab 宽度和输入法。每条先逐键停顿，再连打。原文不确定时在独立副本插入 7 查落点。中途多出输入就保留现场，换新副本重做。对照应用只提供体验参考。

1. **标题与输入法**　从 `## 你好¶¶|` 逐个输入 7 个井号，再逐个退格到 1 个。输入空格、退格、再输入空格，行高和纵坐标都应保持不变。用拼音输入 wen 再取消，随后提交「标题」并保存。编辑中井号可见，回车确认后下一行是正文。另测 `# 1|2` 回车、撤销、重做、7，结果为 `# 1¶¶7|2`。
   从 `## 你好¶¶#|错位了¶¶` 补空格，移到「了」后按 ↓，确认上一行当场显示为一级标题。在空段组字、取消、上屏、撤销，上一行不应再变小。回到标题也应保持大字。另测同一标题内折行和空标题，均应保留草稿。
2. **任务项**　输入短横线和空格。分别粘贴和逐键输入 `[ ]`，应看到一对括号。直接写 7 仍为普通列表。按左、空格后才显示任务框。退格后落盘应为 `- 7`，光标在 7 前。对照打开已有空任务和菜单创建任务。
3. **引用粘贴 C3**　从 `> 1. 准备|¶> 2. 验收` 回车，粘贴 `- 甲¶- 乙`。结果为 `> 1. 准备¶> 2. 甲¶> 3. 乙|¶> 4. 验收`。撤销一次回空项，再次撤销回原文，重做两次再保存重开。
4. **缩进代码 A5**　同一原稿，回车、退格，额外敲四个半角空格，写「说明」，回车并粘贴上例列表。确认「说明」为代码，甲乙为准备的子列表，验收仍是第 2 项。换成三格时「说明」是正文。
5. **段落边界**　从 `- 列表¶¶|正文` 连按 Tab、Tab、Shift+Tab、左、右、退格。原文和光标复原。再从 `- 甲|¶- 乙` 回车、Tab、Shift+Tab、7，得到 `- 甲¶- 7|¶- 乙`。对原有空行另做对照。
6. **代码制表位**　在围栏中预置一个 Tab 后接 X、两个 Tab 后接 X、ab 加 Tab 后接 X。宽度 4 时 X 的零基列为 4、8、4，宽度 2 时为 2、4、4。点击空白两端，复制单个 Tab，保存后检查字符数。
7. **分隔线**　首次打开 `---¶¶title: 普通文字¶¶---¶¶后文`，搜索「普通文字」应在第 3 行，导出 HTML 后检查正文保留该段和两条分隔线。另用文首合法属性、BOM、CRLF 重做，核对实际行号。
8. **行内格式**　逐键输入 `9 **1**2`，左移三次再写 7。保存应得到 `9 **17**2`，2 在粗体外。另测删除线和反引号，分别检查符号半闭合和全部闭合时的落点。
   用 `` 前`ab`、`cd`后 `` 另起一段。光标移开时检查代码底色与顿号之间的空隙。依次点入 a 和 b、c 和 d 之间，输入 7 得到 `` 前`ab`、`c7d`后 ``，撤销后点走，间距应恢复。再加真实空格对照。
9. **链接**　从 `[中|](文(一).md)尾` 按 Tab、7，得到 `[中](文(一).md)7|尾`。撤销与重做后检查地址不变。用转义右括号和带标题的链接各复验一次。
10. **中文任务框**　在已有的 `- |` 后用中文输入法依次敲左方括号、空格、右方括号。自动配对时应显示 `- 【 】|`，保存核对没有多余右括号。开启中文快捷输入时，在右括号外补空格得到未勾选的任务，立即退格保留外层圆点。关闭快捷输入时保留全角原文。
11. **行末导航**　打开只有数字 9 和一个半角空格的文件，按 ⌘→（其他平台按 End）再写 7，保存得到 `9 7`。以从行首两次右移再写 7 为对照。另一份在首行行尾留两个空格，光标先放在末行，点击首行文字右侧后写 7，核对两个空格都在 7 之前。
12. **引用里的标题**　在空行粘贴半角 `>`，按空格，键入 `# 6`。编辑中仍看得到井号，回车或移到另一段时放大。回车后输入 7，回车两次再写 8，得到 `> # 6¶>¶> 7¶¶8`。从 `> > 6|` 回车两次再写 8，得到 `> > 6¶>¶> 8`。从 `> 旧文¶>¶> |` 回车写 8，保留手写的空引用行。
13. **只粘贴开围栏**　在可编辑预览的 `|¶¶后文` 首行粘贴三个反引号和 j，按 Esc，点击后文末尾写 7。闭合行应在后文之前，「后文7」为正文。再用 `~~~js` 验证一次，粘贴后立即撤销应还原初稿。用已经有闭合行的文档检查没有重复补齐。
14. **分隔线的两种入口**　空文档输入 9，回车，输入两个短横线。记录其纵向位置，补到四个、退格至三个、再退至两个、重新补第三个，观察每一步。回车写 7，保存为 `9¶¶---¶¶7`。另打开 `前文¶¶---¶¶后文`，记下后文位置，单击横线中央，确认整条选中，按 Esc 到符号末尾，补第四个、退格，再点回后文末尾。后文应留在原位，输入 7 确认落点。 再按 ↑，确认整条选中。直接打 7 会替换横线，撤销恢复整线选择。另粘贴原样的 `---`，只收起选择，不增加文字历史。
15. **样式与选区**　在第 8 条中加测单星号和行内代码。移回内部插入 7 再按 Tab，只有 17 带样式，9 和 2 保持正文。另起空稿键入 1、回车、2，按两次全选。第一次选中当前段 2，第二次覆盖整篇。
16. **列表里的标题和说明段**　从 `- 甲|` 回车、退格，键入 `# 标题`，井号可见，光标保持在正文行。按回车确认标题，输入 3、回车、4。两段都与甲的正文对齐。再回车两次，输入 5，保存重开应得到 `- 甲¶¶  # 标题¶¶  3¶¶  4¶¶- 5`。撤销、重做新增圆点后核对层级。对照首段 `- # 标题|`，一次回车应新增同级项。

每次记录「用例、构建、初始文件、按键、首次异常步骤、预期与实测、保存文件、重开结果、证据路径、验收人」。丢字、串段、错位写入、撤销不还原或导出丢正文应阻止放行。显示时机差异单列，明确约定再写自动断言。修复时先让旧版在最短序列失败，再在新版本复跑同组、快检和 `cargo xtask test`。
