//! Build the native extension for the same architecture and deployment target as the app.
use super::{BUNDLE_ID, Command, Path, root, run};
use std::fs;

pub(super) fn embed(
    contents: &Path,
    built: &Path,
    arch: &str,
    version: &str,
) -> Result<(), String> {
    let source = root().join("crates/plinth-quicklook");
    let bundle = contents.join("PlugIns/PlinthQuickLook.appex");
    let dir = bundle.join("Contents");
    let binary = dir.join("MacOS/PlinthQuickLook");
    let io = |e: std::io::Error| e.to_string();
    fs::create_dir_all(dir.join("MacOS")).map_err(io)?;
    let plist = fs::read_to_string(source.join("Info.plist"))
        .map_err(io)?
        .replace("@BUNDLE_ID@", BUNDLE_ID)
        .replace("@VERSION@", version);
    fs::write(dir.join("Info.plist"), plist).map_err(io)?;
    fs::copy(
        source.join("Quick Look.md"),
        contents.join("Resources/Quick Look.md"),
    )
    .map_err(io)?;
    run(Command::new("xcrun")
        .current_dir(&source)
        .args([
            "swiftc",
            "-O",
            "-swift-version",
            "5",
            "-application-extension",
            "-parse-as-library",
            "-target",
            &format!("{arch}-apple-macosx11.0"),
            "-file-prefix-map",
            &format!("{}=/plinth", root().display()),
            "-import-objc-header",
            "Bridge.h",
            "PreviewViewController.swift",
            "-Xlinker",
            "-e",
            "-Xlinker",
            "_NSExtensionMain",
            "-Xlinker",
            "-dead_strip",
        ])
        .arg(built.join("libplinth_quicklook.a"))
        .arg("-o")
        .arg(binary))?;
    run(Command::new("codesign")
        .args(["--force", "--sign", "-", "--entitlements"])
        .arg(source.join("QuickLook.entitlements"))
        .arg(bundle))
}
