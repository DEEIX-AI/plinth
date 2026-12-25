use super::*;

#[test]
fn includes_markers_only_for_complete_visible_spans() {
    let line = "A **重点** or [link](https://example.com).";
    let start = line.find("重点").unwrap();
    assert_eq!(
        &line[include_markers(line, start..start + "重点".len())],
        "**重点**"
    );
    assert_eq!(
        &line[include_markers(line, start..start + "重".len())],
        "重"
    );
    let start = line.find("link").unwrap();
    assert_eq!(
        &line[include_markers(line, start..start + 4)],
        "[link](https://example.com)"
    );

    let extra = "Use `code`, `` `tick` ``, $x+y$, ==mark==, `==keep==`, and ![alt](pic.png).";
    let code_at = extra.find("code").unwrap();
    assert_eq!(
        &extra[include_markers(extra, code_at..code_at + 4)],
        "`code`"
    );
    let tick_at = extra.find("`tick`").unwrap();
    assert_eq!(
        &extra[include_markers(extra, tick_at..tick_at + 6)],
        "`` `tick` ``"
    );
    let math_at = extra.find("x+y").unwrap();
    assert_eq!(
        &extra[include_markers(extra, math_at..math_at + 3)],
        "$x+y$"
    );
    let mark_at = extra.find("mark").unwrap();
    assert_eq!(
        &extra[include_markers(extra, mark_at..mark_at + 4)],
        "==mark=="
    );
    let keep_at = extra.find("keep").unwrap();
    assert_eq!(&extra[include_markers(extra, keep_at..keep_at + 4)], "keep");
    let alt_at = extra.find("alt").unwrap();
    assert_eq!(
        &extra[include_markers(extra, alt_at..alt_at + 3)],
        "![alt](pic.png)"
    );
}

#[test]
fn a_clipped_link_is_filtered_like_any_other_clipboard_html() {
    let text = "链接 [甲乙](javascript:alert%281%29)\n\n后文";
    let start = text.find('乙').unwrap();
    let end = text.find('文').unwrap();
    let (plain, html) = formatted_range(text, start..end, Default::default()).unwrap();
    assert_eq!(plain, "乙\n后");
    assert!(!html.contains("javascript:") && !html.contains(['甲', '文']));
}

#[test]
fn html_keeps_formatting_without_executing_raw_markup_or_unsafe_urls() {
    let (plain, html) =
        formatted("A **boy** and [apples](javascript:alert%281%29) <script>bad()</script>");
    assert_eq!(plain, "A boy and apples bad()");
    assert!(html.contains("<strong>boy</strong>"));
    assert!(!html.contains("<script") && !html.contains("javascript:"));
}

#[test]
fn include_hidden_markers_respects_options_latex_scripts_and_nested_spans() {
    let highlight_line = "Keep ==mark== literal.";
    let at = highlight_line.find("mark").unwrap();
    let opts_off = ParseOptions {
        highlight: false,
        ..ParseOptions::default()
    };
    assert_eq!(
        &highlight_line[include_hidden_markers(highlight_line, at..at + 4, None, opts_off)],
        "mark"
    );
    assert_eq!(
        &highlight_line
            [include_hidden_markers(highlight_line, at..at + 4, None, ParseOptions::default())],
        "==mark=="
    );

    let strict = ParseOptions {
        strict_mode: true,
        ..ParseOptions::default()
    };
    let scripts = "H~2~O and x^2^";
    let two = scripts.find('2').unwrap();
    assert_eq!(
        &scripts[include_hidden_markers(scripts, two..two + 1, None, ParseOptions::default())],
        "~2~"
    );
    assert_eq!(
        &scripts[include_hidden_markers(scripts, two..two + 1, None, strict)],
        "2"
    );

    let latex = r"Eq \(x+y\) end";
    let body = latex.find("x+y").unwrap();
    assert_eq!(
        &latex[include_hidden_markers(latex, body..body + 3, None, ParseOptions::default())],
        r"\(x+y\)"
    );

    let display_dollar = "- $$e\u{301}$$**粗体**";
    let inner_sel = display_dollar.find("$e").unwrap()..display_dollar.find("$$**").unwrap() + 1;
    assert_eq!(
        include_hidden_markers(
            display_dollar,
            inner_sel.clone(),
            None,
            ParseOptions::default()
        ),
        inner_sel
    );
    let tex_only = display_dollar.find("e\u{301}").unwrap()..display_dollar.find("$$**").unwrap();
    assert_eq!(
        include_hidden_markers(
            display_dollar,
            tex_only.clone(),
            None,
            ParseOptions::default()
        ),
        tex_only
    );
    let display_latex = r"\[x+y\]";
    let latex_body = display_latex.find("x+y").unwrap();
    assert_eq!(
        &display_latex[include_hidden_markers(
            display_latex,
            latex_body..latex_body + 3,
            None,
            ParseOptions::default()
        )],
        "x+y"
    );

    let nested_code = "See **`code`** end";
    let code_at = nested_code.find("code").unwrap();
    assert_eq!(
        &nested_code[include_hidden_markers(
            nested_code,
            code_at..code_at + 4,
            None,
            ParseOptions::default()
        )],
        "**`code`**"
    );

    let nested_link = "See [**重点**](https://example.com) end";
    let label_at = nested_link.find("重点").unwrap();
    assert_eq!(
        &nested_link[include_hidden_markers(
            nested_link,
            label_at..label_at + "重点".len(),
            None,
            ParseOptions::default()
        )],
        "[**重点**](https://example.com)"
    );
}
