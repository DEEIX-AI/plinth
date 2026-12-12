//! `lang` 模块的测试：按文件名与扩展名识别语言、Dockerfile 指令的适用范围，以及按 id 与名字
//! 查找语言。
//!
//! 关键字与内置名表按常用词抽样检查，覆盖相近语言不混入、词表扩充后仍能识别常见词两项要求。

use super::*;

#[test]
fn detects_by_name_and_extension() {
    // 样本覆盖常见扩展名、大写扩展名、无扩展名的文件名（`Makefile`、`Cargo.lock`）和以点开头的
    // 配置文件名；`README` 没有扩展名。
    assert_eq!(detect("main.PY").id, "python");
    assert_eq!(detect("Makefile").name, "Makefile");
    assert_eq!(detect("build.sh").name, "Shell");
    assert_eq!(detect("Cargo.lock").name, "TOML");
    assert_eq!(detect("rustfmt.toml").name, "TOML");
    assert_eq!(detect("ci.yml").name, "YAML");
    assert_eq!(detect("阅读与书单.base").id, "base");
    assert_eq!(detect("setup.cfg").name, "INI");
    assert_eq!(detect(".env").name, "Dotenv");
    assert_eq!(detect(".gitignore").name, "Ignore");
    assert_eq!(detect("main.cpp").name, "C++");
    assert_eq!(detect("main.c").name, "C");
    assert_eq!(detect("App.kt").name, "Kotlin");
    assert_eq!(detect("ContentView.swift").name, "Swift");
    assert_eq!(detect("index.html").name, "HTML");
    assert_eq!(detect("style.less").name, "Less");
    assert_eq!(detect("README").id, "text");
    assert_eq!(detect("a.ts").indent_unit, "  ");
    assert_eq!(detect("Makefile").indent_unit, "\t");
    assert_eq!(detect("rules.mk").indent_unit, "\t");
    assert_eq!(detect("Dockerfile.rs").id, "rust");
    assert_eq!(detect("Makefile.md").id, "markdown");
    assert_eq!(detect("Dockerfile.dev").id, "dockerfile");
}

#[test]
fn finds_by_id_or_name_ignoring_case() {
    assert_eq!(find("json").map(|l| l.name), Some("JSON"));
    assert_eq!(find("C++").map(|l| l.id), Some("cpp"));
    assert_eq!(find("objective-c").map(|l| l.name), Some("Objective-C"));
    assert!(find("text").is_none() && find("Plain Text").is_none());
    assert!(find("cobol").is_none());
    // 各语言的 id 和名字互不相同，按哪个查找都能找到同一种语言。
    for language in languages() {
        assert_eq!(find(language.id).map(|l| l.id), Some(language.id));
        assert_eq!(find(language.name).map(|l| l.id), Some(language.id));
    }
}

#[test]
fn detects_scripts_by_shebang() {
    let by_shebang = |line: &str| detect_with_first_line("script", line).name;
    assert_eq!(by_shebang("#!/bin/bash"), "Shell");
    assert_eq!(by_shebang("#!/usr/bin/env python3.12"), "Python");
    assert_eq!(by_shebang("#!/usr/bin/env -S node --flag"), "JavaScript");
    assert_eq!(by_shebang("#!/usr/bin/env ts-node"), "TypeScript");
    assert_eq!(by_shebang("#!/usr/bin/env tsx"), "TypeScript");
    assert_eq!(by_shebang("#!/usr/bin/ruby -w"), "Ruby");
    assert_eq!(by_shebang("#!/usr/bin/env pwsh"), "PowerShell");
    assert_eq!(by_shebang("not a shebang"), "Plain Text");
    // 按文件名认得出时不看首行。
    assert_eq!(detect_with_first_line("a.py", "#!/bin/sh").name, "Python");
}

#[test]
fn names_and_related_languages() {
    let name = |file: &str, line: &str, col: usize| {
        let chars: Vec<char> = line.chars().collect();
        detect(file)
            .name_range(&chars, col)
            .map(|r| chars[r].iter().collect::<String>())
    };
    assert_eq!(name("a.css", ".my-class {", 3).as_deref(), Some("my-class"));
    assert_eq!(
        name("a.css", "  --main-color: red", 4).as_deref(),
        Some("--main-color")
    );
    assert_eq!(name("a.php", "echo $total;", 7).as_deref(), Some("$total"));
    assert_eq!(name("a.rb", "if valid? then", 4).as_deref(), Some("valid?"));
    assert_eq!(name("a.rb", "@name = 1", 3).as_deref(), Some("@name"));
    assert_eq!(name("a.js", "const $el = 1", 7).as_deref(), Some("$el"));
    assert_eq!(name("a.clj", "(if-let [x]", 2).as_deref(), Some("if-let"));
    // 光标紧挨在名字之后也取这个名字；其他语言中 `-` 不属于名字。
    assert_eq!(name("a.rs", "a-b", 1).as_deref(), Some("a"));
    assert_eq!(name("a.rs", "x  ", 2), None);
    assert!(detect("a.rs").is_name("名字") && !detect("a.rs").is_name("1x"));

    assert!(detect("a.c").is_related(detect("b.hpp")));
    assert!(detect("a.ts").is_related(detect("App.vue")));
    assert!(detect("Index.ets").is_related(detect("a.ts")));
    assert!(detect("a.ts").is_related(detect("Index.ets")));
    assert!(!detect("Index.ets").is_related(detect("a.rs")));
    assert!(detect("a.css").is_related(detect("index.html")));
    assert!(!detect("a.rs").is_related(detect("README.md")));
}
