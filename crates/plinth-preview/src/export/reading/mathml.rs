//! Serialize the same formula tree as native typesetting. Only fixed markup and
//! escaped token text enter the page, including when rendering inside Finder.
use crate::export::escape_html_text;
use plinth_markdown::math::{self, Accent, Arrow, Class, Font, Node};
use std::fmt::{self, Write};

pub(super) fn formula(tex: &str, display: bool) -> Option<String> {
    // Bound both parser work and markup expansion for an individual expression.
    if tex.trim().is_empty() || tex.len() > 8192 {
        return None;
    }
    let tree = math::parse(tex);
    let mode = if display { "block" } else { "inline" };
    let mut out =
        format!(r#"<math xmlns="http://www.w3.org/1998/Math/MathML" display="{mode}"><semantics>"#);
    write_node(&mut out, &tree, display).ok()?;
    write!(
        out,
        "<annotation encoding=\"application/x-tex\">{}</annotation></semantics></math>",
        escape_html_text(tex)
    )
    .ok()?;
    Some(out)
}

fn token(out: &mut String, tag: &str, value: &str) -> fmt::Result {
    write!(out, "<{tag}>{}</{tag}>", escape_html_text(value))
}

fn symbol(out: &mut String, text: &str, class: Class, font: Font) -> fmt::Result {
    if font == Font::Text {
        return token(out, "mtext", text);
    }
    if class != Class::Ord {
        return token(out, "mo", text);
    }
    if text.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return token(out, "mn", text);
    }
    let variant = match font {
        Font::Italic => return token(out, "mi", text),
        Font::Bold => "bold",
        Font::BoldItalic => "bold-italic",
        Font::Mono => "monospace",
        Font::Roman | Font::Text => "normal",
    };
    write!(
        out,
        "<mi mathvariant=\"{variant}\">{}</mi>",
        escape_html_text(text)
    )
}

enum ScriptPlacement {
    Side,
    AboveBelow,
}

fn scripts(
    out: &mut String,
    base: &Node,
    low: Option<&Node>,
    high: Option<&Node>,
    placement: ScriptPlacement,
    display: bool,
) -> fmt::Result {
    let tag = match (low.is_some(), high.is_some(), placement) {
        (true, true, ScriptPlacement::AboveBelow) => "munderover",
        (true, false, ScriptPlacement::AboveBelow) => "munder",
        (false, true, ScriptPlacement::AboveBelow) => "mover",
        (true, true, ScriptPlacement::Side) => "msubsup",
        (true, false, ScriptPlacement::Side) => "msub",
        (false, true, ScriptPlacement::Side) => "msup",
        _ => return write_node(out, base, display),
    };
    write!(out, "<{tag}>")?;
    write_node(out, base, display)?;
    for child in low.into_iter().chain(high) {
        write_node(out, child, false)?;
    }
    write!(out, "</{tag}>")
}

fn accent(a: Accent) -> &'static str {
    match a {
        Accent::Hat => "^",
        Accent::Check => "ˇ",
        Accent::Tilde => "~",
        Accent::Bar => "¯",
        Accent::Underline => "_",
        Accent::Vec => "→",
        Accent::LeftArrow => "←",
        Accent::Dot => "˙",
        Accent::DDot => "¨",
        Accent::OverBrace => "⏞",
        Accent::UnderBrace => "⏟",
    }
}

