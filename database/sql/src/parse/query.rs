// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Queries: `SELECT`, `VALUES`, `UNION`, `ORDER BY`, row limits, the
//! `FOR` and `WITH` clauses, and table references with joins.

use super::Parser;
use crate::ast::{
    Expr, Ident, JoinKind, Literal, OrderItem, Query, QueryBody, Select, SelectItem, SetOp,
    SystemTime, TableRef,
};
use crate::error::{Result, SqlError};
use crate::lex::Tok;

impl Parser {
    /// A full query with its clauses.
    pub(crate) fn query(&mut self) -> Result<Query> {
        self.nested(Self::query_body)
    }

    fn query_body(&mut self) -> Result<Query> {
        if self.starts_cte() {
            return self.with_query();
        }
        let body = self.union_body()?;
        let mut q = Query::of(body);
        if self.eat_words(&["ORDER", "BY"]) {
            q.order_by.push(self.order_item()?);
            while self.eat_sym(",") {
                q.order_by.push(self.order_item()?);
            }
        }
        loop {
            if self.eat_word("OFFSET") {
                q.offset = Some(self.additive_for_limit()?);
                if !self.eat_word("ROWS") {
                    self.eat_word("ROW");
                }
            } else if self.eat_word("FETCH") {
                if !self.eat_word("FIRST") {
                    self.expect_word("NEXT")?;
                }
                q.fetch_first = Some(if self.is_word("ROW") || self.is_word("ROWS") {
                    Expr::num("1")
                } else {
                    self.additive_for_limit()?
                });
                if !self.eat_word("ROWS") {
                    self.expect_word("ROW")?;
                }
                self.expect_word("ONLY")?;
            } else if self.eat_word("LIMIT") {
                let n = self.additive_for_limit()?;
                if self.eat_sym(",") {
                    q.offset = Some(n);
                    q.fetch_first = Some(self.additive_for_limit()?);
                } else {
                    q.fetch_first = Some(n);
                    if self.eat_word("OFFSET") {
                        q.offset = Some(self.additive_for_limit()?);
                    }
                }
            } else if self.eat_word("FOR") {
                if self.eat_word("UPDATE") {
                    let mut cols = Vec::new();
                    if self.eat_word("OF") {
                        cols.push(self.ident()?);
                        while self.eat_sym(",") {
                            cols.push(self.ident()?);
                        }
                    }
                    q.for_update = Some(cols);
                } else if self.eat_words(&["READ", "ONLY"]) || self.eat_words(&["FETCH", "ONLY"]) {
                    q.read_only = true;
                } else {
                    return Err(self.expected("UPDATE or READ ONLY"));
                }
            } else if self.eat_words(&["OPTIMIZE", "FOR"]) {
                // A row goal the planner weighs (`plan`); a value given
                // when the statement runs is a hint without a number.
                if self.eat_word("ALL") {
                    q.optimize_for = Some(u64::MAX);
                } else {
                    let n = self.additive_for_limit()?;
                    if let Expr::Literal(Literal::Num(t)) = &n {
                        match t.parse::<u64>() {
                            Ok(0) | Err(_) => {
                                return Err(SqlError::Coded {
                                    code: -405,
                                    state: "42820",
                                    what: format!(
                                        "OPTIMIZE FOR {t} ROWS: the number of rows must be 1 or more"
                                    ),
                                });
                            }
                            Ok(v) => q.optimize_for = Some(v),
                        }
                    }
                }
                if !self.eat_word("ROWS") {
                    self.expect_word("ROW")?;
                }
            } else if let Some(iso) = self.isolation() {
                q.isolation = Some(iso);
                q.skip_locked |= std::mem::take(&mut self.skip_locked);
            } else {
                q.skip_locked |= std::mem::take(&mut self.skip_locked);
                return Ok(q);
            }
        }
    }

    /// A row count: a number, a parameter or a host variable.
    fn additive_for_limit(&mut self) -> Result<Expr> {
        match self.tok().clone() {
            Tok::Num(n) => {
                self.advance();
                Ok(Expr::num(&n))
            }
            Tok::Param => {
                self.advance();
                let i = self.params;
                self.params += 1;
                Ok(Expr::Param(i))
            }
            Tok::Host { name, ind } => {
                self.advance();
                Ok(Expr::Host { name, ind })
            }
            _ => Err(self.expected("a row count")),
        }
    }

