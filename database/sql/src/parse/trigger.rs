// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `CREATE TRIGGER` and `DROP TRIGGER`.

use std::fmt::Write as _;

use super::Parser;
use crate::ast::{CreateTrigger, Statement, TriggerEvent, TriggerTime};
use crate::error::Result;
use crate::lex::Tok;

impl Parser {
    /// `CREATE [OR REPLACE] TRIGGER`, after `OR REPLACE`.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn create_trigger(&mut self, replace: bool) -> Result<Statement> {
        self.expect_word("TRIGGER")?;
        let name = self.object_name()?;
        let time = if self.eat_words(&["NO", "CASCADE", "BEFORE"]) || self.eat_word("BEFORE") {
            TriggerTime::Before
        } else if self.eat_word("AFTER") {
            TriggerTime::After
        } else if self.eat_words(&["INSTEAD", "OF"]) {
            TriggerTime::InsteadOf
        } else {
            return Err(self.expected("BEFORE, AFTER or INSTEAD OF"));
        };
        let event = self.trigger_event()?;
        // INSERT OR UPDATE OR DELETE: one trigger for several events.
        let mut more_events: Vec<TriggerEvent> = Vec::new();
        while self.eat_word("OR") {
            let e = self.trigger_event()?;
            let same = |a: &TriggerEvent| std::mem::discriminant(a) == std::mem::discriminant(&e);
            if same(&event) || more_events.iter().any(same) {
                return Err(crate::error::SqlError::Coded {
                    code: -104,
                    state: "42601",
                    what: "an event given twice in a trigger".into(),
                });
            }
            more_events.push(e);
        }
        self.expect_word("ON")?;
        let table = self.object_name()?;
        let mut t = CreateTrigger {
            replace,
            name,
            time,
            event,
            more_events,
            secured: false,
            predicates: false,
            table,
            old_row: None,
            new_row: None,
            old_table: None,
            new_table: None,
            statement: false,
            db2sql: None,
            options: Vec::new(),
            when: None,
            body: Box::new(crate::ast::PlStmt {
                label: None,
                line: 0,
                kind: crate::ast::PlKind::Leave(crate::ast::Ident {
                    value: String::new(),
                    delimited: false,
                }),
            }),
            body_text: String::new(),
        };
        if self.eat_word("REFERENCING") {
            self.referencing(&mut t)?;
        }
        loop {
            if self.eat_words(&["FOR", "EACH", "ROW"]) {
                t.statement = false;
            } else if self.eat_words(&["FOR", "EACH", "STATEMENT"]) {
                t.statement = true;
            } else if self.eat_words(&["MODE", "DB2ROW"]) {
                t.db2sql = Some(false);
            } else if self.eat_words(&["MODE", "DB2SQL"]) {
                t.db2sql = Some(true);
            } else if self.eat_words(&["NOT", "SECURED"]) {
                t.secured = false;
            } else if self.eat_word("SECURED") {
                t.secured = true;
            } else if self.eat_words(&["SET", "OPTION"]) {
                loop {
                    let Tok::Word(k) = self.advance() else {
                        return Err(self.expected("an option"));
                    };
                    self.expect_sym("=")?;
                    let m = self.mark();
                    self.eat_sym("*");
                    self.advance();
                    t.options.push((k, self.text_from(m)));
                    if !self.eat_sym(",") {
                        break;
                    }
                }
            } else {
                break;
            }
        }
        if self.eat_word("WHEN") {
            self.expect_sym("(")?;
            t.when = Some(self.pl_expr()?);
            self.expect_sym(")")?;
        }
        if let Some(w) = &mut t.when
            && let Some(text) = event_predicates(&w.text)
        {
            t.predicates = true;
            w.expr = Self::new(&text, self.naming)?.pl_expr()?.expr;
        }
        if self.at_end() || self.is_sym(";") {
            return Err(self.expected("the triggered statement"));
        }
        let m = self.mark();
        t.body = Box::new(self.pl_stmt()?);
        t.body_text = self.text_from(m);
        // INSERTING, UPDATING and DELETING read the event the trigger
        // buffer gives; the statement keeps them as written.
        if let Some(text) = event_predicates(&t.body_text) {
            t.predicates = true;
            t.body = Box::new(Self::new(&text, self.naming)?.pl_stmt()?);
        }
        if !self.at_end() && !self.is_sym(";") {
            return Err(self.expected("end of statement"));
        }
        Ok(Statement::CreateTrigger(Box::new(t)))
    }

    /// `INSERT`, `DELETE` or `UPDATE [OF col, ...]`.
    fn trigger_event(&mut self) -> Result<TriggerEvent> {
        if self.eat_word("INSERT") {
            Ok(TriggerEvent::Insert)
        } else if self.eat_word("DELETE") {
            Ok(TriggerEvent::Delete)
        } else if self.eat_word("UPDATE") {
            let mut cols = Vec::new();
            if self.eat_word("OF") {
                cols.push(self.ident()?);
                while self.eat_sym(",") {
                    cols.push(self.ident()?);
                }
            }
            Ok(TriggerEvent::Update(cols))
        } else {
            Err(self.expected("INSERT, DELETE or UPDATE"))
        }
    }

    /// `OLD [ROW] [AS] name`, `NEW [ROW] [AS] name`, `OLD TABLE [AS] name`,
    /// `NEW TABLE [AS] name` (`OLD_TABLE`, `NEW_TABLE`), in any order.
    fn referencing(&mut self, t: &mut CreateTrigger) -> Result<()> {
        let mut any = false;
        loop {
            let (old, table) = if self.eat_word("OLD_TABLE") {
                (true, true)
            } else if self.eat_word("NEW_TABLE") {
                (false, true)
            } else if self.eat_word("OLD") {
                (
                    true,
                    self.eat_word("TABLE") || {
                        self.eat_word("ROW");
                        false
                    },
                )
            } else if self.eat_word("NEW") {
                (
                    false,
                    self.eat_word("TABLE") || {
                        self.eat_word("ROW");
                        false
                    },
                )
            } else {
                break;
            };
            self.eat_word("AS");
            let n = self.ident()?;
            let slot = match (old, table) {
                (true, false) => &mut t.old_row,
                (false, false) => &mut t.new_row,
                (true, true) => &mut t.old_table,
                (false, true) => &mut t.new_table,
            };
            if slot.is_some() {
                return Err(crate::error::SqlError::Coded {
                    code: -104,
                    state: "42601",
                    what: format!(
                        "{} is the second name of the same kind in REFERENCING",
                        n.value
                    ),
                });
            }
            *slot = Some(n);
            any = true;
        }
        if !any {
            return Err(self.expected("OLD, NEW, OLD TABLE or NEW TABLE"));
        }
        Ok(())
    }
}

