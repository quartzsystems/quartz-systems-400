// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! XML values as trees, for `XMLTABLE`'s paths: one arena of nodes, a
//! root a document (or a fragment, as the publishing functions make).
//! Element and attribute names are resolved against the namespaces in
//! scope.

#![allow(clippy::many_single_char_names)]

use super::build::{escape, escape_attr};
use crate::error::Result;

/// An attribute.
#[derive(Clone, Debug)]
pub struct Attr {
    /// The name as written.
    pub qname: String,
    /// Its namespace (empty for none).
    pub uri: String,
    /// The local part.
    pub local: String,
    /// The value.
    pub value: String,
}

/// What a node is.
#[derive(Clone, Debug)]
pub enum Kind {
    /// A document's root.
    Root,
    /// An element.
    Elem {
        /// The name as written.
        qname: String,
        /// Its namespace (empty for none).
        uri: String,
        /// The local part.
        local: String,
        /// Its attributes, namespace declarations among them.
        attrs: Vec<Attr>,
    },
    /// Text.
    Text(String),
    /// A comment.
    Comment(String),
    /// A processing instruction: target and data.
    Pi(String, String),
}

/// A node.
#[derive(Clone, Debug)]
pub struct Node {
    /// Its parent.
    pub parent: Option<usize>,
    /// What it is.
    pub kind: Kind,
    /// Its children.
    pub kids: Vec<usize>,
}

/// Every node of the values a statement reads.
#[derive(Clone, Debug, Default)]
pub struct Forest {
    /// The nodes.
    pub nodes: Vec<Node>,
}

struct Reader<'a> {
    s: &'a [char],
    at: usize,
}

impl Reader<'_> {
    fn starts(&self, w: &str) -> bool {
        (self.at..)
            .zip(w.chars())
            .all(|(i, c)| self.s.get(i) == Some(&c))
    }

    fn eat(&mut self, w: &str) -> bool {
        if self.starts(w) {
            self.at += w.chars().count();
            true
        } else {
            false
        }
    }

    fn ws(&mut self) {
        while self
            .s
            .get(self.at)
            .is_some_and(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
        {
            self.at += 1;
        }
    }

    fn name(&mut self) -> Result<String> {
        let start = self.at;
        while self
            .s
            .get(self.at)
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | ':' | '-' | '.'))
        {
            self.at += 1;
        }
        if self.at == start {
            return Err(super::parse_failed("a name is expected"));
        }
        Ok(self.s[start..self.at].iter().collect())
    }

    fn until(&mut self, end: &str) -> Result<String> {
        let start = self.at;
        while !self.starts(end) {
            if self.at >= self.s.len() {
                return Err(super::parse_failed(&format!("{end} is missing")));
            }
            self.at += 1;
        }
        let t = self.s[start..self.at].iter().collect();
        self.at += end.chars().count();
        Ok(t)
    }

    fn reference(&mut self) -> Result<char> {
        let body = self.until(";")?;
        Ok(match body.as_str() {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            b => {
                let n = if let Some(h) = b.strip_prefix("#x") {
                    u32::from_str_radix(h, 16).ok()
                } else {
                    b.strip_prefix('#').and_then(|d| d.parse().ok())
                };
                return n.and_then(char::from_u32).ok_or_else(|| {
                    super::parse_failed(&format!("&{b}; is not a known reference"))
                });
            }
        })
    }
}

/// The namespaces in scope: prefix to URI, the innermost last.
type Scope = Vec<(String, String)>;

fn resolve(scope: &Scope, qname: &str, element: bool) -> (String, String) {
    let (prefix, local) = match qname.split_once(':') {
        Some((p, l)) => (p, l),
        None if element => ("", qname),
        None => return (String::new(), qname.to_string()),
    };
    let uri = scope
        .iter()
        .rev()
        .find(|(p, _)| p == prefix)
        .map(|(_, u)| u.clone())
        .unwrap_or_default();
    (uri, local.to_string())
}

