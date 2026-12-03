// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The `XPath` that `XMLTABLE` takes, as pub400 answers it
//! (`tools/conformance/sql/expected/types/XMLPUB2.out`): location
//! paths over the child, descendant, attribute, self, parent, ancestor
//! and sibling axes with name, wildcard and kind tests and predicates;
//! variables; literals; comparisons, `and`, `or`, arithmetic; and the
//! common functions. The rest of `XQuery` (`if`, `for`, `let`, `some`,
//! `every`) is refused with IBM's `SQ16031`.

#![allow(
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::unused_self
)]

use std::collections::HashMap;

use super::tree::{Forest, Kind};
use crate::error::{Result, SqlError};

fn coded(code: i32, state: &'static str, what: impl Into<String>) -> SqlError {
    SqlError::Coded {
        code,
        state,
        what: what.into(),
    }
}

/// `SQ16002`: the expression does not parse.
fn syntax(what: &str) -> SqlError {
    coded(-16002, "10505", format!("the XPath expression has {what}"))
}

/// `SQ16061`: a value that does not convert.
pub(crate) fn cast_failed(what: &str) -> SqlError {
    coded(-16061, "10608", format!("{what} cannot be converted"))
}

/// `SQ16003`: more than one item where one is expected.
pub(crate) fn many() -> SqlError {
    coded(
        -16003,
        "10507",
        "the XPath expression gives more than one item where one is expected",
    )
}

/// An item of a sequence.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A node.
    Node(usize),
    /// An element's attribute, by position.
    Attr(usize, usize),
    /// A string.
    Str(String),
    /// A number.
    Num(f64),
    /// A boolean.
    Bool(bool),
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Slash,
    Slash2,
    LBr,
    RBr,
    LPar,
    RPar,
    At,
    Comma,
    Dot,
    Dot2,
    Star,
    Dollar,
    Bar,
    Axis(String),
    Name(String),
    Num(f64),
    Str(String),
    Op(&'static str),
    End,
}

fn name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.')
}

fn tokens(s: &str) -> Result<Vec<Tok>> {
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        let next = c.get(i + 1).copied();
        let t = match ch {
            ' ' | '\t' | '\n' | '\r' => {
                i += 1;
                continue;
            }
            '/' if next == Some('/') => {
                i += 1;
                Tok::Slash2
            }
            '/' => Tok::Slash,
            '[' => Tok::LBr,
            ']' => Tok::RBr,
            '(' => Tok::LPar,
            ')' => Tok::RPar,
            '@' => Tok::At,
            ',' => Tok::Comma,
            '|' => Tok::Bar,
            '$' => Tok::Dollar,
            '*' => Tok::Star,
            '=' => Tok::Op("="),
            '+' => Tok::Op("+"),
            '-' => Tok::Op("-"),
            '!' if next == Some('=') => {
                i += 1;
                Tok::Op("!=")
            }
            '<' if next == Some('=') => {
                i += 1;
                Tok::Op("<=")
            }
            '<' => Tok::Op("<"),
            '>' if next == Some('=') => {
                i += 1;
                Tok::Op(">=")
            }
            '>' => Tok::Op(">"),
            '.' if next == Some('.') => {
                i += 1;
                Tok::Dot2
            }
            '.' if !next.is_some_and(|n| n.is_ascii_digit()) => Tok::Dot,
            '"' | '\'' => {
                let mut v = String::new();
                i += 1;
                loop {
                    match c.get(i) {
                        None => return Err(syntax("a string not closed")),
                        Some(&q) if q == ch => {
                            if c.get(i + 1) == Some(&ch) {
                                v.push(ch);
                                i += 2;
                                continue;
                            }
                            break;
                        }
                        Some(&x) => {
                            v.push(x);
                            i += 1;
                        }
                    }
                }
                Tok::Str(v)
            }
            d if d.is_ascii_digit() || d == '.' => {
                let start = i;
                while c
                    .get(i)
                    .is_some_and(|x| x.is_ascii_digit() || *x == '.' || *x == 'e' || *x == 'E')
                {
                    i += 1;
                }
                let text: String = c[start..i].iter().collect();
                let n = text
                    .parse()
                    .map_err(|_| syntax(&format!("a number {text} it cannot read")))?;
                out.push(Tok::Num(n));
                continue;
            }
            a if a.is_alphabetic() || a == '_' => {
                let start = i;
                while c.get(i).is_some_and(|x| name_char(*x)) {
                    i += 1;
                }
                // A prefix: `p:name` or `p:*`, not `axis::`.
                if c.get(i) == Some(&':') && c.get(i + 1) != Some(&':') {
                    if c.get(i + 1) == Some(&'*') {
                        i += 2;
                    } else if c.get(i + 1).is_some_and(|x| x.is_alphabetic() || *x == '_') {
                        i += 1;
                        while c.get(i).is_some_and(|x| name_char(*x)) {
                            i += 1;
                        }
                    }
                }
                let name: String = c[start..i].iter().collect();
                let mut j = i;
                while c.get(j).is_some_and(|x| x.is_whitespace()) {
                    j += 1;
                }
                if c.get(j) == Some(&':') && c.get(j + 1) == Some(&':') {
                    i = j + 2;
                    out.push(Tok::Axis(name));
                } else {
                    out.push(Tok::Name(name));
                }
                continue;
            }
            other => return Err(syntax(&format!("an unexpected {other}"))),
        };
        out.push(t);
        i += 1;
    }
    out.push(Tok::End);
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    Child,
    Descendant,
    DescOrSelf,
    Itself,
    Parent,
    Attribute,
    Ancestor,
    AncestorOrSelf,
    Following,
    Preceding,
}