/// The variable a trigger body reads its event from: the trigger
/// buffer's event, `1` insert, `2` delete, `3` update.
pub const EVENT_VAR: &str = "QS_TRGEVT";

/// `text` with each `INSERTING`, `UPDATING` and `DELETING` (outside
/// strings and delimited names, not qualified) as a test of
/// [`EVENT_VAR`]; `None` when it has none.
#[must_use]
pub fn event_predicates(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut found = false;
    let mut chars = text.char_indices().peekable();
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '#' | '@' | '$');
    let mut prev = ' ';
    while let Some((i, c)) = chars.next() {
        if c == '\'' || c == '"' {
            out.push(c);
            for (_, d) in chars.by_ref() {
                out.push(d);
                if d == c {
                    break;
                }
            }
            prev = c;
            continue;
        }
        if word(c) && !word(prev) {
            let mut end = i + c.len_utf8();
            while let Some(&(j, d)) = chars.peek() {
                if !word(d) {
                    break;
                }
                end = j + d.len_utf8();
                chars.next();
            }
            let w = &text[i..end];
            let code = match w.to_ascii_uppercase().as_str() {
                "INSERTING" => Some('1'),
                "DELETING" => Some('2'),
                "UPDATING" => Some('3'),
                _ => None,
            };
            match code {
                Some(k) if prev != '.' => {
                    found = true;
                    let _ = write!(out, "({EVENT_VAR} = '{k}')");
                }
                _ => out.push_str(w),
            }
            prev = w.chars().last().unwrap_or(' ');
            continue;
        }
        out.push(c);
        prev = c;
    }
    found.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::event_predicates;

    #[test]
    fn the_event_predicates_read_the_event() {
        assert_eq!(
            event_predicates("IF inserting THEN SET N.V = 'UPDATING'; END IF").as_deref(),
            Some("IF (QS_TRGEVT = '1') THEN SET N.V = 'UPDATING'; END IF")
        );
        assert_eq!(event_predicates("SET N.DELETING = 1"), None);
        assert_eq!(event_predicates("SET X_UPDATING = 1"), None);
    }
}
