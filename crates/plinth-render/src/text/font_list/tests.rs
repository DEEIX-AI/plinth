//! `font_list` 的测试：已安装字族的排序与等宽判断、按宽松写法查找，以及读取字体文件的名字表。

use super::*;

#[test]
fn families_are_sorted_and_deduplicated_ignoring_how_names_are_written() {
    let family = |name: &str| FontFamily {
        name: name.to_owned(),
        monospace: false,
        latin: true,
        cjk: false,
        file: FontFile::first("a.ttf"),
    };
    let names: Vec<String> = sorted(vec![
        family("Zed"),
        family("apple"),
        family("Maple Mono"),
        family("MapleMono"),
    ])
    .into_iter()
    .map(|family| family.name)
    .collect();
    assert_eq!(names, ["apple", "Maple Mono", "Zed"]);
}

#[cfg(target_os = "macos")]
#[test]
fn scanning_font_files_reads_families_and_prefers_the_regular_face() {
    let paths = ["/System/Library/Fonts/Menlo.ttc", "/etc/hosts"].map(std::path::PathBuf::from);
    let families = scan(paths.iter());
    assert_eq!(families.len(), 1);
    assert_eq!(families[0].name, "Menlo");
    assert!(families[0].monospace);
    assert_eq!(
        families[0].file.postscript.as_deref(),
        Some("Menlo-Regular")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn installed_families_report_latin_cjk_traits_and_index_lookup() {
    let fonts = installed_fonts();
    let helvetica_idx = find_installed_family("helvetica").unwrap();
    assert_eq!(fonts[helvetica_idx].name, "Helvetica");
    assert!(fonts[helvetica_idx].latin);
    assert!(!fonts[helvetica_idx].cjk);

    let pingfang_idx = find_installed_family("PingFang SC").unwrap();
    assert!(fonts[pingfang_idx].latin);
    assert!(fonts[pingfang_idx].cjk);
    assert_eq!(find_installed_family("plinth-no-such-font"), None);
}