impl Forest {
    fn add(&mut self, parent: Option<usize>, kind: Kind) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node {
            parent,
            kind,
            kids: Vec::new(),
        });
        if let Some(p) = parent {
            self.nodes[p].kids.push(id);
        }
        id
    }

    /// Read an XML value (a document or a fragment) under a new root.
    pub fn read(&mut self, text: &str) -> Result<usize> {
        let s: Vec<char> = text.chars().collect();
        let mut r = Reader { s: &s, at: 0 };
        let root = self.add(None, Kind::Root);
        r.ws();
        if r.eat("<?xml ") {
            r.until("?>")?;
        }
        let mut scope = Scope::new();
        self.content(&mut r, root, &mut scope, None)?;
        Ok(root)
    }

    fn content(
        &mut self,
        r: &mut Reader<'_>,
        parent: usize,
        scope: &mut Scope,
        closing: Option<&str>,
    ) -> Result<()> {
        let mut text = String::new();
        loop {
            if r.at >= r.s.len() {
                if let Some(n) = closing {
                    return Err(super::parse_failed(&format!("element {n} is not closed")));
                }
                self.text(parent, &mut text);
                return Ok(());
            }
            if r.eat("</") {
                self.text(parent, &mut text);
                let end = r.name()?;
                r.ws();
                if Some(end.as_str()) != closing || !r.eat(">") {
                    return Err(super::parse_failed(&format!(
                        "</{end}> closes nothing open"
                    )));
                }
                return Ok(());
            }
            if r.eat("<![CDATA[") {
                text.push_str(&r.until("]]>")?);
            } else if r.eat("<!--") {
                self.text(parent, &mut text);
                let c = r.until("-->")?;
                self.add(Some(parent), Kind::Comment(c));
            } else if r.eat("<?") {
                self.text(parent, &mut text);
                let target = r.name()?;
                let data = r.until("?>")?;
                self.add(
                    Some(parent),
                    Kind::Pi(target, data.trim_start().to_string()),
                );
            } else if r.eat("<") {
                self.text(parent, &mut text);
                self.element(r, parent, scope)?;
            } else {
                let c = r.s[r.at];
                r.at += 1;
                if c == '&' {
                    text.push(r.reference()?);
                } else {
                    text.push(c);
                }
            }
        }
    }

    fn text(&mut self, parent: usize, text: &mut String) {
        if !text.is_empty() {
            self.add(Some(parent), Kind::Text(std::mem::take(text)));
        }
    }

    fn element(&mut self, r: &mut Reader<'_>, parent: usize, scope: &mut Scope) -> Result<()> {
        let qname = r.name()?;
        let mut raw = Vec::new();
        let empty = loop {
            r.ws();
            if r.eat("/>") {
                break true;
            }
            if r.eat(">") {
                break false;
            }
            let n = r.name()?;
            r.ws();
            if !r.eat("=") {
                return Err(super::parse_failed("= is expected after an attribute name"));
            }
            r.ws();
            let q = match r.s.get(r.at) {
                Some('"') => '"',
                Some('\'') => '\'',
                _ => return Err(super::parse_failed("an attribute value is expected")),
            };
            r.at += 1;
            let mut v = String::new();
            loop {
                match r.s.get(r.at) {
                    None => return Err(super::parse_failed("an attribute value is not closed")),
                    Some(c) if *c == q => {
                        r.at += 1;
                        break;
                    }
                    Some('&') => {
                        r.at += 1;
                        v.push(r.reference()?);
                    }
                    Some(c) => {
                        v.push(*c);
                        r.at += 1;
                    }
                }
            }
            raw.push((n, v));
        };
        let depth = scope.len();
        for (n, v) in &raw {
            if n == "xmlns" {
                scope.push((String::new(), v.clone()));
            } else if let Some(p) = n.strip_prefix("xmlns:") {
                scope.push((p.to_string(), v.clone()));
            }
        }
        let attrs = raw
            .into_iter()
            .map(|(qname, value)| {
                let (uri, local) = resolve(scope, &qname, false);
                Attr {
                    qname,
                    uri,
                    local,
                    value,
                }
            })
            .collect();
        let (uri, local) = resolve(scope, &qname, true);
        let id = self.add(
            Some(parent),
            Kind::Elem {
                qname: qname.clone(),
                uri,
                local,
                attrs,
            },
        );
        let r2 = if empty {
            Ok(())
        } else {
            self.content(r, id, scope, Some(&qname))
        };
        scope.truncate(depth);
        r2
    }

    /// A node's string value: its text, or every text under it.
    #[must_use]
    pub fn string(&self, id: usize) -> String {
        match &self.nodes[id].kind {
            Kind::Text(t) | Kind::Comment(t) | Kind::Pi(_, t) => t.clone(),
            Kind::Root | Kind::Elem { .. } => {
                let mut s = String::new();
                self.texts(id, &mut s);
                s
            }
        }
    }

    fn texts(&self, id: usize, out: &mut String) {
        for &k in &self.nodes[id].kids {
            match &self.nodes[k].kind {
                Kind::Text(t) => out.push_str(t),
                Kind::Elem { .. } => self.texts(k, out),
                _ => {}
            }
        }
    }

    /// A node serialized.
    pub fn write(&self, id: usize, out: &mut String) {
        match &self.nodes[id].kind {
            Kind::Root => {
                for &k in &self.nodes[id].kids {
                    self.write(k, out);
                }
            }
            Kind::Elem { qname, attrs, .. } => {
                out.push('<');
                out.push_str(qname);
                for a in attrs {
                    out.push(' ');
                    out.push_str(&a.qname);
                    out.push_str("=\"");
                    escape_attr(&a.value, out);
                    out.push('"');
                }
                if self.nodes[id].kids.is_empty() {
                    out.push_str("/>");
                    return;
                }
                out.push('>');
                for &k in &self.nodes[id].kids {
                    self.write(k, out);
                }
                out.push_str("</");
                out.push_str(qname);
                out.push('>');
            }
            Kind::Text(t) => escape(t, out),
            Kind::Comment(c) => {
                out.push_str("<!--");
                out.push_str(c);
                out.push_str("-->");
            }
            Kind::Pi(t, d) => {
                out.push_str("<?");
                out.push_str(t);
                out.push(' ');
                out.push_str(d);
                out.push_str("?>");
            }
        }
    }

    /// The root above a node.
    #[must_use]
    pub fn root_of(&self, mut id: usize) -> usize {
        while let Some(p) = self.nodes[id].parent {
            id = p;
        }
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_back() {
        let mut f = Forest::default();
        let text = "<r xmlns=\"http://n\" a=\"1\"><i>x &amp; y</i><!--c--><j/></r>";
        let root = f.read(text).unwrap();
        let mut out = String::new();
        f.write(root, &mut out);
        assert_eq!(out, text);
        assert_eq!(f.string(root), "x & y");
        let r = f.nodes[root].kids[0];
        let Kind::Elem { uri, local, .. } = &f.nodes[r].kind else {
            panic!("an element");
        };
        assert_eq!((uri.as_str(), local.as_str()), ("http://n", "r"));
        assert!(f.read("<a><b></a>").is_err());
        let frag = f.read("<a/>t<b/>").unwrap();
        assert_eq!(f.nodes[frag].kids.len(), 3);
    }
}
