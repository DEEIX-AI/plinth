//! `theme` 的测试：文件类型图标的识别顺序、各套配色的对比度底线、对比度保护与项目徽章。

use super::*;

#[test]
fn file_kinds_follow_whole_names_then_extensions() {
    use FileGlyph::*;
    let glyph = |name: &str| file_kind(name).0;
    assert_eq!(glyph("photo.HEIC"), Image);
    assert_eq!(glyph("logo.svg"), Image);
    assert_eq!(glyph("song.flac"), Audio);
    assert_eq!(glyph("clip.mov"), Video);
    assert_eq!(glyph("Inter.woff2"), Font);
    assert_eq!(glyph("dist.tar.gz"), Archive);
    assert_eq!(glyph("libfoo.dylib"), Binary);
    assert_eq!(glyph("Cargo.lock"), Lock);
    assert_eq!(glyph("id_ed25519.pub"), Lock);
    // 整个名字先认：没有扩展名的、点开头的、带点的。
    assert_eq!(glyph("Dockerfile"), Docker);
    assert_eq!(glyph("Dockerfile.dev"), Docker);
    assert_eq!(glyph("docker-compose.yml"), Docker);
    assert_eq!(glyph(".dockerignore"), Docker);
    assert_eq!(glyph("Makefile"), Shell);
    assert_eq!(glyph("go.mod"), Package);
    assert_eq!(glyph("package.json"), Package);
    assert_eq!(glyph("Cargo.toml"), Package);
    assert_eq!(glyph(".env.local"), Key);
    assert_eq!(glyph(".gitignore"), Git);
    assert_eq!(glyph(".gitattributes"), Git);
    assert_eq!(glyph("LICENSE"), License);
    assert_eq!(glyph("LICENSE.md"), License);
    assert_eq!(glyph("README.zh-CN.md"), Info);
    assert_eq!(glyph("NOTES.md"), Markdown);
    assert_eq!(glyph("turbo.json"), Json);
    assert_eq!(glyph("config.yaml"), Config);
    assert_eq!(glyph("ruff.toml"), Config);
    assert_eq!(glyph(".editorconfig"), Config);
    // NOTICE 是普通文档，LICENSE 才是许可证。
    assert_eq!(glyph("NOTICE.txt"), Text);
    assert_eq!(glyph("NOTICE"), Text);
    assert_eq!(glyph("COPYING"), License);
    assert_eq!(glyph("COPYING.LESSER"), License);
    assert_eq!(glyph("LICENSE-MIT"), License);
    assert_eq!(glyph("LICENSE_APACHE"), License);
    // 扩展名说明了是什么时不按名字认：这些是代码。
    assert_eq!(glyph("copying.rs"), Letters("RS"));
    assert_eq!(glyph("notice.rs"), Letters("RS"));
    assert_eq!(glyph("readme.py"), Letters("PY"));
    assert_eq!(glyph("license.json"), Json);
    // 扩展名表没有、编辑器能高亮的：按该语言的主扩展名配图标。
    assert_eq!(glyph("BUILD.bzl"), Letters("PY"));
    assert_eq!(file_kind("build.zon"), file_kind("build.zig"));
    assert_eq!(file_kind("main.tftest"), file_kind("main.tf"));
    assert_eq!(file_kind("index.php5"), file_kind("index.php"));
    assert_eq!(glyph("data.tab"), Table);
    assert_eq!(glyph("notes.mkd"), Markdown);
    // 界面文字的翻译、私钥、direnv 的脚本。
    assert_eq!(glyph("menu.ftl"), Data);
    assert_eq!(glyph("zh_CN.po"), Data);
    assert_eq!(glyph("Localizable.xcstrings"), Data);
    assert_eq!(glyph("server.key"), Lock);
    assert_eq!(glyph(".envrc"), Shell);
    assert_eq!(glyph(".env"), Key);
    assert_eq!(glyph("VERSION"), Plain);
    assert_eq!(glyph("README-zh.md"), Info);
}

