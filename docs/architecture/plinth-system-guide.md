# Plinth 编辑内核与渲染架构指南

> 类型：架构蓝图（长期维护）

本文面向核心开发者、架构评审者与扩展作者，系统阐述 **Plinth** 富文本编辑器内核与原生渲染管线的设计哲学、文档模型、增量机制、坐标映射、会话协议与明确边界。

> 阅读本文前建议对照产品边界总览 [`PRODUCT.zh-CN.md`](../../PRODUCT.zh-CN.md) 与行为回归契约 [`richtext-matrix.md`](../specs/richtext-matrix.md)。本文只描述长期架构与不变量，不承载阶段排期。

---

## 1. 引言与架构定位（Introduction）

Plinth 的产品定位是**本地优先、Rust 原生渲染的 Markdown 写作与个人知识工作区**。在桌面富文本与笔记软件谱系中，Plinth 处于**「实时预览 Markdown（Live Preview Markdown）」**这一工程赛道，其最核心的架构抉择可以概括为一句话：

> **以纯文本 `Rope` 为唯一事实来源，以实时派生的块树驱动真实容器排版，以纯 Rust CPU 光栅化（不嵌 WebView）直出屏幕。**

行业内解决「所见即所得写作」通常存在两条经典路线，各自带着沉重的结构税：

1. **行缓冲 + 样式装饰路线**（如在代码编辑器行缓冲上叠加隐藏标记装饰）：磁盘写回天然无损，但按单行堆叠模拟引用嵌套列表、列表嵌套表格等盒状结构时，段距、边框与行高高度耦合，深层嵌套极易出现布局错位与塌陷。
2. **块级结构树 + 反解析写出路线**（如将编辑态真相彻底转为块树 AST，保存时再序列化回 Markdown）：盒模型嵌套自然、拖拽手感好，但任何一次保存都必须依赖「局部块切分 + 语法风格保留提示 + 上下文边界消歧 + 反向序列化器」来尽量还原未改动段落的原始格式，且往往需要向 `.md` 写入 `U+200B` 零宽空格等不可见标记以弥合纯文本表达力缺口。

**Plinth 选择了第三条复合路线**：

- **存储真相不妥协**：编辑态与落盘态永远共享同一份底层 `Rope`（UTF-8 原文字节与字符序列），所有操作最终都编译为对 `Rope` 的原子 `Transaction`。未修改的字节、换行符风格（LF / CRLF / CR）、列表符号偏好与多余空行**天然 100% 原样保留**。
- **渲染视图不凑合**：后台与同步解析器将源码实时构建为规范的块级结构树 `Markdown`（含 `SourceMap` 双向偏移锚点），交由 `plinth-typeset` 按真实容器盒子递归排版，从根上避免按行模拟盒状容器导致的布局错位。
- **代价与对策显式化**：该路线的真正工程难点集中在两处——**编辑中间态的抗抖动隔离**（输入半截符号时不把后文吞没或塌陷），以及**原文偏移 ↔ 显示偏移 ↔ 屏幕像素的精确双向桥接**。Plinth 的整个编辑内核正是围绕这两件事构建的。

### 1.1 分层架构与单向依赖

Plinth 在 Rust Workspace 内通过严格的 Crate 边界防止界面胶水反向污染编辑内核，所有层级严格遵守 `unsafe_code = "deny"`：

```mermaid
flowchart TD
    Core["plinth-core\nRope · Transaction · History · Selection · Attribution"]
    Markdown["plinth-markdown (Zero Internal Deps)\nMarkdown Parser · SourceMap · incremental · reveal · transient · blocks · properties · delims"]
    Typeset["plinth-typeset\nLaidBlock · Item · Memo · Math/Mermaid/Table Layout · ImageMetrics"]
    Richtext["plinth-richtext\nmapping · decorations · layout::Laid · session::LiveState · selection · table · commands · input_rules · clipboard"]
    Preview["plinth-preview\nImages · SVG · PDF · docx · xlsx · epub · JSON"]
    Render["plinth-render & plinth-cpui\nCPU Rasterizer (swash/zeno) · IOSurface · Flexbox UI (taffy)"]
    App["plinth-app (Desktop) & plinth-web (wasm32)"]
    Cli["plinth-cli (Zero GUI)\nplinth-core + plinth-config + plinth-preview + plinth-theme"]

    Markdown --> Typeset
    Markdown --> Richtext
    Markdown --> Preview
    Core --> Richtext
    Typeset --> Richtext
    Richtext --> Render
    Render --> App
    Richtext --> App
    Preview --> App
    Core --> Cli
    Preview --> Cli
```

