//! 各个菜单有哪些项：状态栏、文件树、标签、编辑区、终端、差异、日志、提交视图、项目、格式化工具。

use plinth_editor::Encoding;
use plinth_i18n::t;

use super::*;

/// 返回状态栏缩进菜单的菜单项：使用空格还是 Tab、宽度（子菜单，`size_title` 为其标题）、
/// 转换已有的缩进、从内容中重新检测。
///
/// `editable` 为 `false`（只读的文件）时不能转换。
pub fn indent_menu(size_title: &str, editable: bool) -> Vec<MenuEntry> {
    use MenuCommand::*;
    use MenuEntry::{Item, Separator, Submenu};

    let sizes = INDENT_SIZES.map(|n| Item(IndentSize(n), true)).collect();
    vec![
        Item(IndentUsingSpaces, true),
        Item(IndentUsingTabs, true),
        Separator,
        Submenu(size_title.to_owned(), None, sizes),
        Separator,
        Item(ConvertToSpaces, editable),
        Item(ConvertToTabs, editable),
        Separator,
        Item(DetectIndentation, true),
    ]
}

/// 返回状态栏编码菜单的菜单项：两个子菜单「通过编码重新打开」「通过编码保存」，内容是各种编码。
///
/// `reopen` 返回能否按某种编码重新打开（未命名的文档都不能，大文件只能用 UTF-8）；
/// `save` 返回能否改用某种编码保存（只读的文档都不能，大文件只能用 UTF-8）。
pub fn encoding_menu(
    reopen: impl Fn(Encoding) -> bool,
    save: impl Fn(Encoding) -> bool,
) -> Vec<MenuEntry> {
    use MenuEntry::Submenu;

    vec![
        Submenu(
            t!("menu-reopen-with-encoding").to_owned(),
            None,
            encoding_reopen_menu(reopen),
        ),
        Submenu(
            t!("menu-save-with-encoding").to_owned(),
            None,
            encoding_save_menu(save),
        ),
    ]
}

/// 返回「通过编码重新打开」菜单项列表。
pub fn encoding_reopen_menu(reopen: impl Fn(Encoding) -> bool) -> Vec<MenuEntry> {
    CHOICES
        .iter()
        .enumerate()
        .map(|(i, &(encoding, _))| {
            MenuEntry::Item(MenuCommand::ReopenEncoding(i), reopen(encoding))
        })
        .collect()
}

/// 返回「通过编码保存」菜单项列表。
pub fn encoding_save_menu(save: impl Fn(Encoding) -> bool) -> Vec<MenuEntry> {
    CHOICES
        .iter()
        .enumerate()
        .map(|(i, &(encoding, _))| MenuEntry::Item(MenuCommand::SaveEncoding(i), save(encoding)))
        .collect()
}

/// 返回状态栏行尾菜单的菜单项：LF、CRLF（文件当前是 CR 时还有 CR）。
///
/// `editable` 为 `false`（只读的文件）时不能更换。
pub fn line_ending_menu(current: LineEnding, editable: bool) -> Vec<MenuEntry> {
    LINE_ENDINGS
        .into_iter()
        .filter(|&eol| eol != LineEnding::Cr || current == LineEnding::Cr)
        .map(|eol| MenuEntry::Item(MenuCommand::LineEnding(eol), editable))
        .collect()
}

/// 返回状态栏只读菜单的菜单项。
///
/// `own` 表示文档自身已设为只读；`all` 表示窗口的全部文档已设为只读，此时文档自身的一项禁用。
pub fn read_only_menu(own: bool, all: bool) -> Vec<MenuEntry> {
    vec![
        MenuEntry::Item(MenuCommand::ReadOnly(!own), !all),
        MenuEntry::Item(MenuCommand::ReadOnlyAll(!all), true),
    ]
}

/// 返回「快捷键」页中一行的菜单项：`has_keys` 表示命令现在有快捷键，`customized` 表示改过。
pub fn shortcut_menu(has_keys: bool, customized: bool) -> Vec<MenuEntry> {
    vec![
        MenuEntry::Item(MenuCommand::ShortcutChange, true),
        MenuEntry::Item(MenuCommand::ShortcutRemove, has_keys),
        MenuEntry::Separator,
        MenuEntry::Item(MenuCommand::ShortcutReset, customized),
    ]
}

