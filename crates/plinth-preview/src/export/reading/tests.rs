use super::*;
use pulldown_cmark::html::push_html;

fn page(source: &str, opts: ParseOptions) -> String {
    let (_, events) = document(source, opts);
    let mut out = String::new();
    push_html(&mut out, present(events, opts, &mut |_| None));
    out
}

#[test]
fn document_and_web_have_the_same_visible_content() {
    let source = include_str!("../../../testdata/reading.md");
    let doc = plinth_markdown::parse(source);
    assert!(doc.has_toc);
    let html = page(source, ParseOptions::default());
    for fragment in [
        "<mark>Visible</mark>",
        "🎉",
        "<msup>",
        "<mfrac>",
        "href=\"#results\"",
        "id=\"results\"",
        "tok-kw",
        "alert-title",
        "%%literal%%",
        "$literal$",
        "language-mermaid",
    ] {
        assert!(html.contains(fragment), "missing {fragment}: {html}");
    }
    for hidden in ["draft-only", "unread.png", "[TOC]"] {
        assert!(!html.contains(hidden), "{html}");
    }
}

#[test]
fn fences_and_formulas_never_turn_source_into_markup() {
    let opts = ParseOptions::default();
    for fence in ["math", "latex", "MATH"] {
        let html = page(&format!("~~~{fence}\nx^2\n~~~"), opts);
        assert!(html.contains("<msup>"), "{html}");
    }
    let html = page(r"$\text{<script>}$ and $\unknown{x}$", opts);
    assert!(!html.contains("<script>"));
    assert!(html.contains("unknown"));
    let html = page("~~~rust\nlet x = \"<script>\";\n~~~", opts);
    assert!(!html.contains("<script>"));
    assert!(html.contains("&lt;script&gt;"));
    assert!(mathml::formula(&"x".repeat(8193), false).is_none());
}

#[test]
fn align_visibility_across_inline_boundaries_and_respect_switches() {
    let input =
        "> - %%draft *one*\n>   two%% ==shown== :tada: \n\n| A | B |\n|---|---|\n| %%one%% | two |";
    let html = page(input, ParseOptions::default());
    assert!(!html.contains("draft") && !html.contains("one"), "{html}");
    assert!(
        html.contains("<mark>shown</mark>") && html.contains("🎉") && html.contains("<td>two</td>")
    );
    let opts = ParseOptions {
        strict_mode: true,
        math_enabled: false,
        ..Default::default()
    };
    let html = page("%%draft%% ==text== :tada: $x$\n\n~~~math\nx^2\n~~~", opts);
    assert!(html.contains("%%draft%% ==text== :tada: $x$") && !html.contains("<math"));
    let html = page(r"\%%keep%% and \==keep==", Default::default());
    assert!(
        html.contains("%%keep%%") && html.contains("==keep=="),
        "{html}"
    );
}

#[test]
fn code_and_non_document_markers_stay_literal() {
    for source in ["`[TOC]`", "> [TOC]", "- [TOC]", "~~~txt\n[TOC]\n~~~"] {
        let html = page(&format!("{source}\n\n# Title"), Default::default());
        assert!(html.contains("[TOC]"), "{html}");
    }
    let html = page(
        "~~~txt\n%%keep%% ==keep== :tada:\n~~~\n\n%%gone%%",
        Default::default(),
    );
    assert!(html.contains("%%keep%% ==keep== :tada:") && !html.contains("gone"));
}

#[test]
fn structure_survives_nested_formulas_and_literal_addresses() {
    let source = r"$\sqrt[3]{x} + \boxed{y} + \xrightarrow[b]{a} z$";
    let html = page(source, Default::default());
    for part in ["<mroot>", r#"class="boxed""#, "<munderover>"] {
        assert!(html.contains(part), "{html}");
    }
    for prefix in ["", "%%hidden%% "] {
        let html = page(
            &format!("{prefix}<https://example.invalid/:tada:>"),
            Default::default(),
        );
        assert!(
            html.contains(">https://example.invalid/:tada:</a>"),
            "{html}"
        );
    }
}

#[test]
fn math_array_exports_each_shared_rule_once() {
    let html = mathml::formula(
        r"\begin{array}{|c||r|}\hline x&y\\\hline z&w\\\hline\end{array}",
        true,
    )
    .unwrap();
    assert_eq!(html.matches("border-left:3px double").count(), 2);
    assert_eq!(html.matches("border-right:1px solid").count(), 2);
    assert_eq!(html.matches("border-top:1px solid").count(), 4);
    assert_eq!(html.matches("border-bottom:1px solid").count(), 2);
}