| Crate | 核心职责 | 硬性依赖红线 |
| :--- | :--- | :--- |
| `plinth-core` | 字符坐标文本内核：`EditBuffer`、`Change`、`Transaction`、`History`、`Selection`、`LineEnding`、词级 `diff`、AI 归属范围计算 | 仅依赖纯文本与算法库，零解析器/GUI 依赖 |
| `plinth-markdown` | 纯 Markdown 解析内核：`pulldown-cmark` 扩展解析、`SourceMap`/`BlankRows`、`reparse_local` 增量解析、`reveal` 显隐、`transient` 中间态隔离、`delims` / `math_source` LaTeX 定界符与表格公式保护、`blocks` 单元重排、`properties` YAML 局部 patch（支持 `PanelLabels` 注入）、`cells`/`enter`/`words`/`note_links` | **零内部 workspace crate 依赖**，零图片/PDF/GUI/i18n 依赖，可直接无头单测 |
| `plinth-typeset` | 位置无关块级排版引擎：产出逻辑像素 `LaidBlock` 与绘制原语 `Item`，内置 `Memo` 排版缓存、Mermaid/公式/表格布局，以及仅含尺寸与状态的 `ImageMetrics` / `ImageStatus` 查询抽象 | 不依赖 `plinth-preview`、窗口系统与文件 I/O |
| `plinth-richtext` | **富文本编辑内核**：`mapping` 坐标桥、`decorations` 非侵入式装饰、`layout::Laid` 整篇缓存几何、`session::LiveState` 会话导航、`selection` 指针选区、`table` 表格几何/拖拽/单元格夹紧、`commands` 纯命令规划、`input_rules` 输入规则、`clipboard` | **不依赖 `plinth-preview`、窗口系统（`winit`）与顶层 `App`**，支持纯无头测试、独立示例与 `wasm32` |
| `plinth-preview` | 多格式与多媒体解码/导出层：基于 `plinth-markdown` 向上重导出 Markdown 内核，并提供图片、SVG、PDF、Word（`docx`）、Excel/CSV、EPUB 与交互式 JSON 预览 | 不依赖编辑器会话与 GUI 框架 |
| `plinth-render` / `plinth-cpui` | `swash`/`zeno` 字形与矢量光栅化、`IOSurface`/帧呈现；基于 `taffy` 的声明式 Flexbox 界面、命中测试与浮层控件 | 不侵入 Markdown 解析与文档事务逻辑 |
| `plinth-app` / `plinth-web` | 桌面应用外壳（`winit` + IME + 剪贴板 + 工作区视图，含 `ImagePool` / `PanelLabels` 具体实现）与浏览器 `wasm32` 离屏交互入口（`WebApp`） | 通过声明式指令/状态桥调用 `plinth-richtext`，逐层收口交互胶水 |
| `plinth-cli` | 面向外部 AI Agent 与脚本的无界面工作区 CLI（乐观锁 `--expect-rev`、写锁、`--dry-run`、归属统计） | **严格零 GUI 依赖**（不引入 `plinth-render`/`winit`） |

---

## 2. 文档模型（Document Model）

### 2.1 唯一事实来源：`Rope` 与原子事务

`plinth-core` 底层使用 `ropey::Rope`（通过 `cr_lines` 特性严格限定**只把 `LF`、`CRLF`、`CR` 识别为换行符**），避免默认 `unicode_lines` 将 `\u{000C}`（分页符 FF）、`\u{000B}`（VT）、`\u{2028}`/`\u{2029}` 误拆成多行，从而确保行号永远与 Git、`grep` 及编译器保持一致。

文档模型遵守三条铁律：

1. **所有改写走 `Transaction`**：每次用户输入、格式化、输入规则触发、属性面板修改或块拖拽重排，都必须生成一个或多个原子 `Change` 打包进 `Transaction` 进入 `History`。
2. **保存即写回原文**：磁盘保存直接序列化 `Rope` 字节流，绝不把派生块树 `Markdown` 反向序列化覆写回 `.md`。
3. **跨平台行尾原生保真**：在 `CRLF` 文档中，回车、硬换行（`  \n` / `  \r\n`）、表格加行、输入规则与跨块粘贴均遵循文档原生 `LineEnding`，绝不混入孤立 `\n`。

### 2.2 派生块树与源码锚定：`Markdown` 与 `SourceMap`