/// 返回状态栏语言菜单的菜单项：有文件名（`named`）时第一项是按文件名识别，然后是纯文本，
/// 其余语言按名字排序。
pub fn document_language_menu(named: bool) -> Vec<MenuEntry> {
    use MenuEntry::{Item, Separator};

    let mut languages: Vec<_> = plinth_syntax::languages().iter().enumerate().collect();
    languages.sort_by_key(|(_, l)| l.name.to_lowercase());
    let mut menu = Vec::new();
    if named {
        menu.extend([Item(MenuCommand::DetectLanguage, true), Separator]);
    }
    menu.push(Item(MenuCommand::UsePlainText, true));
    menu.extend((languages.into_iter()).map(|(i, _)| Item(MenuCommand::UseLanguage(i), true)));
    menu
}

/// 返回文件树菜单的菜单项。
///
/// `kind` 是右键点中的那一项的类型，`None` 表示空白处（根目录）：根目录不能改名、删除，
/// 也没有相对路径。「在目录中查找」只对目录和根目录出现。
pub fn tree_menu(kind: Option<EntryKind>, can_paste: bool) -> Vec<MenuEntry> {
    use MenuCommand::*;
    use MenuEntry::{Item, Separator};

    let mut menu = Vec::new();
    if kind == Some(EntryKind::File) {
        menu.extend([
            Item(OpenInNewTab, true),
            Item(OpenInNewWindow, true),
            Separator,
        ]);
    } else if kind == Some(EntryKind::Dir) {
        menu.extend([Item(OpenInNewWindow, true), Separator]);
    }
    menu.extend([
        Item(NewFile, true),
        Item(NewBase, true),
        Item(NewFolder, true),
        Separator,
    ]);
    menu.push(Item(Reveal, true));
    menu.push(Item(OpenInTerminal, true));
    if kind != Some(EntryKind::File) {
        menu.push(Item(FindInFolder, true));
    }
    menu.push(Separator);
    if kind.is_some() {
        menu.extend([Item(Cut, true), Item(Copy, true)]);
    }
    menu.push(Item(Paste, can_paste));
    menu.push(Separator);
    menu.push(Item(CopyPath, true));
    if kind.is_some() {
        menu.extend([
            Item(CopyRelativePath, true),
            Separator,
            Item(Rename, true),
            Item(Delete, true),
        ]);
    }
    menu
}

/// 返回文件树里选中了多项、右键点在其中一项上时的菜单项：打开（`files`：选中的文件数，没有
/// 文件时灰显）、比较所选文件（正好两个文件时才有）、剪切、复制、复制路径、复制相对路径和删除，
/// 都作用于选中的各项。
///
/// 新建、改名等在多项选择下没有意义的项不出现。
pub fn tree_selection_menu(files: usize) -> Vec<MenuEntry> {
    use MenuCommand::*;
    use MenuEntry::{Item, Separator};

    let mut menu = vec![Item(OpenFiles, files > 0)];
    if files == 2 {
        menu.push(Item(CompareFiles, true));
    }
    menu.extend([
        Separator,
        Item(Cut, true),
        Item(Copy, true),
        Separator,
        Item(CopyPath, true),
        Item(CopyRelativePath, true),
        Separator,
        Item(Delete, true),
    ]);
    menu
}

/// 返回标签栏菜单的菜单项：右键点的是第 `first` 到第 `last` 个标签（从 0 起，只点了一个标签时
/// 两者相同；多选时是选中的最左、最右一个），其中 `selected` 个是菜单作用的（多选时选中的
/// 个数，否则是 1），共 `count` 个。
///
/// `has_path` 表示该文档有路径，`in_workspace` 表示该文档在已打开的目录内，`any_saved`
/// 表示是否有没有未保存修改的标签。
pub fn tab_menu(
    (first, last): (usize, usize),
    selected: usize,
    count: usize,
    has_path: bool,
    in_workspace: bool,
    any_saved: bool,
    pinned: bool,
) -> Vec<MenuEntry> {
    use MenuCommand::*;
    use MenuEntry::{Item, Separator};

    vec![
        Item(PinTab(!pinned), true),
        Separator,
        Item(Close, !pinned),
        Item(CloseOthers, selected < count),
        Item(CloseLeft, first > 0),
        Item(CloseRight, last + 1 < count),
        Item(CloseSaved, any_saved),
        Item(CloseAll, true),
        Separator,
        Item(SplitRight, true),
        Item(SplitDown, true),
        Item(MoveToSplitRight, count > 1),
        Item(MoveToSplitDown, count > 1),
        Item(MoveTabToWindow, true),
        Separator,
        Item(CopyPath, has_path),
        Item(CopyRelativePath, in_workspace),
        Separator,
        Item(Reveal, has_path),
        Item(RevealInTree, in_workspace),
    ]
}

