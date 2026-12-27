//! 裸网址自动变成链接（GFM 的扩展自动链接）：正文里直接写的 `https://…`、`http://…`、
//! `www.…`、邮箱、`mailto:` 和 `xmpp:` 不加尖括号也会变成链接。
//!
//! 规则取自 GFM：网址前面必须是开头、空白、`*_~(` 或中日韩文字；遇到空白、`<` 为止，末尾的
//! `?!.,:*_~`、`'"` 和没配对的 `)` 不计入。遇到中日韩文字和全角标点也为止：中文里常常紧挨着
//! 写「见 `https://x.dev`。」，句号不计入网址。

mod events;
use super::{Inline, Run, Style, is_cjk};
pub use events::linked_body_events;

/// 把 `inline` 里不在链接和行内代码中的裸网址标成链接。
pub(super) fn autolink(inline: &mut Inline, source: &str) {
    if !candidate(&inline.text) {
        return;
    }
    let mut runs = Vec::with_capacity(inline.runs.len());
    let mut start = 0;
    for run in std::mem::take(&mut inline.runs) {
        let style = run.style;
        if style.link != 0 || style.has(Style::CODE) || style.has(Style::MATH) {
            runs.push(run);
            start = run.end;
            continue;
        }
        let mut at = start;
        while let Some((from, to, kind)) = next_link(&inline.text, at, run.end) {
            // 已解码的 HTML 实体在屏幕上可能只剩一个字符。
            let to = trim_decoded_entity(&inline.text, from, to, source, &inline.map);
            let Ok(link) = u16::try_from(inline.links.len() + 1) else {
                break;
            };
            inline.links.push(kind.destination(&inline.text[from..to]));
            if from > at {
                runs.push(Run { end: from, style });
            }
            runs.push(Run {
                end: to,
                style: Style { link, ..style },
            });
            at = to;
        }
        if run.end > at {
            runs.push(Run {
                end: run.end,
                style,
            });
        }
        start = run.end;
    }
    inline.runs = runs;
}

/// 网址末尾不计入的标点；`)` 另按是否配对处理。
const TRAILING: &str = "?!.,:*_~'\"";

pub(super) fn candidate(text: &str) -> bool {
    text.contains('@') || text.contains("http") || text.contains("www.")
}

#[derive(Clone, Copy)]
enum Kind {
    Url,
    Web,
    Email,
}

impl Kind {
    fn destination(self, text: &str) -> String {
        match self {
            Self::Email => format!("mailto:{text}"),
            Self::Web => format!("http://{text}"),
            Self::Url => text.to_owned(),
        }
    }
}

pub(super) fn find(text: &str, from: usize, to: usize) -> Option<(usize, usize)> {
    next_link(text, from, to).map(|(a, b, _)| (a, b))
}

fn trim_decoded_entity(
    text: &str,
    from: usize,
    end: usize,
    source: &str,
    map: &super::SourceMap,
) -> usize {
    let Some((i, _)) = text[from..end].char_indices().next_back() else {
        return end;
    };
    let at = from + i;
    if at > from
        && let Some(raw) = map.source(at).and_then(|byte| source.get(byte..))
        && let Some(tail) = raw.strip_prefix('&')
        && tail
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && tail
            .trim_start_matches(|ch: char| ch.is_ascii_alphanumeric())
            .starts_with(';')
    {
        return at;
    }
    end
}

// 合法尖括号链接已由 Markdown 解析器处理。留在文字中的不完整语法不能
// 因为解码了转义或去掉了前后空格，再被当作一次新的裸链接输入。
fn literal_angles(text: &str, start: usize, end: usize) -> bool {
    text[..start].trim_end_matches([' ', '\t']).ends_with('<')
        && (text[start..end].ends_with('>')
            || text[end..].trim_start_matches([' ', '\t']).starts_with('>'))
}

