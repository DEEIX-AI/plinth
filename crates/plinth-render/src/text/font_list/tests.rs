//! `font_list` 的测试：已安装字族的排序与等宽判断、按宽松写法查找，以及读取字体文件的名字表。

use super::*;

#[test]
fn families_are_sorted_and_deduplicated_ignoring_how_names_are_written() {
    let family = |name: &str| FontFamily {
        name: name.to_owned(),
        localized_name: None,
        aliases: Vec::new(),
        monospace: false,
        pixel_grid: false,
        serif: false,
        system: false,
        latin: true,
        cjk: false,
        coverage: Coverage::default(),
        file: FontFile::first("a.ttf"),
    };
    let names: Vec<String> = sorted(vec![
        family("Zebra"),
        family("apple"),
        family("Maple Mono"),
        family("MapleMono"),
    ])
    .into_iter()
    .map(|family| family.name)
    .collect();
    assert_eq!(names, ["apple", "Maple Mono", "Zebra"]);
}

#[test]
fn font_family_matches_localized_aliases_and_normalized_queries() {
    let family = FontFamily {
        name: "Source Han Sans SC".to_owned(),
        localized_name: Some("思源黑体".to_owned()),
        aliases: vec!["SourceHanSansSC-Regular".to_owned()],
        monospace: false,
        pixel_grid: false,
        serif: false,
        system: false,
        latin: true,
        cjk: true,
        coverage: Coverage::default(),
        file: FontFile::first("SourceHanSansSC.otf"),
    };
    assert!(family.matches_query("source han"));
    assert!(family.matches_query("SourceHanSans"));
    assert!(family.matches_query("思源"));
    assert!(family.matches_query("Regular"));
    assert!(!family.matches_query("MapleMono"));
    assert!(family.matches_name("思源黑体"));
    assert!(family.matches_name("sourcehansanssc"));

    let mut catalog = Catalog {
        system: Some(vec![family.clone()].into()),
        ..Catalog::default()
    };
    catalog.rebuild();
    assert_eq!(catalog.names.get("思源黑体"), Some(&0));
    assert_eq!(catalog.names.get("sourcehansansscregular"), Some(&0));
    let mut added = family;
    added.name = "SourceHanSansSC-Regular".to_owned();
    catalog.application.push(added);
    catalog.rebuild();
    assert_eq!(catalog.names.get("sourcehansansscregular"), Some(&1));
    catalog.application.clear();
    catalog.rebuild();
    assert_eq!(catalog.names.get("sourcehansansscregular"), Some(&0));
}

#[cfg(target_os = "macos")]
#[test]
fn scanning_font_files_reads_families_and_prefers_the_regular_face() {
    let paths = ["/System/Library/Fonts/Menlo.ttc", "/etc/hosts"].map(std::path::PathBuf::from);
    let families = scan(paths.iter());
    assert_eq!(families.len(), 1);
    assert_eq!(families[0].name, "Menlo");
    assert!(families[0].monospace);
    assert!(families[0].covers('A'));
    assert!(!families[0].covers('汉'));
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
    assert_eq!(
        find_installed_family("苹方-简"),
        Some(pingfang_idx),
        "localized Chinese family name should resolve to PingFang SC"
    );
    if std::path::Path::new("/System/Library/Fonts/Supplemental/Iowan Old Style.ttc").is_file() {
        let iowan = find_installed_family("Iowan Old Style").unwrap();
        assert!(fonts[iowan].serif);
        assert!(fonts[iowan].system);
    }
    assert!(
        find_installed_family("Apple Braille").is_none(),
        "non-text symbol/braille utility fonts should be filtered from installed catalog"
    );
    assert!(
        find_installed_family("Abyssinica SIL").is_none(),
        "single-script supplemental fallback fonts should be excluded from default catalog"
    );
    assert_eq!(find_installed_family("plinth-no-such-font"), None);
}