    pub(crate) fn order_item(&mut self) -> Result<OrderItem> {
        // ORDER OF x: the order of derived table x.
        if self.is_words(&["ORDER", "OF"]) {
            self.advance();
            self.advance();
            let t = self.ident()?;
            return Ok(OrderItem {
                expr: Expr::Column(crate::ast::ColumnRef {
                    table: Some(t),
                    column: Ident {
                        value: crate::words::ORDER_COLUMN.into(),
                        delimited: true,
                    },
                }),
                desc: false,
                nulls_first: None,
            });
        }
        let expr = self.expr()?;
        let desc = if self.eat_word("DESC") {
            true
        } else {
            self.eat_word("ASC");
            false
        };
        // Db2 for i has no NULLS FIRST or NULLS LAST.
        if self.is_word("NULLS") {
            return Err(self.keyword());
        }
        let nulls_first = None;
        Ok(OrderItem {
            expr,
            desc,
            nulls_first,
        })
    }

    /// `UNION` and `EXCEPT` left to right over `INTERSECT` terms, which
    /// bind tighter (Db2 for i's order).
    fn union_body(&mut self) -> Result<QueryBody> {
        let mut left = self.intersect_body()?;
        loop {
            let op = if self.eat_word("UNION") {
                SetOp::Union
            } else if self.eat_word("EXCEPT") {
                SetOp::Except
            } else {
                return Ok(left);
            };
            let all = self.set_quantifier(op)?;
            let right = self.intersect_body()?;
            left = QueryBody::Union {
                left: Box::new(left),
                right: Box::new(right),
                all,
                op,
            };
        }
    }

    fn intersect_body(&mut self) -> Result<QueryBody> {
        let mut left = self.simple_body()?;
        while self.eat_word("INTERSECT") {
            let all = self.set_quantifier(SetOp::Intersect)?;
            let right = self.simple_body()?;
            left = QueryBody::Union {
                left: Box::new(left),
                right: Box::new(right),
                all,
                op: SetOp::Intersect,
            };
        }
        Ok(left)
    }

    /// `ALL` or `DISTINCT` after a set operator: `EXCEPT ALL` and
    /// `INTERSECT ALL` are not Db2 for i 7.1's (SQL0104 there too).
    fn set_quantifier(&mut self, op: SetOp) -> Result<bool> {
        if self.is_word("ALL") && op != SetOp::Union {
            let t = &self.toks[self.at.min(self.toks.len() - 1)];
            return Err(SqlError::Syntax {
                line: t.line,
                col: t.col,
                found: t.tok.describe(),
                expected: "DISTINCT or a query".into(),
            });
        }
        let all = self.eat_word("ALL");
        if !all {
            self.eat_word("DISTINCT");
        }
        Ok(all)
    }

    fn simple_body(&mut self) -> Result<QueryBody> {
        if self.eat_sym("(") {
            let q = self.query()?;
            self.expect_sym(")")?;
            return Ok(QueryBody::Nested(Box::new(q)));
        }
        if self.eat_word("VALUES") {
            let mut rows = vec![self.values_row()?];
            while self.eat_sym(",") {
                rows.push(self.values_row()?);
            }
            return Ok(QueryBody::Values(rows));
        }
        self.expect_word("SELECT")?;
        Ok(QueryBody::Select(Box::new(self.select()?)))
    }

    /// `(a, b)` or a single value.
    pub(crate) fn values_row(&mut self) -> Result<Vec<Expr>> {
        if self.is_sym("(") && !self.starts_query() {
            self.advance();
            let mut row = vec![self.expr()?];
            while self.eat_sym(",") {
                row.push(self.expr()?);
            }
            self.expect_sym(")")?;
            return Ok(row);
        }
        Ok(vec![self.expr()?])
    }

    fn select(&mut self) -> Result<Select> {
        let distinct = if self.eat_word("DISTINCT") {
            true
        } else {
            self.eat_word("ALL");
            false
        };
        let mut items = vec![self.select_item()?];
        while self.eat_sym(",") {
            items.push(self.select_item()?);
        }
        let mut from = Vec::new();
        if self.eat_word("FROM") {
            from.push(self.table_ref()?);
            while self.eat_sym(",") {
                from.push(self.table_ref()?);
            }
        }
        let where_clause = if self.eat_word("WHERE") {
            Some(self.expr()?)
        } else {
            None
        };
        let mut group_by = Vec::new();
        if self.eat_words(&["GROUP", "BY"]) {
            group_by.push(self.grouping_element()?);
            while self.eat_sym(",") {
                group_by.push(self.grouping_element()?);
            }
        }
        let having = if self.eat_word("HAVING") {
            Some(self.expr()?)
        } else {
            None
        };
        Ok(Select {
            distinct,
            items,
            from,
            where_clause,
            group_by,
            having,
        })
    }