#[derive(Clone, Debug)]
enum Test {
    Any,
    Name(Option<String>, String),
    Prefix(String),
    Text,
    Node,
    Comment,
    Pi,
}

#[derive(Clone, Debug)]
struct Step {
    axis: Axis,
    test: Test,
    preds: Vec<Ex>,
}

#[derive(Clone, Debug)]
enum Start {
    Root,
    Context,
    Expr(Box<Ex>, Vec<Ex>),
}

/// A parsed expression.
#[derive(Clone, Debug)]
pub enum Ex {
    /// `a or b`.
    Or(Box<Ex>, Box<Ex>),
    /// `a and b`.
    And(Box<Ex>, Box<Ex>),
    /// A comparison.
    Cmp(&'static str, Box<Ex>, Box<Ex>),
    /// Arithmetic.
    Arith(&'static str, Box<Ex>, Box<Ex>),
    /// `-a`.
    Neg(Box<Ex>),
    /// `a | b`.
    Union(Box<Ex>, Box<Ex>),
    /// A number.
    Num(f64),
    /// A string.
    Str(String),
    /// `$name`.
    Var(String),
    /// `f(args)`.
    Call(String, Vec<Ex>),
    /// A location path.
    Path(Box<PathEx>),
}

/// A location path.
#[derive(Clone, Debug)]
pub struct PathEx {
    start: Start,
    steps: Vec<Step>,
}

struct P {
    t: Vec<Tok>,
    at: usize,
}

const FORBIDDEN: &[&str] = &["if", "for", "let", "some", "every", "typeswitch", "switch"];

impl P {
    fn peek(&self) -> &Tok {
        &self.t[self.at.min(self.t.len() - 1)]
    }

    fn peek2(&self) -> &Tok {
        &self.t[(self.at + 1).min(self.t.len() - 1)]
    }

    fn next(&mut self) -> Tok {
        let t = self.peek().clone();
        self.at += 1;
        t
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == t {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, t: &Tok) -> Result<()> {
        if self.eat(t) {
            Ok(())
        } else {
            Err(syntax(&format!(
                "{:?} where {t:?} is expected",
                self.peek()
            )))
        }
    }

    fn word(&self, w: &str) -> bool {
        matches!(self.peek(), Tok::Name(n) if n == w)
    }

    fn expr(&mut self) -> Result<Ex> {
        if let Tok::Name(n) = self.peek()
            && FORBIDDEN.contains(&n.as_str())
            && matches!(self.peek2(), Tok::LPar | Tok::Dollar)
        {
            return Err(coded(
                -16031,
                "10509",
                format!("the XQuery expression {n} is not supported"),
            ));
        }
        let mut l = self.and()?;
        while self.word("or") {
            self.at += 1;
            l = Ex::Or(Box::new(l), Box::new(self.and()?));
        }
        Ok(l)
    }

    fn and(&mut self) -> Result<Ex> {
        let mut l = self.cmp()?;
        while self.word("and") {
            self.at += 1;
            l = Ex::And(Box::new(l), Box::new(self.cmp()?));
        }
        Ok(l)
    }

    fn cmp(&mut self) -> Result<Ex> {
        let l = self.add()?;
        let op = match self.peek() {
            Tok::Op(o @ ("=" | "!=" | "<" | "<=" | ">" | ">=")) => *o,
            Tok::Name(n) => match n.as_str() {
                "eq" => "=",
                "ne" => "!=",
                "lt" => "<",
                "le" => "<=",
                "gt" => ">",
                "ge" => ">=",
                _ => return Ok(l),
            },
            _ => return Ok(l),
        };
        self.at += 1;
        Ok(Ex::Cmp(op, Box::new(l), Box::new(self.add()?)))
    }

    fn add(&mut self) -> Result<Ex> {
        let mut l = self.mul()?;
        loop {
            let op = match self.peek() {
                Tok::Op("+") => "+",
                Tok::Op("-") => "-",
                _ => return Ok(l),
            };
            self.at += 1;
            l = Ex::Arith(op, Box::new(l), Box::new(self.mul()?));
        }
    }

    fn mul(&mut self) -> Result<Ex> {
        let mut l = self.unary()?;
        loop {
            let op = match self.peek() {
                Tok::Star => "*",
                Tok::Name(n) if n == "div" => "div",
                Tok::Name(n) if n == "idiv" => "idiv",
                Tok::Name(n) if n == "mod" => "mod",
                _ => return Ok(l),
            };
            self.at += 1;
            l = Ex::Arith(op, Box::new(l), Box::new(self.unary()?));
        }
    }

    fn unary(&mut self) -> Result<Ex> {
        if self.eat(&Tok::Op("-")) {
            return Ok(Ex::Neg(Box::new(self.unary()?)));
        }
        if self.eat(&Tok::Op("+")) {
            return self.unary();
        }
        let mut l = self.path()?;
        while self.eat(&Tok::Bar) {
            l = Ex::Union(Box::new(l), Box::new(self.path()?));
        }
        Ok(l)
    }

    fn starts_step(&self) -> bool {
        matches!(
            self.peek(),
            Tok::Dot | Tok::Dot2 | Tok::At | Tok::Star | Tok::Axis(_) | Tok::Name(_)
        )
    }

    fn path(&mut self) -> Result<Ex> {
        let (start, mut steps) = if self.eat(&Tok::Slash) {
            if !self.starts_step() {
                return Ok(Ex::Path(Box::new(PathEx {
                    start: Start::Root,
                    steps: Vec::new(),
                })));
            }
            (Start::Root, vec![self.step()?])
        } else if self.eat(&Tok::Slash2) {
            (Start::Root, vec![desc_or_self(), self.step()?])
        } else {
            match self.primary()? {
                Some(e) => {
                    let mut preds = Vec::new();
                    while self.eat(&Tok::LBr) {
                        preds.push(self.expr()?);
                        self.expect(&Tok::RBr)?;
                    }
                    if preds.is_empty() && !matches!(self.peek(), Tok::Slash | Tok::Slash2) {
                        return Ok(e);
                    }
                    (Start::Expr(Box::new(e), preds), Vec::new())
                }
                None => (Start::Context, vec![self.step()?]),
            }
        };
        loop {
            if self.eat(&Tok::Slash) {
                steps.push(self.step()?);
            } else if self.eat(&Tok::Slash2) {
                steps.push(desc_or_self());
                steps.push(self.step()?);
            } else {
                break;
            }
        }
        Ok(Ex::Path(Box::new(PathEx { start, steps })))
    }

    /// A literal, variable, parenthesized expression or function call;
    /// `None` when a step comes next.
    fn primary(&mut self) -> Result<Option<Ex>> {
        Ok(Some(match self.peek().clone() {
            Tok::Num(n) => {
                self.at += 1;
                Ex::Num(n)
            }
            Tok::Str(s) => {
                self.at += 1;
                Ex::Str(s)
            }
            Tok::Dollar => {
                self.at += 1;
                match self.next() {
                    Tok::Name(n) => Ex::Var(n),
                    t => return Err(syntax(&format!("{t:?} after $"))),
                }
            }
            Tok::LPar => {
                self.at += 1;
                if self.eat(&Tok::RPar) {
                    return Ok(Some(Ex::Call("()".into(), Vec::new())));
                }
                let e = self.expr()?;
                self.expect(&Tok::RPar)?;
                e
            }
            Tok::Name(n)
                if self.peek2() == &Tok::LPar
                    && !matches!(
                        n.as_str(),
                        "text" | "node" | "comment" | "processing-instruction"
                    ) =>
            {
                self.at += 2;
                let mut args = Vec::new();
                if !self.eat(&Tok::RPar) {
                    loop {
                        args.push(self.expr()?);
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                    }
                    self.expect(&Tok::RPar)?;
                }
                let n = n.strip_prefix("fn:").unwrap_or(&n).to_string();
                Ex::Call(n, args)
            }
            _ => return Ok(None),
        }))
    }

    fn step(&mut self) -> Result<Step> {
        let (axis, test) = match self.next() {
            Tok::Dot => (Axis::Itself, Test::Node),
            Tok::Dot2 => (Axis::Parent, Test::Node),
            Tok::At => (Axis::Attribute, self.test()?),
            Tok::Axis(a) => {
                let axis = match a.as_str() {
                    "child" => Axis::Child,
                    "descendant" => Axis::Descendant,
                    "descendant-or-self" => Axis::DescOrSelf,
                    "self" => Axis::Itself,
                    "parent" => Axis::Parent,
                    "attribute" => Axis::Attribute,
                    "ancestor" => Axis::Ancestor,
                    "ancestor-or-self" => Axis::AncestorOrSelf,
                    "following-sibling" => Axis::Following,
                    "preceding-sibling" => Axis::Preceding,
                    _ => return Err(syntax(&format!("the axis {a}"))),
                };
                (axis, self.test()?)
            }
            t => {
                self.at -= 1;
                if !matches!(t, Tok::Star | Tok::Name(_)) {
                    return Err(syntax(&format!("{t:?} where a step is expected")));
                }
                (Axis::Child, self.test()?)
            }
        };
        let mut preds = Vec::new();
        while self.eat(&Tok::LBr) {
            preds.push(self.expr()?);
            self.expect(&Tok::RBr)?;
        }
        Ok(Step { axis, test, preds })
    }

    fn test(&mut self) -> Result<Test> {
        match self.next() {
            Tok::Star => Ok(Test::Any),
            Tok::Name(n) => {
                if self.peek() == &Tok::LPar {
                    let t = match n.as_str() {
                        "text" => Test::Text,
                        "node" => Test::Node,
                        "comment" => Test::Comment,
                        "processing-instruction" => Test::Pi,
                        _ => return Err(syntax(&format!("the kind test {n}()"))),
                    };
                    self.at += 1;
                    self.expect(&Tok::RPar)?;
                    return Ok(t);
                }
                Ok(match n.split_once(':') {
                    Some((p, "*")) => Test::Prefix(p.into()),
                    Some((p, l)) => Test::Name(Some(p.into()), l.into()),
                    None => Test::Name(None, n),
                })
            }
            t => Err(syntax(&format!("{t:?} where a name is expected"))),
        }
    }
}

fn desc_or_self() -> Step {
    Step {
        axis: Axis::DescOrSelf,
        test: Test::Node,
        preds: Vec::new(),
    }
}

/// Parse an expression.
pub fn parse(text: &str) -> Result<Ex> {
    let mut p = P {
        t: tokens(text)?,
        at: 0,
    };
    let e = p.expr()?;
    if p.peek() != &Tok::End {
        return Err(syntax(&format!("{:?} after the expression", p.peek())));
    }
    Ok(e)
}

/// Where an expression is evaluated: the forest, the variables and the
/// namespaces (`""` the default element namespace).
pub struct Env<'a> {
    /// The nodes.
    pub forest: &'a Forest,
    /// The variables by name.
    pub vars: &'a HashMap<String, Vec<Item>>,
    /// Namespace prefixes to URIs.
    pub ns: &'a [(String, String)],
}

/// The focus: the context item, its position and the size.
#[derive(Clone, Debug)]
pub struct Focus {
    /// The context item.
    pub item: Option<Item>,
    /// Its position from 1.
    pub pos: usize,
    /// The sequence's size.
    pub size: usize,
}

fn num_text(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.is_infinite() {
        if n < 0.0 { "-INF" } else { "INF" }.into()
    } else if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{n:.0}")
    } else {
        format!("{n}")
    }
}

fn to_num(s: &str) -> Result<f64> {
    let t = s.trim();
    match t {
        "INF" => Ok(f64::INFINITY),
        "-INF" => Ok(f64::NEG_INFINITY),
        "NaN" => Ok(f64::NAN),
        _ => t.parse().map_err(|_| cast_failed(&format!("'{t}'"))),
    }
}

impl Env<'_> {
    /// An item's string value.
    #[must_use]
    pub fn string(&self, i: &Item) -> String {
        match i {
            Item::Node(n) => self.forest.string(*n),
            Item::Attr(e, a) => match &self.forest.nodes[*e].kind {
                Kind::Elem { attrs, .. } => attrs[*a].value.clone(),
                _ => String::new(),
            },
            Item::Str(s) => s.clone(),
            Item::Num(n) => num_text(*n),
            Item::Bool(b) => if *b { "true" } else { "false" }.into(),
        }
    }