/// 返回全局搜索结果里一行的菜单项：打开；文件行是复制路径、复制相对路径、在文件树中显示，
/// 匹配行是复制这一行的文字；最后是替换（`replace`：替换输入展开着）和从结果中移除。
///
/// `file` 表示右键点着的是文件行。结果都来自打开的目录，因此相对路径、在文件树中显示总是可用。
pub fn search_result_menu(file: bool, replace: bool) -> Vec<MenuEntry> {
    use MenuCommand::*;
    use MenuEntry::{Item, Separator};

    let mut menu = vec![Item(OpenFiles, true), Separator];
    if file {
        menu.extend([
            Item(CopyPath, true),
            Item(CopyRelativePath, true),
            Separator,
            Item(RevealInTree, true),
        ]);
    } else {
        menu.push(Item(Copy, true));
    }
    menu.push(Separator);
    if replace {
        menu.push(Item(ReplaceResult(file), true));
    }
    menu.push(Item(DismissResult, true));
    menu
}

/// 返回编辑区菜单的菜单项：转到定义、查找引用，添加/删除书签、列出书签，格式化（有选区时多一项
/// 「格式化选中部分」）、修复问题，最后是剪切、复制、粘贴。
///
/// `bookmarked` 决定「添加书签」「删除书签」哪个可用。没有选区时剪切、复制作用于光标所在的整行，
/// 与 `⌘X`、`⌘C` 相同；只读的文件不能格式化、剪切、粘贴。格式化和修复总是可以点击，无法执行时
/// 点击后说明原因。「粘贴」不检查剪贴板里有没有文字：弹出菜单不应读取其他应用复制的内容。
pub fn editor_menu(editable: bool, _selected: bool, bookmarked: bool) -> Vec<MenuEntry> {
    use MenuCommand::*;
    use MenuEntry::{Item, Separator};

    vec![
        Item(AddBookmark, !bookmarked),
        Item(RemoveBookmark, bookmarked),
        Item(ListBookmarks, true),
        Separator,
        Item(Cut, editable),
        Item(Copy, true),
        Item(Paste, editable),
        Item(CopyReference, true),
    ]
}

/// 返回终端里的菜单项：右键点在命令块上时（`block`：报了命令行，能不能重新运行）先是复制命令、
/// 复制输出、重新运行；然后复制（有选区时）、粘贴（程序还在运行时）、全选，查找、清屏，最大化
/// 面板，新建、关闭终端。
pub fn terminal_menu(selected: bool, running: bool, block: Option<(bool, bool)>) -> Vec<MenuEntry> {
    use MenuCommand::*;
    use MenuEntry::{Item, Separator};

    let mut menu = match block {
        Some((text, rerun)) => vec![
            Item(CopyCommand, text),
            Item(CopyOutput, true),
            Item(Rerun, rerun),
            Separator,
        ],
        None => Vec::new(),
    };
    menu.extend([
        Item(Copy, selected),
        Item(Paste, running),
        Item(SelectAll, true),
        Separator,
        Item(TerminalFind, true),
        Item(TerminalClear, running),
        Separator,
        Item(TerminalMaximize, true),
        Item(TerminalDock, true),
        Separator,
        Item(NewTerminal, true),
        Item(SplitTerminal, running),
        Item(CloseTerminal, true),
    ]);
    menu
}

/// 返回差异标签里文字的菜单项：右侧（`right`）是剪切、复制、粘贴；左侧只读，只有复制。
pub fn diff_menu(right: bool) -> Vec<MenuEntry> {
    use MenuCommand::*;
    use MenuEntry::Item;

    if !right {
        return vec![Item(Copy, true)];
    }
    vec![Item(Cut, true), Item(Copy, true), Item(Paste, true)]
}