/// 按字节单向查找候选。前缀都是 ASCII，命中处必为字符边界。每个 `@` 最多
/// 检查其两侧相邻片段，每个网址候选复用当前单词的标点和主机名位置。
fn next_link(text: &str, from: usize, to: usize) -> Option<(usize, usize, Kind)> {
    let mut token: Option<Token> = None;
    for i in memchr::memchr3_iter(b'h', b'w', b'@', &text.as_bytes()[from..to]) {
        let begin = from + i;
        if text.as_bytes()[begin] == b'@' {
            if let Some((start, end, kind)) = email(text, from, begin, to)
                && !literal_angles(text, start, end)
            {
                return Some((start, end, kind));
            }
            continue;
        }
        let rest = &text[begin..to];
        let Some(prefix) = ["https://", "http://", "www."]
            .into_iter()
            .find(|s| rest.starts_with(s))
        else {
            continue;
        };
        let before = text[..begin].chars().next_back();
        if before.is_none_or(|c| c.is_whitespace() || "*_~(".contains(c) || is_cjk(c)) {
            let body = begin + prefix.len();
            let token = match &mut token {
                Some(t) if body <= t.end => t,
                slot => slot.insert(Token::new(text, body, to)),
            };
            if let Some(end) = token.url_end(text, body)
                && token.host_ok(text, body, end, prefix == "www.")
                && !literal_angles(text, begin, end)
            {
                return Some((
                    begin,
                    end,
                    if prefix == "www." {
                        Kind::Web
                    } else {
                        Kind::Url
                    },
                ));
            }
        }
    }
    None
}

fn email(text: &str, from: usize, at: usize, to: usize) -> Option<(usize, usize, Kind)> {
    let label = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
    let bytes = text.as_bytes();
    let left = bytes[from..at]
        .iter()
        .rev()
        .take_while(|&&b| label(b) || matches!(b, b'+' | b'.'))
        .count();
    if left == 0 || text[..at - left].ends_with('@') {
        return None;
    }
    let right = bytes[at + 1..to]
        .iter()
        .take_while(|&&b| label(b) || b == b'.')
        .count();
    let host = text[at + 1..at + 1 + right].trim_end_matches('.');
    if !host.contains('.')
        || host.split('.').any(str::is_empty)
        || host.ends_with(['-', '_'])
        || bytes.get(at + 1 + right) == Some(&b'@')
    {
        return None;
    }
    let start = at - left;
    let end = at + 1 + host.len();
    // 地址本身已带协议时保留完整目标。特别是 xmpp 的资源也可能含 @，
    // 不能把会话地址拆成两个 mailto。是否能打开仍由调用者单独判断。
    let before = &bytes[from..start];
    for scheme in [b"mailto:".as_slice(), b"xmpp:"] {
        if before.len() < scheme.len()
            || !before[before.len() - scheme.len()..].eq_ignore_ascii_case(scheme)
        {
            continue;
        }
        let begin = start - scheme.len();
        if text[..begin].ends_with(|c: char| c.is_ascii_alphanumeric()) {
            break;
        }
        let mut limit = end;
        if scheme == b"xmpp:"
            && let Some(resource) = text[end..to].strip_prefix('/')
        {
            let len = resource
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'@' | b'.'))
                .count();
            if len > 0 {
                limit += 1 + len;
            }
        }
        return Some((begin, limit, Kind::Url));
    }
    Some((start, end, Kind::Email))
}

/// 一段不含空白（以及 `<`、中日韩文字）的文字：其中各候选网址的终点、主机名都在这里查找，
/// 候选从前往后移动，记下的位置只往后移。
struct Token {
    /// 这一段的终点（字节偏移）。
    end: usize,
    /// 末尾那一串可能被去掉的字符（`TRAILING` 和 `)`）的起点（字节偏移）。
    run: usize,
    /// 那一串里各个 `)` 的位置，从前往后。
    closes_in_run: Vec<usize>,
    /// `(` 的个数与 `)` 的个数，统计范围是 `counted` 到 `run`；`counted` 为 `None` 时尚未统计。
    counted: Option<usize>,
    opens: usize,
    closes: usize,
    /// 不早于上次查找处的下一个主机名分隔符（`/?#:`）、不能出现在主机名里的字符、点。
    delimiter: Option<usize>,
    bad: Option<usize>,
}