#[test]
fn application_family_lookup_does_not_require_system_scan() {
    let mut catalog = Catalog::default();
    let app_font = FontFamily {
        name: "Plinth Private Test Font".to_owned(),
        localized_name: Some("私有测试字体".to_owned()),
        aliases: vec!["PlinthPrivateTest".to_owned()],
        monospace: false,
        pixel_grid: false,
        serif: false,
        system: false,
        latin: true,
        cjk: true,
        coverage: Coverage::default(),
        file: FontFile::first("private.ttf"),
    };
    catalog.application.push(app_font);
    assert!(catalog.system.is_none());
    assert!(catalog.combined.is_none());
    assert!(
        catalog
            .application
            .iter()
            .any(|f| f.matches_name("私有测试字体"))
    );

    // Also test global helper with an isolated name check returning None safely when absent.
    assert!(find_application_family("").is_none());
    assert!(find_application_family("plinth-missing-app-font-xyz").is_none());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn font_catalog_cache_round_trips_and_invalidates_on_change() {
    let _ = cache::default_cache_path();
    let dir = std::env::temp_dir().join(format!("plinth-font-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let font_a = dir.join("Alpha.ttf");
    let font_b = dir.join("Beta.ttf");
    std::fs::write(&font_a, b"font-a-v1").unwrap();
    let cache_file = dir.join("font-catalog-v1.bin");

    let families = vec![FontFamily {
        name: "Alpha".to_owned(),
        localized_name: Some("阿尔法".to_owned()),
        aliases: vec!["Alpha-Regular".to_owned()],
        monospace: true,
        pixel_grid: false,
        serif: true,
        system: true,
        latin: true,
        cjk: false,
        coverage: Coverage(vec![(65, 90), (97, 122)].into()),
        file: FontFile {
            path: font_a.clone(),
            postscript: Some("Alpha-Regular".to_owned()),
            index: Some(0),
        },
    }];

    let fp1 = cache::fingerprint(std::slice::from_ref(&font_a));
    cache::save(&cache_file, fp1, &families);
    assert_eq!(cache::load(&cache_file, fp1), Some(families));

    // Adding a file invalidates the cache.
    std::fs::write(&font_b, b"font-b").unwrap();
    let fp2 = cache::fingerprint(&[font_a.clone(), font_b]);
    assert_eq!(cache::load(&cache_file, fp2), None);

    // Modifying size/content invalidates the cache.
    std::fs::write(&font_a, b"font-a-v2-longer").unwrap();
    let fp3 = cache::fingerprint(&[font_a]);
    assert_eq!(cache::load(&cache_file, fp3), None);

    // Corrupt payload fails cleanly.
    std::fs::write(&cache_file, b"CORRUPT").unwrap();
    assert_eq!(cache::load(&cache_file, fp1), None);

    // Wrong version fails cleanly.
    let mut bad_ver = std::fs::read(&cache_file).unwrap_or_default();
    bad_ver.extend_from_slice(b"PLFC\x02\x00\x00\x00");
    std::fs::write(&cache_file, bad_ver).unwrap();
    assert_eq!(cache::load(&cache_file, fp1), None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn prefilters_reject_non_text_and_supplemental_fonts_before_loading() {
    use std::path::Path;

    assert!(is_rejected_catalog_name(".SF NS"));
    assert!(is_rejected_catalog_name("Apple Color Emoji"));
    assert!(is_rejected_catalog_name("Abyssinica SIL"));
    assert!(!is_rejected_catalog_name("PingFang SC"));
    assert!(!is_rejected_catalog_name("JetBrains Mono"));

    assert!(is_rejected_font_path(Path::new(
        "/System/Library/Fonts/Apple Color Emoji.ttc"
    )));
    assert!(is_rejected_font_path(Path::new(
        "/System/Library/Fonts/Supplemental/AbyssinicaSIL.ttf"
    )));
    assert!(is_rejected_font_path(Path::new(
        "/System/Library/Fonts/Supplemental/AbyssinicaSIL-Regular.ttf"
    )));
    assert!(is_rejected_font_path(Path::new(
        "/System/Library/Fonts/LastResort.otf"
    )));
    assert!(!is_rejected_font_path(Path::new(
        "/System/Library/Fonts/Menlo.ttc"
    )));
    assert!(!is_rejected_font_path(Path::new(
        "/System/Library/Fonts/Menlo-Regular.ttf"
    )));
    assert!(!is_rejected_font_path(Path::new(
        "/System/Library/Fonts/PingFangSC-Regular.ttf"
    )));
}

#[test]
fn coverage_handles_gaps_and_non_bmp_characters() {
    let coverage = Coverage(Arc::from([(65, 68), (92, 92), (0x20000, 0x20001)]));
    for c in ['A', 'D', '\\', '𠀀'] {
        assert!(coverage.contains(c));
    }
    for c in ['0', 'E', '汉', char::MAX] {
        assert!(!coverage.contains(c));
    }
}

#[test]
fn pixel_grid_is_independent_of_family_name_and_fixed_pitch() {
    for family in installed_fonts().iter() {
        if family.matches_name("Departure Mono") {
            assert!(family.pixel_grid);
        } else if [
            "Menlo",
            "Monaco",
            "SF Mono",
            "JetBrains Mono",
            "Courier New",
        ]
        .iter()
        .any(|name| family.matches_name(name))
        {
            assert!(!family.pixel_grid, "{}", family.name);
        }
    }
}

#[test]
fn fingerprint_with_extra_changes_when_extra_names_change() {
    let a = cache::fingerprint_with_extra(&[], &["Alpha".to_owned(), "Beta".to_owned()]);
    let b = cache::fingerprint_with_extra(&[], &["Beta".to_owned(), "Alpha".to_owned()]);
    let c = cache::fingerprint_with_extra(&[], &["Alpha".to_owned(), "Gamma".to_owned()]);
    assert_eq!(a, b);
    assert_ne!(a, c);
}

#[test]
fn installed_fonts_cached_is_true_after_load() {
    let _ = installed_fonts();
    assert!(installed_fonts_cached());
}
