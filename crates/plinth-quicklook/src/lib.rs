//! Sandboxed Finder preview. No app startup, workspace access, preferences or `WebKit` file grants.
#![cfg(unix)]

mod files;
#[cfg(test)]
mod tests;

use std::ffi::{CStr, CString, OsStr, c_char};
use std::fmt::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use plinth_preview::export::{escape_html_text, reading};
use plinth_preview::markdown::{ParseOptions, reading_fragment, single_html_image};
use pulldown_cmark::{Event, Tag, TagEnd, html};

// Bound the *expanded* output as well as input (e.g. references repeated thousands of times).
struct Page(String);

impl Write for Page {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if self.0.len() + text.len() > 16 << 20 {
            return Err(fmt::Error);
        }
        self.0.push_str(text);
        Ok(())
    }
}

// Consume the entire alt run. Nested links and images describe the outer image,
// and must never trigger another file read or create a navigation target.
fn alt_text<'a>(events: &mut impl Iterator<Item = Event<'a>>) -> String {
    let mut depth = 0usize;
    let mut alt = String::new();
    for event in events {
        match event {
            Event::Start(Tag::Image { .. }) => depth += 1,
            Event::End(TagEnd::Image) if depth == 0 => break,
            Event::End(TagEnd::Image) => depth -= 1,
            Event::Text(text) | Event::Code(text) => alt.push_str(&text),
            Event::SoftBreak | Event::HardBreak => alt.push(' '),
            _ => {}
        }
    }
    alt
}

fn image_markup(images: &mut files::Images<'_>, url: &str, alt: &str) -> Event<'static> {
    let label = escape_html_text(alt.trim());
    let markup = if let Some(src) = images.load(url) {
        format!("<span class=picture><img src=\"{src}\" alt=\"\"><span>{label}</span></span>")
    } else {
        let label = if label.is_empty() {
            files::fallback_label(url).map_or_else(String::new, |name| escape_html_text(&name))
        } else {
            label
        };
        format!("<span class=missing>▧ {label}</span>")
    };
    Event::InlineHtml(markup.into())
}

fn render(path: &Path) -> Option<String> {
    let (bytes, version) = files::document(path)?;
    let decoded = plinth_search::text::decode(&bytes);
    let mut images = files::Images::new(path, &version);
    let mut page = Page(include_str!("header.html").replace("/*reading*/", reading::CSS));
    let (title, mut events) = reading::document(&decoded.text, ParseOptions::default());
    if let Some(title) = title {
        write!(page, "<div class=title>{}</div>", escape_html_text(&title)).ok()?;
    }
    // Keep the export parser but never use the exporter’s file resolution, active
    // links or raw HTML. No directory access is needed for a text-only preview.
    let mut container = false;
    let safe = std::iter::from_fn(|| {
        loop {
            let event = events.next()?;
            return Some(match event {
                Event::End(TagEnd::HtmlBlock) => {
                    container = false;
                    event
                }
                Event::Html(raw) | Event::InlineHtml(raw) => {
                    if let Some((src, alt)) = single_html_image(&raw) {
                        image_markup(&mut images, &src, &alt)
                    } else if let Some(visible) = reading_fragment(&raw, &mut container) {
                        Event::InlineHtml(visible.into())
                    } else {
                        continue;
                    }
                }
                Event::Start(Tag::Link { .. }) => Event::InlineHtml("<span class=link>".into()),
                Event::End(TagEnd::Link) => Event::InlineHtml("</span>".into()),
                Event::Start(Tag::Image { dest_url, .. }) => {
                    image_markup(&mut images, &dest_url, &alt_text(&mut events))
                }
                Event::FootnoteReference(name) => {
                    Event::InlineHtml(format!("<sup>[{}]</sup>", escape_html_text(&name)).into())
                }
                Event::Start(Tag::FootnoteDefinition(name)) => Event::InlineHtml(
                    format!(
                        "<div class=footnote><sup>[{}]</sup> ",
                        escape_html_text(&name)
                    )
                    .into(),
                ),
                Event::End(TagEnd::FootnoteDefinition) => Event::InlineHtml("</div>".into()),
                other => other,
            });
        }
    });
    let mut diagrams = plinth_typeset::DiagramRenderer::default();
    html::write_html_fmt(
        &mut page,
        reading::present(safe, ParseOptions::default(), &mut |source| {
            diagrams.render(source)
        }),
    )
    .ok()?;
    if images.missing_local {
        let hint = plinth_i18n::trusted!("preview-quick-look-missing-images");
        write!(page, "<aside>{}</aside>", escape_html_text(hint)).ok()?;
    }
    page.write_str("</main></body></html>").ok()?;
    files::current(path, &version).then_some(page.0)
}

// Keep the ABI to two functions. Swift passes a file system representation and copies
// the UTF-8 result before returning its allocation to Rust.
#[allow(unsafe_code, reason = "exposes C ABI to the Swift Quick Look host")]
mod bridge {
    use super::*;

    #[unsafe(no_mangle)]
    unsafe extern "C" fn plinth_preview(path: *const c_char, chinese: bool) -> *mut c_char {
        if path.is_null() {
            return std::ptr::null_mut();
        }
        // SAFETY: withUnsafeFileSystemRepresentation keeps this C string alive for the call.
        let bytes = unsafe { CStr::from_ptr(path) }.to_bytes();
        // This process is the preview extension. Never read the editor’s preferences
        // or external language packs to localize a Finder preview.
        use plinth_i18n::Locale;
        plinth_i18n::set_locale(if chinese { Locale::ZhCn } else { Locale::EnUs });
        render(Path::new(OsStr::from_bytes(bytes)))
            .and_then(|html| CString::new(html).ok())
            .map_or(std::ptr::null_mut(), CString::into_raw)
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn plinth_preview_free(html: *mut c_char) {
        // SAFETY: called exactly once for each non-null result, unmodified by Swift.
        drop(unsafe { CString::from_raw(html) });
    }
}
