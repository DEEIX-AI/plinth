---
title: Markdown 全标签渲染与编辑手感自测总档
date: 2026-12-03
updated: 2026-12-03 12:05
draft: false
version: 1.0
tags:
  - markdown
  - 自测总档
  - editor-feel
  - QA
author:
  name: Plinth QA
  role: 编辑体验测试
aliases:
  - Markdown 自测清单
  - RichText Feel Test
---

# Markdown 全标签渲染与编辑手感自测总档

> [!NOTE] 使用说明
> 本文件用于一次性检验 Markdown 编辑器的**解析渲染完整度**、**样式排版美观度**与**实时编辑交互手感**。
> 建议自上而下阅读并直接在「[三、互动手感压测区](#三互动手感压测区)」敲字实操；同时观察左侧/右侧大纲（TOC）、属性面板、任务复选框与性能监控浮窗。

## 目录（TOC 块与页内锚点）

[TOC]

- 快速跳转：[一、块级元素](#一块级元素block-elements) ｜ [二、行内元素](#二行内元素inline-elements) ｜ [三、互动手感压测区](#三互动手感压测区) ｜ [文末脚注与引用定义](#文末脚注与引用定义)

---

## 一、块级元素（Block Elements）

### 1.1 标题（H1–H6 / Setext / 混合行内语法）

# 一级标题 H1（ATX 写法）
## 二级标题 H2（ATX 写法）
### 三级标题 H3（ATX 写法）
#### 四级标题 H4（ATX 写法）
##### 五级标题 H5（ATX 写法）
###### 六级标题 H6（ATX 写法）

Setext 一级标题（下方 `===`）
===========================

Setext 二级标题（下方 `---`）
---------------------------

#### 混合语法标题：**粗体**、`inline_code`、[链接](https://commonmark.org)、行内公式 $E=mc^2$ 与中文《书名号》混排

> [!TIP] 大纲联动自测点
> 确认上方所有标题均正确出现在大纲（TOC）面板中，且点击大纲条目能准确平滑滚动到对应标题行。

---

### 1.2 段落与换行

这是一个普通的中英文混排段落：在 CommonMark 与 GFM 规范中，连续文本构成一个段落；测试中文标点（“引号”、【方括号】、《书名号》、——破折号）与英文单词 `Plinth`、数字 `2026` 之间的字间距（CJK spacing）与折行视觉节奏。

这是**软换行**测试：下面这两行之间只有一次回车，按标准应合并为同一段（或视编辑器偏好折行）：
第一行软换行文本
第二行软换行文本

这是**硬换行**测试（行尾两个空格 `  `）：  
第一行末尾有两个空格，应当强制另起一行且保持在同一个段落间距内。  
这是反斜杠硬换行（行尾 `\`）：\
这一行前面使用了反斜杠 `\` 换行。

这是用**空行分隔**的两个独立段落，两段之间应呈现明显的段落间距。

---

### 1.3 列表（无序 / 有序 / 任务 / 多级嵌套 / 松散列表）

#### 无序列表（`-` / `*` / `+` 三种标记混用测试）

- 使用连字符 `-` 的第一项 
  - 1
    - 2
      - 3
        - 4
          - 4
* 使用星号 `*` 的第二项
+ 使用加号 `+` 的第三项

#### 有序列表（含非 `1` 起始与 `)` 分隔符）

1. 第一项：默认数字点号 `1.`
2. 第二项：验证连续编号与左侧对齐宽度
3. 第三项：测试中间插删一项后是否自动重编号

4. 非 `1` 起始有序列表（`5.` 开头）
5. 应显示为第 `6.` 项

1) 使用右括号 `1)` 的有序列表第一项
2) 使用右括号 `2)` 的有序列表第二项

#### 任务列表（Task List）

- [ ] 未完成的任务（点击左侧复选框应能直接切换状态并写回源码）
- [x] 已完成的任务（检查删除线或柔和降权样式是否自然）
- [ ] 包含行内样式的任务：**重要** `git status` [规范链接](https://github.github.com/gfm/)
  - [x] 子任务 A：已完成
  - [ ] 子任务 B：未完成
    - [ ] 三级嵌套子任务 C

#### 四级深度混合嵌套与松散列表（列表项内嵌段落、代码、引用、表格）

- 第 1 层无序列表：开启一个**松散列表项**

  这是同一列表项下的第二自然段，需要与上一行保持正确的缩进对齐。

  > 列表项内嵌套引用块：检查引用左竖线是否跟随列表缩进。

  ```rust
  // 列表项内嵌套围栏代码块
  fn nested_in_list() -> &'static str {
      "ok"
  }
  ```

  1. 第 2 层有序列表（在松散列表中）
     - 第 3 层无序列表
       - [ ] 第 4 层任务列表，内嵌紧凑子表：

         | 参数 | 说明 |
         | :--- | :--- |
         | `depth` | 嵌套层级 `4` |
         | `status` | 正常对齐 |

---

### 1.4 引用与提示框（Blockquotes & Callouts）

#### 普通引用与 3 层嵌套引用

> 一级引用文本，含 **粗体** 与 `行内代码`。
>
> > 二级嵌套引用：检查多层左边框叠加的视觉清晰度。
> >
> > > 三级嵌套引用：
> > > - 引用内嵌列表项 1
> > > - 引用内嵌列表项 2

#### 五种标准 Callout 提示框

> [!NOTE] NOTE 提示框
> 用于补充背景说明与常规上下文信息。

> [!TIP] TIP 技巧框
> 按 `Cmd + F` 或在侧边栏切换到搜索，可测试混合相关性排序。

> [!IMPORTANT] IMPORTANT 重要提示
> 修改跨文件协议前请先确认向后兼容性。

> [!WARNING] WARNING 警告框
> 未保存的临时草稿在强制退出后可能丢失。

> [!CAUTION] CAUTION 高危警告
> 此操作将不可逆地清空本地索引缓存。

#### 可折叠 Callout（`-` 默认折叠 / `+` 默认展开）

> [!NOTE]- 默认折叠的 Callout（点击标题栏应可展开/收起）
> 你已展开了默认折叠的内容，内部支持 `代码` 与 **加粗**。

> [!TIP]+ 默认展开的 Callout（点击标题栏可收起）
> 这段内容初始处于展开状态，再次点击可折叠。

---

### 1.5 代码块与图表块

#### 围栏代码块（`` ``` `` 与 `~~~`，多语言语法高亮）

