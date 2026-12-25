//! 时序图（`sequenceDiagram`）的解析：参与者、消息、激活状态、注释与分组框。

use super::{Actor, Arrow, Event, MAX_EVENTS, MAX_NODES, ParseError, Sequence, Side, label};

/// 解析时序图的正文；参与者超过 `MAX_NODES` 或事件超过 `MAX_EVENTS` 条时返回超限错误。
pub(super) fn parse(lines: &[&str]) -> Result<Sequence, ParseError> {
    let mut seq = Sequence {
        actors: Vec::new(),
        events: Vec::new(),
        numbered: false,
        title: None,
    };
    fn actor(seq: &mut Sequence, id: &str) -> usize {
        let id = id.trim();
        match seq.actors.iter().position(|a| a.id == id) {
            Some(i) => i,
            None => {
                seq.actors.push(Actor {
                    id: id.to_owned(),
                    label: id.to_owned(),
                    person: false,
                });
                seq.actors.len() - 1
            }
        }
    }
    for line in lines {
        if seq.actors.len() > MAX_NODES || seq.events.len() > MAX_EVENTS {
            return Err(ParseError::LimitExceeded);
        }
        let line = line.trim();
        let (word, rest) = line
            .split_once(char::is_whitespace)
            .map_or((line, ""), |(w, r)| (w, r.trim()));
        match word {
            "participant" | "actor" => {
                let (id, name) = rest.split_once(" as ").unwrap_or((rest, rest));
                let i = actor(&mut seq, id);
                seq.actors[i].label = label(name);
                seq.actors[i].person = word == "actor";
                continue;
            }
            "autonumber" => {
                seq.numbered = true;
                continue;
            }
            "title" => {
                seq.title = Some(label(rest.trim_start_matches(':')));
                continue;
            }
            "activate" | "deactivate" => {
                let i = actor(&mut seq, rest);
                seq.events.push(Event::Activate(i, word == "activate"));
                continue;
            }
            "loop" | "alt" | "opt" | "par" | "critical" | "break" | "rect" => {
                seq.events.push(Event::Begin(word.to_owned(), label(rest)));
                continue;
            }
            "else" | "and" | "option" => {
                seq.events.push(Event::Divide(label(rest)));
                continue;
            }
            "end" => {
                seq.events.push(Event::End);
                continue;
            }
            "box" | "create" | "destroy" | "links" | "link" | "properties" | "details" => continue,
            _ => {}
        }
        if word.eq_ignore_ascii_case("note") {
            let (place, text) = rest.split_once(':').unwrap_or((rest, ""));
            let place = place.trim();
            // 方位关键字不区分大小写，参与者的名字保持原样。
            let after = |prefix: &str| {
                place
                    .get(..prefix.len())
                    .filter(|p| p.eq_ignore_ascii_case(prefix))
                    .map(|_| &place[prefix.len()..])
            };
            let (side, who) = if let Some(w) = after("left of") {
                (Side::Left, w)
            } else if let Some(w) = after("right of") {
                (Side::Right, w)
            } else {
                (Side::Over, after("over").unwrap_or(place))
            };
            let (a, b) = who.split_once(',').unwrap_or((who, who));
            let a = actor(&mut seq, a);
            let b = actor(&mut seq, b);
            seq.events.push(Event::Note {
                side,
                actors: (a, b),
                text: label(text),
            });
            continue;
        }
        if let Some(event) = message(&mut seq, line, actor) {
            seq.events.push(event);
        }
        if seq.actors.len() > MAX_NODES || seq.events.len() > MAX_EVENTS {
            return Err(ParseError::LimitExceeded);
        }
    }
    if seq.actors.len() > MAX_NODES || seq.events.len() > MAX_EVENTS {
        return Err(ParseError::LimitExceeded);
    }
    if seq.actors.is_empty() && seq.events.is_empty() {
        return Err(ParseError::InvalidSyntax);
    }
    Ok(seq)
}

/// 一条消息 `A->>+B: 文字`。
fn message(
    seq: &mut Sequence,
    line: &str,
    actor: fn(&mut Sequence, &str) -> usize,
) -> Option<Event> {
    // 长的箭头先认。
    const ARROWS: &[(&str, bool, Arrow, bool)] = &[
        ("<<-->>", true, Arrow::Filled, true),
        ("<<->>", false, Arrow::Filled, true),
        ("-->>", true, Arrow::Filled, false),
        ("->>", false, Arrow::Filled, false),
        ("--x", true, Arrow::Cross, false),
        ("-x", false, Arrow::Cross, false),
        ("--)", true, Arrow::Open, false),
        ("-)", false, Arrow::Open, false),
        ("-->", true, Arrow::Plain, false),
        ("->", false, Arrow::Plain, false),
    ];
    let (head, text) = line.split_once(':').unwrap_or((line, ""));
    let (at, &(mark, dotted, arrow, both)) = ARROWS
        .iter()
        .filter_map(|a| head.find(a.0).map(|i| (i, a)))
        .min_by_key(|&(i, a)| (i, std::cmp::Reverse(a.0.len())))?;
    let from = head[..at].trim();
    let mut to = head[at + mark.len()..].trim();
    let mut activate = None;
    if let Some(t) = to.strip_prefix('+') {
        activate = Some(true);
        to = t.trim();
    } else if let Some(t) = to.strip_prefix('-') {
        activate = Some(false);
        to = t.trim();
    }
    if from.is_empty() || to.is_empty() {
        return None;
    }
    let from = actor(seq, from);
    let to = actor(seq, to);
    Some(Event::Message {
        from,
        to,
        text: label(text),
        dotted,
        arrow,
        both,
        activate,
    })
}
