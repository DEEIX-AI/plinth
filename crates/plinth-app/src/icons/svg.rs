//! Minimal vector SVG parser and renderer for bundled UI icons (`MingCute`, Lucide and Plinth).
//!
//! Uses `roxmltree` and emits `plinth_render` filled vector [`Path`] primitives and stroke
//! primitives so both filled and stroked SVG icons scale cleanly at any DPI
//! and recolor dynamically with the active theme.

use std::cell::RefCell;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use plinth_render::{Color, FillRule, Frame, Path, Rect, Stroke};

/// Flattening tolerance in icon viewBox units when subdividing cubic/quadratic Beziers.
const BEZIER_FLATNESS: f32 = 0.05;
/// Maximum subdivision depth to guard pathological curves.
const MAX_SUBDIV_DEPTH: u8 = 8;

/// Normalized path command in SVG `viewBox` coordinates for filled vector paths.
#[derive(Debug, Clone, Copy)]
pub(super) enum PathCmd {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),
    Close,
}

/// Parsed vector representation of a single SVG child shape/path element.
#[derive(Debug, Clone)]
pub(super) enum SvgElement {
    Circle { cx: f32, cy: f32, r: f32 },
    Polylines(Vec<Vec<(f32, f32)>>),
    Filled { cmds: Vec<PathCmd>, rule: FillRule },
}

/// Parsed vector SVG icon normalized around its `viewBox`.
#[derive(Debug, Clone)]
pub(super) struct SvgIcon {
    pub(super) view_box: (f32, f32, f32, f32),
    pub(super) elements: Vec<SvgElement>,
}

impl SvgIcon {
    /// Parses a static SVG string into fill- and stroke-ready vector elements.
    pub(super) fn parse(source: &str) -> Result<Self, String> {
        let doc = roxmltree::Document::parse(source).map_err(|e| format!("SVG XML error: {e}"))?;
        let root = doc.root_element();
        if !root.has_tag_name("svg") {
            return Err("root element is not <svg>".to_owned());
        }
        let view_box = parse_view_box(root);
        let fill = root
            .attribute("fill")
            .is_none_or(|v| v != "none" && v != "transparent");
        let stroke = root
            .attribute("stroke")
            .is_some_and(|v| v != "none" && v != "transparent");
        let rule = if root.attribute("fill-rule") == Some("evenodd") {
            FillRule::EvenOdd
        } else {
            FillRule::NonZero
        };
        let mut elements = Vec::new();
        collect_elements(root, (fill, stroke, rule), &mut elements)?;
        Ok(Self { view_box, elements })
    }

    /// Draws the icon centered at `center` scaled to square `size`, filling vector paths and
    /// snapping stroke elements to round-cap strokes.
    pub(super) fn draw(
        &self,
        frame: &mut Frame<'_>,
        center: (f32, f32),
        size: f32,
        stroke_width: f32,
        color: Color,
        clip: Rect,
    ) {
        thread_local! {
            static STROKE_SCRATCH: RefCell<Vec<Stroke>> = const { RefCell::new(Vec::new()) };
            static PATH_SCRATCH: RefCell<Path> = const { RefCell::new(Path::new()) };
        }
        let (vb_x, vb_y, vb_w, vb_h) = self.view_box;
        let span = vb_w.max(vb_h).max(1.0);
        let factor = size / span;
        let origin_x = center.0 - (vb_w * factor) * 0.5 - vb_x * factor;
        let origin_y = center.1 - (vb_h * factor) * 0.5 - vb_y * factor;
        let to_screen = |x: f32, y: f32| (origin_x + x * factor, origin_y + y * factor);

        let mut has_strokes = false;
        PATH_SCRATCH.with(|cell| {
            let mut path = cell.borrow_mut();
            for element in &self.elements {
                match element {
                    SvgElement::Filled { cmds, rule } => {
                        path.clear();
                        for &cmd in cmds {
                            match cmd {
                                PathCmd::MoveTo(x, y) => {
                                    let p = to_screen(x, y);
                                    path.move_to(p.0, p.1);
                                }
                                PathCmd::LineTo(x, y) => {
                                    let p = to_screen(x, y);
                                    path.line_to(p.0, p.1);
                                }
                                PathCmd::QuadTo(cx, cy, x, y) => {
                                    let c = to_screen(cx, cy);
                                    let p = to_screen(x, y);
                                    path.quad_to(c.0, c.1, p.0, p.1);
                                }
                                PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                                    let c1 = to_screen(c1x, c1y);
                                    let c2 = to_screen(c2x, c2y);
                                    let p = to_screen(x, y);
                                    path.cubic_to(c1.0, c1.1, c2.0, c2.1, p.0, p.1);
                                }
                                PathCmd::Close => {
                                    path.close();
                                }
                            }
                        }
                        if !path.is_empty() {
                            frame.fill_path(&path, *rule, color, clip);
                        }
                    }
                    SvgElement::Circle { .. } | SvgElement::Polylines(_) => {
                        has_strokes = true;
                    }
                }
            }
        });
        if has_strokes {
            STROKE_SCRATCH.with(|cell| {
                let mut strokes = cell.borrow_mut();
                self.collect_strokes_into(center, size, &mut strokes);
                if !strokes.is_empty() {
                    frame.stroke_snapped(&strokes, stroke_width, color, clip);
                }
            });
        }
    }

    pub(super) fn collect_strokes_into(
        &self,
        (cx, cy): (f32, f32),
        size: f32,
        strokes: &mut Vec<Stroke>,
    ) {
        strokes.clear();
        let (vb_x, vb_y, vb_w, vb_h) = self.view_box;
        let span = vb_w.max(vb_h).max(1.0);
        let factor = size / span;
        let origin_x = cx - (vb_w * factor) * 0.5 - vb_x * factor;
        let origin_y = cy - (vb_h * factor) * 0.5 - vb_y * factor;
        let to_screen = |pt: (f32, f32)| (origin_x + pt.0 * factor, origin_y + pt.1 * factor);

        for element in &self.elements {
            match element {
                SvgElement::Circle { cx, cy, r } => {
                    let center = to_screen((*cx, *cy));
                    strokes.push(Stroke::Circle(center.0, center.1, *r * factor));
                }
                SvgElement::Polylines(lines) => {
                    for line in lines {
                        emit_polyline(line, &to_screen, strokes);
                    }
                }
                SvgElement::Filled { .. } => {}
            }
        }
    }
}

