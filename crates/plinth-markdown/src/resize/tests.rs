//! 改写图片大小的测试。

use super::*;

fn apply(text: &str, width: Option<Width>) -> String {
    let (range, new) = resize(text, width, true).expect("应当改写");
    format!("{}{new}{}", &text[..range.start], &text[range.end..])
}

#[test]
fn image_source_window_wiki_resize_changes_only_the_dimension_suffix() {
    let width = Some(Width::Px(240));
    for original in [
        "![[图.png]]",
        "![[目录/图.png|热力图]]",
        "![[a.png|带 空格]]",
    ] {
        let sized = apply(original, width);
        assert_eq!(
            sized,
            format!("{}|240]]", original.strip_suffix("]]").unwrap())
        );
        assert!(resize(&sized, width, true).is_none());
        assert_eq!(apply(&sized, None), original);
        assert!(resize(original, None, true).is_none());
    }
    assert_eq!(
        apply("![[图.png|300]] 后文 ![[b.png]]", width),
        "![[图.png|240]] 后文 ![[b.png]]"
    );
    assert_eq!(
        apply("![[图.png|原图|300x100]]", width),
        "![[图.png|原图|240]]"
    );
    assert_eq!(apply("![[图.png|300x100]]", None), "![[图.png]]");
}

#[test]
fn removing_the_size_turns_plain_html_back_into_markdown() {
    let text = "<img src=\"my shot.png\" alt=\"a [b]\" width=\"320\">";
    assert_eq!(apply(text, None), "![a \\[b\\]](<my%20shot.png>)");
    let text = "<img src=\"a.png\" alt=\"&amp;\" title=\"t\" width=\"1\">";
    assert_eq!(apply(text, None), "![&](a.png \"t\")");
    let text = "<img src=\"a.png\" title='a\\ \"b\"' width=\"1\">";
    assert_eq!(apply(text, None), "![](a.png \"a\\\\ \\\"b\\\"\")");
    // 带其他属性时保留 HTML，只去掉大小。
    let text = "<img src=\"a.png\" class=x width=\"1\">";
    assert_eq!(apply(text, None), "<img src=\"a.png\" class=x>");
    // 写入宽度后再去掉，恢复原文。
    let text = "![图](a.png)";
    let sized = apply(text, Some(Width::Px(200)));
    assert_eq!(apply(&sized, None), text);
}

#[test]
fn delete_range_handles_inline_standalone_and_html_blocks() {
    let apply_del = |full: &str, needle: &str| {
        let start = full.find(needle).unwrap();
        let range = delete_range(full, start, full.len()).unwrap();
        format!("{}{}", &full[..range.start], &full[range.end..])
    };

    // 行内图片只删除自身并折叠多余空格。
    assert_eq!(apply_del("前文 ![图](a.png) 后文\n", "!["), "前文 后文\n");

    // 独立段落图片连同空行移除，不留三连空行。
    assert_eq!(
        apply_del("前文\n\n![主图](first.png)\n\n后文\n", "!["),
        "前文\n\n后文\n"
    );

    // 文首与文末独立图片。
    assert_eq!(apply_del("![主图](first.png)\n\n正文\n", "!["), "正文\n");
    assert_eq!(apply_del("前文\n\n![主图](first.png)", "!["), "前文\n");

    // 单个 <p> 包裹的独立 HTML 图片整块移除；多图容器仅移除目标 <img>。
    assert_eq!(
        apply_del(
            "前文\n\n<p align=\"center\">\n  <img src=\"a.png\" width=\"120\">\n</p>\n\n后文\n",
            "<img"
        ),
        "前文\n\n后文\n"
    );
    assert_eq!(
        apply_del(
            "<p align=\"center\">\n  <img src=\"a.png\">\n  <img src=\"b.png\">\n</p>\n",
            "<img src=\"a.png\""
        ),
        "<p align=\"center\">\n  <img src=\"b.png\">\n</p>\n"
    );
}

#[test]
fn image_span_accepts_html_with_multibyte_text_at_the_prefix_boundary() {
    assert_eq!(image_span("<p>中文</p>"), None);
    let picture = "<PICTURE><img alt='中文'></PICTURE>";
    assert_eq!(image_span(picture), Some(0..picture.len()));
}

#[test]
fn html_image_edits_keep_the_closing_marker_on_utf8_boundaries() {
    for close in ["/　>", "/\u{a0}>", "/ >", "/>", ">"] {
        let tag = format!(r#"<img src="a.png" alt="示例" class="图"{close}"#);
        let source = format!("{tag}后文");
        let (range, sized) = resize(&source, Some(Width::Px(180)), false).unwrap();
        assert_eq!(range, 0..tag.len());
        assert_eq!(
            sized,
            format!(r#"<img src="a.png" alt="示例" class="图" width="180"{close}"#)
        );
        assert_eq!(resize(&sized, None, false).unwrap().1, tag);
        let (range, changed) = replace_src(&source, "b.png").unwrap();
        assert_eq!(range, 0..tag.len());
        assert_eq!(changed, tag.replace("a.png", "b.png"));
    }
}

#[test]
fn html_image_source_edit_preserves_space_after_slash() {
    let src = "<img src='a' alt='示例' /　>";
    assert_eq!(
        replace_src(src, "b").unwrap().1,
        "<img src=\"b\" alt='示例' /　>"
    );
}