```rust
use std::collections::HashMap;

/// Rust 语法高亮测试
#[derive(Debug, Clone)]
pub struct NoteMeta {
    pub title: String,
    pub tags: Vec<String>,
}

fn count_words(input: &str) -> usize {
    input.split_whitespace().count()
}
```

```typescript
interface SearchResult {
  file: string;
  score: number;
  matches: Array<{ line: number; text: string }>;
}

export async function queryDocs(term: string): Promise<SearchResult[]> {
  return term.trim() ? [] : [];
}
```

```python
def fibonacci(n: int) -> list[int]:
    a, b = 0, 1
    out = []
    for _ in range(n):
        out.append(a)
        a, b = b, a + b
    return out
```

```json
{
  "editor": "Plinth",
  "perfHud": true,
  "features": ["GFM", "Callouts", "LaTeX", "Mermaid"]
}
```

```diff
- let old_divider = p.separator.alpha(0.45);
+ let new_divider = p.separator.alpha(p.separator.a * 0.55);
```

~~~text
这是使用波浪线 `~~~` 包裹的纯文本围栏代码块（无高亮，测试关闭标记识别与复制按钮）。
~~~

#### 超长单行代码块（>180 字符无空格，测横向滚动 vs 折行与拖动选中）

```text
LONG_SINGLE_LINE_STRESS_TEST_0123456789_ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz_0123456789_ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz_END_MARKER_99999
```

#### 四空格缩进代码块

    fn indented_code_block() {
        println!("4 spaces indent");
    }

#### Mermaid 图表块（流程图 + 时序图）

```mermaid
flowchart LR
    A["用户输入查询"] --> B{"范围选择"}
    B -->|"文件名"| C["仅匹配文件名与路径"]
    B -->|"全文"| D["分层排序（笔记 > 文件名 > 标题 > 正文）"]
    C --> E["卡片分组渲染"]
    D --> E
```

```mermaid
sequenceDiagram
    participant U as 用户
    participant E as 编辑器视图
    participant P as 解析引擎
    U->>E: 输入 Markdown 语法
    E->>P: 增量重解析 AST
    P-->>E: 返回块布局与行内样式
    E-->>U: 实时更新渲染
```

---

### 1.6 表格（GFM Tables）

#### 标准对齐与单元格行内语法表

