//! 剪贴板 HTML 转换为 Markdown 的测试。

use super::*;

fn md(html: &str) -> String {
    from_html(html).text
}

#[test]
fn clipboard_html_falls_back_only_for_a_nonempty_text_prefix() {
    let html = "<style>p { color: red }</style><b>甲 &amp;</b> 乙";
    assert!(from_clipboard_html(html, "甲& 乙\n丙").is_none());
    for plain in ["甲&乙", "甲&乙  ", "甲丙丁", "甲", ""] {
        assert_eq!(from_clipboard_html(html, plain), Some(from_html(html)));
    }
    let image = "<b>甲</b><img alt='乙' src='https://example.org/p.png'>";
    assert_eq!(from_clipboard_html(image, "甲乙"), Some(from_html(image)));
}

#[test]
fn blocks_and_inline_styles_follow_the_elements() {
    let html = "<meta charset='utf-8'><!--StartFragment--><h2>安装</h2>\
        <p>先运行 <code>cargo build</code>，再看<a href=\"https://github.com/DEEIX-AI/plinth/docs\">文档</a>。</p>\
        <p><strong>注意</strong>：<em>不要</em> 用 <del>旧版</del>。<br>第二行</p>\
        <blockquote><p>引用一</p><p>引用二</p></blockquote><hr>\
        <img src=\"https://a.dev/x.png\" alt=\"图\"><!--EndFragment-->";
    let out = from_html(html);
    assert!(out.rich);
    assert_eq!(
        out.text,
        "## 安装\n\n先运行 `cargo build`，再看[文档](https://github.com/DEEIX-AI/plinth/docs)。\n\n\
         **注意**：*不要* 用 ~~旧版~~。\\\n第二行\n\n> 引用一\n>\n> 引用二\n\n---\n\n\
         ![图](https://a.dev/x.png)\n"
    );
}

#[test]
fn pasted_inline_code_keeps_text_without_nested_formatting() {
    let html = "<p><code><strong>let</strong> <i>x</i> = <a href='https://example.org'>a</a> &amp; b;</code> <b>正文</b></p>";
    assert_eq!(md(html), "`let x = a & b;` **正文**\n");
    assert_eq!(md("<code><b>`x`</b></code>"), "`` `x` ``\n");
    assert_eq!(
        md("<strong>前 <code><strong>*x*</strong></code> 后</strong>"),
        "**前 `*x*` 后**\n"
    );
}

#[test]
fn pasted_inline_code_ends_at_its_own_closing_tag() {
    for tag in ["code", "kbd", "samp", "tt"] {
        let html = format!("<p>按 <{tag}><kbd>Ctrl</kbd>+C</{tag}> 复制</p>");
        assert_eq!(md(&html), "按 `Ctrl+C` 复制\n", "{tag}");
    }
}

#[test]
fn skipped_elements_and_relative_addresses() {
    // `head` 中的其他标签和脚本文字中的标签不影响后续内容。
    let html = "<head><base href=\"https://a.dev/\"><title>t</title></head>\
        <script>let s = \"<div>\";</script><h2>标题</h2>";
    assert_eq!(md(html), "## 标题\n");
    // 站内根路径 `/guide` 与危险/内嵌协议保留文字；文档相对路径的链接与图片保留目标。
    let html = "<p><a href=\"/guide\">指南</a> <a href=\"mailto:a@b.c\">信</a> \
        <a href=\"./sub/note.md\">笔记</a> <a href=\"javascript:alert(1)\">脚本</a> \
        <img src=\"assets/logo.png\" alt=\"标志\"></p>";
    assert_eq!(
        md(html),
        "指南 [信](mailto:a@b.c) [笔记](./sub/note.md) 脚本 ![标志](assets/logo.png)\n"
    );
}