    fn number(&self, i: &Item) -> Result<f64> {
        match i {
            Item::Num(n) => Ok(*n),
            Item::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
            other => to_num(&self.string(other)),
        }
    }

    fn one(&self, s: &[Item]) -> Result<Option<Item>> {
        match s {
            [] => Ok(None),
            [one] => Ok(Some(one.clone())),
            _ => Err(many()),
        }
    }

    fn ebv(&self, s: &[Item]) -> Result<bool> {
        Ok(match s {
            [] => false,
            [Item::Node(_) | Item::Attr(..), ..] => true,
            [Item::Bool(b)] => *b,
            [Item::Str(t)] => !t.is_empty(),
            [Item::Num(n)] => *n != 0.0 && !n.is_nan(),
            _ => return Err(many()),
        })
    }

    fn compare(&self, op: &str, a: &Item, b: &Item) -> Result<bool> {
        let numeric = matches!(a, Item::Num(_)) || matches!(b, Item::Num(_));
        let ord = if numeric {
            let (x, y) = (self.number(a)?, self.number(b)?);
            x.partial_cmp(&y)
        } else if matches!(a, Item::Bool(_)) || matches!(b, Item::Bool(_)) {
            let x = matches!(a, Item::Bool(true)) || !matches!(a, Item::Bool(_));
            let y = matches!(b, Item::Bool(true)) || !matches!(b, Item::Bool(_));
            Some(x.cmp(&y))
        } else {
            Some(self.string(a).cmp(&self.string(b)))
        };
        let Some(o) = ord else {
            return Ok(op == "!=");
        };
        Ok(match op {
            "=" => o.is_eq(),
            "!=" => o.is_ne(),
            "<" => o.is_lt(),
            "<=" => o.is_le(),
            ">" => o.is_gt(),
            _ => o.is_ge(),
        })
    }