fn emit_polyline(
    pts: &[(f32, f32)],
    to_screen: &impl Fn((f32, f32)) -> (f32, f32),
    out: &mut Vec<Stroke>,
) {
    if pts.len() < 2 {
        return;
    }
    let mut prev = to_screen(pts[0]);
    for &pt in &pts[1..] {
        let cur = to_screen(pt);
        out.push(Stroke::Line(prev.0, prev.1, cur.0, cur.1));
        prev = cur;
    }
}

fn parse_view_box(root: roxmltree::Node<'_, '_>) -> (f32, f32, f32, f32) {
    if let Some(vb) = root.attribute("viewBox") {
        let nums = parse_number_list(vb);
        if nums.len() == 4 {
            return (nums[0], nums[1], nums[2], nums[3]);
        }
    }
    let w = root
        .attribute("width")
        .and_then(parse_float)
        .unwrap_or(24.0);
    let h = root
        .attribute("height")
        .and_then(parse_float)
        .unwrap_or(24.0);
    (0.0, 0.0, w, h)
}

fn collect_elements(
    parent: roxmltree::Node<'_, '_>,
    (inherited_fill, inherited_stroke, inherited_rule): (bool, bool, FillRule),
    out: &mut Vec<SvgElement>,
) -> Result<(), String> {
    for node in parent.children().filter(|n| n.is_element()) {
        let tag = node.tag_name().name();
        if matches!(
            tag,
            "defs"
                | "clipPath"
                | "mask"
                | "filter"
                | "linearGradient"
                | "radialGradient"
                | "title"
                | "desc"
                | "metadata"
                | "style"
        ) || node.attribute("display") == Some("none")
            || node.attribute("visibility") == Some("hidden")
        {
            continue;
        }
        let has_fill = match node.attribute("fill") {
            Some(v) => v != "none" && v != "transparent",
            None => inherited_fill,
        };
        let has_stroke = match node.attribute("stroke") {
            Some(v) => v != "none" && v != "transparent",
            None => inherited_stroke,
        };
        let eff_rule = match node.attribute("fill-rule") {
            Some("evenodd") => FillRule::EvenOdd,
            Some("nonzero") => FillRule::NonZero,
            _ => inherited_rule,
        };
        if !has_fill && !has_stroke {
            continue;
        }
        match tag {
            "g" => collect_elements(node, (has_fill, has_stroke, eff_rule), out)?,
            "path" => {
                let d = node.attribute("d").unwrap_or_default();
                if has_fill {
                    let cmds = parse_path_commands(d)?;
                    if !cmds.is_empty() {
                        out.push(SvgElement::Filled {
                            cmds,
                            rule: eff_rule,
                        });
                    }
                }
                if has_stroke {
                    out.push(SvgElement::Polylines(parse_path_data(d)?));
                }
            }
            "circle" => {
                let cx = attr_f32(node, "cx", 0.0);
                let cy = attr_f32(node, "cy", 0.0);
                let r = attr_f32(node, "r", 0.0);
                if r > 0.0 {
                    if has_fill {
                        out.push(SvgElement::Filled {
                            cmds: closed_polygon_cmds(&sample_ellipse(cx, cy, r, r)),
                            rule: eff_rule,
                        });
                    }
                    if has_stroke {
                        out.push(SvgElement::Circle { cx, cy, r });
                    }
                }
            }
            "ellipse" => {
                let cx = attr_f32(node, "cx", 0.0);
                let cy = attr_f32(node, "cy", 0.0);
                let rx = attr_f32(node, "rx", 0.0);
                let ry = attr_f32(node, "ry", 0.0);
                if rx > 0.0 && ry > 0.0 {
                    let pts = sample_ellipse(cx, cy, rx, ry);
                    if has_fill {
                        out.push(SvgElement::Filled {
                            cmds: closed_polygon_cmds(&pts),
                            rule: eff_rule,
                        });
                    }
                    if has_stroke {
                        out.push(SvgElement::Polylines(vec![pts]));
                    }
                }
            }
            "line" if has_stroke => {
                let x1 = attr_f32(node, "x1", 0.0);
                let y1 = attr_f32(node, "y1", 0.0);
                let x2 = attr_f32(node, "x2", 0.0);
                let y2 = attr_f32(node, "y2", 0.0);
                out.push(SvgElement::Polylines(vec![vec![(x1, y1), (x2, y2)]]));
            }
            "rect" => {
                let pts = build_rounded_rect(node);
                if has_fill {
                    out.push(SvgElement::Filled {
                        cmds: closed_polygon_cmds(&pts),
                        rule: eff_rule,
                    });
                }
                if has_stroke {
                    out.push(SvgElement::Polylines(vec![pts]));
                }
            }
            "polyline" if has_stroke => {
                let pts = parse_point_pairs(node.attribute("points").unwrap_or_default());
                if pts.len() >= 2 {
                    out.push(SvgElement::Polylines(vec![pts]));
                }
            }
            "polygon" => {
                let mut pts = parse_point_pairs(node.attribute("points").unwrap_or_default());
                if pts.len() >= 2 {
                    pts.push(pts[0]);
                    if has_fill {
                        out.push(SvgElement::Filled {
                            cmds: closed_polygon_cmds(&pts),
                            rule: eff_rule,
                        });
                    }
                    if has_stroke {
                        out.push(SvgElement::Polylines(vec![pts]));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn closed_polygon_cmds(pts: &[(f32, f32)]) -> Vec<PathCmd> {
    let Some(&first) = pts.first() else {
        return Vec::new();
    };
    let mut cmds = Vec::with_capacity(pts.len() + 1);
    cmds.push(PathCmd::MoveTo(first.0, first.1));
    for &(x, y) in &pts[1..] {
        cmds.push(PathCmd::LineTo(x, y));
    }
    cmds.push(PathCmd::Close);
    cmds
}

fn attr_f32(node: roxmltree::Node<'_, '_>, name: &str, default: f32) -> f32 {
    node.attribute(name)
        .and_then(parse_float)
        .unwrap_or(default)
}

fn parse_float(s: &str) -> Option<f32> {
    s.trim().trim_end_matches("px").parse::<f32>().ok()
}

fn parse_number_list(s: &str) -> Vec<f32> {
    let mut parser = PathScanner::new(s);
    let mut nums = Vec::new();
    while let Some(v) = parser.next_number() {
        nums.push(v);
    }
    nums
}

fn parse_point_pairs(s: &str) -> Vec<(f32, f32)> {
    parse_number_list(s)
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[x, y]| (x, y))
        .collect()
}

fn sample_ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<(f32, f32)> {
    let steps = 28;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let angle = (i as f32 / steps as f32) * TAU;
        pts.push((cx + rx * angle.cos(), cy + ry * angle.sin()));
    }
    pts
}

fn build_rounded_rect(node: roxmltree::Node<'_, '_>) -> Vec<(f32, f32)> {
    let x = attr_f32(node, "x", 0.0);
    let y = attr_f32(node, "y", 0.0);
    let w = attr_f32(node, "width", 0.0).max(0.0);
    let h = attr_f32(node, "height", 0.0).max(0.0);
    let rx_attr = node.attribute("rx").and_then(parse_float);
    let ry_attr = node.attribute("ry").and_then(parse_float);
    let rx = rx_attr.or(ry_attr).unwrap_or(0.0).clamp(0.0, w * 0.5);
    let ry = ry_attr.or(rx_attr).unwrap_or(0.0).clamp(0.0, h * 0.5);

    if rx <= 1e-4 || ry <= 1e-4 {
        return vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)];
    }

    let mut pts = Vec::with_capacity(32);
    let corners = [
        (x + w - rx, y + ry, -FRAC_PI_2, 0.0),
        (x + w - rx, y + h - ry, 0.0, FRAC_PI_2),
        (x + rx, y + h - ry, FRAC_PI_2, PI),
        (x + rx, y + ry, PI, PI * 1.5),
    ];
    for (cx, cy, start, end) in corners {
        let steps = 5;
        for i in 0..=steps {
            let a = start + (end - start) * (i as f32 / steps as f32);
            pts.push((cx + rx * a.cos(), cy + ry * a.sin()));
        }
    }
    if let Some(&first) = pts.first() {
        pts.push(first);
    }
    pts
}

/// Scanner for compact SVG `d="..."` path strings, handling chained numbers and packed arc flags.
struct PathScanner<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> PathScanner<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_sep(&mut self) {
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_whitespace() || b == b',' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek_command(&mut self) -> Option<u8> {
        self.skip_sep();
        let &b = self.bytes.get(self.pos)?;
        if b.is_ascii_alphabetic() {
            Some(b)
        } else {
            None
        }
    }

    fn consume_command(&mut self) -> Option<u8> {
        let cmd = self.peek_command()?;
        self.pos += 1;
        Some(cmd)
    }

    fn has_more_numbers(&mut self) -> bool {
        self.skip_sep();
        matches!(
            self.bytes.get(self.pos),
            Some(b'0'..=b'9' | b'+' | b'-' | b'.')
        )
    }

    fn next_flag(&mut self) -> Option<bool> {
        self.skip_sep();
        match self.bytes.get(self.pos) {
            Some(b'0') => {
                self.pos += 1;
                Some(false)
            }
            Some(b'1') => {
                self.pos += 1;
                Some(true)
            }
            _ => None,
        }
    }

    fn next_number(&mut self) -> Option<f32> {
        self.skip_sep();
        let start = self.pos;
        if start >= self.bytes.len() {
            return None;
        }
        if matches!(self.bytes[self.pos], b'+' | b'-') {
            self.pos += 1;
        }
        let mut saw_digit = false;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            saw_digit = true;
            self.pos += 1;
        }
        if self.bytes.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                saw_digit = true;
                self.pos += 1;
            }
        }
        if !saw_digit {
            self.pos = start;
            return None;
        }
        if matches!(self.bytes.get(self.pos), Some(b'e' | b'E')) {
            let exp_start = self.pos;
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let mut exp_digits = false;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                exp_digits = true;
                self.pos += 1;
            }
            if !exp_digits {
                self.pos = exp_start;
            }
        }
        std::str::from_utf8(&self.bytes[start..self.pos])
            .ok()?
            .parse::<f32>()
            .ok()
    }
}

