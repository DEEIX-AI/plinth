//! Rendering-independent frontmatter property panel block builder with injectable UI labels.

use crate::Align;

use super::{
    Block, Field, Inline, KIND_MAP, KIND_SEQ, Kind, PANEL, Style, YAML_NODE, YamlNode, date_parts,
    datetime_parts, input_value, list_items,
};

/// Date formatting callback taking `(year, month, day)`.
pub type DateFormatter<'a> = &'a dyn Fn(i32, u32, u32) -> String;

/// UI labels and date formatter supplied by callers when building a localized property panel block.
pub struct PanelLabels<'a> {
    /// Section heading text (for example `"Properties"`).
    pub title: &'a str,
    /// Button label leaving YAML source editing mode (for example `"Done"`).
    pub source_done: &'a str,
    /// Button label cancelling YAML source edits (for example `"Cancel"`).
    pub source_cancel: &'a str,
    /// Button label entering YAML source editing mode (for example `"YAML source"`).
    pub view_source: &'a str,
    /// Placeholder text shown for empty scalar values (for example `"Empty"`).
    pub empty_value: &'a str,
    /// Button label adding a new top-level property (for example `"Add property"`).
    pub add: &'a str,
    /// Button label appending an item inside nested collections (for example `"Add item"`).
    pub add_item: &'a str,
    /// Segmented tab label for structured field editing (for example `"Fields"`).
    pub tab_fields: &'a str,
    /// Segmented tab label for raw YAML source editing (for example `"YAML"`).
    pub tab_yaml: &'a str,
    /// Fallback text when an unsupported complex YAML value has no compact display text.
    pub unsupported_value: &'a str,
    /// Optional locale-aware date formatter receiving `(year, month, day)`.
    pub format_date: Option<DateFormatter<'a>>,
}

impl Default for PanelLabels<'_> {
    fn default() -> Self {
        Self {
            title: "Properties",
            source_done: "Done",
            source_cancel: "Cancel",
            view_source: "YAML source",
            empty_value: "Empty",
            add: "Add property",
            add_item: "Add item",
            tab_fields: "Fields",
            tab_yaml: "YAML",
            unsupported_value: "Complex YAML (preserved)",
            format_date: None,
        }
    }
}

impl PanelLabels<'_> {
    fn format_date(&self, year: i32, month: u32, day: u32) -> String {
        if let Some(fmt) = self.format_date {
            fmt(year, month, day)
        } else {
            format!("{year:04}-{month:02}-{day:02}")
        }
    }
}

/// Build the collapsible, source-independent display block using default English labels.
pub fn panel(fields: &[Field], source: Option<String>, open: bool) -> Block {
    panel_with_labels(fields, source, open, &PanelLabels::default())
}

/// Build the collapsible, source-independent display block with caller-supplied localized labels.
pub fn panel_with_labels(
    fields: &[Field],
    source: Option<String>,
    open: bool,
    labels: &PanelLabels<'_>,
) -> Block {
    let mut summary = Inline::default();
    summary.links.push(PANEL.into());
    summary.push(
        labels.title,
        Style {
            flags: Style::STRONG,
            link: 0,
        },
    );
    summary.links.extend(fields.iter().map(|f| f.name.clone()));
    let label = |text: &str| {
        let mut inline = Inline::default();
        inline.push(text, Style::default());
        inline
    };
    let rows = fields
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let mut name = Inline::default();
            name.push(&f.name, Style::default());
            // The layout recognizes PANEL and consumes these as metadata, not hyperlinks.
            let kind_token = if f.editable {
                if matches!(f.value, YamlNode::Null) && f.kind == Kind::Text {
                    "null"
                } else {
                    f.kind.id()
                }
            } else {
                match &f.value {
                    YamlNode::Map { .. } => KIND_MAP,
                    YamlNode::Seq { .. } => KIND_SEQ,
                    _ => f.kind.id(),
                }
            };
            name.links.push(kind_token.to_owned());
            let display = match f.kind {
                Kind::Date => date_parts(&f.input)
                    .map(|(year, month, day)| labels.format_date(year, month, day))
                    .or_else(|| {
                        datetime_parts(&f.input).map(|((year, month, day), suffix)| {
                            let d = labels.format_date(year, month, day);
                            format!("{d}{suffix}")
                        })
                    }),
                _ => None,
            };
            let display = match display.as_deref() {
                Some(text) => text,
                None if !f.editable && f.display.is_empty() => labels.unsupported_value,
                None => &f.display,
            };
            let mut value = Inline::default();
            if f.editable {
                value.links.push(i.to_string());
                if f.kind.is_choice()
                    && let Some((_, labels)) = input_value(f.kind, &f.input)
                {
                    value.links.extend(labels);
                } else if f.kind == Kind::List
                    && let Some(labels) = list_items(&f.input)
                {
                    value.links.extend(labels);
                }
            } else {
                value.links.push(format!("{YAML_NODE}{}", f.value.encode()));
                value.links.push(i.to_string());
            }
            value.push(display, Style::default());
            vec![name, value]
        })
        .collect::<Vec<_>>();
    let blocks = if let Some(text) = source {
        let mut toggle = label(labels.source_done);
        toggle.links.push(String::new());
        toggle.links.push(labels.source_cancel.into());
        toggle.links.push(labels.empty_value.into());
        toggle.links.push(labels.tab_fields.into());
        toggle.links.push(labels.tab_yaml.into());
        vec![
            Block::Code {
                lang: "yaml".into(),
                text,
                map: Default::default(),
                fence: None,
            },
            Block::Paragraph(toggle),
        ]
    } else {
        let mut toggle = label(labels.view_source);
        toggle.links.push(String::new());
        toggle.links.push(labels.empty_value.into());
        toggle.links.push(labels.add.into());
        toggle.links.push(labels.add_item.into());
        toggle.links.push(labels.tab_fields.into());
        toggle.links.push(labels.tab_yaml.into());
        vec![
            Block::Table(vec![Align::None; 2], rows, false),
            Block::Paragraph(label(labels.add)),
            Block::Paragraph(toggle),
        ]
    };
    Block::Details {
        open,
        summary,
        blocks,
    }
}
