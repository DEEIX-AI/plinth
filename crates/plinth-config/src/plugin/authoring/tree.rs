//! 带位置的宽容 JSONC 读取，供清单诊断定位键和值。

const MAX_DEPTH: usize = 128;

#[derive(Debug)]
pub(crate) struct Node {
    pub start: usize,
    pub end: usize,
    pub value: Value,
}

#[derive(Debug)]
pub(crate) enum Value {
    Object(Vec<Member>),
    Array(Vec<Node>),
    String(String),
    Word,
}

#[derive(Debug)]
pub(crate) struct Member {
    pub key: String,
    pub key_start: usize,
    pub key_end: usize,
    pub value: Option<Node>,
}

impl Node {
    pub fn members(&self) -> Option<&[Member]> {
        match &self.value {
            Value::Object(members) => Some(members),
            _ => None,
        }
    }

    pub fn items(&self) -> Option<&[Node]> {
        match &self.value {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match &self.value {
            Value::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn member(&self, key: &str) -> Option<&Member> {
        self.members()?
            .iter()
            .rev()
            .find(|member| member.key == key)
    }

    pub fn get(&self, key: &str) -> Option<&Node> {
        self.member(key)?.value.as_ref()
    }
}

pub(crate) fn parse(text: &str) -> Option<Node> {
    let mut reader = Reader { text, pos: 0 };
    reader.skip_trivia();
    reader.value(0)
}

struct Reader<'a> {
    text: &'a str,
    pos: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    fn bump(&mut self) {
        self.pos += self.text[self.pos..]
            .chars()
            .next()
            .map_or(1, char::len_utf8);
    }

    fn skip_trivia(&mut self) {
        let bytes = self.text.as_bytes();
        loop {
            if self.text[self.pos..].starts_with('\u{feff}') {
                self.pos += '\u{feff}'.len_utf8();
            } else if bytes.get(self.pos).is_some_and(u8::is_ascii_whitespace) {
                self.pos += 1;
            } else if self.text[self.pos..].starts_with("//") {
                self.pos = self.text[self.pos..]
                    .find('\n')
                    .map_or(self.text.len(), |at| self.pos + at);
            } else if self.text[self.pos..].starts_with("/*") {
                self.pos = self.text[self.pos + 2..]
                    .find("*/")
                    .map_or(self.text.len(), |at| self.pos + 2 + at + 2);
            } else {
                return;
            }
        }
    }

    fn value(&mut self, depth: usize) -> Option<Node> {
        if depth > MAX_DEPTH {
            self.pos = self.text.len();
            return None;
        }
        match self.peek()? {
            b'{' => Some(self.object(depth)),
            b'[' => Some(self.array(depth)),
            b'"' => {
                let start = self.pos;
                let text = self.string();
                Some(Node {
                    start,
                    end: self.pos,
                    value: Value::String(text),
                })
            }
            b',' | b':' | b'}' | b']' => None,
            _ => {
                let start = self.pos;
                let empty = self.word().is_empty();
                (!empty).then_some(Node {
                    start,
                    end: self.pos,
                    value: Value::Word,
                })
            }
        }
    }

    fn word(&mut self) -> &str {
        let start = self.pos;
        let rest = &self.text[start..];
        let len = rest
            .find(|c: char| c.is_ascii_whitespace() || ",:{}[]\"/".contains(c))
            .unwrap_or(rest.len());
        self.pos += len;
        &self.text[start..self.pos]
    }

    fn object(&mut self, depth: usize) -> Node {
        let start = self.pos;
        self.pos += 1;
        let mut members = Vec::new();
        loop {
            self.skip_trivia();
            let Some(byte) = self.peek() else { break };
            match byte {
                b'}' => {
                    self.pos += 1;
                    break;
                }
                b']' => break,
                b',' | b':' => self.pos += 1,
                b'{' | b'[' => {
                    self.value(depth + 1);
                }
                _ => {
                    let before = self.pos;
                    let member = self.member(depth);
                    if self.pos == before {
                        self.bump();
                    } else {
                        members.push(member);
                    }
                }
            }
        }
        Node {
            start,
            end: self.pos,
            value: Value::Object(members),
        }
    }

    fn member(&mut self, depth: usize) -> Member {
        let key_start = self.pos;
        let key = if self.peek() == Some(b'"') {
            self.string()
        } else {
            self.word().to_owned()
        };
        let key_end = self.pos;
        let mut member = Member {
            key,
            key_start,
            key_end,
            value: None,
        };
        self.skip_trivia();
        if self.peek() == Some(b':') {
            self.pos += 1;
            self.skip_trivia();
            member.value = self.value(depth + 1);
        }
        member
    }

    fn array(&mut self, depth: usize) -> Node {
        let start = self.pos;
        self.pos += 1;
        let mut items = Vec::new();
        loop {
            self.skip_trivia();
            let Some(byte) = self.peek() else { break };
            match byte {
                b']' => {
                    self.pos += 1;
                    break;
                }
                b'}' => break,
                b',' | b':' => self.pos += 1,
                _ => match self.value(depth + 1) {
                    Some(item) => items.push(item),
                    None => self.bump(),
                },
            }
        }
        Node {
            start,
            end: self.pos,
            value: Value::Array(items),
        }
    }

    fn string(&mut self) -> String {
        self.pos += 1;
        let mut out = String::new();
        let mut chars = self.text[self.pos..].char_indices();
        let base = self.pos;
        while let Some((at, c)) = chars.next() {
            match c {
                '"' => {
                    self.pos = base + at + 1;
                    return out;
                }
                '\n' | '\r' => {
                    self.pos = base + at;
                    return out;
                }
                '\\' => match chars.next() {
                    Some((_, 'n')) => out.push('\n'),
                    Some((_, 't')) => out.push('\t'),
                    Some((_, 'r')) => out.push('\r'),
                    Some((_, 'b')) => out.push('\u{8}'),
                    Some((_, 'f')) => out.push('\u{c}'),
                    Some((at, 'u')) => {
                        let hex = self.text.get(base + at + 1..base + at + 5);
                        let code = hex.and_then(|hex| u32::from_str_radix(hex, 16).ok());
                        if let Some(code) = code {
                            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                            for _ in 0..4 {
                                chars.next();
                            }
                        }
                    }
                    Some((at, '\n' | '\r')) => {
                        self.pos = base + at;
                        return out;
                    }
                    Some((_, other)) => out.push(other),
                    None => break,
                },
                other => out.push(other),
            }
        }
        self.pos = self.text.len();
        out
    }
}
