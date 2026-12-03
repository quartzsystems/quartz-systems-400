// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SQL/XML publishing functions (`XMLELEMENT`, `XMLATTRIBUTES`,
//! `XMLFOREST`, `XMLCONCAT`, `XMLAGG`, `XMLGROUP`, `XMLROW`, `XMLTEXT`,
//! `XMLCOMMENT`, `XMLPI`, `XMLDOCUMENT`, `XMLNAMESPACES`) and
//! `XMLTABLE`. A call is a function whose first argument holds its
//! clauses ([`Opts`]), whose second is `NULL`, and whose others come in
//! threes: a tag, a name (or `NULL`) and a value (`exec::xml::build`
//! reads them). The tags: `E` the element's or instruction's name, `N` a
//! namespace (name the prefix, `''` the default; value the URI), `A` an
//! attribute, `C` content, `F` a named item of a forest or row. `A`,
//! `C` and `F` carry the value's form: `X` an XML value, `H` a
//! hexadecimal literal (its bytes are characters), `-` anything else.

use super::Parser;
use crate::ast::{Expr, Function, Ident, Literal, ObjectName, TableRef};
use crate::error::{Result, SqlError};
use crate::words::Opts;

/// Calls whose result is XML.
pub(crate) const MAKES_XML: &[&str] = &[
    "XMLPARSE",
    "XMLELEMENT",
    "XMLFOREST",
    "XMLCONCAT",
    "XMLAGG",
    "XMLTEXT",
    "XMLCOMMENT",
    "XMLPI",
    "XMLDOCUMENT",
    "XMLGROUP",
    "XMLROW",
];

fn lit(s: &str) -> Expr {
    Expr::Literal(Literal::Str(s.into()))
}

fn null() -> Expr {
    Expr::Literal(Literal::Null)
}

/// `SQ20275`: a name XML does not allow.
fn bad_name(n: &str) -> SqlError {
    SqlError::Coded {
        code: -20275,
        state: "42634",
        what: format!("{n} is not a valid XML name"),
    }
}