#[test]
fn file_kinds_cover_each_ecosystem() {
    use FileGlyph::*;
    let glyph = |name: &str| file_kind(name).0;
    // 各生态的锁文件按整个名字认，不当成 JSON、YAML、TOML、HCL。
    for name in [
        "npm-shrinkwrap.json",
        "deno.lock",
        "pdm.lock",
        "Package.resolved",
        "pubspec.lock",
        "Manifest.toml",
        "go.work.sum",
        ".terraform.lock.hcl",
        "gradle.lockfile",
        "packages.lock.json",
    ] {
        assert_eq!(glyph(name), Lock, "{name}");
    }
    // 包的清单：整个名字或扩展名。
    for name in [
        "Package.swift",
        "pubspec.yaml",
        "mix.exs",
        "build.sbt",
        "Project.toml",
        "deno.json",
        "settings.gradle.kts",
        "requirements-dev.txt",
        "vcpkg.json",
        "App.csproj",
        "Plinth.sln",
        "demo.cabal",
        "project.pbxproj",
    ] {
        assert_eq!(glyph(name), Package, "{name}");
    }
    // 构建脚本与 Makefile 同一个提示符；Bazel 的 BUILD 不当成 Python。
    for name in [
        "BUILD",
        "BUILD.bazel",
        "MODULE.bazel",
        "meson.build",
        "gradlew",
        "Makefile.am",
    ] {
        assert_eq!(glyph(name), Shell, "{name}");
    }
    assert_eq!(glyph(".tool-versions"), Config);
    assert_eq!(glyph(".python-version"), Config);
    // 各种 ignore 文件、模板、用文字写的图。
    for name in [".stylelintignore", ".vscodeignore", ".gcloudignore"] {
        assert_eq!(glyph(name), Data, "{name}");
    }
    for name in ["page.hbs", "base.html.j2", "index.pug", "Index.cshtml"] {
        assert_eq!(glyph(name), Code, "{name}");
    }
    assert_eq!(glyph("flow.mmd"), Code);
    assert_eq!(glyph("arch.drawio"), Image);
    // 其他语言、脚本、二进制和证书。
    for name in [
        "solver.f90",
        "unit.pas",
        "main.adb",
        "top.vhd",
        "player.gd",
        "app.coffee",
    ] {
        assert_eq!(glyph(name), Code, "{name}");
    }
    assert_eq!(glyph("setup.vbs"), Shell);
    assert_eq!(glyph("native.pyd"), Binary);
    assert_eq!(glyph("vault.kdbx"), Lock);
    assert_eq!(glyph("report.qmd"), Markdown);
    // 轮转的日志按编辑器的识别仍是日志。
    assert_eq!(glyph("app.log.1"), Text);
    // 锁文件按整个名字认，不当成 JSON、YAML。
    assert_eq!(glyph("pnpm-lock.yaml"), Lock);
    assert_eq!(glyph("package-lock.json"), Lock);
    assert_eq!(glyph("users.csv"), Table);
    assert_eq!(glyph("schema.sql"), Database);
    assert_eq!(glyph("main.rb"), Letters("RB"));
    // 常见语言是缩写，JSX、TSX 和 JS、TS 同一个缩写、换个颜色。
    assert_eq!(glyph("app.ts"), Letters("TS"));
    assert_eq!(glyph("App.tsx"), Letters("TS"));
    assert_ne!(file_kind("app.ts").1, file_kind("App.tsx").1);
    assert_eq!(glyph("Index.ets"), Letters("ETS"));
    assert_eq!(file_kind("Index.ets").1, file_kind("app.ts").1);
    assert_eq!(glyph("index.mjs"), Letters("JS"));
    assert_eq!(glyph("main.py"), Letters("PY"));
    assert_eq!(glyph("main.go"), Letters("GO"));
    assert_eq!(glyph("lib.rs"), Letters("RS"));
    assert_eq!(glyph("main.c"), Letters("C"));
    assert_eq!(glyph("main.cpp"), Letters("C++"));
    assert_eq!(glyph("Main.java"), Java);
    assert_eq!(glyph("App.vue"), Code);
    // `file_kind` 给出的每种记号都在 `FileGlyph::ALL` 里：目录菜单按它事先画图标。
    let samples = [
        "a.ts",
        "a.ets",
        "a.js",
        "a.py",
        "a.go",
        "a.rs",
        "a.c",
        "a.cpp",
        "a.cs",
        "a.kt",
        "a.rb",
        "a.swift",
        "a.java",
        "a.json",
        "a.yaml",
        "a.toml",
        "a.md",
        "Dockerfile",
        ".gitignore",
        "LICENSE",
        "README",
        ".env",
        "package.json",
        "a.csv",
        "a.sql",
        "a.txt",
        "a.bin",
        "a.png",
        "a.zip",
        "a.mp3",
        "a.mp4",
        "a.ttf",
        "a.lock",
        "a.sh",
        "a.vue",
        "a.xyz",
    ];
    for name in samples {
        assert!(FileGlyph::ALL.contains(&glyph(name)), "{name}");
    }
    assert_eq!(glyph("whatever.xyz"), Plain);
}

#[test]
fn project_badges_take_the_initials_and_the_given_color() {
    let light = Palette(plinth_theme::PLINTH_DAY);
    let badge = light.project_badge("grok2api", 3);
    assert_eq!(badge.initials, "GR");
    assert_eq!((badge.background, badge.text), light.badges[3]);
    assert_eq!(light.project_badge("Plinth-Notes", 0).initials, "PL");
    // 全角字符占两个显示列，只取一个；半角字符之后放不下全角字符时只取半角字符。
    assert_eq!(light.project_badge("中文项目", 0).initials, "中");
    assert_eq!(light.project_badge("한글", 0).initials, "한");
    assert_eq!(light.project_badge("a中文", 0).initials, "A");
    assert_eq!(light.project_badge("中a", 0).initials, "中");
    assert_eq!(light.project_badge("straße", 0).initials, "ST");
    assert_eq!(light.project_badge("ßeta", 0).initials, "SS");
    assert_eq!(light.project_badge("--", 0).initials, "W");

    // 十种颜色互不相同，深色、浅色两套配色都是如此。
    for palette in plinth_theme::LIGHT_THEMES
        .iter()
        .chain(&plinth_theme::DARK_THEMES)
        .map(|t| t.palette)
    {
        for (i, a) in palette.badges.iter().enumerate() {
            assert!(palette.badges[i + 1..].iter().all(|b| b.0 != a.0), "{i}");
        }
    }
}
