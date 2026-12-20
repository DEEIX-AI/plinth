//! 剪贴板 HTML 转换为 Markdown 的测试。

use super::*;

fn md(html: &str) -> String {
    from_html(html).text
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