/// 返回项目名菜单的菜单项：最近的目录（不含当前目录；按住 `⌥` 时是「在新窗口中打开」），之后是
/// 「新建窗口」「打开目录…」「关闭目录」。
///
/// `recent` 为最近列表的长度，`current` 为当前目录在最近列表中的位置，`opened` 表示是否已经
/// 打开目录（没有打开时「关闭目录」不可用）。
pub fn project_menu(recent: usize, current: Option<usize>, opened: bool) -> Vec<MenuEntry> {
    use MenuEntry::{Alternate, Item, Separator};

    let mut menu: Vec<MenuEntry> = (0..recent)
        .filter(|&i| Some(i) != current)
        .flat_map(|i| {
            [
                Item(MenuCommand::OpenRecent(i), true),
                Alternate(MenuCommand::OpenRecentInNewWindow(i), true),
            ]
        })
        .collect();
    if !menu.is_empty() {
        menu.push(Separator);
    }
    menu.push(Item(MenuCommand::NewWindow, true));
    menu.push(Item(MenuCommand::OpenFolder, true));
    menu.push(Item(MenuCommand::CloseFolder, opened));
    menu
}

/// 返回在按钮下方弹出菜单时传给系统的位置：菜单外框的上沿与按钮相距 [`MENU_GAP`]，左边与按钮对齐。
pub(in crate::app) fn menu_below(button: Rect) -> (f32, f32) {
    (button.x, button.bottom() + MENU_GAP + MENU_TOP_PADDING)
}

/// 返回外观页「字数统计单位」菜单的菜单项。
pub fn word_count_unit_menu() -> Vec<MenuEntry> {
    (0..plinth_config::WordCountUnit::ALL.len())
        .map(|i| MenuEntry::Item(MenuCommand::WordCountUnit(i), true))
        .collect()
}

/// 返回外观页「字体大小」菜单的菜单项。
pub fn markdown_font_size_menu() -> Vec<MenuEntry> {
    std::iter::once(MenuEntry::Item(MenuCommand::MarkdownFontSize(None), true))
        .chain(
            (0..crate::layout::FONT_SIZE_OPTIONS.len())
                .map(|i| MenuEntry::Item(MenuCommand::MarkdownFontSize(Some(i)), true)),
        )
        .chain([
            MenuEntry::Separator,
            MenuEntry::Item(MenuCommand::MarkdownFontSizeCustom, true),
        ])
        .collect()
}

/// 返回外观页「行高」菜单的菜单项。
pub fn line_height_menu() -> Vec<MenuEntry> {
    std::iter::once(MenuEntry::Item(MenuCommand::LineHeight(None), true))
        .chain(
            (0..crate::layout::LINE_HEIGHT_OPTIONS.len())
                .map(|i| MenuEntry::Item(MenuCommand::LineHeight(Some(i)), true)),
        )
        .chain([
            MenuEntry::Separator,
            MenuEntry::Item(MenuCommand::LineHeightCustom, true),
        ])
        .collect()
}

/// 返回外观页「字间距」菜单的菜单项（含「自定义…」）。
pub fn letter_spacing_menu() -> Vec<MenuEntry> {
    std::iter::once(MenuEntry::Item(MenuCommand::LetterSpacing(None), true))
        .chain(
            (0..crate::layout::LETTER_SPACING_OPTIONS.len())
                .map(|i| MenuEntry::Item(MenuCommand::LetterSpacing(Some(i)), true)),
        )
        .chain([
            MenuEntry::Separator,
            MenuEntry::Item(MenuCommand::LetterSpacingCustom, true),
        ])
        .collect()
}

/// 返回与设置页「外观 › 内容宽度」一致的四档正文宽度菜单项（窄 / 标准 / 宽 / 全宽）。
pub fn text_width_menu() -> Vec<MenuEntry> {
    plinth_config::TextWidth::ALL
        .into_iter()
        .map(|width| MenuEntry::Item(MenuCommand::TextWidth(width), true))
        .collect()
}

/// 返回正文内容宽度的标准档位菜单项（用于 Markdown 右键菜单）。
pub fn content_width_preset_menu() -> Vec<MenuEntry> {
    std::iter::once(MenuEntry::Item(MenuCommand::ContentWidth(None), true))
        .chain(
            (0..crate::layout::CONTENT_WIDTH_OPTIONS.len())
                .map(|i| MenuEntry::Item(MenuCommand::ContentWidth(Some(i)), true)),
        )
        .chain(std::iter::once(MenuEntry::Item(
            MenuCommand::ContentWidthFull,
            true,
        )))
        .collect()
}

