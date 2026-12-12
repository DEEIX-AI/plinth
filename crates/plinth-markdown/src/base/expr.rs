//! Filter and formula expression parser and evaluator for Obsidian Bases.

use std::collections::BTreeMap;

use super::parse::FilterNode;
use super::{CellValue, FileProp, NoteRecord, PropRef, format_number};

const MAX_FORMULA_DEPTH: usize = 16;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Ident(String),
    Str(String),
    Num(f64),
    Bool(bool),
    Null,
    Dot,
    Comma,
    LParen,
    RParen,
    Bang,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    EqEq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    AndAnd,
    OrOr,
}

fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            let quote = b;
            i += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < bytes.len() {
                let ch = input[i..].chars().next().ok_or("unexpected end")?;
                if ch as u32 == u32::from(quote) {
                    i += ch.len_utf8();
                    closed = true;
                    break;
                }
                if ch == '\\' {
                    i += 1;
                    if i >= bytes.len() {
                        return Err("unterminated escape sequence".to_owned());
                    }
                    let esc = input[i..].chars().next().ok_or("unexpected escape")?;
                    i += esc.len_utf8();
                    match esc {
                        'n' => s.push('\n'),
                        'r' => s.push('\r'),
                        't' => s.push('\t'),
                        '\\' => s.push('\\'),
                        '"' => s.push('"'),
                        '\'' => s.push('\''),
                        other => s.push(other),
                    }
                } else {
                    s.push(ch);
                    i += ch.len_utf8();
                }
            }
            if !closed {
                return Err("unterminated string literal".to_owned());
            }
            tokens.push(Token::Str(s));
            continue;
        }
        if b.is_ascii_digit() {
            let start = i;
            let mut seen_dot = false;
            while i < bytes.len() {
                let c = bytes[i];
                if c.is_ascii_digit() {
                    i += 1;
                } else if c == b'.'
                    && !seen_dot
                    && i + 1 < bytes.len()
                    && bytes[i + 1].is_ascii_digit()
                {
                    seen_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            let num: f64 = input[start..i]
                .parse()
                .map_err(|_| format!("invalid number `{}`", &input[start..i]))?;
            tokens.push(Token::Num(num));
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-')
            {
                // Keep `-` out of identifiers when followed by space or digit/expression? Wait:
                // in Base expressions `a - b` has spaces, while `due-date` may appear in keys.
                // Only include `-` if followed by an ASCII letter/underscore.
                if bytes[i] == b'-'
                    && !(i + 1 < bytes.len()
                        && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_'))
                {
                    break;
                }
                i += 1;
            }
            let ident = &input[start..i];
            match ident {
                "true" => tokens.push(Token::Bool(true)),
                "false" => tokens.push(Token::Bool(false)),
                "null" => tokens.push(Token::Null),
                _ => tokens.push(Token::Ident(ident.to_owned())),
            }
            continue;
        }
        let two = input.get(i..i + 2);
        match two {
            Some("==") => {
                tokens.push(Token::EqEq);
                i += 2;
                continue;
            }
            Some("!=") => {
                tokens.push(Token::NotEq);
                i += 2;
                continue;
            }
            Some("<=") => {
                tokens.push(Token::LtEq);
                i += 2;
                continue;
            }
            Some(">=") => {
                tokens.push(Token::GtEq);
                i += 2;
                continue;
            }
            Some("&&") => {
                tokens.push(Token::AndAnd);
                i += 2;
                continue;
            }
            Some("||") => {
                tokens.push(Token::OrOr);
                i += 2;
                continue;
            }
            _ => {}
        }
        let tok = match b {
            b'.' => Token::Dot,
            b',' => Token::Comma,
            b'(' => Token::LParen,
            b')' => Token::RParen,
            b'!' => Token::Bang,
            b'+' => Token::Plus,
            b'-' => Token::Minus,
            b'*' => Token::Star,
            b'/' => Token::Slash,
            b'%' => Token::Percent,
            b'<' => Token::Lt,
            b'>' => Token::Gt,
            _ => {
                return Err(format!("unexpected character `{}`", b as char));
            }
        };
        tokens.push(tok);
        i += 1;
    }
    Ok(tokens)
}

#[derive(Clone, Debug)]
pub(crate) enum Expr {
    Literal(CellValue),
    Ident(String),
    Call {
        name: String,
        args: Vec<Expr>,
    },
    Member {
        object: Box<Expr>,
        field: String,
    },
    MethodCall {
        object: Box<Expr>,
        method: String,
        args: Vec<Expr>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum UnaryOp {
    Not,
    Neg,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        let tok = self.tokens.get(self.pos).cloned();
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn parse_expr(&mut self) -> Result<Expr, String> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_and()?;
        while matches!(self.peek(), Some(Token::OrOr)) {
            self.next();
            let right = self.parse_and()?;
            left = Expr::Binary {
                op: BinOp::Or,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_eq()?;
        while matches!(self.peek(), Some(Token::AndAnd)) {
            self.next();
            let right = self.parse_eq()?;
            left = Expr::Binary {
                op: BinOp::And,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_eq(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_cmp()?;
        loop {
            let op = match self.peek() {
                Some(Token::EqEq) => BinOp::Eq,
                Some(Token::NotEq) => BinOp::Ne,
                _ => break,
            };
            self.next();
            let right = self.parse_cmp()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_cmp(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Some(Token::Lt) => BinOp::Lt,
                Some(Token::LtEq) => BinOp::Le,
                Some(Token::Gt) => BinOp::Gt,
                Some(Token::GtEq) => BinOp::Ge,
                _ => break,
            };
            self.next();
            let right = self.parse_add()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_add(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Some(Token::Plus) => BinOp::Add,
                Some(Token::Minus) => BinOp::Sub,
                _ => break,
            };
            self.next();
            let right = self.parse_mul()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_mul(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Some(Token::Star) => BinOp::Mul,
                Some(Token::Slash) => BinOp::Div,
                Some(Token::Percent) => BinOp::Mod,
                _ => break,
            };
            self.next();
            let right = self.parse_unary()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Some(Token::Bang) => {
                self.next();
                Ok(Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            Some(Token::Minus) => {
                self.next();
                Ok(Expr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_primary()?;
        while matches!(self.peek(), Some(Token::Dot)) {
            self.next();
            let Some(Token::Ident(name)) = self.next() else {
                return Err("expected member name after `.`".to_owned());
            };
            if matches!(self.peek(), Some(Token::LParen)) {
                let args = self.parse_args()?;
                expr = Expr::MethodCall {
                    object: Box::new(expr),
                    method: name,
                    args,
                };
            } else {
                expr = Expr::Member {
                    object: Box::new(expr),
                    field: name,
                };
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Token::Str(s)) => Ok(Expr::Literal(CellValue::Text(s))),
            Some(Token::Num(n)) => Ok(Expr::Literal(CellValue::Number(n))),
            Some(Token::Bool(b)) => Ok(Expr::Literal(CellValue::Bool(b))),
            Some(Token::Null) => Ok(Expr::Literal(CellValue::Null)),
            Some(Token::Ident(name)) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    let args = self.parse_args()?;
                    Ok(Expr::Call { name, args })
                } else {
                    Ok(Expr::Ident(name))
                }
            }
            Some(Token::LParen) => {
                let expr = self.parse_expr()?;
                match self.next() {
                    Some(Token::RParen) => Ok(expr),
                    _ => Err("expected `)`".to_owned()),
                }
            }
            Some(other) => Err(format!("unexpected token {other:?}")),
            None => Err("unexpected end of expression".to_owned()),
        }
    }

    fn parse_args(&mut self) -> Result<Vec<Expr>, String> {
        if !matches!(self.next(), Some(Token::LParen)) {
            return Err("expected `(`".to_owned());
        }
        let mut args = Vec::new();
        if matches!(self.peek(), Some(Token::RParen)) {
            self.next();
            return Ok(args);
        }
        loop {
            args.push(self.parse_expr()?);
            match self.next() {
                Some(Token::Comma) => {}
                Some(Token::RParen) => break,
                _ => return Err("expected `,` or `)` in arguments".to_owned()),
            }
        }
        Ok(args)
    }
}

fn parse_expression(src: &str) -> Result<Expr, String> {
    let tokens = tokenize(src)?;
    if tokens.is_empty() {
        return Err("empty expression".to_owned());
    }
    let mut parser = Parser { tokens, pos: 0 };
    let expr = parser.parse_expr()?;
    if parser.pos < parser.tokens.len() {
        return Err("trailing tokens in expression".to_owned());
    }
    Ok(expr)
}

pub(crate) enum CompiledFilter {
    And(Vec<CompiledFilter>),
    Or(Vec<CompiledFilter>),
    Not(Vec<CompiledFilter>),
    Expr(Option<Expr>),
}

impl CompiledFilter {
    pub(crate) fn compile(node: &FilterNode) -> Self {
        match node {
            FilterNode::And(children) => Self::And(children.iter().map(Self::compile).collect()),
            FilterNode::Or(children) => Self::Or(children.iter().map(Self::compile).collect()),
            FilterNode::Not(children) => Self::Not(children.iter().map(Self::compile).collect()),
            FilterNode::Expr(raw) => Self::Expr(parse_expression(raw).ok()),
        }
    }
}

pub(crate) fn compile_formulas(
    formulas: &BTreeMap<String, String>,
) -> BTreeMap<String, Option<Expr>> {
    formulas
        .iter()
        .map(|(k, v)| (k.clone(), parse_expression(v).ok()))
        .collect()
}

pub(crate) struct EvalContext<'a> {
    pub record: &'a NoteRecord,
    pub formulas: &'a BTreeMap<String, Option<Expr>>,
    pub this_record: Option<&'a NoteRecord>,
}

pub(crate) fn eval_compiled_filter(node: &CompiledFilter, ctx: &EvalContext<'_>) -> bool {
    match node {
        CompiledFilter::And(children) => children.iter().all(|c| eval_compiled_filter(c, ctx)),
        CompiledFilter::Or(children) => children.iter().any(|c| eval_compiled_filter(c, ctx)),
        CompiledFilter::Not(children) => !children.iter().any(|c| eval_compiled_filter(c, ctx)),
        CompiledFilter::Expr(expr) => expr
            .as_ref()
            .is_some_and(|parsed| eval_ast(parsed, ctx, 0).is_truthy()),
    }
}

pub(crate) fn eval_prop(prop: &PropRef, ctx: &EvalContext<'_>) -> CellValue {
    match prop {
        PropRef::File(file_prop) => ctx.record.file_value(*file_prop),
        PropRef::Note(name) => ctx.record.note_value(name),
        PropRef::Formula(name) => eval_formula(name, ctx, 0),
    }
}

pub(crate) fn eval_formula(name: &str, ctx: &EvalContext<'_>, depth: usize) -> CellValue {
    if depth >= MAX_FORMULA_DEPTH {
        return CellValue::Null;
    }
    let Some(Some(expr)) = ctx.formulas.get(name) else {
        return CellValue::Null;
    };
    eval_ast(expr, ctx, depth + 1)
}

fn eval_ast(expr: &Expr, ctx: &EvalContext<'_>, depth: usize) -> CellValue {
    match expr {
        Expr::Literal(val) => val.clone(),
        Expr::Ident(name) => match name.as_str() {
            "file" => ctx.record.as_link(),
            "this" => ctx.this_record.map_or(CellValue::Null, NoteRecord::as_link),
            _ => ctx.record.note_value(name),
        },
        Expr::Member { object, field } => match &**object {
            Expr::Ident(root) if root == "file" => {
                FileProp::from_name(field).map_or(CellValue::Null, |p| ctx.record.file_value(p))
            }
            Expr::Ident(root) if root == "note" => ctx.record.note_value(field),
            Expr::Ident(root) if root == "formula" => eval_formula(field, ctx, depth),
            Expr::Ident(root) if root == "this" => match field.as_str() {
                "file" => ctx.this_record.map_or(CellValue::Null, NoteRecord::as_link),
                other => ctx
                    .this_record
                    .map_or(CellValue::Null, |r| r.note_value(other)),
            },
            Expr::Member {
                object: inner_obj,
                field: inner_field,
            } if matches!(&**inner_obj, Expr::Ident(r) if r == "this") => {
                let Some(this_rec) = ctx.this_record else {
                    return CellValue::Null;
                };
                match inner_field.as_str() {
                    "file" => FileProp::from_name(field)
                        .map_or(CellValue::Null, |p| this_rec.file_value(p)),
                    "note" => this_rec.note_value(field),
                    _ => CellValue::Null,
                }
            }
            _ => {
                let obj = eval_ast(object, ctx, depth);
                eval_member(&obj, field)
            }
        },
        Expr::Call { name, args } => eval_call(name, args, ctx, depth),
        Expr::MethodCall {
            object,
            method,
            args,
        } => {
            if let Expr::Ident(root) = &**object
                && root == "file"
            {
                return eval_file_method_on(ctx.record, method, args, ctx, depth);
            }
            if let Expr::Member {
                object: inner_obj,
                field: inner_field,
            } = &**object
                && matches!(&**inner_obj, Expr::Ident(r) if r == "this")
                && inner_field == "file"
            {
                return ctx.this_record.map_or(CellValue::Null, |this_rec| {
                    eval_file_method_on(this_rec, method, args, ctx, depth)
                });
            }
            let receiver = eval_ast(object, ctx, depth);
            eval_value_method(&receiver, method, args, ctx, depth)
        }
        Expr::Unary { op, expr } => {
            let v = eval_ast(expr, ctx, depth);
            match op {
                UnaryOp::Not => CellValue::Bool(!v.is_truthy()),
                UnaryOp::Neg => v
                    .as_number()
                    .map_or(CellValue::Null, |n| CellValue::Number(-n)),
            }
        }
        Expr::Binary { op, left, right } => eval_binary(*op, left, right, ctx, depth),
    }
}

fn eval_call(name: &str, args: &[Expr], ctx: &EvalContext<'_>, depth: usize) -> CellValue {
    match name {
        "if" => {
            let Some(cond) = args.first() else {
                return CellValue::Null;
            };
            if eval_ast(cond, ctx, depth).is_truthy() {
                args.get(1)
                    .map_or(CellValue::Bool(true), |e| eval_ast(e, ctx, depth))
            } else {
                args.get(2)
                    .map_or(CellValue::Null, |e| eval_ast(e, ctx, depth))
            }
        }
        "date" => {
            let Some(arg) = args.first() else {
                return CellValue::Null;
            };
            let val = eval_ast(arg, ctx, depth);
            match val {
                CellValue::Date(s) => CellValue::Date(s),
                CellValue::Text(s) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        CellValue::Null
                    } else {
                        CellValue::Date(trimmed.to_owned())
                    }
                }
                _ => CellValue::Null,
            }
        }
        "min" | "max" => {
            let nums: Vec<f64> = args
                .iter()
                .filter_map(|a| eval_ast(a, ctx, depth).as_number())
                .collect();
            if nums.is_empty() {
                return CellValue::Null;
            }
            let chosen = if name == "min" {
                nums.into_iter().reduce(f64::min)
            } else {
                nums.into_iter().reduce(f64::max)
            };
            chosen.map_or(CellValue::Null, CellValue::Number)
        }
        _ => CellValue::Null,
    }
}

fn eval_file_method_on(
    target_record: &NoteRecord,
    method: &str,
    args: &[Expr],
    ctx: &EvalContext<'_>,
    depth: usize,
) -> CellValue {
    let first_text = args
        .first()
        .map(|a| eval_ast(a, ctx, depth))
        .and_then(|v| match v {
            CellValue::Text(s) | CellValue::Link(s) | CellValue::Date(s) => Some(s),
            _ => None,
        });

    match method {
        "inFolder" => {
            let matched = first_text
                .as_deref()
                .is_some_and(|folder| target_record.in_folder(folder));
            CellValue::Bool(matched)
        }
        "hasTag" => {
            let matched = args.iter().any(|arg| match eval_ast(arg, ctx, depth) {
                CellValue::Text(tag) => target_record.has_tag(&tag),
                _ => false,
            });
            CellValue::Bool(matched)
        }
        "hasLink" => {
            let matched = first_text
                .as_deref()
                .is_some_and(|target| target_record.has_link(target));
            CellValue::Bool(matched)
        }
        "hasProperty" => {
            let matched = first_text
                .as_deref()
                .is_some_and(|key| target_record.field(key).is_some());
            CellValue::Bool(matched)
        }
        "asLink" => target_record.as_link(),
        _ => CellValue::Null,
    }
}

fn eval_member(obj: &CellValue, field: &str) -> CellValue {
    match (obj, field) {
        (CellValue::Text(s) | CellValue::Date(s) | CellValue::Link(s), "length") => {
            CellValue::Number(s.chars().count() as f64)
        }
        (CellValue::List(items), "length") => CellValue::Number(items.len() as f64),
        (CellValue::Number(n), "days") => CellValue::Number(*n),
        _ => CellValue::Null,
    }
}

fn eval_value_method(
    receiver: &CellValue,
    method: &str,
    args: &[Expr],
    ctx: &EvalContext<'_>,
    depth: usize,
) -> CellValue {
    match method {
        "toFixed" => {
            let Some(n) = receiver.as_number() else {
                return CellValue::Text(String::new());
            };
            let digits = args
                .first()
                .and_then(|a| eval_ast(a, ctx, depth).as_number())
                .unwrap_or(0.0)
                .clamp(0.0, 10.0) as usize;
            CellValue::Text(format!("{n:.digits$}"))
        }
        "round" => {
            let Some(n) = receiver.as_number() else {
                return CellValue::Null;
            };
            let digits = args
                .first()
                .and_then(|a| eval_ast(a, ctx, depth).as_number())
                .unwrap_or(0.0)
                .clamp(0.0, 10.0) as i32;
            let factor = 10_f64.powi(digits);
            CellValue::Number((n * factor).round() / factor)
        }
        "floor" => receiver
            .as_number()
            .map_or(CellValue::Null, |n| CellValue::Number(n.floor())),
        "ceil" => receiver
            .as_number()
            .map_or(CellValue::Null, |n| CellValue::Number(n.ceil())),
        "abs" => receiver
            .as_number()
            .map_or(CellValue::Null, |n| CellValue::Number(n.abs())),
        "isEmpty" => CellValue::Bool(receiver.is_empty_value()),
        "contains" => {
            let needle = args
                .first()
                .map(|a| eval_ast(a, ctx, depth).display_text())
                .unwrap_or_default();
            let found = match receiver {
                CellValue::List(items) => items.iter().any(|item| item == &needle),
                CellValue::Null => false,
                other => other.display_text().contains(&needle),
            };
            CellValue::Bool(found)
        }
        "startsWith" => {
            let prefix = args
                .first()
                .map(|a| eval_ast(a, ctx, depth).display_text())
                .unwrap_or_default();
            CellValue::Bool(receiver.display_text().starts_with(&prefix))
        }
        "endsWith" => {
            let suffix = args
                .first()
                .map(|a| eval_ast(a, ctx, depth).display_text())
                .unwrap_or_default();
            CellValue::Bool(receiver.display_text().ends_with(&suffix))
        }
        "toLowerCase" | "lower" => CellValue::Text(receiver.display_text().to_lowercase()),
        "toUpperCase" | "upper" => CellValue::Text(receiver.display_text().to_uppercase()),
        "trim" => CellValue::Text(receiver.display_text().trim().to_owned()),
        "toString" => CellValue::Text(receiver.display_text()),
        _ => CellValue::Null,
    }
}

fn eval_binary(
    op: BinOp,
    left_expr: &Expr,
    right_expr: &Expr,
    ctx: &EvalContext<'_>,
    depth: usize,
) -> CellValue {
    match op {
        BinOp::And => {
            let l = eval_ast(left_expr, ctx, depth);
            if !l.is_truthy() {
                return CellValue::Bool(false);
            }
            CellValue::Bool(eval_ast(right_expr, ctx, depth).is_truthy())
        }
        BinOp::Or => {
            let l = eval_ast(left_expr, ctx, depth);
            if l.is_truthy() {
                return CellValue::Bool(true);
            }
            CellValue::Bool(eval_ast(right_expr, ctx, depth).is_truthy())
        }
        _ => {
            let left = eval_ast(left_expr, ctx, depth);
            let right = eval_ast(right_expr, ctx, depth);
            eval_eager_binary(op, &left, &right)
        }
    }
}

fn eval_eager_binary(op: BinOp, left: &CellValue, right: &CellValue) -> CellValue {
    match op {
        BinOp::Eq => CellValue::Bool(values_equal(left, right)),
        BinOp::Ne => CellValue::Bool(!values_equal(left, right)),
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            if matches!(left, CellValue::Null) || matches!(right, CellValue::Null) {
                return CellValue::Bool(false);
            }
            let ord = if let (Some(a), Some(b)) = (left.as_number(), right.as_number()) {
                a.partial_cmp(&b)
            } else {
                Some(left.display_text().cmp(&right.display_text()))
            };
            let Some(ord) = ord else {
                return CellValue::Bool(false);
            };
            let ok = match op {
                BinOp::Lt => ord.is_lt(),
                BinOp::Le => ord.is_le(),
                BinOp::Gt => ord.is_gt(),
                BinOp::Ge => ord.is_ge(),
                _ => unreachable!(),
            };
            CellValue::Bool(ok)
        }
        BinOp::Add => {
            if matches!(
                left,
                CellValue::Text(_) | CellValue::Date(_) | CellValue::Link(_)
            ) || matches!(
                right,
                CellValue::Text(_) | CellValue::Date(_) | CellValue::Link(_)
            ) {
                let l = match left {
                    CellValue::Null => String::new(),
                    CellValue::Number(n) => format_number(*n),
                    other => other.display_text(),
                };
                let r = match right {
                    CellValue::Null => String::new(),
                    CellValue::Number(n) => format_number(*n),
                    other => other.display_text(),
                };
                return CellValue::Text(format!("{l}{r}"));
            }
            match (left.as_number(), right.as_number()) {
                (Some(a), Some(b)) => CellValue::Number(a + b),
                _ => CellValue::Null,
            }
        }
        BinOp::Sub => {
            if let (CellValue::Date(a), CellValue::Date(b)) = (left, right)
                && let (Some(da), Some(db)) = (parse_epoch_days(a), parse_epoch_days(b))
            {
                return CellValue::Number((da - db) as f64);
            }
            match (left.as_number(), right.as_number()) {
                (Some(a), Some(b)) => CellValue::Number(a - b),
                _ => CellValue::Null,
            }
        }
        BinOp::Mul => match (left.as_number(), right.as_number()) {
            (Some(a), Some(b)) => CellValue::Number(a * b),
            _ => CellValue::Null,
        },
        BinOp::Div => match (left.as_number(), right.as_number()) {
            (Some(a), Some(b)) if b != 0.0 => CellValue::Number(a / b),
            _ => CellValue::Null,
        },
        BinOp::Mod => match (left.as_number(), right.as_number()) {
            (Some(a), Some(b)) if b != 0.0 => CellValue::Number(a % b),
            _ => CellValue::Null,
        },
        BinOp::And | BinOp::Or => unreachable!(),
    }
}

fn values_equal(left: &CellValue, right: &CellValue) -> bool {
    match (left, right) {
        (CellValue::Null, CellValue::Null) => true,
        (CellValue::Null, _) | (_, CellValue::Null) => false,
        (CellValue::Bool(a), CellValue::Bool(b)) => a == b,
        (CellValue::Number(a), CellValue::Number(b)) => (a - b).abs() < 1e-9,
        (
            CellValue::Text(a) | CellValue::Date(a) | CellValue::Link(a),
            CellValue::Text(b) | CellValue::Date(b) | CellValue::Link(b),
        ) => a == b,
        _ => left.display_text() == right.display_text(),
    }
}

fn parse_epoch_days(raw: &str) -> Option<i64> {
    let date_part = raw.split(['T', ' ']).next()?.trim();
    let mut parts = date_part.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's civil-from-days inverse algorithm.
    let y = y - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}
