//! `lexer` 模块的测试：各语言的 token、跨行状态、原始字符串与反引号转义、注释规则与键识别。

use super::*;
use crate::lang::detect;

fn lex(file: &str, line: &str, state: LineState) -> (Vec<(String, TokenKind)>, LineState) {
    let chars: Vec<char> = line.chars().collect();
    let mut tokens = Vec::new();
    let next = highlight_line(detect(file), &chars, state, &mut tokens);
    assert_eq!(
        scan_line(detect(file), &chars, state),
        next,
        "只推算状态时结果应一致"
    );

    let out = tokens
        .iter()
        .map(|t| (chars[t.start..t.end].iter().collect(), t.kind))
        .collect();
    (out, next)
}

/// 回归：TOML、YAML、INI 中的撇号被当成字符串的开头；TOML 的字面字符串按反斜杠转义
/// 处理，行内其后部分都被当作字符串。
#[test]
fn config_single_quotes_are_literal_and_apostrophes_are_text() {
    let strings = |file: &str, line: &str| -> (Vec<String>, LineState) {
        let (tokens, next) = lex(file, line, LineState::Normal);
        let strings = tokens
            .into_iter()
            .filter(|(_, k)| *k == TokenKind::String)
            .map(|(s, _)| s)
            .collect();
        (strings, next)
    };
    // 字面字符串里没有转义：末尾的反斜杠不转义收尾的单引号。
    let (found, _) = strings("a.toml", r"path = 'C:\dir\' # 目录");
    assert_eq!(found, [r"'C:\dir\'"]);
    let (found, next) = strings("a.toml", r"re = '''\d\'''");
    assert_eq!(found, [r"'''\d\'''"]);
    assert_eq!(next, LineState::Normal);
    // 值里紧跟字母的单引号是撇号。
    let (found, _) = strings("a.yaml", "title: Don't panic # 注释");
    assert!(found.is_empty(), "{found:?}");
    let (found, _) = strings("a.ini", "name = it's 'quoted'");
    assert_eq!(found, ["'quoted'"]);
    // 双引号字符串仍然有转义，转义序列单独着色。
    let (tokens, _) = lex("a.toml", r#"s = "a\"b""#, LineState::Normal);
    assert_eq!(
        tokens[1..],
        [
            ("\"a".into(), TokenKind::String),
            (r#"\""#.into(), TokenKind::Escape),
            ("b\"".into(), TokenKind::String),
        ]
    );
}

#[test]
fn python_docstring_spans_lines() {
    let (_, next) = lex("a.py", "    \"\"\"文档开始", LineState::Normal);
    assert_eq!(next, LineState::TripleDouble);
    let (tokens, next) = lex("a.py", "结束\"\"\" + x", next);
    assert_eq!(tokens[0], ("结束\"\"\"".into(), TokenKind::String));
    assert_eq!(next, LineState::Normal);
}

#[test]
fn rust_comments_strings_and_lifetimes() {
    let (_, next) = lex("a.rs", "let x = 1; /* start", LineState::Normal);
    assert_eq!(next, LineState::BlockComment { index: 0, depth: 1 });

    let (tokens, next) = lex("a.rs", "end */ fn f<'a>(c: char) { 'x' }", next);
    assert_eq!(tokens[0], ("end */".into(), TokenKind::Comment));
    assert!(tokens.contains(&("'x'".into(), TokenKind::String)));
    assert!(!tokens.iter().any(|(s, _)| s.contains("'a")));
    assert_eq!(next, LineState::Normal);
    // 转义的字符字面量整段着色，被转义的单引号不收尾。
    let (tokens, _) = lex("a.rs", r"let q = '\''; let b = '\\';", LineState::Normal);
    assert!(tokens.contains(&(r"'\''".into(), TokenKind::String)));
    assert!(tokens.contains(&(r"'\\'".into(), TokenKind::String)));

    let (_, next) = lex("a.rs", r#"let s = "first \"line"#, LineState::Normal);
    assert_eq!(next, LineState::DoubleQuote);
    let (tokens, next) = lex("a.rs", "second\"; x", next);
    assert_eq!(tokens[0], ("second\"".into(), TokenKind::String));
    assert_eq!(next, LineState::Normal);
}

#[test]
fn raw_strings_have_no_escapes_and_close_on_their_hashes() {
    // 反斜杠不转义：`r"C:\"` 在第二个引号处结束，之后仍按代码处理。
    let (tokens, next) = lex("a.rs", r#"let p = r"C:\"; x"#, LineState::Normal);
    assert!(tokens.contains(&(r#"r"C:\""#.into(), TokenKind::String)));
    assert_eq!(next, LineState::Normal);

    // `r#"…"#` 里的双引号不收尾，跨行时状态带到下一行。
    let (tokens, next) = lex("a.rs", r##"let j = r#"{"a": 1"##, LineState::Normal);
    assert_eq!(tokens.last().unwrap().1, TokenKind::String);
    assert_eq!(next, LineState::Raw1);
    let (tokens, next) = lex("a.rs", r##"  "b": 2}"#; y"##, next);
    assert_eq!(tokens[0], (r##"  "b": 2}"#"##.into(), TokenKind::String));
    assert_eq!(next, LineState::Normal);

    // 名字里的 `r` 不是原始字符串的开头。
    let (_, next) = lex("a.rs", r#"let bar"#, LineState::Normal);
    assert_eq!(next, LineState::Normal);
}

#[test]
fn backslashes_escape_inside_backticks_only_where_they_do() {
    // Markdown 行内代码和 Go 原始字符串中的反斜杠不是转义，收尾的反引号仍然收尾。
    let (_, next) = lex("a.md", r"按 `\` 转义", LineState::Normal);
    assert_eq!(next, LineState::Normal);
    let (_, next) = lex("a.go", r"strings.TrimSuffix(p, `\`)", LineState::Normal);
    assert_eq!(next, LineState::Normal);
    // JS 模板字符串中的反斜杠是转义。
    let (_, next) = lex("a.js", r"const s = `a\`", LineState::Normal);
    assert_eq!(next, LineState::Backtick);
}

#[test]
fn hash_lines_and_tokens_are_ordered() {
    use TokenKind::*;
    let c = |line: &str| lex("a.h", line, LineState::Normal);
    let own = |items: &[(&str, TokenKind)]| -> Vec<(std::string::String, TokenKind)> {
        items
            .iter()
            .map(|(text, kind)| ((*text).to_owned(), *kind))
            .collect()
    };
    // 指令、宏名、值和行尾注释各自着色。
    assert_eq!(
        c("  #include <stdio.h> // io").0,
        own(&[
            ("#include", Decorator),
            ("<stdio.h>", String),
            ("// io", Comment)
        ])
    );
    assert_eq!(
        c("#include \"app/config.h\"").0,
        own(&[("#include", Decorator), ("\"app/config.h\"", String)])
    );
    assert_eq!(c("#ifndef APP_CONFIG_H").0, own(&[("#ifndef", Decorator)]));
    assert_eq!(
        c("#define APP_CONFIG_H").0,
        own(&[("#define", Decorator), ("APP_CONFIG_H", Function)])
    );
    assert_eq!(
        c("# define BOARD_ETH_MDC_PIN   GPIO_PIN_1").0,
        own(&[("# define", Decorator), ("BOARD_ETH_MDC_PIN", Function)])
    );
    assert_eq!(
        c("#define BOARD_ETH_CLK_EN()  __HAL_RCC_ETH_CLK_ENABLE()").0,
        own(&[
            ("#define", Decorator),
            ("BOARD_ETH_CLK_EN", Function),
            ("__HAL_RCC_ETH_CLK_ENABLE", Function),
        ])
    );
    assert_eq!(
        c("#define TIMEOUT_MS 1500U /* per try */").0,
        own(&[
            ("#define", Decorator),
            ("TIMEOUT_MS", Function),
            ("1500U", Number),
            ("/* per try */", Comment),
        ])
    );
    assert_eq!(
        c("#if defined(DEBUG) && VERSION >= 2").0,
        own(&[("#if", Decorator), ("defined", Function), ("2", Number)])
    );
    assert_eq!(
        c("#endif // APP_CONFIG_H").0,
        own(&[("#endif", Decorator), ("// APP_CONFIG_H", Comment)])
    );
    // 指令行上开始的块注释延续到下一行。
    let (_, next) = c("#define LIMIT 8 /* the");
    assert!(matches!(next, LineState::BlockComment { .. }));
    // 之后是自由文字的指令整行着色，其中的撇号不开始字符。
    for line in ["#pragma mark - Don't", "#error can't build", "#"] {
        let (tokens, next) = c(line);
        assert_eq!(tokens, own(&[(line, Decorator)]));
        assert_eq!(next, LineState::Normal);
    }
    assert_eq!(
        lex("a.cs", "#region Don't touch", LineState::Normal).0,
        own(&[("#region Don't touch", Decorator)])
    );
    assert_eq!(
        lex("a.cs", "#if DEBUG // dev", LineState::Normal).0,
        own(&[("#if", Decorator), ("// dev", Comment)])
    );

    let chars: Vec<char> = "x = foo(1, \"a\")  # c".chars().collect();
    let mut tokens = Vec::new();
    highlight_line(detect("a.py"), &chars, LineState::Normal, &mut tokens);
    assert!(tokens.windows(2).all(|w| w[0].end <= w[1].start));
    assert_eq!(tokens.last().map(|t| t.end), Some(chars.len()));
}

#[test]
fn diff_lines_are_colored_as_a_whole() {
    let kind = |line: &str| {
        let (tokens, state) = lex("a.diff", line, LineState::Normal);
        assert_eq!(state, LineState::Normal);
        tokens.first().map(|(_, kind)| *kind)
    };
    assert_eq!(kind("--- a/main.rs"), Some(TokenKind::Keyword));
    assert_eq!(kind("+++ b/main.rs"), Some(TokenKind::Keyword));
    assert_eq!(kind("@@ -1,3 +1,4 @@"), Some(TokenKind::Function));
    assert_eq!(kind("+let x = \"a // b\";"), Some(TokenKind::Inserted));
    assert_eq!(kind("-/* gone"), Some(TokenKind::Deleted));
    assert_eq!(
        kind("\\ No newline at end of file"),
        Some(TokenKind::Comment)
    );
    // 上下文行不着色，其中的引号与注释符不影响下一行。
    assert_eq!(kind(" \"unclosed /* "), None);
}

#[test]
fn markdown_code_spans_and_fences() {
    // 没有配对的反引号是普通文本，不影响下一行。
    let (tokens, next) = lex("a.md", "按下 ` 键", LineState::Normal);
    assert!(tokens.is_empty());
    assert_eq!(next, LineState::Normal);

    // 收尾的反引号串与开头等长：内部较短的反引号串属于行内代码。
    let (tokens, _) = lex("a.md", "用 `` a ` b `` 和 `c`", LineState::Normal);
    assert_eq!(
        tokens,
        vec![
            ("`` a ` b ``".into(), TokenKind::String),
            ("`c`".into(), TokenKind::String),
        ]
    );

    // 没有指明语言的代码块整块按字符串着色：以 `#` 开头的行不是标题，孤立的反引号
    // 结束代码块。
    let (_, open) = lex("a.md", "```", LineState::Normal);
    assert_eq!(
        open,
        LineState::Fence {
            tilde: false,
            language: u8::MAX,
            inner: 0
        }
    );
    let (tokens, next) = lex("a.md", "# 注释 `x", open);
    assert_eq!(tokens, vec![("# 注释 `x".into(), TokenKind::String)]);
    assert_eq!(next, open);
    // 以 `~` 开头的行不结束反引号代码块。
    let (_, next) = lex("a.md", "~~~", next);
    assert_eq!(next, open);
    let (_, next) = lex("a.md", "  ```  ", next);
    assert_eq!(next, LineState::Normal);

    let (_, next) = lex("a.md", "~~~python", LineState::Normal);
    assert!(matches!(next, LineState::Fence { tilde: true, .. }));
    let (_, next) = lex("a.md", "~~~", next);
    assert_eq!(next, LineState::Normal);

    // 信息字符串中有反引号的是行内代码，不是代码块。
    let (_, next) = lex("a.md", "``` a ```", LineState::Normal);
    assert_eq!(next, LineState::Normal);
}

#[test]
fn js_template_interpolation_and_regex() {
    // 嵌套的模板字符串不会提前结束外层的字符串，插值内部按代码着色。
    let (tokens, next) = lex("a.js", "s = `a ${b ? `c` : 'd'} e`; x", LineState::Normal);
    assert_eq!(
        tokens,
        vec![
            ("`a ${".into(), TokenKind::String),
            ("`c`".into(), TokenKind::String),
            ("'d'".into(), TokenKind::String),
            ("} e`".into(), TokenKind::String),
        ]
    );
    assert_eq!(next, LineState::Normal);

    // 本行内没有闭合的插值按字符串内容处理，字符串跨行时状态带到下一行。
    let (_, next) = lex("a.js", "s = `a ${", LineState::Normal);
    assert_eq!(next, LineState::Backtick);
    let (tokens, next) = lex("a.js", "b} c` + f(1)", LineState::Backtick);
    assert_eq!(tokens[0], ("b} c`".into(), TokenKind::String));
    assert_eq!(next, LineState::Normal);

    // 正则中的反引号、引号和字符类中的斜杠不影响之后的代码。
    let (tokens, next) = lex("a.js", "s.replace(/`'[/]/g, '')", LineState::Normal);
    assert_eq!(tokens[1], ("/`'[/]/g".into(), TokenKind::String));
    assert_eq!(next, LineState::Normal);
    let (tokens, _) = lex("a.js", "return /a\\/b/.test(s)", LineState::Normal);
    assert_eq!(tokens[1], ("/a\\/b/".into(), TokenKind::String));

    // 值之后的斜杠是除号。
    for line in ["x = a / b / c", "x = f(a) / 2 / g(b)", "x = n[0] / 2 / 3"] {
        let (tokens, _) = lex("a.js", line, LineState::Normal);
        assert!(
            !tokens.iter().any(|(_, k)| *k == TokenKind::String),
            "{line}"
        );
    }

    // JSX：结束标签不是正则，正文中的撇号不开始字符串。
    let (tokens, _) = lex("a.jsx", "<li><a>Don't</a></li>", LineState::Normal);
    assert!(
        !tokens.iter().any(|(_, k)| *k == TokenKind::String),
        "{tokens:?}"
    );
}

#[test]
fn shell_cli_arguments_are_not_plain_text() {
    use TokenKind::{Function, Keyword, String as Path};
    let (tokens, _) = lex(
        "a.bash",
        "  python3 工作台/flow_router.py --check | my-tool -q",
        LineState::Normal,
    );
    assert_eq!(
        tokens,
        [
            ("python3".into(), Function),
            ("工作台/flow_router.py".into(), Path),
            ("--check".into(), Keyword),
            ("my-tool".into(), Function),
            ("-q".into(), Keyword),
        ]
    );
    let (tokens, _) = lex("a.sh", "FOO=42; echo '--flag' # --quiet", LineState::Normal);
    assert!(!tokens.iter().any(|(_, k)| matches!(k, Function | Keyword)));
}

#[test]
fn shell_heredocs() {
    let (tokens, next) = lex("a.sh", "cat <<EOF | grep x # c", LineState::Normal);
    assert_eq!(tokens[0], ("cat".into(), TokenKind::Function));
    assert_eq!(tokens[1], ("<<EOF".into(), TokenKind::Keyword));
    assert_eq!(tokens.last(), Some(&("# c".into(), TokenKind::Comment)));
    let body = next;
    assert!(matches!(body, LineState::Heredoc(_)));

    // 内容中的撇号与反引号不影响之后的行，变量单独着色。
    let (tokens, next) = lex("a.sh", "Don't `run` $HOME", body);
    assert_eq!(
        tokens,
        vec![
            ("Don't `run` ".into(), TokenKind::String),
            ("$HOME".into(), TokenKind::Variable),
        ]
    );
    assert_eq!(next, body);
    // 只有与结束标记完全相同的行才结束 here 文档。
    let (_, next) = lex("a.sh", " EOF", body);
    assert_eq!(next, body);
    let (tokens, next) = lex("a.sh", "EOF", body);
    assert_eq!(tokens, vec![("EOF".into(), TokenKind::Keyword)]);
    assert_eq!(next, LineState::Normal);

    // 带引号的结束标记：内容中不展开变量；`<<-` 允许结束行用制表符缩进。
    let (_, body) = lex("a.sh", "cat <<-'END'", LineState::Normal);
    let (tokens, _) = lex("a.sh", "$HOME", body);
    assert_eq!(tokens, vec![("$HOME".into(), TokenKind::String)]);
    let (_, next) = lex("a.sh", "\t\tEND", body);
    assert_eq!(next, LineState::Normal);

    // here 字符串与算术左移不是 here 文档。
    for line in ["cat <<< \"$x\"", "echo $((1 << 2))"] {
        let (_, next) = lex("a.sh", line, LineState::Normal);
        assert_eq!(next, LineState::Normal, "{line}");
    }
}

// 跨行时收尾的定界符必须完全一致；C 不支持原始字符串，按普通字符串处理。
#[test]
fn cpp_raw_strings() {
    let (tokens, next) = lex(
        "a.cpp",
        r#"auto s = R"(say "hi")"; f();"#,
        LineState::Normal,
    );
    assert_eq!(tokens[1], (r#"R"(say "hi")""#.into(), TokenKind::String));
    assert_eq!(tokens[2], ("f".into(), TokenKind::Function));
    assert_eq!(next, LineState::Normal);

    // 跨行时只有定界符相同的收尾才结束字符串。
    let (_, next) = lex("a.cpp", r#"auto s = u8R"sql(SELECT ")""#, LineState::Normal);
    assert!(matches!(next, LineState::CppRaw(_)));
    let (_, next) = lex("a.cpp", r#"  )" )x""#, next);
    assert!(matches!(next, LineState::CppRaw(_)));
    let (tokens, next) = lex("a.cpp", r#")sql"; int x;"#, next);
    assert_eq!(tokens[0], (r#")sql""#.into(), TokenKind::String));
    assert_eq!(next, LineState::Normal);

    // C 没有原始字符串。
    let (tokens, _) = lex("a.c", r#"R"(a)""#, LineState::Normal);
    assert_eq!(tokens, vec![(r#""(a)""#.into(), TokenKind::String)]);
}

/// 返回 `file` 中 `line` 里类别为 `kind` 的 token 文本。
fn texts(file: &str, line: &str, state: LineState, kind: TokenKind) -> Vec<String> {
    lex(file, line, state)
        .0
        .into_iter()
        .filter(|(_, k)| *k == kind)
        .map(|(s, _)| s)
        .collect()
}

#[test]
fn markup_tags_attributes_and_text() {
    let line = r#"<div class="a" id=x>Tom &amp; "Jerry" don't</div>"#;
    let (tokens, next) = lex("a.html", line, LineState::Normal);
    assert_eq!(
        tokens,
        vec![
            ("div".into(), TokenKind::Tag),
            ("class".into(), TokenKind::Attribute),
            ("\"a\"".into(), TokenKind::String),
            ("id".into(), TokenKind::Attribute),
            ("x".into(), TokenKind::String),
            ("&amp;".into(), TokenKind::Escape),
            ("div".into(), TokenKind::Tag),
        ]
    );
    assert_eq!(next, LineState::Normal);

    // 属性跨行时状态停在标签内部。
    let (_, next) = lex("a.html", "<a", LineState::Normal);
    assert_eq!(next, LineState::Tag(0));
    let (tokens, next) = lex("a.html", "  href=\"/\">x</a>", next);
    assert_eq!(tokens[0], ("href".into(), TokenKind::Attribute));
    assert_eq!(next, LineState::Normal);

    // XML 中没有内嵌脚本。
    let (_, next) = lex("a.xml", "<script>", LineState::Normal);
    assert_eq!(next, LineState::Normal);
}

#[test]
fn html_embeds_script_and_style() {
    let (_, next) = lex("a.vue", "<script setup lang=\"ts\">", LineState::Normal);
    assert!(matches!(next, LineState::Embedded { script: true, .. }));
    let (tokens, next) = lex("a.vue", "const s = `a ${b}`; /* c", next);
    assert_eq!(tokens[0], ("const".into(), TokenKind::Keyword));
    assert_eq!(
        next,
        LineState::Embedded {
            script: true,
            inner: 0x41
        }
    );
    let (tokens, next) = lex("a.vue", "*/ </script><p>", next);
    assert_eq!(
        tokens,
        vec![
            ("*/".into(), TokenKind::Comment),
            ("script".into(), TokenKind::Tag),
            ("p".into(), TokenKind::Tag),
        ]
    );
    assert_eq!(next, LineState::Normal);

    let (tokens, _) = lex(
        "a.html",
        "<style>a { color: #fff }</style>",
        LineState::Normal,
    );
    assert!(tokens.contains(&("color".into(), TokenKind::Property)));
    assert!(tokens.contains(&("#fff".into(), TokenKind::Number)));
}

#[test]
fn nested_comments_attributes_and_escapes() {
    let (tokens, next) = lex("a.rs", "/* a /* b */ c */ fn f() {}", LineState::Normal);
    assert_eq!(tokens[0], ("/* a /* b */ c */".into(), TokenKind::Comment));
    assert_eq!(next, LineState::Normal);
    let (_, next) = lex("a.rs", "/* a /* b */", LineState::Normal);
    assert_eq!(next, LineState::BlockComment { index: 0, depth: 1 });
    // C 的块注释不嵌套。
    let (tokens, _) = lex("a.c", "/* a /* b */ int x;", LineState::Normal);
    assert_eq!(tokens[0], ("/* a /* b */".into(), TokenKind::Comment));

    assert_eq!(
        texts(
            "a.rs",
            "#[derive(Debug)]",
            LineState::Normal,
            TokenKind::Decorator
        ),
        ["#[derive"]
    );
    assert_eq!(
        texts(
            "a.rs",
            r#"let s = "a\u{1F600}\n\x41";"#,
            LineState::Normal,
            TokenKind::Escape
        ),
        [r"\u{1F600}", r"\n", r"\x41"]
    );
    // 原始字符串中没有转义序列。
    assert!(texts("a.py", r#"r"\d+""#, LineState::Normal, TokenKind::Escape).is_empty());
}

#[test]
fn language_specific_strings_and_comments() {
    // Lua 的长字符串与长注释。
    let (_, next) = lex("a.lua", "local s = [==[a", LineState::Normal);
    assert_eq!(next, LineState::LongString(2));
    let (_, next) = lex("a.lua", "]] ]==] --[[ c", next);
    assert_eq!(next, LineState::LongComment(0));
    // CMake 的括号注释。
    let (_, next) = lex("a.cmake", "#[=====[.rst:", LineState::Normal);
    assert_eq!(next, LineState::LongComment(5));
    // Ruby、Perl 的块注释只在行首开始和结束。
    let (_, next) = lex("a.rb", "=begin", LineState::Normal);
    assert_eq!(next, LineState::BlockComment { index: 0, depth: 1 });
    let (_, next) = lex("a.rb", " =end", next);
    assert_eq!(next, LineState::BlockComment { index: 0, depth: 1 });
    let (_, next) = lex("a.rb", "=end", next);
    assert_eq!(next, LineState::Normal);
    // Ruby 的 here 文档：结束标记之后可以紧跟方法调用；`a << b` 是运算符。
    let (_, next) = lex("a.rb", "sql = <<~SQL.strip", LineState::Normal);
    assert!(matches!(next, LineState::Heredoc(_)));
    let (_, next) = lex("a.rb", "  SQL", next);
    assert_eq!(next, LineState::Normal);
    let (_, next) = lex("a.rb", "arr << item", LineState::Normal);
    assert_eq!(next, LineState::Normal);
    // Ruby 的百分号字面量可以跨行，内部括号配对。
    let (_, next) = lex("a.rb", "re = %r{a{2}", LineState::Normal);
    assert_eq!(
        next,
        LineState::Percent {
            open: b'{',
            depth: 1
        }
    );
    let (_, next) = lex("a.rb", "}x", next);
    assert_eq!(next, LineState::Normal);
    assert_eq!(
        texts(
            "a.rb",
            "f(:ok, :`, @a, $`)",
            LineState::Normal,
            TokenKind::Variable
        ),
        [":ok", ":`", "@a", "$`"]
    );
    // PHP 的 here 文档：结束行可以缩进，之后紧跟 `;`。
    let (_, next) = lex("a.php", "echo <<<EOT", LineState::Normal);
    let (_, next) = lex("a.php", "  EOT;", next);
    assert_eq!(next, LineState::Normal);
    // PowerShell 的转义字符是反引号，here 字符串可以跨行。
    assert_eq!(
        texts("a.ps1", r#""a`"b""#, LineState::Normal, TokenKind::Escape),
        ["`\""]
    );
    let (_, next) = lex("a.ps1", "$h = @\"", LineState::Normal);
    assert_eq!(next, LineState::BlockString(0));
    // C# 的逐字字符串：`""` 是引号，反斜杠不转义。
    assert_eq!(
        texts(
            "a.cs",
            r#"@"C:\d""q" x"#,
            LineState::Normal,
            TokenKind::String
        ),
        [r#"@"C:\d""q""#]
    );
    // Zig 的多行字符串行、Haskell 的嵌套块注释与批处理的变量。
    assert_eq!(
        texts("a.zig", r"    \\line", LineState::Normal, TokenKind::String),
        [r"\\line"]
    );
    let (_, next) = lex("a.hs", "{- a {- b -}", LineState::Normal);
    assert_eq!(next, LineState::BlockComment { index: 0, depth: 1 });
    assert_eq!(
        texts(
            "a.bat",
            "echo %~dp0 %%i !x! %PATH%",
            LineState::Normal,
            TokenKind::Variable
        ),
        ["%~dp0", "%%i", "!x!", "%PATH%"]
    );
    // LaTeX 的命令、`\%` 转义和数学公式。
    let (tokens, _) = lex("a.tex", r"\emph{a} 50\% $x$ % c", LineState::Normal);
    assert_eq!(
        tokens,
        vec![
            (r"\emph".into(), TokenKind::Keyword),
            ("$x$".into(), TokenKind::String),
            ("% c".into(), TokenKind::Comment),
        ]
    );
}

/// 回归：跨行声明值中以逗号结尾的续行被当成选择器。
#[test]
fn stylesheet_values_span_lines() {
    let (_, next) = lex("a.css", "  font-family:", LineState::Normal);
    assert_eq!(next, LineState::StyleValue);
    let (tokens, next) = lex("a.css", "    -apple-system, Helvetica,", next);
    assert!(tokens.is_empty(), "{tokens:?}");
    assert_eq!(next, LineState::StyleValue);
    let (tokens, next) = lex("a.css", "    sans-serif;", next);
    assert!(tokens.is_empty(), "{tokens:?}");
    assert_eq!(next, LineState::Normal);
    // 最后一条声明没有分号时，值延续到收尾的 `}` 为止。
    let (_, next) = lex("a.css", "  color: red", LineState::Normal);
    let (_, next) = lex("a.css", "}", next);
    assert_eq!(next, LineState::Normal);
    // 选择器列表的续行仍是选择器。
    let (tokens, _) = lex("a.css", ".a,", LineState::Normal);
    assert_eq!(tokens, [(".a".into(), TokenKind::Attribute)]);
    // HTML 中内嵌的样式同样延续。
    let (_, next) = lex("a.html", "<style>a { font:", LineState::Normal);
    assert_eq!(
        next,
        LineState::Embedded {
            script: false,
            inner: 2
        }
    );
}

#[test]
fn markdown_fences_highlight_by_language() {
    let (_, next) = lex("a.md", "```rust", LineState::Normal);
    let (tokens, next) = lex("a.md", "fn main() { /* a", next);
    assert_eq!(
        tokens,
        vec![
            ("fn".into(), TokenKind::Keyword),
            ("main".into(), TokenKind::Function),
            ("/* a".into(), TokenKind::Comment),
        ]
    );
    // 代码中的块注释跨行，代码块本身不结束。
    let (tokens, next) = lex("a.md", "b */ let x = 1; }", next);
    assert_eq!(tokens[0], ("b */".into(), TokenKind::Comment));
    let (_, next) = lex("a.md", "```", next);
    assert_eq!(next, LineState::Normal);

    // 扩展名、别名与带属性的信息字符串。
    for info in [
        "```py",
        "~~~python",
        "```js {1,3}",
        "```golang",
        "```c++",
        "```yml",
    ] {
        let (_, next) = lex("a.md", info, LineState::Normal);
        assert!(
            matches!(next, LineState::Fence { language, .. } if language != u8::MAX),
            "{info}"
        );
    }
    // HTML 代码块中按标签着色。
    let (_, next) = lex("a.md", "```html", LineState::Normal);
    let (tokens, _) = lex("a.md", "<p class=\"a\">x</p>", next);
    assert_eq!(tokens[0], ("p".into(), TokenKind::Tag));
}

#[test]
fn yaml_block_scalars() {
    let (_, next) = lex("a.yaml", "    run: |  # 脚本", LineState::Normal);
    assert_eq!(next, LineState::BlockScalar(4));
    let (tokens, next) = lex("a.yaml", "      echo \"it's\" # c", next);
    assert_eq!(
        tokens,
        vec![("echo \"it's\" # c".into(), TokenKind::String)]
    );
    let (tokens, next) = lex("a.yaml", "      key: value", next);
    assert_eq!(tokens, vec![("key: value".into(), TokenKind::String)]);
    // 空行属于内容；与键同列的下一个键结束块标量。
    let (_, next) = lex("a.yaml", "", next);
    assert_eq!(next, LineState::BlockScalar(4));
    let (tokens, next) = lex("a.yaml", "    env: x", next);
    assert_eq!(tokens[0], ("env".into(), TokenKind::Property));
    assert_eq!(next, LineState::Normal);

    // 列表项中的键、直接写在列表项上的块标量，以及带指示符的写法。
    let (_, next) = lex("a.yaml", "  - run: >-", LineState::Normal);
    assert_eq!(next, LineState::BlockScalar(4));
    let (_, next) = lex("a.yaml", "  - |2", LineState::Normal);
    assert_eq!(next, LineState::BlockScalar(2));
    // 值中含 `|` 的不是块标量。
    let (_, next) = lex("a.yaml", "a: b|", LineState::Normal);
    assert_eq!(next, LineState::Normal);
}

#[test]
fn log_lines_color_timestamps_levels_and_locations() {
    use TokenKind::*;
    let tokens = |line: &str| {
        let (tokens, state) = lex("server.log", line, LineState::Normal);
        assert_eq!(state, LineState::Normal);
        tokens
    };
    let own = |items: &[(&str, TokenKind)]| -> Vec<(std::string::String, TokenKind)> {
        items
            .iter()
            .map(|(text, kind)| ((*text).to_owned(), *kind))
            .collect()
    };
    assert_eq!(
        tokens("2026-11-16T10:42:31.123Z INFO  server: listening on 127.0.0.1:8080"),
        own(&[
            ("2026-11-16T10:42:31.123Z", Comment),
            ("INFO", Inserted),
            ("127.0.0.1:8080", Number),
        ])
    );
    assert_eq!(
        tokens("2026-11-16 10:42:32 WARN  request took 1532ms path=/api/v1/users"),
        own(&[
            ("2026-11-16 10:42:32", Comment),
            ("WARN", Warning),
            ("1532ms", Number),
            ("path", Property),
            ("/api/v1/users", Link),
        ])
    );
    assert_eq!(
        tokens("2026-11-16 10:42:33 ERROR worker failed: connection refused"),
        own(&[("2026-11-16 10:42:33", Comment), ("ERROR", Deleted)])
    );
    assert_eq!(
        tokens("Traceback (most recent call last):"),
        own(&[("Traceback", Keyword)])
    );
    assert_eq!(
        tokens("  File \"/app/main.py\", line 42, in run"),
        own(&[("\"/app/main.py\"", String), ("42", Number)])
    );
    assert_eq!(
        tokens("Caused by: java.net.ConnectException: Connection refused"),
        own(&[("Caused by", Keyword), ("java.net.ConnectException", Type)])
    );
    assert_eq!(
        tokens("\tat com.example.Main$Worker.run(Main.java:42)"),
        own(&[
            ("at", Keyword),
            ("com.example.Main$Worker.run", Function),
            ("42", Number)
        ])
    );
    // 其他时间戳：系统日志、访问日志、只有时间。
    assert_eq!(
        tokens("Nov  6 10:42:33 host sshd[812]: Accepted from 10.0.0.7 port 22"),
        own(&[
            ("Nov  6 10:42:33", Comment),
            ("812", Number),
            ("10.0.0.7", Number),
            ("22", Number),
        ])
    );
    assert_eq!(
        tokens("[16/Nov/2026:10:42:33 +0000] \"GET /x HTTP/1.1\" 200 512"),
        own(&[
            ("16/Nov/2026:10:42:33 +0000", Comment),
            ("\"GET /x HTTP/1.1\"", String),
            ("200", Number),
            ("512", Number),
        ])
    );
    assert_eq!(
        tokens("10:42:31,123+08:00 [debug] level=warn id=3f2a9c1e-7b4d-4c1a-9e2f-0a1b2c3d4e5f"),
        own(&[
            ("10:42:31,123+08:00", Comment),
            ("debug", Builtin),
            ("level", Property),
            ("warn", Warning),
            ("id", Property),
            ("3f2a9c1e-7b4d-4c1a-9e2f-0a1b2c3d4e5f", Number),
        ])
    );
    // 链接、盘符路径、带行列的路径；末尾的句号不计入。
    assert_eq!(
        tokens("see https://example.com/a?b=1. at C:\\logs\\app.txt and ./src/main.rs:12:5."),
        own(&[
            ("https://example.com/a?b=1", Link),
            ("C:\\logs\\app.txt", Link),
            ("./src/main.rs:12:5", Link),
        ])
    );
    assert_eq!(
        tokens("error: thread 'main' panicked at src/main.rs:3: ValueError 99% 0x1F 1.5s"),
        own(&[
            ("error", Deleted),
            ("'main'", String),
            ("panicked", Keyword),
            ("3", Number),
            ("ValueError", Type),
            ("99%", Number),
            ("0x1F", Number),
            ("1.5s", Number),
        ])
    );
    // 行在任意位置截断或从任意位置开始时都能分析，token 按位置排列且互不重叠。
    let sample = "Nov  6 10:42:31,123+08:00 [E] 16/Nov/2026:10:42:33 +0000 a=/x:1:2 C:\\a ~/b \
                  10.0.0.7:80 3f2a9c1e-7b4d-4c1a-9e2f-0a1b2c3d4e5f 0x1F 1.5ms 'q' \"s\" x://y. at a.B$C(";
    let chars: Vec<char> = sample.chars().collect();
    let mut found = Vec::new();
    for cut in 0..=chars.len() {
        for part in [&chars[..cut], &chars[cut..]] {
            highlight_line(detect("a.log"), part, LineState::Normal, &mut found);
            assert!(found.windows(2).all(|w| w[0].end <= w[1].start));
            assert!(found.iter().all(|t| t.start < t.end && t.end <= part.len()));
        }
    }
    // 正文不着色：小写的级别词、撇号、落单的引号、单词中的数字和斜杠、版本号、标签。
    for line in [
        "an error occurred, see the info page and/or the warning",
        "it doesn't work and users' data isn't \"saved",
        "build abc123 of v1.2 used 3f2a for item_7 </div> +/- N/A",
        "连接已关闭，重试中",
    ] {
        assert_eq!(tokens(line), [], "{line}");
    }
}