impl Token {
    /// 从 `from` 起找到这一段的终点（不超过 `to`），记下末尾的标点串。
    fn new(text: &str, from: usize, to: usize) -> Token {
        let body = &text[from..to];
        let end = from
            + body
                .find(|c: char| {
                    c.is_whitespace() || c == '<' || is_cjk(c) || c == super::IMAGE_MARK
                })
                .unwrap_or(body.len());
        let mut run = end;
        for (i, c) in text[from..end].char_indices().rev() {
            if c != ')' && !TRAILING.contains(c) {
                break;
            }
            run = from + i;
        }
        // GFM 的 `&name;` 形状留在链接外，`&name=value` 仍是查询参数。
        if let Some(head) = text[from..run].strip_suffix(';') {
            let stripped = head.trim_end_matches(|c: char| c.is_ascii_alphanumeric());
            if stripped.len() < head.len() && stripped.ends_with('&') {
                run = from + stripped.len() - 1;
            }
        }
        let closes_in_run = text[run..end]
            .match_indices(')')
            .map(|(i, _)| run + i)
            .collect();
        Token {
            end,
            run,
            closes_in_run,
            counted: None,
            opens: 0,
            closes: 0,
            delimiter: None,
            bad: None,
        }
    }

    /// 网址正文从 `body` 起时，返回去掉末尾标点之后的终点；什么也不剩时返回 `None`。
    ///
    /// 末尾的标点总是去掉；`)` 从后往前，比 `(` 多时去掉。末尾那一串里没有 `(`：设那一串之前
    /// `(` 比 `)` 多 k 个，那一串里留下前 k 个 `)`，终点直接算出，无需逐个去掉。
    fn url_end(&mut self, text: &str, body: usize) -> Option<usize> {
        if body >= self.run {
            return None;
        }
        match self.counted {
            Some(counted) if counted <= body => {
                for c in text[counted..body].chars() {
                    self.opens -= usize::from(c == '(');
                    self.closes -= usize::from(c == ')');
                }
            }
            _ => {
                let span = &text[body..self.run];
                self.opens = span.matches('(').count();
                self.closes = span.matches(')').count();
            }
        }
        self.counted = Some(body);
        let kept = self.opens.saturating_sub(self.closes);
        Some(match kept.min(self.closes_in_run.len()) {
            0 => self.run,
            n => self.closes_in_run[n - 1] + 1,
        })
    }

    /// `[body, end)` 的主机名（到 `/?#:` 为止）是否有效：不空、只由字母数字和 `-_.` 组成；
    /// `www` 为真时（`www.` 开头）还要带点。
    fn host_ok(&mut self, text: &str, body: usize, end: usize, www: bool) -> bool {
        let limit = self.end;
        let seek = |slot: &mut Option<usize>, hit: fn(char) -> bool| match *slot {
            Some(pos) if pos >= body => pos,
            _ => {
                let pos = text[body..limit]
                    .char_indices()
                    .find(|&(_, c)| hit(c))
                    .map_or(limit, |(i, _)| body + i);
                *slot = Some(pos);
                pos
            }
        };
        let host_end = seek(&mut self.delimiter, |c| "/?#:".contains(c)).min(end);
        let bad = seek(&mut self.bad, |c| {
            !c.is_alphanumeric() && !"-_.".contains(c)
        });
        if host_end <= body || bad < host_end {
            return false;
        }
        let host = &text[body..host_end];
        let mut segments = host.rsplit('.');
        let last = segments.next().unwrap_or_default();
        let second = segments.next();
        // 允许显式协议指向本机开发服务。www. 必须带公开域名形状。
        !last.contains('_')
            && !second.is_some_and(|s| s.contains('_'))
            && (!www || second.is_some())
            && !host.split('.').any(str::is_empty)
    }
}
