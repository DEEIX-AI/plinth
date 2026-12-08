//! 安装包声明的文件类型的测试：两种 Windows 安装包的列表和各类型的图标一致，常用类型都在，
//! 双击即运行的类型不注册。

use std::path::{Path, PathBuf};

fn release_file(name: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let path: PathBuf = root.join("release").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// `installer.nsi` 的宏 `name` 里列出的各项：（扩展名，文档图标的名称），顺序与文件中相同。
fn nsis_entries(name: &str) -> Vec<(String, String)> {
    let script = release_file("windows/installer.nsi");
    let (_, rest) = script.split_once(&format!("!macro {name} Action")).unwrap();
    let (body, _) = rest.split_once("!macroend").unwrap();
    body.lines()
        .filter_map(|line| line.trim().strip_prefix("!insertmacro ${Action} "))
        .map(|entry| {
            let (kind, icon) = entry.split_once(' ').expect("每一项写成「扩展名 图标」");
            (kind.to_owned(), icon.to_owned())
        })
        .collect()
}

/// `installer.nsi` 的 `ForEachFileType` 里列出的扩展名。
fn nsis_types() -> Vec<String> {
    let entries = nsis_entries("ForEachFileType");
    entries.into_iter().map(|(kind, _)| kind).collect()
}

/// `installer.wxs` 按图标分组列出的各项：（扩展名，文档图标的名称）。分组写成
/// `<?define MarkdownTypes = MD?>`，图标的名称是分组名的小写。
fn wix_entries() -> Vec<(String, String)> {
    let source = release_file("windows/installer.wxs");
    let groups = source.lines().filter_map(|line| {
        let (name, list) = line.strip_prefix("<?define ")?.split_once("Types = ")?;
        (name != "File").then(|| (name.to_lowercase(), list.trim_end_matches("?>")))
    });
    groups
        .flat_map(|(icon, list)| {
            let kinds = list.split(';').map(str::to_owned);
            kinds.map(move |kind| (kind, icon.clone()))
        })
        .collect()
}

#[test]
fn both_windows_installers_register_the_same_types() {
    // 两种安装包的类型及其图标相同：一个按字母列出，一个按图标分组列出。
    let entries = nsis_entries("ForEachFileType");
    let mut grouped = wix_entries();
    grouped.sort();
    assert_eq!(entries, grouped);
    // `FileTypes` 是各个分组的合并，新增的分组须加入其中。
    let source = release_file("windows/installer.wxs");
    let (_, rest) = source.split_once("<?define FileTypes = ").unwrap();
    let (all, _) = rest.split_once("?>").unwrap();
    for (_, icon) in &entries {
        let group = format!("$(var.{}{}Types)", icon[..1].to_uppercase(), &icon[1..]);
        assert!(all.contains(&group), "FileTypes 缺少 {group}");
    }
    // 每个图标都随安装包提供。
    for (kind, icon) in &entries {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join(format!("release/windows/icons/{icon}.ico"));
        assert!(file.is_file(), "{kind} 的图标 {} 不存在", file.display());
    }
    let types = nsis_types();
    // 类型列显示的名称取自这个写法（`JSON File`）。
    assert!(types.iter().all(|t| *t == t.to_uppercase()), "要写成大写");
    let mut sorted = types.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(types, sorted, "列表要按字母排序、不重复");
    for common in ["JSON", "MARKDOWN", "MD", "PY", "RS", "TS", "TXT", "YAML"] {
        assert!(types.iter().any(|t| t == common), "缺少 {common}");
    }
}

#[test]
fn markdown_association_matches_across_windows_installers() {
    let md_entries = nsis_entries("ForEachMarkdownType");
    let expected = vec![
        ("MARKDOWN".to_owned(), "markdown".to_owned()),
        ("MD".to_owned(), "markdown".to_owned()),
    ];
    assert_eq!(md_entries, expected);

    let source = release_file("windows/installer.wxs");
    let (_, md_rest) = source.split_once("<?define MarkdownTypes = ").unwrap();
    let (md_all, _) = md_rest.split_once("?>").unwrap();
    let wix_md: Vec<(String, String)> = md_all
        .split(';')
        .map(|kind| (kind.to_owned(), "markdown".to_owned()))
        .collect();
    assert_eq!(md_entries, wix_md);

    let (_, other_rest) = source.split_once("<?define OtherFileList = ").unwrap();
    let (other_all, _) = other_rest.split_once("?>").unwrap();
    assert!(
        !other_all.contains("$(var.MarkdownTypes)"),
        "OtherFileList 不应包含 MarkdownTypes"
    );
    let types = nsis_entries("ForEachFileType");
    for (_, icon) in &types {
        if icon == "markdown" {
            continue;
        }
        let group = format!("$(var.{}{}Types)", icon[..1].to_uppercase(), &icon[1..]);
        assert!(other_all.contains(&group), "OtherFileList 缺少 {group}");
    }
}

/// `installer.nsi` 的 `ForEachRetiredFileType` 里列出的扩展名。
fn nsis_retired_types() -> Vec<String> {
    let entries = nsis_entries("ForEachRetiredFileType");
    entries.into_iter().map(|(kind, _)| kind).collect()
}

#[test]
fn types_windows_runs_on_double_click_are_never_registered() {
    // 回归：注册了 BAT、CMD 后，Windows 双击这类文件时改为询问用哪个程序打开，脚本不再运行。
    // 这些类型的默认操作是运行：列进「打开方式」会使双击时改为询问。
    let runnable = [
        "BAT", "CMD", "COM", "CPL", "EXE", "HTA", "LNK", "MSC", "MSI", "PIF", "REG", "SCR", "VBE",
        "VBS", "WSF", "WSH",
    ];
    let types = nsis_types();
    for kind in runnable {
        assert!(!types.iter().any(|t| t == kind), "不能注册 {kind}");
    }
    // 较早版本注册过的类型在安装和卸载时清除，并且不再出现在注册的列表中。
    let retired = nsis_retired_types();
    for kind in ["BAT", "CMD"] {
        assert!(retired.iter().any(|t| t == kind), "清除列表缺少 {kind}");
    }
    assert!(retired.iter().all(|t| !types.contains(t)));
}

#[test]
fn the_linux_desktop_entry_declares_types_outside_plain_text() {
    let entry = release_file("linux/plinth.desktop");
    let mime = entry
        .lines()
        .find_map(|line| line.strip_prefix("MimeType="))
        .unwrap();
    assert!(mime.ends_with(';'));
    // `application/json` 不是 `text/plain` 的子类型，要单独声明。
    for common in ["text/plain", "inode/directory", "application/json"] {
        assert!(mime.split(';').any(|t| t == common), "缺少 {common}");
    }
}
