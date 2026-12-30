//! Offline fixture probe for the Markdown comparison script. Reads UTF-8 JSON on stdin.
use plinth_markdown::{
    LinkTarget, Markdown, ParseOptions, parse, parse_for_editing, reparse_for_editing,
    reparse_local,
};
use plinth_preview::export::html::document_events;
use serde_json::json;
use std::io::Write;

fn render(s: &str, options: ParseOptions) -> String {
    let mut out = String::new();
    pulldown_cmark::html::push_html(&mut out, document_events(s, options).1);
    out
}

fn check(doc: &Markdown, s: &str, reference: bool) {
    assert_eq!(doc.len, s.len());
    assert!(doc.ranges.iter().all(|r| s.get(r.clone()).is_some()));
    if reference {
        let from = s.find("[foo]").unwrap() + 1;
        assert_eq!(
            doc.links_with_text(),
            [(from..from + 3, LinkTarget::LocalPath("/url".into()), "foo")]
        );
    }
}

fn state(local: Option<&Markdown>, full: &Markdown) -> char {
    match local {
        None => 'R',
        Some(doc) if doc == full => '=',
        Some(_) => '!',
    }
}

fn main() {
    let cases: Vec<(String, String)> = serde_json::from_reader(std::io::stdin().lock()).unwrap();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let opts = ParseOptions::default();
    let strict = ParseOptions {
        strict_mode: true,
        footnotes: false,
        math_enabled: false,
        math_single_dollar: false,
        autolink: false,
        ..opts
    };
    for (id, source) in cases {
        let reference = matches!(id.as_str(), "cm218" | "gfm187");
        let old = parse(&source);
        check(&old, &source, reference);
        let mut document = String::new();
        let mut editing = String::new();
        for at in [0, source.find('\n').unwrap_or(source.len()), source.len()] {
            let mut new = source.clone();
            new.insert(at, '中');
            let end = at + '中'.len_utf8();
            let line = |b: usize| new.as_bytes()[..b].iter().filter(|&&c| c == b'\n').count();
            let slice = |r: std::ops::Range<usize>| new[r].to_owned();
            let full = parse(&new);
            check(&full, &new, reference && at != source.len());
            let local = reparse_local(&old, at..at, at..end, new.len(), line, slice);
            document.push(state(local.as_ref(), &full));

            let mut edit = parse_for_editing(&source, opts, at);
            check(&edit, &source, reference);
            let before = edit.clone();
            let ok = reparse_for_editing(&mut edit, at..at, at..end, new.len(), line, slice, 65536);
            if !ok {
                assert_eq!(edit, before, "{id} at {at}: refusal changed the document");
            }
            let reopened = parse_for_editing(&new, opts, end);
            check(&reopened, &new, reference && at != source.len());
            editing.push(state(ok.then_some(&edit), &reopened));
        }
        let links: Vec<_> = old
            .links_with_text()
            .into_iter()
            .map(|(r, target, label)| {
                let (kind, url) = match target {
                    LinkTarget::External(url) => ("external", url),
                    LinkTarget::Wiki(url) => ("wiki", url),
                    _ => ("other", String::new()),
                };
                (r.start, r.end, kind, url, label)
            })
            .collect();
        writeln!(
            out,
            "{}",
            json!({"id":id,"source":source,"html":render(&source,opts),
            "strict":render(&source,strict),"links":links,"document":document,"editing":editing})
        )
        .unwrap();
    }
    out.flush().unwrap();
}