    /// Evaluate `e` at `focus`.
    pub fn eval(&self, e: &Ex, focus: &Focus) -> Result<Vec<Item>> {
        Ok(match e {
            Ex::Num(n) => vec![Item::Num(*n)],
            Ex::Str(s) => vec![Item::Str(s.clone())],
            Ex::Var(v) => self.vars.get(v).cloned().ok_or_else(|| {
                coded(
                    -16005,
                    "10506",
                    format!("the variable ${v} is not declared"),
                )
            })?,
            Ex::Or(a, b) => vec![Item::Bool(
                self.ebv(&self.eval(a, focus)?)? || self.ebv(&self.eval(b, focus)?)?,
            )],
            Ex::And(a, b) => vec![Item::Bool(
                self.ebv(&self.eval(a, focus)?)? && self.ebv(&self.eval(b, focus)?)?,
            )],
            Ex::Cmp(op, a, b) => {
                let (l, r) = (self.eval(a, focus)?, self.eval(b, focus)?);
                let mut hit = false;
                'all: for x in &l {
                    for y in &r {
                        if self.compare(op, x, y)? {
                            hit = true;
                            break 'all;
                        }
                    }
                }
                vec![Item::Bool(hit)]
            }
            Ex::Arith(op, a, b) => {
                let (Some(x), Some(y)) = (
                    self.one(&self.eval(a, focus)?)?,
                    self.one(&self.eval(b, focus)?)?,
                ) else {
                    return Ok(Vec::new());
                };
                let (x, y) = (self.number(&x)?, self.number(&y)?);
                vec![Item::Num(match *op {
                    "+" => x + y,
                    "-" => x - y,
                    "*" => x * y,
                    "div" => x / y,
                    "idiv" => (x / y).trunc(),
                    _ => x % y,
                })]
            }
            Ex::Neg(a) => match self.one(&self.eval(a, focus)?)? {
                Some(x) => vec![Item::Num(-self.number(&x)?)],
                None => Vec::new(),
            },
            Ex::Union(a, b) => {
                let mut s = self.eval(a, focus)?;
                s.extend(self.eval(b, focus)?);
                self.order(s)
            }
            Ex::Call(name, args) => self.call(name, args, focus)?,
            Ex::Path(p) => self.path(p, focus)?,
        })
    }

    /// Nodes in document order, each once.
    fn order(&self, mut s: Vec<Item>) -> Vec<Item> {
        let key = |i: &Item| match i {
            Item::Node(n) => (*n, 0),
            Item::Attr(e, a) => (*e, a + 1),
            _ => (usize::MAX, 0),
        };
        s.sort_by_key(key);
        s.dedup();
        s
    }

    fn path(&self, p: &PathEx, focus: &Focus) -> Result<Vec<Item>> {
        let mut cur = match &p.start {
            Start::Context => focus.item.clone().into_iter().collect(),
            Start::Root => match &focus.item {
                Some(Item::Node(n) | Item::Attr(n, _)) => vec![Item::Node(self.forest.root_of(*n))],
                _ => return Err(not_node()),
            },
            Start::Expr(e, preds) => {
                let s = self.eval(e, focus)?;
                self.filter(s, preds)?
            }
        };
        for step in &p.steps {
            let mut next = Vec::new();
            for it in &cur {
                let base = match it {
                    Item::Node(n) => *n,
                    Item::Attr(..) if matches!(step.axis, Axis::Itself) => {
                        if matches!(step.test, Test::Node) {
                            next.push(it.clone());
                        }
                        continue;
                    }
                    Item::Attr(e, _) if matches!(step.axis, Axis::Parent) => {
                        next.push(Item::Node(*e));
                        continue;
                    }
                    Item::Attr(..) => continue,
                    _ => return Err(not_node()),
                };
                let found = self.axis(base, step)?;
                next.extend(self.filter(found, &step.preds)?);
            }
            cur = self.order(next);
        }
        Ok(cur)
    }

    fn filter(&self, mut s: Vec<Item>, preds: &[Ex]) -> Result<Vec<Item>> {
        for p in preds {
            let size = s.len();
            let mut kept = Vec::new();
            for (i, it) in s.into_iter().enumerate() {
                let f = Focus {
                    item: Some(it.clone()),
                    pos: i + 1,
                    size,
                };
                let r = self.eval(p, &f)?;
                let keep = match r.as_slice() {
                    [Item::Num(n)] => (*n - (i + 1) as f64).abs() < f64::EPSILON,
                    r => self.ebv(r)?,
                };
                if keep {
                    kept.push(it);
                }
            }
            s = kept;
        }
        Ok(s)
    }

    /// The nodes on `step`'s axis from `n` that its test matches, in the
    /// axis's order.
    fn axis(&self, n: usize, step: &Step) -> Result<Vec<Item>> {
        let f = self.forest;
        let mut out = Vec::new();
        if step.axis == Axis::Attribute {
            if let Kind::Elem { attrs, .. } = &f.nodes[n].kind {
                for (i, a) in attrs.iter().enumerate() {
                    if a.qname == "xmlns" || a.qname.starts_with("xmlns:") {
                        continue;
                    }
                    let ok = match &step.test {
                        Test::Any | Test::Node => true,
                        Test::Name(p, l) => {
                            let uri = match p {
                                Some(p) => self.prefix(p)?,
                                None => String::new(),
                            };
                            a.local == *l && a.uri == uri
                        }
                        Test::Prefix(p) => a.uri == self.prefix(p)?,
                        _ => false,
                    };
                    if ok {
                        out.push(Item::Attr(n, i));
                    }
                }
            }
            return Ok(out);
        }
        let mut cands = Vec::new();
        match step.axis {
            Axis::Child => cands.extend(&f.nodes[n].kids),
            Axis::Descendant | Axis::DescOrSelf => {
                if step.axis == Axis::DescOrSelf {
                    cands.push(n);
                }
                let mut stack: Vec<usize> = f.nodes[n].kids.iter().rev().copied().collect();
                while let Some(k) = stack.pop() {
                    cands.push(k);
                    stack.extend(f.nodes[k].kids.iter().rev());
                }
            }
            Axis::Itself => cands.push(n),
            Axis::Parent => cands.extend(f.nodes[n].parent),
            Axis::Ancestor | Axis::AncestorOrSelf => {
                if step.axis == Axis::AncestorOrSelf {
                    cands.push(n);
                }
                let mut p = f.nodes[n].parent;
                while let Some(x) = p {
                    cands.push(x);
                    p = f.nodes[x].parent;
                }
            }
            Axis::Following | Axis::Preceding => {
                if let Some(p) = f.nodes[n].parent {
                    let sibs = &f.nodes[p].kids;
                    let at = sibs.iter().position(|k| *k == n).unwrap_or(0);
                    if step.axis == Axis::Following {
                        cands.extend(&sibs[at + 1..]);
                    } else {
                        cands.extend(sibs[..at].iter().rev());
                    }
                }
            }
            Axis::Attribute => {}
        }
        for c in cands {
            if self.matches(c, &step.test)? {
                out.push(Item::Node(c));
            }
        }
        // A reverse axis lists the nearest first, as predicates count;
        // the caller puts the nodes back in document order.
        Ok(out)
    }

    fn prefix(&self, p: &str) -> Result<String> {
        self.ns
            .iter()
            .find(|(x, _)| x == p)
            .map(|(_, u)| u.clone())
            .ok_or_else(|| syntax(&format!("the prefix {p} with no namespace declared")))
    }

    fn matches(&self, n: usize, t: &Test) -> Result<bool> {
        let k = &self.forest.nodes[n].kind;
        Ok(match t {
            Test::Node => true,
            Test::Text => matches!(k, Kind::Text(_)),
            Test::Comment => matches!(k, Kind::Comment(_)),
            Test::Pi => matches!(k, Kind::Pi(..)),
            Test::Any => matches!(k, Kind::Elem { .. }),
            Test::Prefix(p) => {
                let want = self.prefix(p)?;
                matches!(k, Kind::Elem { uri, .. } if *uri == want)
            }
            Test::Name(p, l) => {
                let want = match p {
                    Some(p) => self.prefix(p)?,
                    None => self
                        .ns
                        .iter()
                        .find(|(x, _)| x.is_empty())
                        .map(|(_, u)| u.clone())
                        .unwrap_or_default(),
                };
                matches!(k, Kind::Elem { uri, local, .. } if local == l && *uri == want)
            }
        })
    }

    fn arg_or_context(&self, args: &[Ex], focus: &Focus) -> Result<Option<Item>> {
        match args.first() {
            Some(a) => self.one(&self.eval(a, focus)?),
            None => Ok(focus.item.clone()),
        }
    }

    fn arg_string(&self, args: &[Ex], i: usize, focus: &Focus) -> Result<String> {
        match args.get(i) {
            Some(a) => Ok(self
                .one(&self.eval(a, focus)?)?
                .map(|x| self.string(&x))
                .unwrap_or_default()),
            None => Ok(String::new()),
        }
    }

    #[allow(clippy::too_many_lines)]
    fn call(&self, name: &str, args: &[Ex], focus: &Focus) -> Result<Vec<Item>> {
        let s = |x: String| Ok(vec![Item::Str(x)]);
        let b = |x: bool| Ok(vec![Item::Bool(x)]);
        let n = |x: f64| Ok(vec![Item::Num(x)]);
        let arity = |lo: usize, hi: usize| {
            if (lo..=hi).contains(&args.len()) {
                Ok(())
            } else {
                Err(coded(
                    -16009,
                    "10506",
                    format!(
                        "the function {name} with {} arguments is not known",
                        args.len()
                    ),
                ))
            }
        };
        match name {
            "()" => Ok(Vec::new()),
            "name" | "local-name" | "namespace-uri" => {
                arity(0, 1)?;
                let Some(it) = self.arg_or_context(args, focus)? else {
                    return s(String::new());
                };
                let (q, u, l) = match &it {
                    Item::Node(x) => match &self.forest.nodes[*x].kind {
                        Kind::Elem {
                            qname, uri, local, ..
                        } => (qname.clone(), uri.clone(), local.clone()),
                        Kind::Pi(t, _) => (t.clone(), String::new(), t.clone()),
                        _ => Default::default(),
                    },
                    Item::Attr(e, a) => match &self.forest.nodes[*e].kind {
                        Kind::Elem { attrs, .. } => {
                            let a = &attrs[*a];
                            (a.qname.clone(), a.uri.clone(), a.local.clone())
                        }
                        _ => Default::default(),
                    },
                    _ => return Err(not_node()),
                };
                s(match name {
                    "name" => q,
                    "local-name" => l,
                    _ => u,
                })
            }
            "string" | "data" => {
                arity(0, 1)?;
                let it = self.arg_or_context(args, focus)?;
                s(it.map(|x| self.string(&x)).unwrap_or_default())
            }
            "number" => {
                arity(0, 1)?;
                let it = self.arg_or_context(args, focus)?;
                n(it.map_or(f64::NAN, |x| self.number(&x).unwrap_or(f64::NAN)))
            }
            "string-length" => {
                arity(0, 1)?;
                let it = self.arg_or_context(args, focus)?;
                let t = it.map(|x| self.string(&x)).unwrap_or_default();
                n(t.chars().count() as f64)
            }
            "normalize-space" => {
                arity(0, 1)?;
                let it = self.arg_or_context(args, focus)?;
                let t = it.map(|x| self.string(&x)).unwrap_or_default();
                s(t.split_whitespace().collect::<Vec<_>>().join(" "))
            }
            "upper-case" | "lower-case" => {
                arity(1, 1)?;
                let t = self.arg_string(args, 0, focus)?;
                s(if name == "upper-case" {
                    t.to_uppercase()
                } else {
                    t.to_lowercase()
                })
            }
            "concat" => {
                if args.len() < 2 {
                    arity(2, usize::MAX)?;
                }
                let mut out = String::new();
                for i in 0..args.len() {
                    out.push_str(&self.arg_string(args, i, focus)?);
                }
                s(out)
            }
            "contains" | "starts-with" | "ends-with" => {
                arity(2, 2)?;
                let (x, y) = (
                    self.arg_string(args, 0, focus)?,
                    self.arg_string(args, 1, focus)?,
                );
                b(match name {
                    "contains" => x.contains(&y),
                    "starts-with" => x.starts_with(&y),
                    _ => x.ends_with(&y),
                })
            }
            "substring" => {
                arity(2, 3)?;
                let t: Vec<char> = self.arg_string(args, 0, focus)?.chars().collect();
                let start = self
                    .one(&self.eval(&args[1], focus)?)?
                    .map_or(Ok(f64::NAN), |x| self.number(&x))?
                    .round();
                let end = match args.get(2) {
                    Some(a) => {
                        start
                            + self
                                .one(&self.eval(a, focus)?)?
                                .map_or(Ok(f64::NAN), |x| self.number(&x))?
                                .round()
                    }
                    None => f64::INFINITY,
                };
                let out: String = t
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| {
                        let p = (i + 1) as f64;
                        p >= start && p < end
                    })
                    .map(|(_, c)| *c)
                    .collect();
                s(out)
            }
            "count" => {
                arity(1, 1)?;
                n(self.eval(&args[0], focus)?.len() as f64)
            }
            "sum" => {
                arity(1, 1)?;
                let mut t = 0.0;
                for it in self.eval(&args[0], focus)? {
                    t += self.number(&it)?;
                }
                n(t)
            }
            "position" => {
                arity(0, 0)?;
                n(focus.pos as f64)
            }
            "last" => {
                arity(0, 0)?;
                n(focus.size as f64)
            }
            "not" | "boolean" | "exists" | "empty" => {
                arity(1, 1)?;
                let r = self.eval(&args[0], focus)?;
                b(match name {
                    "not" => !self.ebv(&r)?,
                    "boolean" => self.ebv(&r)?,
                    "exists" => !r.is_empty(),
                    _ => r.is_empty(),
                })
            }
            "true" | "false" => {
                arity(0, 0)?;
                b(name == "true")
            }
            "round" | "floor" | "ceiling" | "abs" => {
                arity(1, 1)?;
                let Some(x) = self.one(&self.eval(&args[0], focus)?)? else {
                    return Ok(Vec::new());
                };
                let x = self.number(&x)?;
                n(match name {
                    "round" => (x + 0.5).floor(),
                    "floor" => x.floor(),
                    "ceiling" => x.ceil(),
                    _ => x.abs(),
                })
            }
            _ => Err(coded(
                -16009,
                "10506",
                format!("the function {name} is not known"),
            )),
        }
    }
}