fn nc_name(s: &str) -> bool {
    let mut cs = s.chars();
    cs.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && cs.all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// The form of a value: `X` for a call that makes XML, `H` for a
/// hexadecimal literal, else `-`.
fn form(e: &Expr) -> char {
    match e {
        Expr::Function(f) if MAKES_XML.contains(&f.name.as_str()) => 'X',
        Expr::Literal(Literal::Hex(_)) => 'H',
        _ => '-',
    }
}

/// A call's arguments as it is being written.
#[derive(Default)]
struct Call {
    opts: Opts,
    items: Vec<Expr>,
    keys: Vec<Expr>,
}

impl Call {
    fn item(&mut self, tag: &str, name: Option<&str>, value: Expr) {
        self.items.push(lit(tag));
        self.items.push(name.map_or_else(null, lit));
        self.items.push(value);
    }

    fn expr(self, name: &str) -> Expr {
        let mut args = vec![Expr::Literal(Literal::Str(self.opts.text())), null()];
        args.extend(self.items);
        args.extend(self.keys);
        Expr::Function(Function {
            name: name.into(),
            distinct: false,
            star: false,
            args,
        })
    }
}

impl Parser {
    /// An XML function's call after its `(`; `None` for other names.
    pub(crate) fn xml_call(&mut self, name: &str) -> Result<Option<Expr>> {
        let e = match name {
            "XMLELEMENT" => self.xml_element()?,
            "XMLFOREST" => self.xml_forest()?,
            "XMLCONCAT" => {
                let mut c = Call::default();
                loop {
                    let e = self.xml_value()?;
                    c.item("CX", None, e);
                    if !self.eat_sym(",") {
                        break;
                    }
                }
                self.expect_sym(")")?;
                c.expr(name)
            }
            "XMLAGG" => {
                let mut c = Call::default();
                let e = self.xml_value()?;
                c.item("CX", None, e);
                self.xml_order(&mut c)?;
                self.expect_sym(")")?;
                c.expr(name)
            }
            "XMLTEXT" | "XMLCOMMENT" => {
                let mut c = Call::default();
                let e = self.expr()?;
                c.item("C-", None, e);
                self.expect_sym(")")?;
                c.expr(name)
            }
            "XMLDOCUMENT" => {
                let mut c = Call::default();
                let e = self.xml_value()?;
                c.item("CX", None, e);
                self.expect_sym(")")?;
                c.expr(name)
            }
            "XMLPI" => {
                let mut c = Call::default();
                self.expect_word("NAME")?;
                let n = self.ident()?.value;
                if !nc_name(&n) || n.eq_ignore_ascii_case("xml") {
                    return Err(bad_name(&n));
                }
                c.item("E", Some(&n), null());
                if self.eat_sym(",") {
                    let e = self.expr()?;
                    c.item("C-", None, e);
                }
                self.expect_sym(")")?;
                c.expr(name)
            }
            "XMLROW" | "XMLGROUP" => self.xml_rows(name)?,
            "XMLATTRIBUTES" | "XMLNAMESPACES" => {
                return Err(Self::unsupported(&format!(
                    "{name} outside XMLELEMENT, XMLFOREST or XMLTABLE"
                )));
            }
            _ => return Ok(None),
        };
        Ok(Some(e))
    }

    /// `CAST(e AS XML)`: of `NULL` or an XML value only (`SQL0461`
    /// otherwise; `XMLPARSE` reads text), as one `XMLCONCAT` operand.
    pub(crate) fn xml_cast(e: Expr) -> Result<Expr> {
        if !matches!(e, Expr::Literal(Literal::Null)) && form(&e) != 'X' {
            return Err(SqlError::Coded {
                code: -461,
                state: "42846",
                what: "only NULL or an XML value can be cast to XML".into(),
            });
        }
        let mut c = Call::default();
        c.item("CX", None, e);
        Ok(c.expr("XMLCONCAT"))
    }

    /// An operand that must be XML (`SQL0171` otherwise).
    fn xml_value(&mut self) -> Result<Expr> {
        let e = self.expr()?;
        if form(&e) != 'X' {
            return Err(SqlError::Coded {
                code: -171,
                state: "42815",
                what: "the argument is not an XML value".into(),
            });
        }
        Ok(e)
    }

    /// `ORDER BY e [ASC|DESC], ...` of an aggregate: the keys, and their
    /// directions in `ord`.
    fn xml_order(&mut self, c: &mut Call) -> Result<()> {
        if !self.eat_words(&["ORDER", "BY"]) {
            return Ok(());
        }
        let mut ord = String::new();
        loop {
            c.keys.push(self.expr()?);
            ord.push(if self.eat_word("DESC") {
                'D'
            } else {
                self.eat_word("ASC");
                'A'
            });
            if !self.eat_sym(",") {
                break;
            }
        }
        c.opts.set("ord", ord);
        Ok(())
    }

    /// `XMLNAMESPACES(uri AS prefix | DEFAULT uri | NO DEFAULT, ...)` after
    /// its name: the declarations, each prefix pushed for the names
    /// inside.
    fn xml_namespaces(&mut self, c: &mut Call) -> Result<()> {
        self.expect_sym("(")?;
        let mut seen = Vec::new();
        loop {
            let (prefix, uri) = if self.eat_words(&["NO", "DEFAULT"]) {
                (String::new(), String::new())
            } else if self.eat_word("DEFAULT") {
                (String::new(), self.string()?)
            } else {
                let uri = self.string()?;
                self.expect_word("AS")?;
                let p = self.ident()?.value;
                if !nc_name(&p) || p.eq_ignore_ascii_case("xml") || p == "xmlns" || uri.is_empty() {
                    return Err(bad_name(&p));
                }
                (p, uri)
            };
            if seen.contains(&prefix) {
                return Err(SqlError::Coded {
                    code: -242,
                    state: "42713",
                    what: format!("the namespace prefix '{prefix}' is declared twice"),
                });
            }
            seen.push(prefix.clone());
            self.xml_prefixes.push(prefix.clone());
            c.item("N", Some(&prefix), lit(&uri));
            if !self.eat_sym(",") {
                break;
            }
        }
        self.expect_sym(")")
    }

    /// An element's or attribute's name: an `NCName`, or `prefix:name`
    /// with the prefix declared around it.
    fn xml_check_name(&self, n: &str) -> Result<()> {
        let ok = match n.split_once(':') {
            Some((p, l)) => nc_name(p) && nc_name(l) && self.xml_prefixes.iter().any(|x| x == p),
            None => nc_name(n),
        };
        if ok { Ok(()) } else { Err(bad_name(n)) }
    }

    /// A value's name: `AS name`, else the column's name (`SQ20227`
    /// without one).
    fn xml_item_name(&mut self, e: &Expr) -> Result<String> {
        if self.eat_word("AS") {
            return Ok(self.ident()?.value);
        }
        match e {
            Expr::Column(c) => Ok(c.column.value.clone()),
            _ => Err(SqlError::Coded {
                code: -20227,
                state: "42633",
                what: "an expression in an XML function needs AS and a name".into(),
            }),
        }
    }

    /// `OPTION EMPTY ON NULL | NULL ON NULL | XMLBINARY [USING] BASE64 |
    /// HEX`, and for a row `ROW name | ROOT name | AS ATTRIBUTES`.
    fn xml_options(&mut self, c: &mut Call, rows: bool) -> Result<()> {
        if !self.eat_word("OPTION") {
            return Ok(());
        }
        let mut any = false;
        loop {
            if self.eat_words(&["EMPTY", "ON", "NULL"]) {
                c.opts.set("null", "empty");
            } else if self.eat_words(&["NULL", "ON", "NULL"]) {
                c.opts.set("null", "null");
            } else if self.eat_word("XMLBINARY") {
                self.eat_word("USING");
                if self.eat_word("HEX") {
                    c.opts.set("bin", "hex");
                } else {
                    self.expect_word("BASE64")?;
                }
            } else if rows && self.eat_word("ROW") {
                let n = self.ident()?.value;
                self.xml_check_name(&n)?;
                c.items.splice(0..0, [lit("R"), lit(&n), null()]);
            } else if rows && self.eat_word("ROOT") {
                let n = self.ident()?.value;
                self.xml_check_name(&n)?;
                c.items.splice(0..0, [lit("T"), lit(&n), null()]);
            } else if rows && self.eat_words(&["AS", "ATTRIBUTES"]) {
                c.opts.set("attr", "1");
            } else if any {
                return Ok(());
            } else {
                return Err(self.expected("an XML option"));
            }
            any = true;
        }
    }

    /// `XMLELEMENT(NAME n [, XMLNAMESPACES(...)] [, XMLATTRIBUTES(...)]
    /// [, content ...] [OPTION ...])`.
    fn xml_element(&mut self) -> Result<Expr> {
        let mut c = Call::default();
        self.expect_word("NAME")?;
        let name = self.ident()?.value;
        let depth = self.xml_prefixes.len();
        let r = self.xml_element_rest(&mut c, &name);
        self.xml_prefixes.truncate(depth);
        r?;
        Ok(c.expr("XMLELEMENT"))
    }

    fn xml_element_rest(&mut self, c: &mut Call, name: &str) -> Result<()> {
        let mut first = true;
        let mut checked = false;
        let mut content = false;
        while self.eat_sym(",") {
            // `OPTION` follows the last operand without a comma.
            if self.is_word("OPTION") {
                return Err(self.keyword());
            }
            if first && self.is_word("XMLNAMESPACES") && self.is_sym_at(1, "(") {
                self.advance();
                self.xml_namespaces(c)?;
            } else if !content && self.is_word("XMLATTRIBUTES") && self.is_sym_at(1, "(") {
                if !checked {
                    self.xml_check_name(name)?;
                    checked = true;
                }
                self.advance();
                self.xml_attributes(c)?;
            } else {
                if !checked {
                    self.xml_check_name(name)?;
                    checked = true;
                }
                content = true;
                let e = self.expr()?;
                let f = form(&e);
                c.item(&format!("C{f}"), None, e);
            }
            first = false;
        }
        if !checked {
            self.xml_check_name(name)?;
        }
        c.items.splice(0..0, [lit("E"), lit(name), null()]);
        self.xml_options(c, false)?;
        self.expect_sym(")")
    }

    /// `XMLATTRIBUTES(e [AS name], ...)` after its name.
    fn xml_attributes(&mut self, c: &mut Call) -> Result<()> {
        self.expect_sym("(")?;
        let mut names: Vec<String> = Vec::new();
        loop {
            let e = self.expr()?;
            let n = self.xml_item_name(&e)?;
            self.xml_check_name(&n)?;
            if n == "xmlns" || n.starts_with("xmlns:") {
                return Err(bad_name(&n));
            }
            if names.contains(&n) {
                return Err(SqlError::Coded {
                    code: -242,
                    state: "42713",
                    what: format!("the attribute {n} is named twice"),
                });
            }
            names.push(n.clone());
            let f = form(&e);
            c.item(&format!("A{f}"), Some(&n), e);
            if !self.eat_sym(",") {
                break;
            }
        }
        self.expect_sym(")")
    }

    /// `XMLFOREST([XMLNAMESPACES(...),] e [AS name], ... [OPTION ...])`.
    fn xml_forest(&mut self) -> Result<Expr> {
        let mut c = Call::default();
        let depth = self.xml_prefixes.len();
        let r = self.xml_items(&mut c, true);
        self.xml_prefixes.truncate(depth);
        r?;
        self.xml_options(&mut c, false)?;
        self.expect_sym(")")?;
        Ok(c.expr("XMLFOREST"))
    }

    /// Named items, `XMLNAMESPACES` first when `ns`.
    fn xml_items(&mut self, c: &mut Call, ns: bool) -> Result<()> {
        if ns && self.is_word("XMLNAMESPACES") && self.is_sym_at(1, "(") {
            self.advance();
            self.xml_namespaces(c)?;
            self.expect_sym(",")?;
        }
        loop {
            let e = self.expr()?;
            let n = self.xml_item_name(&e)?;
            self.xml_check_name(&n)?;
            let f = form(&e);
            c.item(&format!("F{f}"), Some(&n), e);
            if !self.eat_sym(",") {
                return Ok(());
            }
        }
    }

    /// `XMLROW(e [AS name], ... [OPTION ROW n | AS ATTRIBUTES])` and
    /// `XMLGROUP(... [ORDER BY ...] [OPTION ROW n | ROOT n | AS
    /// ATTRIBUTES])`.
    fn xml_rows(&mut self, name: &str) -> Result<Expr> {
        let mut c = Call::default();
        self.xml_items(&mut c, false)?;
        if name == "XMLGROUP" {
            self.xml_order(&mut c)?;
        }
        self.xml_options(&mut c, true)?;
        self.expect_sym(")")?;
        Ok(c.expr(name))
    }

    /// `XMLTABLE([XMLNAMESPACES(...),] 'row path' [PASSING [BY REF] e [AS
    /// name], ...] [COLUMNS ...]) [AS] x` after its `(`: a table function
    /// of `exec::xml::table` whose arguments come in fives (kind, name,
    /// value, type as a `CAST` of `NULL`, default). Kinds: `row` the
    /// path, `ns` a namespace, `pass` a passed value (name its variable),
    /// `ord` an ordinality column, `col` a column (value its path), `xml`
    /// an XML column.
    pub(crate) fn xml_table(&mut self) -> Result<TableRef> {
        let mut args = Vec::new();
        let mut five = |kind: &str, name: Option<&str>, value: Expr, ty: Expr, dflt: Expr| {
            args.extend([lit(kind), name.map_or_else(null, lit), value, ty, dflt]);
        };
        if self.is_word("XMLNAMESPACES") && self.is_sym_at(1, "(") {
            self.advance();
            let mut c = Call::default();
            let depth = self.xml_prefixes.len();
            let r = self.xml_namespaces(&mut c);
            self.xml_prefixes.truncate(depth);
            r?;
            for t in c.items.chunks(3) {
                let [_, p, uri] = t else { continue };
                five("ns", None, uri.clone(), null(), p.clone());
            }
            self.expect_sym(",")?;
        }
        let path = self.string()?;
        five("row", None, lit(&path), null(), null());
        if self.eat_word("PASSING") {
            self.eat_words(&["BY", "REF"]);
            loop {
                let e = self.expr()?;
                let name = if self.eat_word("AS") {
                    Some(self.ident()?.value)
                } else {
                    None
                };
                let f = form(&e);
                five("pass", name.as_deref(), e, null(), lit(&f.to_string()));
                if !self.eat_sym(",") {
                    break;
                }
            }
        }
        let mut columns = Vec::new();
        if self.eat_word("COLUMNS") {
            loop {
                let name = self.ident()?;
                if columns.contains(&name.value) {
                    return Err(SqlError::Coded {
                        code: -612,
                        state: "42711",
                        what: format!("the column {} is named twice", name.value),
                    });
                }
                columns.push(name.value.clone());
                if self.eat_words(&["FOR", "ORDINALITY"]) {
                    five("ord", Some(&name.value), null(), null(), null());
                } else {
                    let xml = self.eat_word("XML");
                    let ty = if xml {
                        null()
                    } else {
                        Expr::Cast(Box::new(null()), self.type_spec()?)
                    };
                    self.eat_words(&["BY", "REF"]);
                    let mut dflt = null();
                    let mut path = name.value.clone();
                    loop {
                        if self.eat_word("DEFAULT") {
                            dflt = self.expr()?;
                        } else if self.eat_word("PATH") {
                            path = self.string()?;
                        } else {
                            break;
                        }
                    }
                    five(
                        if xml { "xml" } else { "col" },
                        Some(&name.value),
                        lit(&path),
                        ty,
                        dflt,
                    );
                }
                if !self.eat_sym(",") {
                    break;
                }
            }
        } else {
            // No COLUMNS: one unnamed XML column of each row's item.
            five("xml", Some("00001"), lit("."), null(), null());
        }
        self.expect_sym(")")?;
        let (alias, columns) = self.correlation()?;
        let alias = alias.ok_or_else(|| self.expected("a correlation name"))?;
        Ok(TableRef::Lateral(Box::new(TableRef::Function {
            name: ObjectName {
                schema: None,
                name: Ident::new("XMLTABLE"),
            },
            args,
            alias,
            columns,
        })))
    }
}
