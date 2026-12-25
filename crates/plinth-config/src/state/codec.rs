//! `state.json` 读写所需的窗口、分栏窗格与阅读位置 JSON 编解码辅助函数。

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::{PaneNode, SessionPane, SessionPanes, WindowFrame};
use crate::json::Json;

/// 读取 `"panes"`：格式不对时返回 `None`，只是不恢复拆分。
pub(super) fn read_panes(value: &Json) -> Option<SessionPanes> {
    let object = value.as_object()?;
    let index = |v: &Json| {
        v.as_number()
            .filter(|n| n.is_finite() && *n >= 0.0)
            .map(|n| n as usize)
    };
    let panes = (object.get("panes")?.as_array()?.iter())
        .map(|pane| {
            let pane = pane.as_object()?;
            let tabs = pane
                .get("tabs")?
                .as_array()?
                .iter()
                .filter_map(index)
                .collect();
            Some(SessionPane {
                tabs,
                active: pane.get("active").and_then(index),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let tree = read_node(object.get("tree")?, 0)?;
    let focused = object.get("focused").and_then(index).unwrap_or(0);
    Some(SessionPanes {
        tree,
        panes,
        focused,
    })
}

/// 读取窗格排列的一个节点；嵌套过深时放弃。
fn read_node(value: &Json, depth: usize) -> Option<PaneNode> {
    if depth > 32 {
        return None;
    }
    let object = value.as_object()?;
    if let Some(pane) = object.get("pane") {
        let at = pane.as_number().filter(|n| n.is_finite() && *n >= 0.0)?;
        return Some(PaneNode::Pane(at as usize));
    }
    let share = object.get("share")?.as_number()?.clamp(0.05, 0.95) as f32;
    Some(PaneNode::Split {
        column: object.get("split")?.as_str()? == "column",
        share,
        first: Box::new(read_node(object.get("first")?, depth + 1)?),
        second: Box::new(read_node(object.get("second")?, depth + 1)?),
    })
}

/// 返回写进 `state.json` 的窗格，格式见 [`read_panes`]。
pub(super) fn panes_json(panes: &SessionPanes) -> Json {
    let pane = |p: &SessionPane| {
        let tabs = p.tabs.iter().map(|&t| Json::Number(t as f64)).collect();
        let mut items = vec![("tabs", Json::Array(tabs))];
        if let Some(active) = p.active {
            items.push(("active", Json::Number(active as f64)));
        }
        Json::object(items)
    };
    Json::object(vec![
        ("tree", node_json(&panes.tree)),
        ("panes", Json::Array(panes.panes.iter().map(pane).collect())),
        ("focused", Json::Number(panes.focused as f64)),
    ])
}

fn node_json(node: &PaneNode) -> Json {
    match node {
        PaneNode::Pane(at) => Json::object(vec![("pane", Json::Number(*at as f64))]),
        PaneNode::Split {
            column,
            share,
            first,
            second,
        } => Json::object(vec![
            (
                "split",
                Json::String(if *column { "column" } else { "row" }.into()),
            ),
            ("share", Json::Number(f64::from(*share))),
            ("first", node_json(first)),
            ("second", node_json(second)),
        ]),
    }
}

/// 返回写进 `state.json` 的窗口大小和位置，格式见 [`window_frame`]。
pub(super) fn window_json(frame: &WindowFrame) -> Json {
    let mut window = vec![
        ("width", Json::Number(frame.width)),
        ("height", Json::Number(frame.height)),
        ("scale", Json::Number(frame.scale)),
        ("maximized", Json::Bool(frame.maximized)),
    ];
    if let Some((x, y)) = frame.position {
        window.push(("x", Json::Number(x)));
        window.push(("y", Json::Number(y)));
    }
    Json::object(window)
}

/// 读取 `previewMode`：对象按种类取各自的方式，旧式字符串用于当时已有的种类。
pub(super) fn preview_modes(json: Option<&Json>) -> BTreeMap<String, String> {
    const LEGACY: [&str; 3] = ["markdown", "svg", "table"];
    const KINDS: [&str; 7] = [
        "markdown", "svg", "table", "json", "mermaid", "base", "html",
    ];
    let valid = |mode: &&str| matches!(*mode, "source" | "split" | "preview");
    match json {
        Some(Json::Object(modes)) => (modes.iter())
            .filter(|(kind, _)| KINDS.contains(&kind.as_str()))
            .filter_map(|(kind, mode)| {
                Some((kind.clone(), mode.as_str().filter(valid)?.to_owned()))
            })
            .collect(),
        Some(Json::String(mode)) if valid(&mode.as_str()) => {
            LEGACY.map(|kind| (kind.to_owned(), mode.clone())).into()
        }
        _ => BTreeMap::new(),
    }
}

/// 从 `state.json` 的 `window` 一节读出窗口的大小和位置；缺项或者数值不合理时为 `None`。
pub(super) fn window_frame(json: &BTreeMap<String, Json>) -> Option<WindowFrame> {
    let number = |key: &str| {
        json.get(key)
            .and_then(Json::as_number)
            .filter(|n| n.is_finite())
    };
    let (width, height, scale) = (number("width")?, number("height")?, number("scale")?);
    (width > 0.0 && height > 0.0 && scale > 0.0).then_some(WindowFrame {
        position: number("x").zip(number("y")),
        width,
        height,
        scale,
        maximized: json
            .get("maximized")
            .and_then(Json::as_bool)
            .unwrap_or(false),
    })
}

/// 读出各文件的阅读位置（`pdfPlaces`、`bookPlaces`）：每项是文件路径到 `[序号, 比例]`，序号
/// 为负数或小数、比例不是有限的数、缺少一项的记录跳过。
pub(super) fn read_places(value: Option<&Json>) -> Vec<(PathBuf, (usize, f32))> {
    let place = |place: &Json| match place.as_array()? {
        [index, at] => {
            let index = index.as_number()?;
            let at = at.as_number().filter(|n| n.is_finite())?;
            (index >= 0.0 && index.fract() == 0.0).then_some((index as usize, at as f32))
        }
        _ => None,
    };
    (value.and_then(Json::as_object))
        .map(|files| {
            (files.iter())
                .filter(|(path, _)| !path.is_empty())
                .filter_map(|(path, at)| Some((PathBuf::from(path), place(at)?)))
                .collect()
        })
        .unwrap_or_default()
}

/// 写出各文件的阅读位置；比例保留四位小数：一页（一块）高 10000 逻辑像素时误差为 1 逻辑像素。
pub(super) fn write_places(places: &[(PathBuf, (usize, f32))]) -> Json {
    let files = places.iter().map(|(file, (index, at))| {
        let at = (f64::from(*at) * 1e4).round() / 1e4;
        let place = vec![Json::Number(*index as f64), Json::Number(at)];
        (file.to_string_lossy().into_owned(), Json::Array(place))
    });
    Json::Object(files.collect())
}