/// 返回外观页「内容宽度」菜单的菜单项（含「全宽」与「自定义…」）。
pub fn content_width_menu() -> Vec<MenuEntry> {
    let mut menu = content_width_preset_menu();
    menu.extend([
        MenuEntry::Separator,
        MenuEntry::Item(MenuCommand::ContentWidthCustom, true),
    ]);
    menu
}

/// 返回外观页「段落间距」菜单的菜单项。
pub fn paragraph_spacing_menu() -> Vec<MenuEntry> {
    std::iter::once(MenuEntry::Item(MenuCommand::ParagraphSpacing(None), true))
        .chain(
            (0..crate::layout::PARAGRAPH_SPACING_OPTIONS.len())
                .map(|i| MenuEntry::Item(MenuCommand::ParagraphSpacing(Some(i)), true)),
        )
        .chain([
            MenuEntry::Separator,
            MenuEntry::Item(MenuCommand::ParagraphSpacingCustom, true),
        ])
        .collect()
}

/// 返回「Meta 键」菜单的菜单项，当前的选择打勾。
pub fn option_as_meta_menu() -> Vec<MenuEntry> {
    (0..plinth_config::OptionAsMeta::ALL.len())
        .map(|i| MenuEntry::Item(MenuCommand::OptionAsMeta(i), true))
        .collect()
}

/// 返回「默认 Shell」菜单的菜单项：系统默认、检测到的 `shells` 个 shell 和「自定义命令…」，
/// 当前的选择打勾。
pub fn default_shell_menu(shells: usize) -> Vec<MenuEntry> {
    use MenuEntry::{Item, Separator};
    let mut menu = vec![Item(MenuCommand::DefaultShell(None), true)];
    if shells > 0 {
        menu.push(Separator);
        menu.extend((0..shells).map(|i| Item(MenuCommand::DefaultShell(Some(i)), true)));
    }
    menu.extend([Separator, Item(MenuCommand::DefaultShellCustom, true)]);
    menu
}

/// 返回「网络代理」菜单项：跟随系统、不使用代理（直连）、自定义代理…。
pub fn network_proxy_menu() -> Vec<MenuEntry> {
    use MenuEntry::{Item, Separator};
    vec![
        Item(MenuCommand::NetworkProxySystem, true),
        Item(MenuCommand::NetworkProxyDirect, true),
        Separator,
        Item(MenuCommand::NetworkProxyCustom, true),
    ]
}

/// 字体菜单中直接列出的常用编程字体：各平台自带的等宽字体和常见的开源编程字体，按字母顺序。
///
/// 系统声明等宽的字体还包括泰文、日文字体和符号字体，全部直接列出时难以找到编程字体，因此只
/// 直接列出这些，其余的等宽字体排在「其他字体」的最前面。
pub(crate) const COMMON_FONTS: &[&str] = &[
    "Cascadia Code",
    "Cascadia Mono",
    "Consolas",
    "Courier New",
    "DejaVu Sans Mono",
    "Fira Code",
    "Hack",
    "IBM Plex Mono",
    "Iosevka",
    "JetBrains Mono",
    "Liberation Mono",
    "Menlo",
    "Monaco",
    "Roboto Mono",
    "SF Mono",
    "Source Code Pro",
    "Ubuntu Mono",
];

