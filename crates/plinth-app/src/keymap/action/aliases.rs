//! Cross-entry bilingual search aliases for commands in the Command Palette and Shortcuts page.

use super::Action;

impl Action {
    /// Bilingual aliases remembered from menus, settings, or other Markdown editors.
    pub fn search_aliases(self) -> &'static [&'static str] {
        use Action::*;
        match self {
            Settings => &[
                "偏好设置",
                "选项",
                "正文宽度",
                "内容宽度",
                "preferences",
                "options",
                "text width",
                "content width",
            ],
            ShowCommands => &["命令面板", "搜索命令", "command palette"],
            QuickOpen => &[
                "快速打开",
                "搜索文件",
                "打开文件",
                "quick open",
                "find file",
            ],
            DeleteFile => &["移到废纸篓", "回收站", "trash", "recycle bin"],
            DeleteFilePermanently => &["彻底删除", "permanent delete"],
            SplitRight => &["向右分栏", "左右分屏", "并排", "split pane", "side by side"],
            SplitDown => &["向下分栏", "上下分屏", "split below", "split horizontally"],
            Unsplit => &[
                "取消分栏",
                "关闭分屏",
                "合并分栏",
                "close split",
                "single pane",
            ],
            MarkdownSourceMode => &[
                "富文本",
                "实时预览",
                "所见即所得",
                "源码模式",
                "rich text",
                "live preview",
                "wysiwyg",
                "source mode",
            ],
            MarkdownLivePreview => &[
                "即时预览",
                "实时预览",
                "富文本",
                "所见即所得",
                "live preview",
                "rich text",
                "wysiwyg",
            ],
            MarkdownSourceView => &["源码模式", "源代码", "markdown source", "source mode"],
            MarkdownSplitPreview => &[
                "分栏预览",
                "分栏",
                "双栏",
                "并排预览",
                "split preview",
                "side by side preview",
            ],
            ToggleHideMarkdownSyntax => &["隐藏语法", "语法符号", "hide syntax"],
            LocalHistory => &[
                "备份",
                "恢复",
                "历史版本",
                "时光机",
                "backup",
                "restore",
                "history",
            ],
            EnableTerminal | ToggleTerminal | ToggleTerminalPanel => &[
                "内置终端",
                "命令行",
                "terminal",
                "shell",
                "built-in terminal",
            ],
            ExportImage => &["长图", "导出图片", "png", "image export"],
            ExportLastSettings => &["重新导出", "上次导出", "repeat export"],
            OpenExportSettings => &["导出设置", "导出选项", "export settings"],
            OpenImageSettings => &["图床", "图片设置", "附件设置", "image settings"],
            AlwaysOnTop => &["置顶", "窗口置顶", "pin window", "always on top"],
            LayoutPresetMinimal => &["极简", "极简沉浸", "简洁", "专注布局", "minimal layout"],
            LayoutPresetDocument => &[
                "清透文档",
                "标准",
                "文档布局",
                "document layout",
                "standard layout",
            ],
            LayoutPresetWorkbench => &[
                "全面工作台",
                "工作台",
                "完整",
                "workbench layout",
                "full layout",
            ],
            MarkdownFocusMode => &["专注模式", "聚焦模式", "focus mode"],
            MarkdownTypewriterMode => &["打字机", "居中滚动", "typewriter mode"],
            FormatCjkSpacing => &["盘古之白", "中英文空格", "pangu", "cjk spacing"],
            ChangeEndOfLine => &["行尾序列", "换行符", "lf", "crlf", "line ending", "eol"],
            ReopenWithEncoding | SaveWithEncoding => {
                &["通过编码", "按编码", "编码", "utf-8", "gbk", "encoding"]
            }
            MarkdownFrontMatter => &["YAML 属性头", "属性头", "front matter", "文档属性"],
            MarkdownCalloutNote
            | MarkdownCalloutTip
            | MarkdownCalloutImportant
            | MarkdownCalloutWarning
            | MarkdownCalloutCaution => &["标注", "提示块", "callout"],
            MarkdownPreserveLineBreaks => &["保留换行", "单次回车", "line breaks"],
            TrimTrailingWhitespace => &["尾随空格", "行尾空格", "trailing whitespace"],
            ToggleStickyScroll => &["粘滞滚动", "固定顶部标题", "sticky scroll"],
            ToggleTextReplacements => &["文本替换", "符号自动替换", "text replacements"],
            _ => &[],
        }
    }
}