fn write_node(out: &mut String, node: &Node, display: bool) -> fmt::Result {
    if out.len() > 256 * 1024 {
        return Err(fmt::Error);
    }
    match node {
        Node::Sym(text, class, font) => symbol(out, text, *class, *font)?,
        Node::Op(text, ..) | Node::Big(text, ..) => token(out, "mo", text)?,
        Node::Row(items) => {
            out.push_str("<mrow>");
            for item in items {
                write_node(out, item, display)?;
            }
            out.push_str("</mrow>");
        }
        Node::Frac(a, b, line, _) => {
            out.push_str(if *line {
                "<mfrac>"
            } else {
                "<mfrac linethickness=\"0\">"
            });
            write_node(out, a, false)?;
            write_node(out, b, false)?;
            out.push_str("</mfrac>");
        }
        Node::Sqrt(index, body) => {
            let tag = if index.is_some() { "mroot" } else { "msqrt" };
            write!(out, "<{tag}>")?;
            write_node(out, body, display)?;
            if let Some(n) = index {
                write_node(out, n, false)?;
            }
            write!(out, "</{tag}>")?;
        }
        Node::Scripts(base, high, low) | Node::Stack(base, high, low) => {
            let placement = if matches!(node, Node::Stack(..))
                || matches!(base.as_ref(), Node::Op(_, _, rule) if rule.unwrap_or(display))
            {
                ScriptPlacement::AboveBelow
            } else {
                ScriptPlacement::Side
            };
            scripts(
                out,
                base,
                low.as_deref(),
                high.as_deref(),
                placement,
                display,
            )?;
        }
        Node::Fenced(left, body, right) => {
            out.push_str("<mrow>");
            if !left.is_empty() {
                token(out, "mo", left)?;
            }
            write_node(out, body, display)?;
            if !right.is_empty() {
                token(out, "mo", right)?;
            }
            out.push_str("</mrow>");
        }
        Node::Accent(a, body) => {
            let tag = if matches!(a, Accent::Underline | Accent::UnderBrace) {
                "munder"
            } else {
                "mover"
            };
            write!(out, "<{tag}>")?;
            write_node(out, body, display)?;
            token(out, "mo", accent(*a))?;
            write!(out, "</{tag}>")?;
        }
        Node::Space(n) => write!(
            out,
            "<mspace width=\"{}em\"/>",
            if *n == 0 {
                -3.0 / 18.0
            } else {
                f32::from(*n) / 18.0
            }
        )?,
        Node::Grid(grid) => {
            out.push_str("<mrow>");
            if !grid.left.is_empty() {
                token(out, "mo", &grid.left)?;
            }
            out.push_str("<mtable>");
            for (i, row) in grid.rows.iter().enumerate() {
                out.push_str("<mtr>");
                for (j, cell) in row.iter().enumerate() {
                    // Assign each shared rule to one cell. Only fixed CSS values enter MathML.
                    out.push_str("<mtd");
                    let mut styled = false;
                    for (side, rules) in [
                        ("top", grid.row_rules.get(i)),
                        ("left", grid.col_rules.get(j)),
                        (
                            "bottom",
                            grid.row_rules
                                .get(i + 1)
                                .filter(|_| i + 1 == grid.rows.len()),
                        ),
                        (
                            "right",
                            grid.col_rules.get(j + 1).filter(|_| j + 1 == row.len()),
                        ),
                    ] {
                        let border = match rules.copied().unwrap_or_default() {
                            0 => continue,
                            1 => "1px solid",
                            _ => "3px double",
                        };
                        if !styled {
                            out.push_str(" style=\"");
                            styled = true;
                        }
                        write!(out, "border-{side}:{border};")?;
                    }
                    if styled {
                        out.push('"');
                    }
                    out.push('>');
                    write_node(out, cell, grid.display)?;
                    out.push_str("</mtd>");
                }
                out.push_str("</mtr>");
            }
            out.push_str("</mtable>");
            if !grid.right.is_empty() {
                token(out, "mo", &grid.right)?;
            }
            out.push_str("</mrow>");
        }
        Node::Style(show, inner) => {
            write!(out, "<mstyle displaystyle=\"{show}\">")?;
            write_node(out, inner, *show)?;
            out.push_str("</mstyle>");
        }
        Node::Class(_, inner) | Node::Color(_, inner) => write_node(out, inner, display)?,
        Node::Phantom(inner) => {
            out.push_str("<mphantom>");
            write_node(out, inner, display)?;
            out.push_str("</mphantom>");
        }
        Node::Boxed(inner) => {
            out.push_str(r#"<mrow class="boxed">"#);
            write_node(out, inner, display)?;
            out.push_str("</mrow>");
        }
        Node::ExtensibleArrow(arrow, over, under) => {
            let glyph = match arrow {
                Arrow::Right => "→",
                Arrow::Left => "←",
                Arrow::Both => "↔",
                Arrow::DoubleRight => "⇒",
                Arrow::DoubleLeft => "⇐",
                Arrow::DoubleBoth => "⇔",
                Arrow::Mapsto => "↦",
                Arrow::RightLeft => "⇄",
                Arrow::LeftRight => "⇆",
                Arrow::RightLeftHarpoons => "⇌",
                Arrow::LeftRightHarpoons => "⇋",
                Arrow::Equal => "=",
            };
            let base = Node::Sym(glyph.to_owned(), Class::Rel, Font::Roman);
            scripts(
                out,
                &base,
                under.as_deref(),
                Some(over),
                ScriptPlacement::AboveBelow,
                display,
            )?;
        }
        Node::Error(_) => return Err(fmt::Error),
    }
    Ok(())
}