| 功能维度 | 语法写法示例 | 对齐方式 | 复杂度 / 备注 |
| :--- | :---: | ---: | :--- |
| **粗体与代码** | `**重点**` / `` `code` `` | 100% | 支持 `<br>` 换行：<br>第一行<br>第二行 |
| 链接与转义管道符 | [CommonMark](https://commonmark.org) \| `a \| b` | 99.5% | 测试单元格内的 `\|` 不拆列 |
| 行内数学公式 | $\sum_{i=1}^{n} x_i$ | $O(n \log n)$ | 检查单元格高度撑开后垂直居中 |
| 混合 ~~删除~~ 与 ==高亮== | `~~old~~` / `==new==` | 42 | 在末尾按 `Tab` 应跳到下一行或新建行 |

#### 8 列宽表格（测试横向滚动、单元格 `Tab` / `Shift+Tab` / 方向键切换）

| 列 1（编号） | 列 2（名称） | 列 3（状态） | 列 4（优先级） | 列 5（负责人） | 列 6（耗时 ms） | 列 7（路径示例） | 列 8（详细备注说明） |
| :--- | :--- | :---: | :---: | :--- | ---: | :--- | :--- |
| `#001` | 解析器 | 正常 | P0 | Core Team | 1.42 | `crates/plinth-editor/src/lib.rs` | 测试宽表格在窄窗口下的横向滚动条与表头对齐 |
| `#002` | 渲染器 | 正常 | P1 | UI Team | 2.85 | `crates/plinth-app/src/view.rs` | 测试单元格内文本自动截断或换行与鼠标点击定位 |

---

### 1.7 数学公式块（Block Math / LaTeX）

单行独立公式：

$$
\int_{-\infty}^{+\infty} e^{-x^2}\,dx = \sqrt{\pi}
$$

多行推导（`aligned` 环境）：

$$
\begin{aligned}
\nabla \times \vec{\mathbf{B}} -\, \frac{1}{c}\frac{\partial\vec{\mathbf{E}}}{\partial t} &= \frac{4\pi}{c}\vec{\mathbf{j}} \\
\nabla \cdot \vec{\mathbf{E}} &= 4\pi \rho
\end{aligned}
$$

分段函数（`cases`）与矩阵（`bmatrix`）：

$$
f(x) = \begin{cases}
x^2, & x \ge 0 \\
-x, & x < 0
\end{cases}
\qquad
A = \begin{bmatrix}
1 & 0 & a_{13} \\
0 & 1 & a_{23}
\end{bmatrix}
$$

容错测试块（故意写错的 LaTeX，验证错误提示清晰且编辑器不崩溃）：

$$
\frac{1}{
$$

---

### 1.8 分割线（Thematic Breaks）

上方使用 `---` 紧跟在**空行之后**，不应被误判为 Setext 二级标题；下方再分别测试 `***` 与 `___`：

***

___

> 自测提示：若想触发 Setext 二级标题，`---` 上方**不能有空行**；而紧跟在段落后的空行再输入 `---`，必须是水平分割线。

---

### 1.9 脚注（Footnotes）

这里引用一个标准单行脚注[^1]，以及一个包含多段落和代码的复杂脚注[^multi]。（点击脚注角标应能跳转到底部定义，悬停若支持预览则检查气泡位置。）

---

### 1.10 原生 HTML 块与注释

<details>
<summary>点击展开原生 HTML 折叠块（&lt;details&gt; / &lt;summary&gt;）</summary>

折叠块内部的文本段落，包含 **Markdown 加粗** 与 `inline_code`。

</details>

<!-- 这是一段 HTML 注释：在阅读/实时渲染模式下应不可见，但在源码模式保留 -->

<div align="center">
  <strong>原生 HTML 居中区块测试（&lt;div align="center"&gt;）</strong>
</div>

---

### 1.11 定义列表（Definition Lists，部分方言支持）

Markdown
: 一种轻量级标记语言，支持用纯文本语法排版富文本文档。

即时渲染（Live Preview）
: 光标所在块展开源码标记，离开后恢复排版效果的混合编辑模式。

---

## 二、行内元素（Inline Elements）

### 2.1 文本强调与修饰

- **标准强调**：**星号粗体**、__双下划线粗体__、*星号斜体*、_单下划线斜体_、***粗斜体***
- **交叉嵌套**：**外层粗体里嵌套 *斜体*、~~删除线~~ 与 `行内代码`**
- **扩展修饰**：~~删除线文本~~、==荧光高亮文本==、<u>HTML 下划线</u>、上标 E = mc^2^ / E = mc<sup>2</sup>、下标 H~2~O / H<sub>2</sub>O
- **中文标点与无空格边界压测（重点检查 CommonMark 歧义）**：
  - **《女人啊》**MV 拉片总档
  - *“中文引号紧贴斜体”*测试
  - **（括号边界）**与**【方括号边界】**
  - 前缀文字**紧贴无空格中文粗体**后缀文字
  - 代码标识符中的下划线不应触发斜体：`foo_bar_baz`、`MAX_RETRY_COUNT`

### 2.2 行内代码

- 普通行内代码：`let count = items.len();`
- 内容含单反引号的双反引号写法：`` `nested_backtick` ``
- 保留首尾空格：``  spaced_token  ``
- 长行内代码折行测试：`very_long_identifier_name_for_testing_line_wrapping_behavior_in_narrow_viewports`

### 2.3 链接与笔记引用

- 行内链接（含 title 提示）：[CommonMark 规范官网](https://commonmark.org "CommonMark Specification")
- 引用式链接：[Plinth 仓库地址][plinth-repo]
- 自动链接：尖括号 `<https://example.com>`、裸 URL https://example.com/search?q=markdown&sort=relevance 、邮箱 <qa@example.com>
- 页内锚点跳转：[回到文档顶部标题](#markdown-全标签渲染与编辑手感自测总档) ｜ [跳转到表格测试](#16-表格gfm-tables)
- 笔记扩展语法：
  - WikiLink 双链：`[[README]]`、`[[README|带别名的双链]]`、`[[README#说明]]`
  - 行内标签：`#markdown` `#自测/交互手感` `#2026-Q4`

### 2.4 图片与媒体嵌入

本地相对路径 PNG 图片（带标题）：

![攻击率热力图](./epidemic-modeling/images/attack-rate-heatmap.png "本地 PNG 热力图")

本地相对路径 SVG 矢量图：

![SIR 传染病曲线](./epidemic-modeling/images/sir-curves.svg)

带超链接的图片（点击应跳转或触发链接预览）：

[![群体免疫阈值 SVG](./epidemic-modeling/images/herd-immunity-threshold.svg)](https://commonmark.org)

引用式图片：

![引用式本地图片][ref-img]

HTML 限宽图片（`width="320"`）：

<img src="./epidemic-modeling/images/attack-rate-heatmap.png" width="320" alt="HTML 限宽图片" />

Base64 内联 SVG 图片：

![Base64 SVG 徽章](data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIxMjAiIGhlaWdodD0iMjgiPjxyZWN0IHdpZHRoPSIxMjAiIGhlaWdodD0iMjgiIHJ4PSI2IiBmaWxsPSIjMjU2M2ViIi8+PHRleHQgeD0iNjAiIHk9IjE5IiBmb250LWZhbWlseT0ic2Fucy1zZXJpZiIgZm9udC1zaXplPSIxMyIgZmlsbD0iI2ZmZmZmZiIgdGV4dC1hbmNob3I9Im1pZGRsZSI+U1ZHIEJhZGdlPC90ZXh0Pjwvc3ZnPg==)

裂图 / 不存在路径占位态（应显示优雅占位或 alt 文案，不阻塞排版）：

![故意不存在的裂图路径](./images/not-found-404.png)

Obsidian 风格嵌入语法（若支持双链资源解析）：

![[attack-rate-heatmap.png|300]]

![[README]]

### 2.5 行内公式与货币符号歧义

- 正常行内公式：质能方程 $E = mc^2$，高斯求和 $\sum_{i=1}^n i = \frac{n(n+1)}{2}$，以及矩阵元素 $a_{i,j} \in \mathbb{R}$。
- 货币转义安全写法：该方案价格从 \$10 涨到 \$20。
- **未转义货币符号防误判测试**：如果我写“午饭花了 $10 ，晚饭花了 $20 ”，编辑器不应把中间的中文吞成一段斜体公式！

### 2.6 转义字符与 HTML 实体

- 反斜杠转义：\*不是斜体\*、\_不是斜体\_、\[不是链接\]、\`不是行内代码\`、\\单个反斜杠、\# 不是标签或标题
- HTML 实体：版权 &copy;、长破折号 &mdash;、右箭头 &rarr;、不间断空格 A&nbsp;B、数字实体 &#128640;

### 2.7 Emoji 与复合 Unicode（光标步进与退格删除重点测）

- 基础 Emoji：🚀 📝 ✅ 🔥 ⚠️
- 复合 ZWJ / 修饰符 / 国旗 Emoji：👨‍👩‍👧‍👦 、🧑‍💻 、🇨🇳 、1️⃣
  > 手感检验：把光标放在 `👨‍👩‍👧‍👦` 右侧，按 **1 次 Backspace** 必须完整删掉整家子，不能残留半个性别或零宽连接符；按左右方向键应一格跳过整个图形簇（Grapheme Cluster）。
- 短码测试：`:rocket:` `:white_check_mark:` `:tada:`

### 2.8 行内 HTML

- 按键标签：<kbd>Cmd</kbd> + <kbd>Shift</kbd> + <kbd>P</kbd>
- 行内高亮：<mark>HTML mark 高亮文本</mark>
- 行内颜色样式：<span style="color:#2563eb">蓝色自定义行内文本</span>
- 行内 `<br>` 强换行：行内前半句<br>强制折到下一行的后半句

---

## 三、互动手感压测区

以下 8 项请直接在编辑器中**逐项上手敲击、拖选、粘贴与回退**，完成后勾选左侧复选框：

### 1. 隐形边界光标进出

- [ ] 把光标移到以下行内元素的**最左与最右边界**，依次按 `←` / `→` 并输入字母 `X`，检查新字是否落在预期样式内外；再全删内容，确认空标记是否自动清理：
  - 测试句：前面 **粗体边界** 后面，然后是 `代码边界` 接着 [链接边界](https://example.com) 最后是 $a+b$ 结束。

### 2. 回车 / 退格 / Tab 肌肉记忆

- [ ] **标题拆分**：在下面这行标题的“拆”字前按 `Enter`，再按一次 `Backspace` 合并：
  #### 请在这里拆分标题手感测试
- [ ] **双回车退出块**：在以下列表或引用最后一行末尾连按两次 `Enter`，验证是否退出当前块回到普通正文；对空列表项按 `Backspace`，验证是否先降级或直接取消列表：
  - 列表最后一项（光标放行尾按两次 Enter）
- [ ] **代码块快捷键**：点击进入下方代码块，测试 `Tab` 缩进、连按 `Enter` 保持缩进，以及按第一次 `Cmd + A` 是否**仅全选代码块内部**（第二次才全选整篇文档）：
  ```text
  line_1
      line_2_indented
  ```

### 3. 中文输入法（IME）组合态

- [ ] 在下方空白行中，**全程开启中文拼音输入法**（在拼音尚未按空格上屏的 preedit 状态下），分别直接输入：`# 标题`、`- 列表`、`**《测试》**`、`[[双链`，确认不吞首字母、不重复上屏、光标不乱跳：

（请在这一行下面空行用中文输入法实测）

### 4. 跨块选区与格式开关

- [ ] 鼠标从下面“第一段”中间拖选跨越到“列表第二项”末尾，按 `Backspace` 删除或按 `Cmd + B` 切换加粗；再测试选中 `已被加粗的文字` 按 `Cmd + B` 取消加粗：
  第一段跨块选区起点 **已被加粗的文字** 终点前过渡。
  - 跨块选区列表第一项
  - 跨块选区列表第二项终点

### 5. 复制与粘贴

- [ ] **选中文字贴链接**：双击选中 `粘贴链接到我身上` 后直接按 `Cmd + V` 粘贴一个 URL（如 `https://commonmark.org`），检查是否自动变成 `[粘贴链接到我身上](https://commonmark.org)`。
- [ ] **跨源粘贴**：从浏览器复制一段带标题、列表、表格的网页富文本粘到下方空行，检查 Markdown 转换是否干净；再试一次截屏直接 `Cmd + V` 粘贴图片。

### 6. 极端超长单行压测

- [ ] 观察下面这段 ~300 字符连续无空格 token 在窗口缩放时的软折行、光标点击定位与拖动选中是否丝滑不卡顿：
  `SUPER_LONG_CONTINUOUS_TOKEN_WITHOUT_ANY_SPACES_0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_END`

### 7. 撤销 / 重做（Undo / Redo）粒度

- [ ] 按顺序执行：`输入 "# "`（触发 H1 转换） → `输入 "测试"` → `勾选本条任务框` → 连续按 `Cmd + Z` 撤销并按 `Cmd + Shift + Z` 重做，确认每一步 Undo 粒度符合直觉，不会一次清空整段或卡在标记符号态。

### 8. 滚动与输入帧率监控

- [ ] 打开 **设置 → 编辑器 → 性能浮窗**，在这篇包含嵌套列表、宽表、多块代码块、SVG/PNG 图片、LaTeX 公式和 Mermaid 图表的长文档中快速上下滚动与连续打字，观察实时 FPS、P95 帧耗时与 4 阶段占比是否稳定。

---

## 文末脚注与引用定义

[^1]: 这是文末单行脚注定义，点击右侧返回图标应跳回正文引用处。
[^multi]: 这是支持多段落与代码块的复杂脚注第一段。

    这是复杂脚注的第二段（需要 4 空格或 Tab 缩进以保持归属于当前脚注）。
    
    ```text
    footnote_code_sample = true
    ```

[plinth-repo]: https://github.com/DEEIX-AI/plinth "Plinth GitHub Repository"
[ref-img]: ./epidemic-modeling/images/attack-rate-heatmap.png "引用式图片定义的本地热力图"
