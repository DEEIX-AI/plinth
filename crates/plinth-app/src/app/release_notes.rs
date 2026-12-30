//! 更新日志：更新之后第一次启动时提示，按需读取随包内容，在阅读标签中显示。

use plinth_config::{State, compare_versions};
use plinth_editor::Reading;
use plinth_i18n::t;

use super::*;
use crate::release_notes::{self, Scope};

/// 更新日志在一个窗口中的状态。
#[derive(Debug, Default)]
pub(crate) struct ReleaseNotes {
    /// 尚未显示的更新提示：外层为 `Some` 表示有提示待显示，其中是上次运行的版本（没有记录时
    /// 为 `None`）。
    pub notice: Option<Option<String>>,
    /// 「更新日志」标签的文档；尚未打开过时为 `None`。
    pub tab: Option<DocumentId>,
    /// 最近一次打开更新日志时要显示的版本范围；重试时沿用。
    pub scope: Scope,
}

impl App {
    /// 记下当前运行的版本；这是更新之后的第一次启动时记下一条待显示的更新提示（见
    /// [`App::show_update_notice`]）。
    ///
    /// 第一次运行、版本相同或降级时不提示。
    pub(crate) fn note_version(&mut self, untargeted: bool) {
        let eligible = untargeted
            && self.is_start_home()
            && self.registries.workspaces.workspaces.is_empty()
            && !self.settings.standalone;
        let first_run = self.state == State::default();
        if eligible && (first_run || self.state.setup_pending) {
            self.setup = Some(SetupPage::Appearance);
        }
        let current = plinth_version::VERSION;
        let previous = self.state.version.clone();
        if previous.as_deref() == Some(current) {
            return;
        }
        self.update_state(|state| {
            if eligible && first_run && *state == State::default() {
                state.setup_pending = true;
            }
            state.version = Some(current.to_owned());
        });
        let older = previous
            .as_deref()
            .is_some_and(|previous| compare_versions(current, previous).is_lt());
        if first_run || older {
            return;
        }
        self.release_notes.notice = Some(previous);
    }

    /// 显示待显示的更新提示：右上角提示「已更新到某版本」，提示上的按钮打开更新日志。
    ///
    /// 右上角正显示着别的提示（例如启动时正在连接远端主机）时先不显示，等它收起之后再显示，
    /// 两条提示都不会被对方顶掉。每帧绘制之前调用。
    pub(in crate::app) fn show_update_notice(&mut self) {
        let free = self.notice.text.is_none() && self.notice.leaving.is_none();
        if !free {
            return;
        }
        let Some(previous) = self.release_notes.notice.take() else {
            return;
        };
        self.notify_with(
            NoticeKind::Done,
            t!(
                "workspace-release-notes-updated",
                version = plinth_version::VERSION
            ),
            NoticeAction::ReleaseNotes(previous),
        );
    }

    /// 在只读标签显示随应用附带的更新日志。完整发行记录仍可在浏览器中打开。
    pub(crate) fn open_release_notes(&mut self, scope: Scope) {
        let title = t!("workspace-release-notes-title");
        let missing = t!(
            "workspace-release-notes-missing",
            version = plinth_version::VERSION
        );
        let notes = release_notes::load(plinth_i18n::locale(), &scope, &missing);
        let reading = notes.map_or(Reading::Failed, |notes| Reading::Ready(notes.into()));
        let index = self.editor.show_reading(title, reading);
        self.release_notes.tab = Some(self.editor.documents[index].id);
        self.release_notes.scope = scope;
        self.focus = Focus::Editor;
        self.relayout();
        self.request_redraw();
    }

    /// 重新读取更新日志，范围与上一次相同。
    pub(in crate::app) fn reload_release_notes(&mut self) {
        self.open_release_notes(self.release_notes.scope.clone());
    }

    /// 第 `index` 个标签是否为「更新日志」标签。
    pub(in crate::app) fn is_release_notes_tab(&self, index: usize) -> bool {
        let id = self.editor.documents.get(index).map(|doc| doc.id);
        id.is_some() && id == self.release_notes.tab
    }

    /// 设置的「更新日志」：关闭设置，在阅读标签中打开全部版本。
    pub(in crate::app) fn settings_open_release_notes(&mut self) {
        self.close_settings();
        if self.settings.standalone {
            self.link
                .shared
                .request(crate::plinth::Request::SettingsReleaseNotes);
        } else {
            self.open_release_notes(Scope::All);
        }
    }

