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