fn parse_path_commands(d: &str) -> Result<Vec<PathCmd>, String> {
    let mut scan = PathScanner::new(d);
    let mut cmds = Vec::new();
    let mut cur = (0.0_f32, 0.0_f32);
    let mut start = (0.0_f32, 0.0_f32);
    let mut last_cubic_ctrl: Option<(f32, f32)> = None;
    let mut last_quad_ctrl: Option<(f32, f32)> = None;

    while let Some(cmd) = scan.consume_command() {
        let rel = cmd.is_ascii_lowercase();
        let upper = cmd.to_ascii_uppercase();
        if upper == b'Z' {
            cmds.push(PathCmd::Close);
            cur = start;
            last_cubic_ctrl = None;
            last_quad_ctrl = None;
            continue;
        }

        let mut first_in_cmd = true;
        while scan.has_more_numbers() {
            let eff_cmd = if upper == b'M' && !first_in_cmd {
                b'L'
            } else {
                upper
            };
            first_in_cmd = false;

            match eff_cmd {
                b'M' => {
                    let nx = scan.next_number().ok_or("bad M x")?;
                    let ny = scan.next_number().ok_or("bad M y")?;
                    let target = if rel {
                        (cur.0 + nx, cur.1 + ny)
                    } else {
                        (nx, ny)
                    };
                    cur = target;
                    start = target;
                    cmds.push(PathCmd::MoveTo(cur.0, cur.1));
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                b'L' => {
                    let nx = scan.next_number().ok_or("bad L x")?;
                    let ny = scan.next_number().ok_or("bad L y")?;
                    cur = if rel {
                        (cur.0 + nx, cur.1 + ny)
                    } else {
                        (nx, ny)
                    };
                    cmds.push(PathCmd::LineTo(cur.0, cur.1));
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                b'H' => {
                    let nx = scan.next_number().ok_or("bad H x")?;
                    cur = (if rel { cur.0 + nx } else { nx }, cur.1);
                    cmds.push(PathCmd::LineTo(cur.0, cur.1));
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                b'V' => {
                    let ny = scan.next_number().ok_or("bad V y")?;
                    cur = (cur.0, if rel { cur.1 + ny } else { ny });
                    cmds.push(PathCmd::LineTo(cur.0, cur.1));
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                b'C' => {
                    let x1 = scan.next_number().ok_or("bad C x1")?;
                    let y1 = scan.next_number().ok_or("bad C y1")?;
                    let x2 = scan.next_number().ok_or("bad C x2")?;
                    let y2 = scan.next_number().ok_or("bad C y2")?;
                    let x = scan.next_number().ok_or("bad C x")?;
                    let y = scan.next_number().ok_or("bad C y")?;
                    let p1 = if rel {
                        (cur.0 + x1, cur.1 + y1)
                    } else {
                        (x1, y1)
                    };
                    let p2 = if rel {
                        (cur.0 + x2, cur.1 + y2)
                    } else {
                        (x2, y2)
                    };
                    let p3 = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    cmds.push(PathCmd::CubicTo(p1.0, p1.1, p2.0, p2.1, p3.0, p3.1));
                    cur = p3;
                    last_cubic_ctrl = Some(p2);
                    last_quad_ctrl = None;
                }
                b'S' => {
                    let p1 = match last_cubic_ctrl {
                        Some(prev) => (2.0 * cur.0 - prev.0, 2.0 * cur.1 - prev.1),
                        None => cur,
                    };
                    let x2 = scan.next_number().ok_or("bad S x2")?;
                    let y2 = scan.next_number().ok_or("bad S y2")?;
                    let x = scan.next_number().ok_or("bad S x")?;
                    let y = scan.next_number().ok_or("bad S y")?;
                    let p2 = if rel {
                        (cur.0 + x2, cur.1 + y2)
                    } else {
                        (x2, y2)
                    };
                    let p3 = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    cmds.push(PathCmd::CubicTo(p1.0, p1.1, p2.0, p2.1, p3.0, p3.1));
                    cur = p3;
                    last_cubic_ctrl = Some(p2);
                    last_quad_ctrl = None;
                }
                b'Q' => {
                    let x1 = scan.next_number().ok_or("bad Q x1")?;
                    let y1 = scan.next_number().ok_or("bad Q y1")?;
                    let x = scan.next_number().ok_or("bad Q x")?;
                    let y = scan.next_number().ok_or("bad Q y")?;
                    let p1 = if rel {
                        (cur.0 + x1, cur.1 + y1)
                    } else {
                        (x1, y1)
                    };
                    let p2 = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    cmds.push(PathCmd::QuadTo(p1.0, p1.1, p2.0, p2.1));
                    cur = p2;
                    last_quad_ctrl = Some(p1);
                    last_cubic_ctrl = None;
                }
                b'T' => {
                    let p1 = match last_quad_ctrl {
                        Some(prev) => (2.0 * cur.0 - prev.0, 2.0 * cur.1 - prev.1),
                        None => cur,
                    };
                    let x = scan.next_number().ok_or("bad T x")?;
                    let y = scan.next_number().ok_or("bad T y")?;
                    let p2 = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    cmds.push(PathCmd::QuadTo(p1.0, p1.1, p2.0, p2.1));
                    cur = p2;
                    last_quad_ctrl = Some(p1);
                    last_cubic_ctrl = None;
                }
                b'A' => {
                    let rx = scan.next_number().ok_or("bad A rx")?;
                    let ry = scan.next_number().ok_or("bad A ry")?;
                    let rot = scan.next_number().ok_or("bad A rot")?;
                    let large = scan.next_flag().ok_or("bad A large-arc-flag")?;
                    let sweep = scan.next_flag().ok_or("bad A sweep-flag")?;
                    let x = scan.next_number().ok_or("bad A x")?;
                    let y = scan.next_number().ok_or("bad A y")?;
                    let end = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    let mut arc_pts = Vec::new();
                    flatten_arc(
                        ArcSpec {
                            from: cur,
                            to: end,
                            rx,
                            ry,
                            x_rot_deg: rot,
                            large_arc: large,
                            sweep,
                        },
                        &mut arc_pts,
                    );
                    for pt in arc_pts {
                        cmds.push(PathCmd::LineTo(pt.0, pt.1));
                    }
                    cur = end;
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                other => return Err(format!("unsupported SVG path command '{}'", other as char)),
            }
        }
    }
    Ok(cmds)
}

fn parse_path_data(d: &str) -> Result<Vec<Vec<(f32, f32)>>, String> {
    let mut scan = PathScanner::new(d);
    let mut subpaths: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut current: Vec<(f32, f32)> = Vec::new();
    let mut cur = (0.0_f32, 0.0_f32);
    let mut start = (0.0_f32, 0.0_f32);
    let mut last_cubic_ctrl: Option<(f32, f32)> = None;
    let mut last_quad_ctrl: Option<(f32, f32)> = None;

    while let Some(cmd) = scan.consume_command() {
        let rel = cmd.is_ascii_lowercase();
        let upper = cmd.to_ascii_uppercase();
        if upper == b'Z' {
            if !current.is_empty() {
                if current.last().is_some_and(|p| *p != start) {
                    current.push(start);
                }
                cur = start;
                subpaths.push(std::mem::take(&mut current));
            }
            last_cubic_ctrl = None;
            last_quad_ctrl = None;
            continue;
        }

        let mut first_in_cmd = true;
        while scan.has_more_numbers() {
            let eff_cmd = if upper == b'M' && !first_in_cmd {
                b'L'
            } else {
                upper
            };
            first_in_cmd = false;

            match eff_cmd {
                b'M' => {
                    let nx = scan.next_number().ok_or("bad M x")?;
                    let ny = scan.next_number().ok_or("bad M y")?;
                    let target = if rel {
                        (cur.0 + nx, cur.1 + ny)
                    } else {
                        (nx, ny)
                    };
                    if current.len() >= 2 {
                        subpaths.push(std::mem::take(&mut current));
                    } else {
                        current.clear();
                    }
                    cur = target;
                    start = target;
                    current.push(cur);
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                b'L' => {
                    let nx = scan.next_number().ok_or("bad L x")?;
                    let ny = scan.next_number().ok_or("bad L y")?;
                    cur = if rel {
                        (cur.0 + nx, cur.1 + ny)
                    } else {
                        (nx, ny)
                    };
                    current.push(cur);
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                b'H' => {
                    let nx = scan.next_number().ok_or("bad H x")?;
                    cur = (if rel { cur.0 + nx } else { nx }, cur.1);
                    current.push(cur);
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                b'V' => {
                    let ny = scan.next_number().ok_or("bad V y")?;
                    cur = (cur.0, if rel { cur.1 + ny } else { ny });
                    current.push(cur);
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                b'C' => {
                    let x1 = scan.next_number().ok_or("bad C x1")?;
                    let y1 = scan.next_number().ok_or("bad C y1")?;
                    let x2 = scan.next_number().ok_or("bad C x2")?;
                    let y2 = scan.next_number().ok_or("bad C y2")?;
                    let x = scan.next_number().ok_or("bad C x")?;
                    let y = scan.next_number().ok_or("bad C y")?;
                    let p1 = if rel {
                        (cur.0 + x1, cur.1 + y1)
                    } else {
                        (x1, y1)
                    };
                    let p2 = if rel {
                        (cur.0 + x2, cur.1 + y2)
                    } else {
                        (x2, y2)
                    };
                    let p3 = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    flatten_cubic(cur, p1, p2, p3, 0, &mut current);
                    cur = p3;
                    last_cubic_ctrl = Some(p2);
                    last_quad_ctrl = None;
                }
                b'S' => {
                    let p1 = match last_cubic_ctrl {
                        Some(prev) => (2.0 * cur.0 - prev.0, 2.0 * cur.1 - prev.1),
                        None => cur,
                    };
                    let x2 = scan.next_number().ok_or("bad S x2")?;
                    let y2 = scan.next_number().ok_or("bad S y2")?;
                    let x = scan.next_number().ok_or("bad S x")?;
                    let y = scan.next_number().ok_or("bad S y")?;
                    let p2 = if rel {
                        (cur.0 + x2, cur.1 + y2)
                    } else {
                        (x2, y2)
                    };
                    let p3 = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    flatten_cubic(cur, p1, p2, p3, 0, &mut current);
                    cur = p3;
                    last_cubic_ctrl = Some(p2);
                    last_quad_ctrl = None;
                }
                b'Q' => {
                    let x1 = scan.next_number().ok_or("bad Q x1")?;
                    let y1 = scan.next_number().ok_or("bad Q y1")?;
                    let x = scan.next_number().ok_or("bad Q x")?;
                    let y = scan.next_number().ok_or("bad Q y")?;
                    let p1 = if rel {
                        (cur.0 + x1, cur.1 + y1)
                    } else {
                        (x1, y1)
                    };
                    let p2 = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    flatten_quad(cur, p1, p2, 0, &mut current);
                    cur = p2;
                    last_quad_ctrl = Some(p1);
                    last_cubic_ctrl = None;
                }
                b'T' => {
                    let p1 = match last_quad_ctrl {
                        Some(prev) => (2.0 * cur.0 - prev.0, 2.0 * cur.1 - prev.1),
                        None => cur,
                    };
                    let x = scan.next_number().ok_or("bad T x")?;
                    let y = scan.next_number().ok_or("bad T y")?;
                    let p2 = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    flatten_quad(cur, p1, p2, 0, &mut current);
                    cur = p2;
                    last_quad_ctrl = Some(p1);
                    last_cubic_ctrl = None;
                }
                b'A' => {
                    let rx = scan.next_number().ok_or("bad A rx")?;
                    let ry = scan.next_number().ok_or("bad A ry")?;
                    let rot = scan.next_number().ok_or("bad A rot")?;
                    let large = scan.next_flag().ok_or("bad A large-arc-flag")?;
                    let sweep = scan.next_flag().ok_or("bad A sweep-flag")?;
                    let x = scan.next_number().ok_or("bad A x")?;
                    let y = scan.next_number().ok_or("bad A y")?;
                    let end = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    flatten_arc(
                        ArcSpec {
                            from: cur,
                            to: end,
                            rx,
                            ry,
                            x_rot_deg: rot,
                            large_arc: large,
                            sweep,
                        },
                        &mut current,
                    );
                    cur = end;
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                other => return Err(format!("unsupported SVG path command '{}'", other as char)),
            }
        }
    }
    if current.len() >= 2 {
        subpaths.push(current);
    }
    Ok(subpaths)
}

fn flatten_cubic(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    depth: u8,
    out: &mut Vec<(f32, f32)>,
) {
    let dx = p3.0 - p0.0;
    let dy = p3.1 - p0.1;
    let len_sq = dx * dx + dy * dy;
    let dev = |p: (f32, f32)| -> f32 {
        if len_sq <= 1e-8 {
            (p.0 - p0.0).hypot(p.1 - p0.1)
        } else {
            ((p.0 - p0.0) * dy - (p.1 - p0.1) * dx).abs() / len_sq.sqrt()
        }
    };
    if depth >= MAX_SUBDIV_DEPTH || (dev(p1) <= BEZIER_FLATNESS && dev(p2) <= BEZIER_FLATNESS) {
        out.push(p3);
        return;
    }
    let mid = |a: (f32, f32), b: (f32, f32)| ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
    let m01 = mid(p0, p1);
    let m12 = mid(p1, p2);
    let m23 = mid(p2, p3);
    let m012 = mid(m01, m12);
    let m123 = mid(m12, m23);
    let m0123 = mid(m012, m123);
    flatten_cubic(p0, m01, m012, m0123, depth + 1, out);
    flatten_cubic(m0123, m123, m23, p3, depth + 1, out);
}

fn flatten_quad(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    depth: u8,
    out: &mut Vec<(f32, f32)>,
) {
    let dx = p2.0 - p0.0;
    let dy = p2.1 - p0.1;
    let len_sq = dx * dx + dy * dy;
    let dev = if len_sq <= 1e-8 {
        (p1.0 - p0.0).hypot(p1.1 - p0.1)
    } else {
        ((p1.0 - p0.0) * dy - (p1.1 - p0.1) * dx).abs() / len_sq.sqrt()
    };
    if depth >= MAX_SUBDIV_DEPTH || dev <= BEZIER_FLATNESS {
        out.push(p2);
        return;
    }
    let mid = |a: (f32, f32), b: (f32, f32)| ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
    let m01 = mid(p0, p1);
    let m12 = mid(p1, p2);
    let m012 = mid(m01, m12);
    flatten_quad(p0, m01, m012, depth + 1, out);
    flatten_quad(m012, m12, p2, depth + 1, out);
}

struct ArcSpec {
    from: (f32, f32),
    to: (f32, f32),
    rx: f32,
    ry: f32,
    x_rot_deg: f32,
    large_arc: bool,
    sweep: bool,
}

/// Converts W3C SVG elliptical arc parameterization into sampled polyline vertices.
fn flatten_arc(arc: ArcSpec, out: &mut Vec<(f32, f32)>) {
    let ArcSpec {
        from: p0,
        to: p1,
        rx: rx_in,
        ry: ry_in,
        x_rot_deg,
        large_arc,
        sweep,
    } = arc;
    if (p0.0 - p1.0).abs() <= 1e-6 && (p0.1 - p1.1).abs() <= 1e-6 {
        return;
    }
    let mut rx = rx_in.abs();
    let mut ry = ry_in.abs();
    if rx <= 1e-6 || ry <= 1e-6 {
        out.push(p1);
        return;
    }

    let phi = x_rot_deg.to_radians();
    let (sin_p, cos_p) = phi.sin_cos();
    let dx2 = (p0.0 - p1.0) * 0.5;
    let dy2 = (p0.1 - p1.1) * 0.5;
    let x1p = cos_p * dx2 + sin_p * dy2;
    let y1p = -sin_p * dx2 + cos_p * dy2;

    let rx_sq = rx * rx;
    let ry_sq = ry * ry;
    let x1p_sq = x1p * x1p;
    let y1p_sq = y1p * y1p;
    let lambda = x1p_sq / rx_sq + y1p_sq / ry_sq;
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }

    let rx_sq = rx * rx;
    let ry_sq = ry * ry;
    let denom = rx_sq * y1p_sq + ry_sq * x1p_sq;
    let num = (rx_sq * ry_sq - denom).max(0.0);
    let factor = if denom > 1e-12 {
        (num / denom).sqrt()
    } else {
        0.0
    };
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let cxp = sign * factor * (rx * y1p / ry);
    let cyp = sign * factor * (-ry * x1p / rx);

    let cx = cos_p * cxp - sin_p * cyp + (p0.0 + p1.0) * 0.5;
    let cy = sin_p * cxp + cos_p * cyp + (p0.1 + p1.1) * 0.5;

    let vec_angle = |ux: f32, uy: f32, vx: f32, vy: f32| -> f32 {
        let dot = ux * vx + uy * vy;
        let det = ux * vy - uy * vx;
        det.atan2(dot)
    };

    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;

    let theta1 = vec_angle(1.0, 0.0, ux, uy);
    let mut dtheta = vec_angle(ux, uy, vx, vy);
    if !sweep && dtheta > 0.0 {
        dtheta -= TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += TAU;
    }

    let segs = ((dtheta.abs() * rx.max(ry) / 0.9).ceil() as usize).clamp(4, 32);
    for i in 1..segs {
        let theta = theta1 + dtheta * (i as f32 / segs as f32);
        let (st, ct) = theta.sin_cos();
        let ex = rx * ct;
        let ey = ry * st;
        out.push((cx + cos_p * ex - sin_p * ey, cy + sin_p * ex + cos_p * ey));
    }
    out.push(p1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_packed_arc_flags_and_chained_decimals() {
        let paths = parse_path_data("M.5.5h5a2 2 0 012 2v5a2 2 0 0 1-2 2H.5Z").unwrap();
        assert_eq!(paths.len(), 1);
        assert!(paths[0].len() > 8);
        assert_eq!(paths[0].first(), paths[0].last());
    }

    #[test]
    fn parses_filled_and_stroked_vector_svgs() {
        let filled = SvgIcon::parse(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" fill="currentColor" viewBox="0 0 24 24"><path d="M5 4h14a1 1 0 0 1 1 1v14c0 .55-.45 1-1 1H5Z"/></svg>"#,
        )
        .unwrap();
        assert_eq!(filled.elements.len(), 1);
        assert!(matches!(
            &filled.elements[0],
            SvgElement::Filled { cmds, rule: FillRule::NonZero }
                if matches!(cmds.first(), Some(PathCmd::MoveTo(..)))
                    && matches!(cmds.last(), Some(PathCmd::Close))
        ));

        let stroked = SvgIcon::parse(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor"><path d="M5 12h14"/><circle cx="12" cy="12" r="3"/></svg>"#,
        )
        .unwrap();
        assert_eq!(stroked.elements.len(), 2);
        assert!(matches!(stroked.elements[0], SvgElement::Polylines(_)));
        assert!(matches!(stroked.elements[1], SvgElement::Circle { .. }));
    }
}