/// `SQ16012`: a step from an item that is not a node.
fn not_node() -> SqlError {
    coded(
        -16012,
        "10507",
        "the context item of a path step is not a node",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(doc: &str, path: &str) -> Result<Vec<String>> {
        let mut f = Forest::default();
        let root = f.read(doc).unwrap();
        let vars = HashMap::new();
        let env = Env {
            forest: &f,
            vars: &vars,
            ns: &[],
        };
        let focus = Focus {
            item: Some(Item::Node(root)),
            pos: 1,
            size: 1,
        };
        let e = parse(path)?;
        Ok(env
            .eval(&e, &focus)?
            .iter()
            .map(|i| env.string(i))
            .collect())
    }

    #[test]
    fn paths_as_pub400_answers_them() {
        let d = "<r n=\"q\"><i k=\"1\">a</i><i k=\"2\">b</i><s><i k=\"3\">c</i></s></r>";
        assert_eq!(run(d, "/r/i").unwrap(), ["a", "b"]);
        assert_eq!(run(d, "//i").unwrap(), ["a", "b", "c"]);
        assert_eq!(run(d, "/r/i[2]").unwrap(), ["b"]);
        assert_eq!(run(d, "/r/i[last()]").unwrap(), ["b"]);
        assert_eq!(run(d, "//i[@k > 1]/@k").unwrap(), ["2", "3"]);
        assert_eq!(run(d, "/r/i[@k = \"1\"]/../@n").unwrap(), ["q"]);
        assert_eq!(run(d, "count(//i)").unwrap(), ["3"]);
        assert_eq!(run(d, "/r/i[1] * 1 + 2").unwrap_err().sqlcode(), -16061);
        assert_eq!(run(d, "/r/i[1]/@k * 10").unwrap(), ["10"]);
        assert_eq!(run(d, "name(/r/*[3])").unwrap(), ["s"]);
        assert_eq!(run(d, "/r/i[").unwrap_err().sqlcode(), -16002);
        assert_eq!(run(d, "nosuch()").unwrap_err().sqlcode(), -16009);
        assert_eq!(run(d, "$x/r").unwrap_err().sqlcode(), -16005);
        assert_eq!(
            run(d, "if (1) then 2 else 3").unwrap_err().sqlcode(),
            -16031
        );
        assert_eq!(run(d, "concat(/r/i[1], '-', /r/i[2])").unwrap(), ["a-b"]);
        assert_eq!(run(d, "//i[not(@k = 2)]").unwrap(), ["a", "c"]);
    }
}