`plinth-markdown` 使用 `pulldown-cmark`（开启表格、任务列表、删除线、脚注、`> [!NOTE]` 提示块、`[[WikiLink]]` 与数学定界符等扩展）配合 [`delims.rs`](../../crates/plinth-markdown/src/delims.rs) 与 [`math_source.rs`](../../crates/plinth-markdown/src/math_source.rs) 的等长原地保护（支持 `\(…\)`、`\[…\]`、7 类独立数学环境与表格内含 `|` 公式的完整解析且保持所有 UTF-8 字节偏移不变），产出不可变派生快照 [`Markdown`](../../crates/plinth-markdown/src/types.rs#L35-L66)：

```rust
// 核心结构概念示意（对应 crates/plinth-markdown/src/types.rs）
pub struct Markdown {
    pub blocks: Vec<Block>,                       // 顶层块（脚注定义移至末尾）
    pub hashes: Vec<u64>,                         // 顶层块内容哈希，驱动排版结果零成本复用
    pub lines: Vec<usize>,                        // 顶层块起始行号，驱动分栏对齐
    pub blank_rows: BlankRows,                    // 块间折叠分隔行与空行字节偏移索引
    pub properties: Option<(usize, Vec<Field>)>,  // 结构化 YAML 属性头（正文起始偏移 + 字段列表）
    pub ranges: Vec<Range<usize>>,                // 各顶层块在原文中的 UTF-8 字节范围
    pub leaves: Vec<LeafRange>,                   // 互不重叠的叶子块（段落/标题/表格/代码/公式/HTML/分隔线）
    pub len: usize,                               // 解析快照对应的原文字节总长
    pub has_link_defs: bool,                      // 是否存在非脚注 [id]: url 定义
    pub link_def_ranges: Vec<Range<usize>>,       // 引用定义所在行范围，用于精确判断是否可局部增量解析
    pub has_toc: bool,                            // 是否存在已展开的 [TOC]
}
```

解析过程中的关键工程设计：

- **显式嵌套上限（`MAX_NESTING = 100`）**：参照 `markdown-it` 默认阈值，对引用、列表、脚注与 `<details>` 容器施加深度上限。恶意或极端深层嵌套 `> > > ...` 不会在递归解析、释放或排版时触发栈溢出，超限层级内容直接收容进当前最深容器照常显示。
- **双端定位索引**：每个 [`Inline`](../../crates/plinth-markdown/src/types.rs) 持有相对其所属顶层块的 `source` 起点和 [`SourceMap`](../../crates/plinth-markdown/src/source_map.rs#L280)，将渲染字符序列里的每一个可见字符（含 `IMAGE_MARK` `\u{FFFC}` 占位符）反向锚定到 `.md` 原文 UTF-8 字节区间。

### 2.3 行内源码与原地显隐边界（Inline Reveal Boundary）

与将行内富文本拆成嵌套树状 Marks 的传统编辑器不同，Plinth 把**块/叶子之间的边界作为「结构排版」与「行内源码」的接缝**——块级负责真实容器排版，而叶子块内部的行内内容**本身就是 `Rope` 上的连续原始 Markdown 字符**。

阅读态与编辑态在同一视图内无缝切换的核心机制位于 [`reveal.rs`](../../crates/plinth-markdown/src/reveal.rs)：

1. **非焦点态隐藏定界符**：除光标当前所在的叶子块（[`LiveLeaf`](../../crates/plinth-richtext/src/mapping.rs#L20)）之外，其余段落、标题均以完整排版样式呈现，语法定界符（`**`、`*`、`~~`、`==`、`[text](url)` 的括号与链接目标、`[[` `]]`、`` ` ``、`$…$`/`\(…\)`）隐藏，不扰乱阅读视线。
2. **接触即显隐（`reveal` / `reveal_blocks`）**：当光标进入或贴边某一元素时（如 `**bold**` 或 `[[笔记]]`），`reveal` 仅针对当前叶子块的最新原文切片实时重算显示流，只把**当前被接触元素**的定界符以次要色原地展开（同段其余元素继续保持隐藏）。这一步完全在内存中生成临时显示流与 `SourceMap`，**零文件改动、零撤销记录**。
3. **表格单元格独立显隐（`reveal_table_cell`）**：单元格聚焦时借助虚拟安全前缀 `"x "` 强制按行内流解析并剥离前缀偏移，从而在保持格首字面 `#`、`- [ ]` 文本不被误当成块结构的同时，完整支持格内粗体、代码、链接与数学公式的原地显隐与映射。
4. **选区跨隐藏标记保护（`include_hidden_paragraph_markers` & `plan_repair_emphasis`）**：用户拖拽或键盘选区完整包住一个已隐藏定界符的元素并执行删除/剪切时，自动将两侧隐藏定界符一并纳入选区；跨块删除若只截断了半边 `**`/`~~`/`==`/`$`，规划器自动修复或补齐闭合，杜绝留下残缺符号。

### 2.4 编辑中间态语法隔离（Transient Syntax Isolation）

Pure Markdown 真值模型最经典的用户痛点是「打字打到一半时排版地震」：比如刚在文章开头输入 ```` ``` ```` 或 `$$` 准备写一段代码/公式，还没敲闭合围栏，整篇下文瞬间全变成代码块、引用/列表全塌、滚动条狂跳。

Plinth 通过 [`transient.rs`](../../crates/plinth-markdown/src/transient.rs) 与输入保护规则构筑两道防线：

1. **未闭合围栏与独立 `$$` 局部切断（`split_transient_chunks`）**：扫描源码发现顶层存在未闭合 ```` ``` ```` / `~~~` 或跨空行未配对 `$$` 时，在空行后的首条非空行处将其切断，未闭合区域降级为 `Chunk::Literal` 逐字段落，后方正文继续走 `Chunk::Parse` 正常渲染，直到用户输入闭合定界符后无缝合拢。
2. **实时态 Setext 畸变屏蔽**：按行为契约 B-10，在实时编辑态下输入单个 `-`、`=` 或列表项内的 `---`/`===` 不得把上一行文本瞬间吸成硕大的 Setext H1/H2 标题，彻底消除文字字号跳变闪屏。

---

## 3. 增量解析、块级保真与结构化元数据

### 3.1 局部增量重解析与顶层列表项粒度

用户每敲一个字都全量跑一次全文 `parse` 会在长文档场景下拖慢主线程与后台同步。[`incremental.rs`](../../crates/plinth-markdown/src/incremental.rs) 提供 [`reparse_local`](../../crates/plinth-markdown/src/incremental.rs#L721)（及有界版本 `reparse_local_bounded` / `reparse_local_in_place`），遵循一条**数学级硬不变量**：

> **在任意编辑序列下，只要 `reparse_local` 返回 `Some(Markdown)`，其每一个字段（`blocks`、`hashes`、`ranges`、`leaves`、`lines`、`blank_rows`、`has_link_defs`、`link_def_ranges`、`has_toc`、`len`）必须与从头调用全文 `parse` 的结果逐字段完全等价。**

其工作流如下：

1. **安全窗口定位**：按 `old_edit` 在 `doc.ranges[..main]` 中二分定位受影响的顶层块区间 `b0..b1`，并向外扩展至两侧存在完整空行隔离的安全边界。
2. **跨块全局语法守卫（Safe Fallback）**：以下情形主动放弃局部拼接并返回 `None`，安全交由全文 `parse`：
   - 编辑落入 YAML 属性头或文末脚注定义区；
   - 局部切片或边界块涉及 `[^` 脚注、`]:` 链接引用定义、`<` HTML 块、`[TOC]` 目录、`` ``` `` / `~~~` / `$$` 跨边界围栏，或编辑前后代码块/公式块/分割线边界态发生变化；
   - `continues_or_merges_list` 检测到首行可能与前一块列表合并或缩进续接。
3. **列表项级细粒度演进方向**：CommonMark 中真正不存在外层容器行前缀、天然可作为独立切分单元的层级有两类——**顶层非列表块**与**顶层列表的每个顶层列表项**。将该结构特性引入长列表增量边界后，数百条目的超长清单或大纲文档在局部输入时同样可维持 $O(\text{单条列表项})$ 的解析与重排成本。

### 3.2 块间折叠分隔行（BlankRows）

为了让纯文本里的空行习惯与现代写作器的整洁视觉兼顾，Plinth 将相邻块之间的一条普通空行通过 `BlankRows` 折叠为可控的版面段距（`collapsed_separator_before` / `collapsed_separator_at`）。只有连续多条空行或特定编辑态才显露为可编辑空行槽位（`BlankGaps`）；与此同时，连续按 `Enter` 创建多空行后执行等次数 `Backspace` 必须精确还原，绝不残留「幽灵分隔行」。

### 3.3 块级原子重排与块边界消歧（Boundary Disambiguation）

Plinth 支持左侧 6 点手柄拖拽重排顶层块或携带嵌套子项的列表项，以及边缘框选批量复制/剪切/删除（[`blocks.rs`](../../crates/plinth-markdown/src/blocks.rs)）。即便底层直接改写 `Rope`，只要移动/删除跨越了原有块上下文边界，就必须面对与块树编辑器完全相同的 CommonMark **块边界消歧** 挑战：

1. **分隔线升顶消歧**：若无 YAML Frontmatter 的文档删去顶部块或将 `---` 拖至第 1 行，且后文另有 `---`，裸 `---` 会瞬间被解析器当成 YAML 头围栏吞噬整篇正文。此类操作在落盘拼接前必须将落首的 `---` 自动消歧改写为 `----`。
2. **未闭合围栏边界闭合**：当目标落点紧邻前方一个未闭合的 ```` ``` ```` / `~~~` / `$$` 时，若直接拼接新块会被吞进代码块正文；拼接守卫应先补全匹配闭合围栏再插入。
3. **延迟续行与跨容器归一化**：把带延迟续行（如 `> foo\n===`）或混合缩进的子块移入顶层或异构列表时，需按 `adapt_unit_text` 重新计算缩进列宽与列表前缀（保留 `*`/`-`/`1.` 与任务勾选 `[x]` 状态），并拦截孤立 `===`/`---` 意外退化为 Setext 标题。
4. **严格局部拼接（Strict Local Splice）**：删块或拖块时，清理切口处多余空行只能局限于切口范围本身，**绝不扫描并改写未触碰代码块或远处段落里的连续空行**，且严格继承源文档 `LineEnding`。

### 3.4 结构化 YAML 属性头（Partial-Patch Frontmatter）

[`properties.rs`](../../crates/plinth-markdown/src/properties.rs) 将文档顶部的有效 YAML Frontmatter 解析为独立的 `Header` 与嵌套 `YamlNode`（支持文本、数字、日期、布尔复选框、URL、`[[WikiLink]]`、单选/多选标签、嵌套映射与对象数组）；本地化面板文案通过 [`PanelLabels`](../../crates/plinth-markdown/src/properties/panel.rs) 从应用层注入，不将 i18n 耦合进解析内核。其核心设计准则为：

- **解析校验 + 局部原位 Patch**：`serde_yaml` 仅做结构校验与键值定位，任何单字段值修改、键重命名、容器增删或流式（Flow）↔ 块状（Block）切换只精确替换目标字符切片，保留其余所有字段的键序、缩进习惯、引号风格与 YAML 注释。
- **源码模式容错与安全全选**：提供字段视图 ↔ 原生 YAML 源码视图双态切换，源码校验失败时保留草稿并高亮报错，不强制覆写磁盘；正文区 `⌘A`（`plan_select_all`）先选当前块再选正文（`body_start` 之后），绝不误把隐藏属性头选入删除。
- **无损转换提示与代码块互转边界**：支持在切换属性类型时预判哪些目标类型可不丢数据无损直转，并保持 YAML 条目与正文 `yaml` 代码块间无污染的结构化转换能力。

---

## 4. 坐标系统与位置映射（Coordinates & Position Mapping）

富文本内核同时与四套坐标打交道，**禁止用无区分的裸 `usize` 在模块边界长期透传**是避免中文和 Emoji 越界 Panic 的头号工程准则：

| 坐标系 | 主责 Crate / 边界 | 单位与语义 | 典型用途 |
| :--- | :--- | :--- | :--- |
| **字符坐标（Char）** | `plinth-core` | Unicode 标量（`char`）索引 | `Selection`、`EditBuffer`、`Change`、`History` 撤销点 |
| **源码字节坐标（Byte）** | `plinth-markdown`、`plinth-richtext`、`.plinth/attribution/`、`plinth-cli` | 原文 UTF-8 字节偏移 | `Markdown::ranges`、`LeafRange`、`SourceMap`、`LiveLeaf`、`Decoration`、`AiAttribution` |
| **显示字符与几何坐标（Visual / Point）** | `plinth-typeset`、`plinth-richtext::layout` | 隐藏语法后的显示 `char` 下标 & 逻辑像素 `(x, y)` | `Laid::source_at` ↔ `Laid::caret_point`、`Laid::point_of`、表格列宽与横向滚动 |
| **宿主编码坐标（UTF-16）** | 仅 `plinth-web` Web 边界 | UTF-16 code unit 偏移 | 与浏览器 JS 字符串及 Web IME 事件交换偏移时在入口即刻完成互转 |

### 4.1 位置映射：`ChangeMap`、`Assoc` 与 `SourceBridge`

1. **增量位置重锚（[`mapping.rs`](../../crates/plinth-richtext/src/mapping.rs)）**：借鉴 CodeMirror 6 `ChangeDesc` 模型，[`ChangeMap`](../../crates/plinth-richtext/src/mapping.rs#L83) 记录升序不重叠原子变更 `(old_start, old_len, new_len)`，[`ChangeSeq`](../../crates/plinth-richtext/src/mapping.rs#L195) 组合多步事务。任何附着在旧原文上的位置或装饰通过 `map_pos(pos, Assoc)` 迁移到新文本——`Assoc::Before` 停在插入左侧，`Assoc::After` 随插入后推。
2. **后台追平与零漂移（`SourceBridge`）**：`pulldown-cmark` 后台异步解析尚未追上最新击键版本时，`SourceBridge` 持有自快照版本 `parsed_rev` 到当前编辑版本之间的累计 `ChangeSeq`，在每一帧实时把最新光标位置反映射回旧快照用于临时定位，同时 `Laid` 中的 `Item::shift_source` 同步平移兄弟绘制项偏移，保证快速打字期间**视口与滚动零抖动**。

### 4.2 可见光标、折行归属与 CJK/Emoji 不变量

[`session.rs`](../../crates/plinth-richtext/src/session.rs) 与 [`layout/query.rs`](../../crates/plinth-richtext/src/layout/query.rs) 共同维护四项导航不变量：

- **跳过不可见区域（[`visible_position`](../../crates/plinth-richtext/src/session.rs#L502)）**：左右方向键自动跨越被折叠的分隔行与未显露的语法前缀，绝不卡死在 0 宽度字符上，亦不在文档开头发生下溢。
- **软折行行尾归属（[`row_affinity`](../../crates/plinth-richtext/src/session.rs#L579) & `upstream_line_end`）**：同一字符偏移在软折行边界既可以是上一显示行末尾，也可以是下一显示行行首。`LiveState` 显式追踪归属标志，保证按 `End` / `⌘→` 后光标留在当前显示行末尾而非跳到下一行行首，且 `hit_test` ↔ `caret_point` 往返误差小于半个字符宽。
- **竖直导航目标横坐标（[`vertical_move_target`](../../crates/plinth-richtext/src/session.rs#L593)）**：上下移动（含经过空行或短行）记忆 `NavMemory.goal` 目标列像素坐标，离开竖直导航序列后立即清除。
- **字素簇与多字节免疫**：所有鼠标命中（`hit_content`）、左右移动与 `Backspace` / `Delete` 均基于 `unicode-segmentation` 字素簇（Grapheme Cluster）步进——诸如 `👨‍👩‍👧‍👦`（ZWJ 家庭 Emoji）等复合字素与中文汉字永远作为完整原子单元处理，绝不在字节或码点中间切裂。

---

## 5. 排版、非侵入式装饰与原生渲染

### 5.1 增量块级排版与帧预算（`Laid`）

[`Laid::build`](../../crates/plinth-richtext/src/layout.rs#L112) 是连接「解析结构」与「屏幕像素」的调度中心，承担四项关键优化以保障数万字文档的 60/120Hz 跟手度：

1. **顶层块内容哈希复用（`reuse`）**：未变动且非当前实时编辑焦点的顶层块直接按 `(hash, Arc<LaidBlock>)` O(1) 复用上一帧结果；仅当主题样式、排版宽度 `width`、字号 `base` 或实时焦点叶子块 `LiveKey` 变化时重排受影响块。
2. **邻域视口裁剪与渐进帧预算（`Near` & `LAYOUT_BUDGET`）**：超长文档首次加载或全局调宽时，优先排好视口附近的窗口块（`NEAR_BLOCKS`）并在单帧时间预算 `LAYOUT_BUDGET` 内渐进补齐远端块；超出 `SHED_BLOCKS` 阈值的远端块按需回收绘制项缓存仅保留几何占位，控制峰值内存。
3. **表格横向独立视口（`hscroll`）**：超宽表格支持内置横向滚动条与独立 `hscroll` 状态延续，`Laid::follow_caret` 在格内向右输入或 `Tab` 跳格时自动触发平滑横向跟随。
4. **排版与多媒体解码解耦（`ImageMetrics`）**：`plinth-typeset` 与 `plinth-richtext` 仅通过只读 `ImageMetrics` / `ImageStatus` 接口查询图片尺寸与加载态，不直接依赖解码后端；图片、SVG、PDF、Word（`docx`）、Excel/CSV 表格、EPUB 与 JSON 预览的解码和像素缓存留在 `plinth-preview` / `plinth-app` 层并遵循只读局部刷新模型。

### 5.2 非侵入式装饰层（`DecorationSet`）

借鉴 CodeMirror 6 `Decoration` / `RangeSet` 体系，[`decorations.rs`](../../crates/plinth-richtext/src/decorations.rs) 将一切**不属于文件持久内容、但需要叠加在正文之上**的视图元素彻底从 `.md` 文本和撤销栈剥离：

| 装饰层（`DecorationLayer`） | 形态（`DecorationKind`） | 典型场景 |
| :--- | :--- | :--- |
| `Search` | `Mark(Background)` | `⌘F` 页内查找与当前高亮匹配 |
| `Diagnostic` | `Mark(DashedUnderline)` | 断链 `[[WikiLink]]` 与语法提示 |
| `Annotation` | `Mark(SolidUnderline)` + `BlockWidget` | 批注高亮与折叠审阅卡片 |
| `AiPreview` | `Mark(Strikethrough / Dimmed)` + `InlineWidget` + `BlockWidget` | AI 归属弱化显示（`.plinth/attribution/`）、行内幽灵文字、带 `WidgetAction` 按钮的修订建议条 |

每条 `Decoration` 持有稳定 `DecorationId`、UTF-8 字节范围及 `Assoc` 附着方向；文档持续编辑时直接通过 `ChangeMap` / `ChangeSeq` 自动迁徙偏移，`Laid` 的 `WidgetSlots` 自动在对应块上方或下方预留槽位高度并触发主区顺滑让位。

### 5.3 原生 CPU 光栅化与声明式 UI（`plinth-render` / `plinth-cpui`）

Plinth 不使用 Chromium/WebView，也不借助系统 Web 控件做文本排版：

- **自研光栅化管线（`plinth-render`）**：基于 `swash` 提取字形轮廓并渲染亚像素/灰度字形图集、使用 `zeno` 光栅化 SVG/公式矢量路径与圆角边框；macOS 上直接写入 `IOSurface` 零拷贝交由窗口合成器上屏。
- **跨平台真粗体与标点挤压**：字形度量与排版全链路可控，能够原生实现中文标点挤压、中西文自动间距、真粗体回退与像素级精确的 IME `preedit` 组合下划线及候选框跟随锚点。
- **声明式面板层（`plinth-cpui`）**：使用 `taffy` Flexbox 引擎计算工具栏、卡片主页、属性胶囊、弹出菜单与侧边栏布局，复用快照并保持与编辑器内容区同一套命中测试坐标系。

---

## 6. 编辑会话、无副作用命令与浮层协议

### 6.1 无头状态机（Headless Session）

[`LiveState<D>`](../../crates/plinth-richtext/src/session.rs#L68) 通过泛型文档 ID `D` 完全与宿主应用的窗口生命周期解耦，集中管理三组最小正交状态：

1. `editing` / `followed` / `layout_caret`（`DocCursor<D>`）：当前进入实时编辑态的文档、排版锚点与滚动追踪锚点；
2. `nav`（`NavMemory`）：竖直移动 `goal`、折行行尾归属 `upstream_line_end` 与当帧单击抑制 `pending_click_anchor`；
3. `transient`（`EditTransient<D>`）：互斥瞬态枚举——要么是刚生成的「可收回空段（`EmptyParagraph`）」，要么是「表格工具刚改动的版本（`TableEdit`）」。

> **视图与状态生命周期分离原则**：编辑器状态（光标、选区、撤销栈、已完成的装饰与后台解析快照）应当可独立于当前屏幕绘制视图 `Laid` 存在。切换文件、挂载/卸载搜索右侧即时预览、分屏多视图、甚至未来支持的多文档卡片流，都应当在不丢失会话状态的前提下廉价挂载或卸载视图。

### 6.2 纯函数命令规划器与两段式输入规则

[`commands.rs`](../../crates/plinth-richtext/src/commands.rs) 与 [`input_rules.rs`](../../crates/plinth-richtext/src/input_rules.rs) 全部采用 **Pure Planner（纯规划器）** 模式：

```text
只读输入 (&Rope, &Markdown, Selection, LiveKeyModifiers)
   │
   ▼  plinth_richtext::commands / input_rules（零副作用、可纯 Rust 单测）
纯数据计划 (EditPlan / EnterPlan / InputRulePlan / BackspaceAction / DeleteAction)
   │
   ▼  宿主应用唯一入口执行事务 & 推进 LiveState
Rope::apply(Transaction) + History::push + 局部重解析触发
```

重点模式包括：

- **平台无关按键语义路由（`route_live_key`）**：将快捷键先抽象为 `LiveKeyAction`（`LineEdge`、`LeaveFenced`、`LeaveTable`、`TabOrListShift`、`SpaceRule`、`FenceChar` 等），隔离 `winit` 与浏览器 DOM 按键差异。
- **两段式可单步撤销输入规则（[`InputRulePlan`](../../crates/plinth-richtext/src/input_rules.rs#L22)）**：块前缀（`# `、`- `、`1. `、`> `、`---`、全角 `＃`/`＞`/`1、`、`| A | B |` + `Enter`、任务语法 `[] `、闭合围栏 ```` ``` ````/`~~~`）先提交触发按键本身作为第 1 个撤销点，再紧随提交结构转换作为第 2 个撤销点。用户按第 1 次 `Undo` 还原为原始输入字符，按第 2 次 `Undo` 撤回触发字符；**IME `preedit` 组字态下输入规则严格静默**。

### 6.3 统一浮层所有权与导航键委托（Overlay Ownership & Key Delegation）

实时 Markdown 工作区同时存在多种交互浮层：`/` 斜杠菜单、`[[` 双链补全、`> [!` Callout 补全、代码块语言选择、表格行列手柄菜单、左侧 6 点块手柄菜单与 YAML 属性弹窗。为了避免宿主层的分散互斥检查与内部伪链接字符串，Plinth 确立以下核心浮层协议边界：

1. **单活跃所有权（Single-Owner Overlay）**：同一文档会话在任一时刻**最多只存在一个活跃的触发型或控件型浮层**。激活新触发器或控件自动收起前一个浮层，禁止多层弹窗竞态叠加。
2. **导航键委托（Key Delegation）而非抢夺焦点**：
   - 触发型浮层（如 `/`、`[[`、代码块语言筛选）弹出后，**键盘主焦点与光标始终留在正文中**，用户可继续连续打字或使用中文 IME 拼音筛选候选；
   - 浮层仅向内核声明委托接管有限导航键集合（如 `ArrowUp`、`ArrowDown`、`PageUp`/`PageDown`、`Enter`、`Tab`、`Escape`）；
   - **硬约束**：只要输入法处于 `preedit` 组字态，所有普通字符、空格与确认回车一律穿透给 IME / 文档正文，严禁浮层截胡。
3. **失焦保留触发标识，正文点击/切模式即销毁**：当需要子输入框的控件型浮层打开（导致主编辑器短暂失焦 `blur`）时，会话仍保留当前 `trigger_id` 以便将结果写回准确锚点；一旦用户点击文档其他位置、切换只读态或切换文件，立即销毁残留触发态。
4. **强类型 `ControlHandle` 替代魔法字符串**：行内/面板交互元素（属性标量编辑、布尔勾选、Callout 图标、代码块语言徽标、块手柄）通过强类型结构化句柄绑定原文路径与块标识，逐步淘汰 `\u{1}property:...` 等内部伪链接编码。

---

## 7. 工作区协作、质量契约与明确的设计边界

### 7.1 真实目录协同与无污染 AI 归属

1. **外部修改天然耐受**：Plinth 直接监控本地磁盘目录（`plinth-watch`），Git 切换分支、iCloud 同步或外部编辑器/IDE 改写 `.md` 后自动增量同步；配置与索引外置（参见 [`workspace-spec.md`](../specs/workspace-spec.md)）。
2. **无头 CLI 与 AI 归属联动**：外部 AI Agent 通过 `plinth-cli` 读取目录与大纲、携带 `--expect-rev` 乐观锁写入 `.md` 并在 `.plinth/attribution/` sidecar 记录区间归属（详见 [`plinth-ai-attribution.md`](./plinth-ai-attribution.md)）。正因为 Plinth 编辑内核本身使用 **UTF-8 原文字节坐标** 作为通用锚点，外部写入的 AI 归属区间无需经历“树结构映射”，即可直接映射进 `DecorationLayer::AiPreview` 以淡化对比度（`MarkStyle::Dimmed`）等方式无侵入地呈现在写作界面上。
3. **扩展接口自然对齐**：纯粹数据层面的 L0 声明式扩展（模板、`/` 片段、键位、主题、语言包）与 L1 子进程 JSON 插件（见 [`plinth-extension-system.md`](./plinth-extension-system.md)）均复用上述纯文本事务与装饰槽位协议接入编辑期，不打破单线程输入延迟。

### 7.2 质量契约与安全修改分层

Plinth 通过 [`richtext-matrix.md`](../specs/richtext-matrix.md) 将富文本编辑器的一切交互划分为两级契约，并建立 **M-1 ~ M-7** 全量回归矩阵，同时在 [`plinth-richtext`](../../crates/plinth-richtext/src/lib.rs) 内通过无窗口独立宿主示例（[`standalone_editor.rs`](../../crates/plinth-richtext/examples/standalone_editor.rs)）与集成契约测试（[`standalone_host.rs`](../../crates/plinth-richtext/tests/standalone_host.rs)）持续验证脱离应用层的编辑、导航、装饰与 IME 边界：

- **A 类（标准答案区）**：偏移换算、字节边界、字素簇完整性、无 `panic`、`reparse_local == parse` 逐字段等价、`Undo`/`Redo` 100% 闭环、`hit_test ↔ caret_point` 精度与最小 Diff 源码保真——任何违背均为明确缺陷，直接修复。
- **B 类（已锁定产品手感区，当前 B-01 ~ B-14）**：例如空列表/引用回车退层规则、表格 `Shift+Enter` 插入 `<br>` 与 `⌘⇧Enter` 跳出、光标接触即显隐（B-04）、两段式 `⌘A` 全选（B-13）、块手柄拖拽适配规则（B-14）等。**未经产品决策确认，绝不以“规范统一”为名擅自改坏既有手感。**

### 7.3 明确的设计边界（Architectural Non-Goals）

理解「明确不做什么」与理解「要做什么」同等重要。以下红线保障 Plinth 不在架构演化中偏离根本原则：

1. **绝不向 `.md` 写入 `U+200B`（ZWSP）等不可见占位字符**：块树编辑器常被迫往磁盘注入零宽空格来维持空段或空标题。Plinth 宁可借助内存会话里的 [`EditTransient::EmptyParagraph`](../../crates/plinth-richtext/src/session.rs#L44) 表现文末可收回空段，也绝不用隐形控制字符污染 Git diff、Markdown 互操作性与 AI 读取体验。
2. **绝不以块级 AST 取代 `Rope` 作为持久化真值**：反解析序列化写回虽适合纯树模型，却必然丧失对未改段落的字节级忠实度和原生 CRLF 保留，并破坏 AI 归属与 `plinth-cli` 的直接字节对齐。
3. **绝不嵌入 WebView / `contenteditable` 或通用脚本虚拟机**：输入法控制、毫秒级冷启动、内存足迹与渲染像素确定性全部压在纯 Rust 自绘栈上。
4. **绝不在编辑内核引入中心化数据库、实时 CRDT 状态机或特定个人方法论**：复杂协作与云锁不在 Plinth 的内核边界内；通用知识工作流优先通过标准 `.md`、YAML Frontmatter、双链索引与开放 CLI 生态解决。
