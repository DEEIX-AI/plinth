//! `version` 的测试：预发布版本与旧格式版本号的排序稳定。

use super::*;

#[test]
fn prereleases_and_legacy_versions_have_stable_order() {
    let ordered = [
        "1.0.0-alpha",
        "1.0.0-alpha.1",
        "1.0.0-alpha.beta",
        "1.0.0-beta",
        "1.0.0-beta.2",
        "1.0.0-beta.11",
        "1.0.0-rc.1",
        "1.0.0",
        "1.0.0.1",
    ];
    for pair in ordered.windows(2) {
        assert_eq!(
            compare_versions(pair[0], pair[1]),
            Ordering::Less,
            "{pair:?}"
        );
        assert_eq!(compare_versions(pair[1], pair[0]), Ordering::Greater);
    }
    assert_eq!(
        compare_versions("1.0.0+build.1", "1.0.0+build.2"),
        Ordering::Equal
    );
    assert_eq!(compare_versions("1.0", "1.0.0"), Ordering::Equal);
    assert_eq!(compare_versions("0.1.368.1", "0.1.368"), Ordering::Greater);
}

#[test]
fn stable_channel_allows_downgrading_beta_to_stable_only() {
    // 切回稳定版通道时，正式版高于测试版（支持 0.1.0-beta.N -> 0.0.8 应用内回退）。
    assert_eq!(
        compare_versions_for_channel("0.1.0-beta.3", "0.0.8", UpdateChannel::Stable),
        Ordering::Less
    );
    assert_eq!(
        compare_versions_for_channel("0.0.8", "0.1.0-beta.3", UpdateChannel::Stable),
        Ordering::Greater
    );

    // 同一通道内绝不降级旧稳定版或旧测试版。
    assert_eq!(
        compare_versions_for_channel("0.1.0", "0.0.8", UpdateChannel::Stable),
        Ordering::Greater
    );
    assert_eq!(
        compare_versions_for_channel("0.0.8", "0.0.8", UpdateChannel::Stable),
        Ordering::Equal
    );
    assert_eq!(
        compare_versions_for_channel("0.1.0-beta.3", "0.1.0-beta.2", UpdateChannel::Beta),
        Ordering::Greater
    );

    // 测试版通道下新测试版和正式版毕业升级仍遵循 SemVer。
    assert_eq!(
        compare_versions_for_channel("0.1.0-beta.2", "0.1.0-beta.3", UpdateChannel::Beta),
        Ordering::Less
    );
    assert_eq!(
        compare_versions_for_channel("0.1.0-beta.3", "0.1.0", UpdateChannel::Beta),
        Ordering::Less
    );
    assert_eq!(
        compare_versions_for_channel("0.1.0-beta.3", "0.1.0", UpdateChannel::Stable),
        Ordering::Less
    );
}