/// 返回字体菜单的菜单项：第一项是「系统默认」（终端字体为「跟随编辑器」），其后是已安装的
/// 字族，当前的选择打勾；最后一组是子菜单「其他字体」和「后备字体」（见 [`fallback_font_menu`]）。
///
/// 直接列出已安装的常用编程字体（[`COMMON_FONTS`]）和当前的字体（`current` 中的第一个）。
/// 「其他字体」中先列其余的等宽字体，再列非等宽字体。
#[allow(dead_code)]
pub fn font_menu(_setting: Setting, current: Option<&str>) -> Vec<MenuEntry> {
    use MenuEntry::{Item, Separator, Submenu};

    let item = |(i, _)| Item(MenuCommand::Font(i), true);
    let installed = plinth_render::installed_fonts();
    let fonts = installed.iter().enumerate();
    let primary = plinth_config::font_list(current).first().copied();
    let (first, rest): (Vec<_>, Vec<_>) = fonts.partition(|(_, family)| {
        COMMON_FONTS.contains(&family.name.as_str()) || primary == Some(family.name.as_str())
    });
    let (mono, other): (Vec<_>, Vec<_>) = rest.into_iter().partition(|(_, f)| f.monospace);
    let mut menu = vec![Item(MenuCommand::FontDefault, true)];
    if !first.is_empty() {
        menu.push(Separator);
        menu.extend(first.into_iter().map(item));
    }
    menu.push(Separator);
    if !mono.is_empty() || !other.is_empty() {
        let mut others: Vec<MenuEntry> = mono.into_iter().map(item).collect();
        if !others.is_empty() && !other.is_empty() {
            others.push(Separator);
        }
        others.extend(other.into_iter().map(item));
        menu.push(Submenu(t!("settings-font-others").to_owned(), None, others));
    }
    menu.push(Submenu(
        t!("settings-font-fallbacks").to_owned(),
        None,
        fallback_font_menu(current),
    ));
    menu
}

/// 返回扁平可搜索的字体浮层条目（供非原生字体选择器使用）。
pub(super) fn font_popover_entries(setting: Setting, current: Option<&str>) -> Vec<MenuEntry> {
    use MenuEntry::{Item, Separator};

    let item = |(i, _)| Item(MenuCommand::Font(i), true);
    let installed = plinth_render::installed_fonts();
    let mut entries = vec![Item(MenuCommand::FontDefault, true)];
    if installed.is_empty() {
        return entries;
    }
    entries.push(Separator);

    let prefer_mono = matches!(
        setting,
        Setting::CodeFont | Setting::EditorFont | Setting::TerminalFont
    );
    if prefer_mono {
        let primary = plinth_config::font_list(current).first().copied();
        let (common, rest): (Vec<_>, Vec<_>) = installed.iter().enumerate().partition(|(_, f)| {
            COMMON_FONTS.contains(&f.name.as_str()) || primary == Some(f.name.as_str())
        });
        let (mono, other): (Vec<_>, Vec<_>) = rest.into_iter().partition(|(_, f)| f.monospace);
        entries.extend(common.into_iter().map(item));
        if !mono.is_empty() {
            entries.extend(mono.into_iter().map(item));
        }
        if !other.is_empty() {
            entries.push(Separator);
            entries.extend(other.into_iter().map(item));
        }
    } else {
        entries.extend(installed.iter().enumerate().map(item));
    }
    entries
}

/// 返回「后备字体」子菜单的菜单项：第一个字体缺字时依次使用的字体，点击一项即加入或移出字体
/// 列表。
///
/// 已在列表中的字体按列表的顺序排在前面并打勾，其后是其余已安装的字族；第一个字体本身不列出。
/// 没有设置字体时各项不可用：此时用的是平台默认字体，后备字体由系统决定，要先选择字体。
#[allow(dead_code)]
pub fn fallback_font_menu(current: Option<&str>) -> Vec<MenuEntry> {
    use MenuEntry::{Item, Separator};

    let list = plinth_config::font_list(current);
    let (first, listed) = list
        .split_first()
        .map_or((None, &[][..]), |(f, l)| (Some(*f), l));
    let fonts = plinth_render::installed_fonts();
    let index = |name: &str| fonts.iter().position(|family| family.name == name);
    let chosen: Vec<usize> = listed.iter().filter_map(|&name| index(name)).collect();
    let item = |i| Item(MenuCommand::FallbackFont(i), first.is_some());
    let mut menu: Vec<MenuEntry> = chosen.iter().map(|&i| item(i)).collect();
    let primary = first.and_then(index);
    let rest = (0..fonts.len()).filter(|&i| !chosen.contains(&i) && Some(i) != primary);
    if !menu.is_empty() {
        menu.push(Separator);
    }
    menu.extend(rest.map(item));
    menu
}

/// 返回缩进宽度子菜单的标题：空格缩进时为「缩进大小」（宽度是空格数），制表符缩进时为「制表符长度」
/// （宽度是一个制表符占的列数）。
pub fn indent_size_title(indent: Indent) -> &'static str {
    match indent {
        Indent::Spaces(_) => t!("menu-indent-size"),
        Indent::Tabs => t!("menu-tab-size"),
    }
}