#[test]
fn pasted_table_preserves_cells_and_rows_with_omitted_end_tags() {
    for html in [
        "<table><tr><td>A<td>B</td></tr><tr><td>C<td>D</td></tr></table>",
        "<table><tr><td>A</td><td>B</td><tr><td>C</td><td>D</td></table>",
        "<table><thead><tr><th>A<th>B</thead><tbody><tr><td>C<td>D</tbody></table>",
        "<table><tr><td>A<td>B<tr><td>C<td>D</table>",
        "<table><tr><td>A<td>B<tr><td>C<td>D",
    ] {
        assert_eq!(md(html), "| A | B |\n| --- | --- |\n| C | D |\n", "{html}");
        assert_eq!(
            html_table_tsv(html).as_deref(),
            Some("A\tB\nC\tD"),
            "{html}"
        );
    }
}

#[test]
fn pasted_table_keeps_formatting_and_nested_text_in_their_own_cells() {
    let html = "<table><caption><em>标题</caption><tr><td><strong>甲<td><td>乙\
                <table><tr><td>丙</td></tr></table><td>丁</table>";
    assert_eq!(
        md(html),
        "| **甲** |  | 乙丙 | 丁 |\n| --- | --- | --- | --- |\n"
    );
    assert_eq!(html_table_tsv(html).as_deref(), Some("**甲**\t\t乙丙\t丁"));
}

#[test]
fn html_table_tsv_extracts_structured_tables_and_ignores_single_cell() {
    let html = "<table><tr><th>名称</th><th>说明</th></tr><tr><td><strong>重点</strong></td><td>甲<br>乙</td></tr></table>";
    assert_eq!(
        html_table_tsv(html).as_deref(),
        Some("名称\t说明\n**重点**\t甲<br>乙")
    );
    assert_eq!(
        html_table_tsv("<table><tr><td>唯一</td></tr></table>"),
        None
    );
    assert_eq!(html_table_tsv("<p>普通段落</p>"), None);
}

#[test]
fn mathml_prefers_tex_to_visual_text_once() {
    let math = r#"<math><semantics><msup><mi>x</mi><mn>2</mn></msup><annotation encoding="application/x-tex">x^2</annotation></semantics></math>"#;
    assert_eq!(
        md(&format!("<p><strong>公式</strong> {math}</p>")),
        "**公式** $x^2$\n"
    );
    let katex = format!(
        "<span class='katex'><span class='katex-mathml'>{math}</span><span class='katex-html' aria-hidden='true'>x2</span></span>"
    );
    assert_eq!(md(&format!("左{katex}右")), "左$x^2$右\n");
    assert_eq!(
        md(&format!("<span class='katex-display'>{katex}</span>")),
        "$$\nx^2\n$$\n"
    );
    assert_eq!(
        md(
            "<math display='block'><annotation encoding='application/x-tex'>a &lt; b</annotation></math>"
        ),
        "$$\na < b\n$$\n"
    );
    assert_eq!(
        md("<math><mi>y</mi><annotation encoding='application/x-tex'> </annotation></math>"),
        "y\n"
    );
}

#[test]
fn mathjax_reads_only_explicit_tex_as_raw_text() {
    assert_eq!(
        md(r#"<p><strong>面积</strong> <script type="math/tex">S=\pi r^2</script>。</p>"#),
        "**面积** $S=\\pi r^2$。\n"
    );
    let display = from_html("<script type='math/tex; mode=display'>a<b</script>");
    assert!(display.rich);
    assert_eq!(display.text, "$$\na<b\n$$\n");
    assert_eq!(
        md(
            "<head><script type='math/tex'>x</script></head><script type='math/tex-js'>y</script><script>z</script>余文"
        ),
        "余文\n"
    );
}

#[test]
fn pasted_math_keeps_plain_fallback_and_does_not_import_nested_images() {
    let plain = from_html("<math><mi>y</mi></math>");
    assert_eq!(plain.text, "y\n");
    assert!(!plain.rich);
    let html = r#"<script type="math/tex">x$ ![unexpected](path) $z</script>"#;
    let out = from_html_with_images(html, |_| panic!("image import"));
    assert!(!out.rich);
    assert!(!out.text.contains("!["));
    let html = r#"<script type="math/tex">\text{\$5}</script>"#;
    assert_eq!(md(html), "$\\text{\\$5}$\n");
    assert_eq!(
        md("<span class='katex'>可读文字</span>后文"),
        "可读文字后文\n"
    );
}