    /// 在浏览器中打开完整的更新日志。
    pub(in crate::app) fn open_release_notes_page(&mut self) {
        let page = release_notes::RELEASES;
        if let Err(e) = crate::system::open_url(page) {
            self.flash(t!(
                "preview-markdown-link-open-failed",
                error = e.to_string()
            ));
        }
    }

    /// 在应用内只读标签打开双语 Markdown 语法参考卡片。
    pub(in crate::app) fn open_markdown_reference(&mut self) {
        let title = t!("menu-markdown-reference");
        let content = if plinth_i18n::locale() == plinth_i18n::Locale::ZhCn {
            MARKDOWN_REFERENCE_ZH
        } else {
            MARKDOWN_REFERENCE_EN
        };
        let _ = self
            .editor
            .show_reading(title, Reading::Ready(content.into()));
        self.focus = Focus::Editor;
        self.relayout();
        self.request_redraw();
    }
}

const MARKDOWN_REFERENCE_EN: &str = r#"# Markdown Reference

## Headings & Paragraphs

```markdown
# Heading 1
## Heading 2
### Heading 3
```

## Emphasis & Inline Formatting

- **Bold**: `**text**` (`Cmd+B` / `Ctrl+B`)
- *Italic*: `*text*` (`Cmd+I` / `Ctrl+I`)
- <u>Underline</u>: `<u>text</u>`
- ~~Strikethrough~~: `~~text~~` (`Cmd+Shift+X` / `Ctrl+Shift+X`)
- ==Highlight==: `==text==` (`Cmd+Shift+H` / `Ctrl+Shift+H`)
- `Inline code`: `` `code` `` (`Cmd+E` / `Ctrl+E`)
- Inline math: `$E = mc^2$`

## Lists & Tasks

```markdown
- Bulleted item
1. Ordered item
- [ ] Unchecked task
- [x] Completed task
```

## Links, Wiki Links & Images

- Standard link: `[label](https://example.com)`
- Wiki link: `[[Note Name]]` or `[[Note Name#Heading|Alias]]`
- Image: `![alt](path/to/image.png)`

## Quotes, Callouts & Code Blocks

```markdown
> Blockquote

> [!NOTE]
> Callout body (`NOTE`, `TIP`, `IMPORTANT`, `WARNING`, `CAUTION`)
```

````markdown
```rust
fn main() {
    println!("Hello, Plinth!");
}
```
````

## Math Blocks, Tables, Footnotes & TOC

```markdown
$$
\int_0^1 x^2 \, dx = \frac{1}{3}
$$

| Column A | Column B |
| --- | --- |
| Cell 1 | Cell 2 |

Reference[^1]

[^1]: Footnote text

[TOC]
```
"#;

const MARKDOWN_REFERENCE_ZH: &str = r#"# Markdown 语法参考

## 标题与段落

```markdown
# 一级标题
## 二级标题
### 三级标题
```

## 行内样式

- **粗体**：`**文字**`（`⌘B` / `Ctrl+B`）
- *斜体*：`*文字*`（`⌘I` / `Ctrl+I`）
- <u>下划线</u>：`<u>文字</u>`
- ~~删除线~~：`~~文字~~`（`⇧⌘X` / `Ctrl+Shift+X`）
- ==高亮==：`==文字==`（`⇧⌘H` / `Ctrl+Shift+H`）
- `行内代码`：`` `代码` ``（`⌘E` / `Ctrl+E`）
- 行内公式：`$E = mc^2$`

## 列表与待办任务

```markdown
- 无序列表项
1. 有序列表项
- [ ] 未完成任务
- [x] 已完成任务
```

## 链接、双链与图片

- 标准链接：`[显示文字](https://example.com)`
- 双向链接：`[[笔记名]]` 或 `[[笔记名#标题|别名]]`
- 图片：`![替代文字](path/to/image.png)`

## 引用、标注与代码块

```markdown
> 普通引用

> [!NOTE]
> 标注提示块（支持 `NOTE`、`TIP`、`IMPORTANT`、`WARNING`、`CAUTION`）
```

````markdown
```rust
fn main() {
    println!("Hello, Plinth!");
}
```
````

## 公式块、表格、脚注与目录

```markdown
$$
\int_0^1 x^2 \, dx = \frac{1}{3}
$$

| 列 A | 列 B |
| --- | --- |
| 单元格 1 | 单元格 2 |

正文脚注引用[^1]

[^1]: 脚注说明内容

[TOC]
```
"#;