    fn select_item(&mut self) -> Result<SelectItem> {
        if self.eat_sym("*") {
            return Ok(SelectItem::Star);
        }
        if matches!(self.tok(), Tok::Word(_) | Tok::Delimited(_))
            && matches!(self.tok_at(1), Tok::Sym("."))
            && matches!(self.tok_at(2), Tok::Sym("*"))
        {
            let t = self.ident()?;
            self.advance();
            self.advance();
            return Ok(SelectItem::TableStar(t));
        }
        // SCHEMA.TABLE.*: the table as `FROM` exposes it.
        if matches!(self.tok(), Tok::Word(_) | Tok::Delimited(_))
            && matches!(self.tok_at(1), Tok::Sym("."))
            && matches!(self.tok_at(2), Tok::Word(_) | Tok::Delimited(_))
            && matches!(self.tok_at(3), Tok::Sym("."))
            && matches!(self.tok_at(4), Tok::Sym("*"))
        {
            let schema = self.ident()?;
            self.advance();
            let t = self.ident()?;
            self.advance();
            self.advance();
            self.three_part
                .push((schema.clone(), t.clone(), format!("{schema}.{t}.*")));
            return Ok(SelectItem::TableStar(t));
        }
        let e = self.expr()?;
        let alias = self.alias()?;
        Ok(SelectItem::Expr(e, alias))
    }

    /// A table reference with any joins hanging off it.
    pub(crate) fn table_ref(&mut self) -> Result<TableRef> {
        let mut left = self.table_primary()?;
        loop {
            let kind = if self.eat_words(&["CROSS", "JOIN"]) {
                JoinKind::Cross
            } else if self.eat_word("JOIN") || self.eat_words(&["INNER", "JOIN"]) {
                JoinKind::Inner
            } else if self.eat_word("LEFT") {
                self.eat_word("OUTER");
                if self.eat_word("EXCEPTION") {
                    self.expect_word("JOIN")?;
                    JoinKind::LeftException
                } else {
                    self.expect_word("JOIN")?;
                    JoinKind::Left
                }
            } else if self.eat_word("RIGHT") {
                self.eat_word("OUTER");
                if self.eat_word("EXCEPTION") {
                    self.expect_word("JOIN")?;
                    JoinKind::RightException
                } else {
                    self.expect_word("JOIN")?;
                    JoinKind::Right
                }
            } else if self.eat_word("FULL") {
                self.eat_word("OUTER");
                self.expect_word("JOIN")?;
                JoinKind::Full
            } else if self.eat_words(&["EXCEPTION", "JOIN"]) {
                JoinKind::LeftException
            } else {
                return Ok(left);
            };
            let right = self.table_primary()?;
            if kind != JoinKind::Cross && self.eat_word("USING") {
                let columns = self.ident_list()?;
                left = TableRef::JoinUsing {
                    left: Box::new(left),
                    right: Box::new(right),
                    kind,
                    columns,
                };
                continue;
            }
            let on = if kind == JoinKind::Cross {
                None
            } else {
                self.expect_word("ON")?;
                Some(self.expr()?)
            };
            left = TableRef::Join {
                left: Box::new(left),
                right: Box::new(right),
                kind,
                on,
            };
        }
    }

    fn table_primary(&mut self) -> Result<TableRef> {
        if self.is_sym("(") {
            if self.starts_query() {
                self.advance();
                let q = self.query()?;
                self.expect_sym(")")?;
                self.eat_word("AS");
                let alias = self.ident()?;
                let columns = self.optional_ident_list()?;
                return Ok(TableRef::Subquery {
                    query: Box::new(q),
                    alias,
                    columns,
                });
            }
            // A parenthesized join.
            self.advance();
            let inner = self.table_ref()?;
            self.expect_sym(")")?;
            return Ok(inner);
        }
        if let Some(t) = self.special_table()? {
            return Ok(t);
        }
        let name = self.object_name()?;
        let period = self.system_time()?;
        let alias = self.alias()?;
        self.expose(&name, alias.as_ref());
        let columns = if alias.is_some() {
            self.optional_ident_list()?
        } else {
            Vec::new()
        };
        Ok(TableRef::Table {
            name,
            alias,
            columns,
            period,
        })
    }

    /// `FOR SYSTEM_TIME AS OF e | FROM e TO e | BETWEEN e AND e`.
    fn system_time(&mut self) -> Result<Option<Box<SystemTime>>> {
        if !(self.is_word("FOR") && self.is_word_at(1, "SYSTEM_TIME")) {
            return Ok(None);
        }
        self.advance();
        self.advance();
        let p = if self.eat_words(&["AS", "OF"]) {
            SystemTime::AsOf(self.expr()?)
        } else if self.eat_word("FROM") {
            let a = self.expr()?;
            self.expect_word("TO")?;
            SystemTime::FromTo(a, self.expr()?)
        } else {
            self.expect_word("BETWEEN")?;
            // `AND` ends the first value.
            let a = self.additive()?;
            self.expect_word("AND")?;
            SystemTime::Between(a, self.additive()?)
        };
        Ok(Some(Box::new(p)))
    }

    fn optional_ident_list(&mut self) -> Result<Vec<Ident>> {
        if self.is_sym("(") {
            self.ident_list()
        } else {
            Ok(Vec::new())
        }
    }
}
