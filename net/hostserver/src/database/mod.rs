// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The database server (8471): the SQL protocol JDBC and ODBC clients
//! speak, over the job's SQL session (`sql::embed::Embedded`). A
//! statement lives in a request parameter block (RPB): it is prepared
//! and described, its markers' format comes as a descriptor, then it is
//! executed or opened and fetched in blocks. Replies carry what the
//! request's operation result set (ORS) bitmap asks for. The catalog
//! procedures the driver calls for metadata are answered here; any
//! other `CALL` is the engine's, made in the job: its `OUT` values come
//! back as the execute's result data, its result sets (`RS#n`) open one
//! after another on the statement's request parameter block.

pub mod catalog;
pub mod data;
pub mod format;
pub mod lob;
pub mod package;
pub mod sqlca;
pub mod types;

use std::collections::HashMap;

use hostsvr::cp::{db_reply, db_request};
use hostsvr::database::param::{DbString, expanded, statement_text};
use hostsvr::database::{id, native, ors};
use hostsvr::frame::{Frame, Header, Param};
use regfac::ExitRequest;
use regfac::formats::host::{Sql, func, zdai0100, zdaq0100, zdaq0200};
use sql::embed::{Desc, Embedded, Op, Reply, Request};
use sql::sqlca::Sqlca;
use sql::value::Value;

use catalog::{Call, Rows};
use types::ColType;

use crate::exits::{Exits, who};
use crate::session::{Auth, Session};
use crate::{Handler, Outcome, reply, text};

/// The exit points.
pub const EXIT_INIT: &str = "QIBM_QZDA_INIT";
/// SQL requests, short format.
pub const EXIT_SQL1: &str = "QIBM_QZDA_SQL1";
/// SQL requests, whole statements.
pub const EXIT_SQL2: &str = "QIBM_QZDA_SQL2";

/// Replies longer than this are compressed when the client allows it.
const RLE_THRESHOLD: usize = 1024;

/// The scope the server's statements run in.
const SCOPE: &str = "QZDASOINIT:";

/// Set attributes code points (docs/HOSTSVR.md keeps them in a table).
pub mod attr {
    /// Date format.
    pub const DATE_FORMAT: u16 = 0x3807;
    /// Naming convention.
    pub const NAMING: u16 = 0x380C;
    /// Commitment control level.
    pub const COMMIT: u16 = 0x380E;
    /// Default library.
    pub const DEFAULT_LIBRARY: u16 = 0x380F;
    /// Autocommit.
    pub const AUTOCOMMIT: u16 = 0x3824;
    /// Client interface type.
    pub const INTERFACE_TYPE: u16 = 0x383C;
    /// Client interface name.
    pub const INTERFACE_NAME: u16 = 0x383D;
    /// Client interface level.
    pub const INTERFACE_LEVEL: u16 = 0x383E;
    /// The LOB threshold: LOBs that can be larger travel as locators.
    pub const LOB_THRESHOLD: u16 = 0x3822;
}

/// The LOB threshold when the client sends none (`JTOpen`'s default).
const LOB_THRESHOLD: u32 = 32768;

/// Who the server is.
#[derive(Clone, Debug, Default)]
pub struct DbConfig {
    /// The relational database name (the system name).
    pub rdb: String,
    /// The server job: name, user, number.
    pub job: (String, String, String),
}

/// A statement in a request parameter block.
#[derive(Clone, Debug, Default)]
struct Rpb {
    stmt: String,
    cursor: String,
    text: String,
    select: bool,
    cols: Vec<ColType>,
    markers: Vec<ColType>,
    call: Option<Call>,
    results: Option<Rows>,
    /// A `CALL`'s result sets not opened yet: their cursors (`RS#n`).
    sets: Vec<String>,
    pos: usize,
    open: bool,
}

/// What the last request left for send results.
#[derive(Clone, Debug, Default)]
struct Last {
    function: u16,
    sqlca: Sqlca,
    /// A locator request the server could not do (class 7).
    lob_failed: bool,
}

/// The server.
pub struct Database<A, E, X> {
    /// Sign-on state.
    pub session: Session,
    /// Signing on.
    pub auth: A,
    /// The job's SQL.
    pub sql: E,
    /// Exit programs.
    pub exits: X,
    /// Who the server is.
    pub config: DbConfig,
    rpbs: HashMap<u16, Rpb>,
    descriptors: HashMap<u16, Vec<ColType>>,
    last: Last,
    commit: u16,
    autocommit: bool,
    sql_naming: bool,
    date_format: u16,
    default_lib: String,
    /// The extended dynamic package the client named: library and name.
    package: Option<(String, String)>,
    /// How often this connection prepared each text with a package.
    prepares: HashMap<String, u32>,
    /// The package's statements as last read or added: name and text.
    pkg_stmts: Vec<(String, String)>,
    /// The connection's LOB locators.
    lobs: lob::Locators,
    /// The client's LOB threshold in bytes.
    lob_threshold: u32,
}

/// A request's template.
#[derive(Clone, Copy, Debug, Default)]
struct Req {
    function: u16,
    ors: u32,
    rpb: u16,
    descriptor: u16,
}

impl Req {
    fn of(f: &Frame) -> Self {
        let t = &f.template;
        Self {
            function: f.header.req_rep_id,
            ors: reply::be32(t, 0),
            rpb: reply::be16(t, 14),
            descriptor: reply::be16(t, 16),
        }
    }

    fn wants(&self, bit: u32) -> bool {
        self.ors & bit != 0
    }
}

/// What a reply carries beyond its parameters.
struct Answer {
    /// The function whose results these are.
    of: u16,
    class: u16,
    code: i32,
    params: Vec<Param>,
}

fn db_text(p: &Param) -> String {
    DbString::decode(&p.data, false)
        .ok()
        .and_then(|s| s.to_text())
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn short(ccsid: u16, b: &[u8]) -> Vec<u8> {
    DbString {
        ccsid,
        long: false,
        text: b.to_vec(),
    }
    .encode()
}

impl<A: Auth, E: Embedded, X: Exits> Database<A, E, X> {
    /// A server for one connection.
    pub fn new(auth: A, sql: E, exits: X, config: DbConfig) -> Self {
        Self {
            session: Session::default(),
            auth,
            sql,
            exits,
            config,
            rpbs: HashMap::new(),
            descriptors: HashMap::new(),
            last: Last::default(),
            commit: 0,
            autocommit: true,
            sql_naming: true,
            date_format: 1,
            default_lib: String::new(),
            package: None,
            prepares: HashMap::new(),
            pkg_stmts: Vec::new(),
            lobs: lob::Locators::default(),
            lob_threshold: LOB_THRESHOLD,
        }
    }

    fn user(&self) -> String {
        self.session.user.clone().unwrap_or_default()
    }

    fn desc(&self, op: Op) -> Desc {
        let commit = if self.autocommit || self.commit == 0 {
            None
        } else {
            sql::embed::commit_level(match self.commit {
                1 => "*CS",
                2 => "*CHG",
                _ => "*ALL",
            })
        };
        Desc {
            op,
            sql_naming: self.sql_naming,
            commit,
            ..Desc::default()
        }
    }

    fn run(&mut self, desc: Desc, inputs: Vec<Value>) -> Reply {
        self.sql.run(&Request {
            scope: SCOPE.into(),
            desc,
            inputs,
        })
    }

    fn frame(h: &Header, r: &Req, a: Answer) -> Vec<u8> {
        let mut params = a.params;
        let mut compressed = 0u32;
        // Large replies travel run-length encoded when the client asks.
        if r.wants(ors::REPLY_RLE) {
            let mut raw = Vec::new();
            hostsvr::frame::param::encode_all(&params, &mut raw);
            if raw.len() > RLE_THRESHOLD
                && let Some(c) = hostsvr::rle::compress(&raw)
            {
                let mut d = reply::len32(raw.len()).to_be_bytes().to_vec();
                d.extend(c);
                params = vec![Param::new(db_reply::COMPRESSED, d)];
                compressed = 0x8000_0000;
            }
        }
        let mut t = r.ors.to_be_bytes().to_vec();
        t.extend(compressed.to_be_bytes());
        t.extend(r.rpb.to_be_bytes());
        t.extend(r.function.to_be_bytes());
        t.extend(a.of.to_be_bytes());
        t.extend(a.class.to_be_bytes());
        t.extend(a.code.to_be_bytes());
        reply::frame(h, id::REPLY, t, params)
    }

    /// The SQLCA and messages a request asks for.
    fn results(r: &Req, ca: &Sqlca, with_sqlca: bool) -> Vec<Param> {
        let mut v = Vec::new();
        if ca.sqlcode != 0 {
            if r.wants(ors::MESSAGE_ID) {
                let mut d = 37u16.to_be_bytes().to_vec();
                d.extend(text::ebcdic(&ca.msgid()));
                v.push(Param::new(db_reply::MESSAGE_ID, d));
            }
            let msg = if ca.sqlerrmc.is_empty() {
                format!("The statement ended with SQLCODE {}.", ca.sqlcode)
            } else {
                ca.sqlerrmc.clone()
            };
            if r.wants(ors::FIRST_LEVEL_TEXT) {
                v.push(Param::new(
                    db_reply::FIRST_LEVEL_TEXT,
                    short(37, &text::ebcdic(&msg)),
                ));
            }
            if r.wants(ors::SECOND_LEVEL_TEXT) {
                let help = format!(
                    "SQLSTATE {}: correct the statement or the objects it names and run it again.",
                    ca.sqlstate
                );
                v.push(Param::new(
                    db_reply::SECOND_LEVEL_TEXT,
                    short(37, &text::ebcdic(&help)),
                ));
            }
        }
        if with_sqlca && r.wants(ors::SQLCA) {
            v.push(Param::new(db_reply::SQLCA, sqlca::encode(ca)));
        }
        v
    }

    fn class_of(ca: &Sqlca) -> (u16, i32) {
        if ca.sqlcode == 0 {
            (0, 0)
        } else {
            (1, ca.sqlcode)
        }
    }

    fn sql_allowed(&mut self, function: i32, rpb: &Rpb, text: &str) -> bool {
        let s = Sql {
            statement: rpb.stmt.clone(),
            cursor: rpb.cursor.clone(),
            text: text.to_string(),
            default_lib: self.default_lib.clone(),
            commit: if self.commit == 0 { 'N' } else { 'C' },
            ..Sql::default()
        };
        let w = who(&self.user(), function);
        self.exits
            .allow(EXIT_SQL1, &ExitRequest::host("ZDAQ0100", zdaq0100(&w, &s)))
            && self
                .exits
                .allow(EXIT_SQL2, &ExitRequest::host("ZDAQ0200", zdaq0200(&w, &s)))
    }

    fn set_attributes(&mut self, f: &Frame, params: &[Param]) -> Answer {
        let mut iface = (String::new(), String::new(), String::new());
        for p in params {
            match p.cp {
                attr::COMMIT => self.commit = p.as_u16().unwrap_or(0),
                attr::AUTOCOMMIT => self.autocommit = p.data.first() != Some(&0xD5),
                attr::NAMING => self.sql_naming = p.as_u16().unwrap_or(0) == 0,
                attr::DATE_FORMAT => self.date_format = p.as_u16().unwrap_or(1),
                attr::DEFAULT_LIBRARY => self.default_lib = db_text(p),
                attr::INTERFACE_TYPE => iface.0 = db_text(p),
                attr::INTERFACE_NAME => iface.1 = db_text(p),
                attr::INTERFACE_LEVEL => iface.2 = db_text(p),
                attr::LOB_THRESHOLD => {
                    self.lob_threshold = p.as_u32().unwrap_or(LOB_THRESHOLD);
                }
                _ => {}
            }
        }
        let _ = f;
        let req = ExitRequest::host(
            "ZDAI0100",
            zdai0100(
                &who(&self.user(), func::DB_INIT),
                (&iface.0, &iface.1, &iface.2),
            ),
        );
        if !self.exits.allow(EXIT_INIT, &req) {
            return Answer {
                of: id::SET_ATTRIBUTES,
                class: 8,
                code: -1,
                params: Vec::new(),
            };
        }
        Answer {
            of: id::SET_ATTRIBUTES,
            class: 0,
            code: 0,
            params: vec![Param::new(
                db_reply::SERVER_ATTRIBUTES,
                self.server_attributes(),
            )],
        }
    }

    fn server_attributes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(118);
        v.extend(0u16.to_be_bytes());
        v.extend(self.date_format.to_be_bytes());
        for _ in 0..4 {
            v.extend(0u16.to_be_bytes());
        }
        v.extend(u16::from(!self.sql_naming).to_be_bytes());
        v.extend(1u16.to_be_bytes());
        v.extend(self.commit.to_be_bytes());
        v.extend(1u16.to_be_bytes());
        v.push(0xF0);
        v.extend(37u16.to_be_bytes());
        v.extend(0u16.to_be_bytes());
        v.extend(text::ebcdic("ENU"));
        v.extend(text::ebcdic_fixed("*HEX", 10));
        v.extend(text::ebcdic_fixed("", 10));
        v.extend(text::ebcdic("2924"));
        v.extend(text::ebcdic("V7R1M00014"));
        v.extend(text::ebcdic_fixed(&self.config.rdb, 18));
        v.extend(text::ebcdic_fixed(&self.default_lib, 10));
        let (n, u, num) = &self.config.job;
        v.extend(text::ebcdic_fixed(n, 10));
        v.extend(text::ebcdic_fixed(u, 10));
        v.extend(text::ebcdic_fixed(num, 6));
        v.extend(0u16.to_be_bytes());
        v
    }

    fn create_rpb(&mut self, r: &Req, params: &[Param]) {
        let e = self.rpbs.entry(r.rpb).or_default();
        for p in params {
            match p.cp {
                db_request::STATEMENT_NAME => e.stmt = db_text(p),
                db_request::CURSOR_NAME => e.cursor = db_text(p),
                _ => {}
            }
        }
        if e.stmt.is_empty() {
            e.stmt = format!("STMT{:04}", r.rpb);
        }
        if e.cursor.is_empty() {
            e.cursor = format!("CRSR{:04}", r.rpb);
        }
    }

    fn rpb(&mut self, r: &Req) -> Rpb {
        if !self.rpbs.contains_key(&r.rpb) {
            self.create_rpb(r, &[]);
        }
        self.rpbs[&r.rpb].clone()
    }

    /// The marker rows a request sends, a locator's handle replaced by
    /// the value written to it (one not held is SQL0423).
    fn markers_of(
        &self,
        r: &Req,
        rpb: &Rpb,
        params: &[Param],
    ) -> Result<Vec<Vec<Value>>, Box<Sqlca>> {
        let fmt = self
            .descriptors
            .get(&r.descriptor)
            .cloned()
            .unwrap_or_else(|| rpb.markers.clone());
        let data = params
            .iter()
            .find(|p| p.cp == db_request::EXTENDED_MARKER_DATA || p.cp == db_request::MARKER_DATA)
            .map(|p| p.data.clone());
        let mut rows = match data {
            Some(d) if !fmt.is_empty() => data::decode_rows(&d, &fmt),
            _ => return Ok(vec![Vec::new()]),
        };
        for row in &mut rows {
            for (v, c) in row.iter_mut().zip(&fmt) {
                if c.is_locator() && !v.is_null() {
                    let h = u32::try_from(v.as_i64().unwrap_or(0)).unwrap_or(0);
                    *v = self.lobs.value(h).map_err(|e| Box::new(refused(e)))?;
                }
            }
        }
        Ok(rows)
    }

    fn prepare(&mut self, r: &Req, params: &[Param], describe: bool) -> Answer {
        let mut rpb = self.rpb(r);
        let text = match statement_text(params) {
            Some(Ok(s)) => s.to_text().unwrap_or_default(),
            _ => rpb.text.clone(),
        };
        rpb.text = text.trim().to_string();
        rpb.results = None;
        rpb.cols.clear();
        rpb.markers.clear();
        rpb.call = catalog::parse(&rpb.text);
        rpb.sets.clear();
        // The statement's marker locators go with it.
        self.lobs.free_where(|o| o == lob::Owner::Marker(r.rpb));
        let threshold = self.lob_threshold;
        let fail = |ca: Sqlca| (ca, Vec::new(), Vec::new());
        let (ca, cols, markers) =
            if !self.sql_allowed(i32::from(r.function), &rpb, &rpb.text.clone()) {
                fail(denied())
            } else if let Some(c) = &rpb.call {
                let m = (0..c.markers())
                    .map(|i| ColType::varchar("", if i < 3 { 128 } else { 4000 }, false))
                    .collect();
                (Sqlca::default(), Vec::new(), m)
            } else {
                let d = Desc {
                    name: rpb.stmt.clone(),
                    into: true,
                    ..self.desc(Op::Prepare)
                };
                let rep = self.run(d, vec![Value::Str(rpb.text.clone())]);
                if rep.sqlca.is_error() {
                    fail(rep.sqlca)
                } else {
                    let cols = cols_of(&rep.rows, threshold);
                    let d = Desc {
                        name: rpb.stmt.clone(),
                        orient: "INPUT".into(),
                        ..self.desc(Op::Describe)
                    };
                    let m = self.run(d, Vec::new());
                    let mut markers: Vec<ColType> = cols_of(&m.rows, threshold)
                        .into_iter()
                        .map(|mut c| {
                            // A CALL's markers keep their parameters' names and
                            // join no column.
                            if c.mode == 0 {
                                c.name.clear();
                            }
                            c.column = c.mode == 0;
                            c
                        })
                        .collect();
                    match self.marker_locators(r.rpb, &mut markers) {
                        Ok(()) => (Sqlca::default(), cols, markers),
                        Err(e) => fail(refused(e)),
                    }
                }
            };
        rpb.select = !cols.is_empty();
        rpb.cols = cols;
        rpb.markers = markers;
        let mut ca = ca;
        if !ca.is_error() {
            // SQLERRD(5): how many markers the statement has.
            ca.sqlerrd[4] = i32::try_from(rpb.markers.len()).unwrap_or(0);
        }
        self.rpbs.insert(r.rpb, rpb.clone());
        if !ca.is_error() {
            self.package_prepared(&rpb, params);
        }
        let (class, code) = Self::class_of(&ca);
        let mut params = Self::results(r, &ca, true);
        if describe && r.wants(ors::DATA_FORMAT) {
            let d = if rpb.cols.is_empty() {
                Vec::new()
            } else {
                format::encode(&rpb.cols, true)
            };
            params.push(Param::new(db_reply::SUPER_DATA_FORMAT, d));
        }
        if describe && r.wants(ors::MARKER_FORMAT) {
            let d = if rpb.markers.is_empty() {
                Vec::new()
            } else {
                format::encode(&rpb.markers, false)
            };
            params.push(Param::new(db_reply::SUPER_MARKER_FORMAT, d));
        }
        self.last = Last {
            function: r.function,
            sqlca: ca,
            lob_failed: false,
        };
        Answer {
            of: r.function,
            class,
            code,
            params,
        }
    }

    fn execute(&mut self, r: &Req, params: &[Param]) -> Answer {
        let mut rpb = self.rpb(r);
        let rows = match self.markers_of(r, &rpb, params) {
            Ok(rows) => rows,
            Err(ca) => return self.finish(r, *ca, Vec::new()),
        };
        let mut extra = Vec::new();
        let ca = if let Some(c) = rpb.call.clone() {
            let args = c.values(rows.first().map_or(&[][..], Vec::as_slice));
            let rdb = self.config.rdb.clone();
            let mut results = catalog::answer(&c, &args, &rdb, &mut |q: &str| self.query(q));
            // The last catalog result's locators end here.
            self.lobs.free_where(|o| o == lob::Owner::Row(r.rpb));
            match self.locate(r.rpb, &mut results) {
                Ok(()) => {
                    rpb.results = Some(results);
                    rpb.pos = 0;
                    if r.wants(ors::CURSOR_ATTRIBUTES) {
                        extra.push(cursor_attributes());
                    }
                    Sqlca {
                        sqlcode: 466,
                        sqlstate: "0100C".into(),
                        sqlerrd: [0, 1, 0, 0, 0, 0],
                        ..Sqlca::default()
                    }
                }
                Err(ca) => *ca,
            }
        } else if is_call(&rpb.text) {
            let row = rows.into_iter().next().unwrap_or_default();
            let d = Desc {
                name: rpb.stmt.clone(),
                ..self.desc(Op::Execute)
            };
            let rep = self.run(d, row.clone());
            let outs = self.sql.take_outs();
            rpb.results = None;
            rpb.sets = if rep.sqlca.sqlcode == 466 {
                rep.rows
                    .iter()
                    .filter_map(|r| r.first())
                    .map(Value::as_text)
                    .collect()
            } else {
                Vec::new()
            };
            if !rpb.sets.is_empty() && r.wants(ors::CURSOR_ATTRIBUTES) {
                extra.push(cursor_attributes());
            }
            if !rep.sqlca.is_error() && rpb.markers.iter().any(ColType::is_output) {
                // The markers' values as one row: the inputs as given, the
                // outputs as the call gave them back.
                let mut row = row;
                row.resize(rpb.markers.len(), Value::Null);
                for (m, v) in outs {
                    if let Some(x) = row.get_mut(m) {
                        *x = v;
                    }
                }
                extra.push(Param::new(
                    db_reply::EXTENDED_RESULT_DATA,
                    data::encode_rows(&rpb.markers, &[row], 1),
                ));
            }
            rep.sqlca
        } else {
            let mut total = 0;
            let mut last = Sqlca::default();
            for row in rows {
                let d = Desc {
                    name: rpb.stmt.clone(),
                    ..self.desc(Op::Execute)
                };
                let rep = self.run(d, row);
                total += rep.sqlca.sqlerrd[2];
                last = rep.sqlca;
                if last.is_error() {
                    break;
                }
            }
            if !last.is_error() {
                last.sqlerrd[2] = total;
            }
            last
        };
        self.rpbs.insert(r.rpb, rpb);
        self.finish(r, ca, extra)
    }

    /// A LOB marker past the threshold gets its locator when the
    /// statement is described; the client writes the value to it.
    fn marker_locators(&mut self, rpb: u16, markers: &mut [ColType]) -> Result<(), lob::Refusal> {
        for c in markers.iter_mut().filter(|c| c.is_locator()) {
            c.locator = self.lobs.marker(c, lob::Owner::Marker(rpb))?;
        }
        Ok(())
    }

    /// Rows' values in locator columns held, a handle in their place,
    /// for the request parameter block they were fetched on.
    fn hold_rows(
        &mut self,
        rpb: u16,
        cols: &[ColType],
        rows: &mut [Vec<Value>],
    ) -> Result<(), Box<Sqlca>> {
        let at: Vec<usize> = (0..cols.len()).filter(|&i| cols[i].is_locator()).collect();
        if at.is_empty() {
            return Ok(());
        }
        for row in rows {
            for &i in &at {
                if let Some(v) = row.get_mut(i) {
                    let held = self.lobs.hold(
                        std::mem::replace(v, Value::Null),
                        &cols[i],
                        lob::Owner::Row(rpb),
                    );
                    *v = held.map_err(|e| Box::new(refused(e)))?;
                }
            }
        }
        Ok(())
    }

    /// A result the server keeps whole (a catalog answer, a `CALL`'s
    /// result set): its locator columns held.
    fn locate(&mut self, rpb: u16, rows: &mut Rows) -> Result<(), Box<Sqlca>> {
        let cols = rows.cols.clone();
        self.hold_rows(rpb, &cols, &mut rows.rows)
    }

    /// Retrieve, write or free LOB data of a locator the server holds.
    /// A handle not held fails as the primary's does: class 7, return
    /// code -401, `PWS0001` (with empty result data when asked).
    fn lob_request(&mut self, r: &Req, params: &[Param]) -> Answer {
        let done = match r.function {
            id::FREE_LOB => self.lobs.free_request(params).map(|()| Vec::new()),
            id::WRITE_LOB => self.lobs.write(params).map(|()| {
                if r.wants(ors::RESULT_DATA) {
                    vec![Param::new(db_reply::EXTENDED_RESULT_DATA, Vec::new())]
                } else {
                    Vec::new()
                }
            }),
            _ => self.lobs.retrieve(params),
        };
        match done {
            Ok(params) => self.finish(r, Sqlca::default(), params),
            Err(e) if e == lob::NOT_VALID => {
                self.last = Last {
                    function: r.function,
                    sqlca: refused(e),
                    lob_failed: true,
                };
                let mut params = Vec::new();
                if r.wants(ors::RESULT_DATA) {
                    params.push(Param::new(db_reply::EXTENDED_RESULT_DATA, Vec::new()));
                }
                Answer {
                    of: r.function,
                    class: 7,
                    code: -401,
                    params,
                }
            }
            Err(e) => self.finish(r, refused(e), Vec::new()),
        }
    }

    fn finish(&mut self, r: &Req, ca: Sqlca, extra: Vec<Param>) -> Answer {
        let (class, code) = Self::class_of(&ca);
        let mut params = Self::results(r, &ca, true);
        params.extend(extra);
        self.last = Last {
            function: r.function,
            sqlca: ca,
            lob_failed: false,
        };
        Answer {
            of: r.function,
            class,
            code,
            params,
        }
    }

    /// A `CALL`'s result set, whole: its columns as `DESCRIBE CURSOR`
    /// gives them and its rows.
    fn result_set(&mut self, name: &str) -> Result<Rows, Box<Sqlca>> {
        let d = Desc {
            name: name.to_string(),
            orient: "CURSOR".into(),
            ..self.desc(Op::Describe)
        };
        let r = self.run(d, Vec::new());
        if r.sqlca.is_error() {
            return Err(Box::new(r.sqlca));
        }
        let cols = cols_of(&r.rows, self.lob_threshold);
        let d = Desc {
            name: name.to_string(),
            rows: true,
            ..self.desc(Op::Fetch)
        };
        let f = self.run(d, vec![Value::int(i64::from(i32::MAX))]);
        if f.sqlca.is_error() {
            return Err(Box::new(f.sqlca));
        }
        let d = Desc {
            name: name.to_string(),
            ..self.desc(Op::Close)
        };
        let _ = self.run(d, Vec::new());
        Ok(Rows { cols, rows: f.rows })
    }

    /// Rows of a query the server runs for itself.
    fn query(&mut self, q: &str) -> Vec<Vec<Value>> {
        let name = "QZDAQRY".to_string();
        let d = Desc {
            name: name.clone(),
            text: q.into(),
            ..self.desc(Op::Open)
        };
        let o = self.run(d, Vec::new());
        if o.sqlca.is_error() {
            return Vec::new();
        }
        let d = Desc {
            name: name.clone(),
            rows: true,
            ..self.desc(Op::Fetch)
        };
        let f = self.run(d, vec![Value::int(1_000_000)]);
        let d = Desc {
            name,
            ..self.desc(Op::Close)
        };
        let _ = self.run(d, Vec::new());
        f.rows
    }

    /// The native database functions (server `0xE005`): only the library
    /// list `JTOpen`'s `libraries` property sends; the others SQL0084.
    fn native(&mut self, f: &Frame, r: &Req, params: &[Param]) -> Outcome {
        let a = if r.function == native::id::ADD_LIBRARY_LIST {
            self.library_list(r, params)
        } else {
            self.finish(r, code(-84, "42612"), Vec::new())
        };
        if r.wants(ors::RETURN_DATA) {
            Outcome::one(Self::frame(&f.header, r, a))
        } else {
            Outcome::none()
        }
    }

    /// Add library list (`0x3813`: CCSID, count, then an indicator, a
    /// length and a name each): `C` the current library, `F` first, the
    /// others last, each as the job's command would.
    fn library_list(&mut self, r: &Req, params: &[Param]) -> Answer {
        let Some(p) = params.iter().find(|p| p.cp == LIBRARY_LIST) else {
            return self.finish(r, code(-84, "42612"), Vec::new());
        };
        let d = &p.data;
        let count = usize::from(reply::be16(d, 2));
        let mut at = 4;
        for _ in 0..count {
            if at + 3 > d.len() {
                break;
            }
            let ind = d[at];
            let len = usize::from(reply::be16(d, at + 1));
            let Some(name) = d.get(at + 3..at + 3 + len) else {
                break;
            };
            at += 3 + len;
            let lib = text::from_ebcdic(name).trim().to_string();
            let cmd = match ind {
                0xC3 => format!("CHGCURLIB CURLIB({lib})"),
                0xC6 => format!("ADDLIBLE LIB({lib}) POSITION(*FIRST)"),
                _ => format!("ADDLIBLE LIB({lib}) POSITION(*LAST)"),
            };
            let call = format!("CALL QSYS2.QCMDEXC('{cmd}')");
            let ca = self
                .run(self.desc(Op::ExecImm), vec![Value::Str(call)])
                .sqlca;
            // A library already on the list is no failure.
            if ca.is_error() && !ca.sqlerrmc.contains("CPF2103") {
                return self.finish(r, ca, Vec::new());
            }
        }
        self.finish(r, Sqlca::default(), Vec::new())
    }

    fn exec_immediate(&mut self, r: &Req, params: &[Param]) -> Answer {
        let text = match statement_text(params) {
            Some(Ok(s)) => s.to_text().unwrap_or_default(),
            _ => String::new(),
        };
        let rpb = self.rpb(r);
        let ca = if self.sql_allowed(i32::from(r.function), &rpb, &text) {
            self.run(self.desc(Op::ExecImm), vec![Value::Str(text)])
                .sqlca
        } else {
            denied()
        };
        self.finish(r, ca, Vec::new())
    }

    #[allow(clippy::too_many_lines)]
    fn open(&mut self, r: &Req, params: &[Param], fetch: bool) -> Answer {
        let mut rpb = self.rpb(r);
        let mut ca = Sqlca::default();
        if !rpb.sets.is_empty() && rpb.results.is_none() {
            // The next result set of the CALL the block last ran.
            let name = rpb.sets.remove(0);
            self.lobs.free_where(|o| o == lob::Owner::Row(r.rpb));
            match self.result_set(&name) {
                Ok(mut rows) => match self.locate(r.rpb, &mut rows) {
                    Ok(()) => rpb.results = Some(rows),
                    Err(e) => ca = *e,
                },
                Err(e) => ca = *e,
            }
            rpb.pos = 0;
        } else if rpb.call.is_some() || is_call(&rpb.text) {
            if rpb.results.is_none() {
                ca = code(-501, "24501");
            }
            rpb.pos = 0;
        } else {
            match self.markers_of(r, &rpb, params) {
                Ok(rows) => {
                    let row = rows.into_iter().next().unwrap_or_default();
                    let d = Desc {
                        name: rpb.cursor.clone(),
                        stmt: rpb.stmt.clone(),
                        hold: true,
                        ..self.desc(Op::Open)
                    };
                    ca = self.run(d, row).sqlca;
                }
                Err(e) => ca = *e,
            }
        }
        rpb.open = !ca.is_error();
        let cols = rpb
            .results
            .as_ref()
            .map_or_else(|| rpb.cols.clone(), |x| x.cols.clone());
        self.rpbs.insert(r.rpb, rpb);
        let mut params_out = Vec::new();
        let mut class_code = Self::class_of(&ca);
        let fetched = if fetch && !ca.is_error() {
            let n = block_rows(params, &cols);
            match self.fetch_rows(r.rpb, n) {
                Ok(f) => Some(f),
                Err(e) => {
                    ca = *e;
                    class_code = Self::class_of(&ca);
                    None
                }
            }
        } else {
            None
        };
        if let Some((rows, end)) = fetched {
            ca = Sqlca::rows(rows.len() as u64);
            ca.sqlerrd[3] = i32::try_from(cols.iter().map(|c| c.len).sum::<u32>()).unwrap_or(0);
            if end {
                ca.sqlerrd[4] = 100;
                class_code = (2, 700);
            }
            params_out.extend(Self::results(r, &ca, true));
            if r.wants(ors::CURSOR_ATTRIBUTES) {
                params_out.push(cursor_attributes());
            }
            if r.wants(ors::DATA_FORMAT) {
                params_out.push(Param::new(
                    db_reply::SUPER_DATA_FORMAT,
                    format::encode(&cols, true),
                ));
            }
            params_out.push(Param::new(
                db_reply::EXTENDED_RESULT_DATA,
                data::encode_rows(&cols, &rows, 1),
            ));
        } else {
            if r.wants(ors::SQLCA) {
                // A cursor that opened answers an empty SQLCA.
                let d = if ca.sqlcode == 0 {
                    Vec::new()
                } else {
                    sqlca::encode(&ca)
                };
                params_out.push(Param::new(db_reply::SQLCA, d));
            }
            if r.wants(ors::DATA_FORMAT) && !ca.is_error() {
                params_out.push(Param::new(
                    db_reply::SUPER_DATA_FORMAT,
                    format::encode(&cols, true),
                ));
            }
            if r.wants(ors::CURSOR_ATTRIBUTES) {
                params_out.push(cursor_attributes());
            }
        }
        self.last = Last {
            function: r.function,
            sqlca: ca,
            lob_failed: false,
        };
        Answer {
            of: r.function,
            class: class_code.0,
            code: class_code.1,
            params: params_out,
        }
    }

    /// Up to `n` rows from the RPB's cursor; whether the end was met.
    /// A cursor's LOBs past the threshold are held, their handles in
    /// the rows.
    fn fetch_rows(&mut self, rpb_id: u16, n: usize) -> Result<(Vec<Vec<Value>>, bool), Box<Sqlca>> {
        let Some(mut rpb) = self.rpbs.get(&rpb_id).cloned() else {
            return Ok((Vec::new(), true));
        };
        let out = if let Some(res) = &rpb.results {
            let end = (rpb.pos + n).min(res.rows.len());
            let rows = res.rows[rpb.pos..end].to_vec();
            rpb.pos = end;
            (rows, end >= res.rows.len())
        } else {
            let d = Desc {
                name: rpb.cursor.clone(),
                rows: true,
                ..self.desc(Op::Fetch)
            };
            let rep = self.run(d, vec![Value::int(i64::try_from(n).unwrap_or(1))]);
            let end = rep.rows.len() < n || rep.sqlca.sqlcode == 100;
            let mut rows = rep.rows;
            self.hold_rows(rpb_id, &rpb.cols, &mut rows)?;
            (rows, end)
        };
        self.rpbs.insert(rpb_id, rpb);
        Ok(out)
    }

    fn fetch(&mut self, r: &Req, params: &[Param]) -> Answer {
        let rpb = self.rpb(r);
        let cols = rpb
            .results
            .as_ref()
            .map_or_else(|| rpb.cols.clone(), |x| x.cols.clone());
        let n = block_rows(params, &cols);
        let (rows, end) = match self.fetch_rows(r.rpb, n) {
            Ok(f) => f,
            Err(ca) => return self.finish(r, *ca, Vec::new()),
        };
        if rows.is_empty() {
            let ca = Sqlca::no_data();
            let mut p = Self::results(r, &ca, true);
            p.push(Param::new(db_reply::EXTENDED_RESULT_DATA, Vec::new()));
            self.last = Last {
                function: r.function,
                sqlca: ca,
                lob_failed: false,
            };
            return Answer {
                of: r.function,
                class: 1,
                code: 100,
                params: p,
            };
        }
        let ca = Sqlca::rows(rows.len() as u64);
        let mut p = Self::results(r, &ca, true);
        p.push(Param::new(
            db_reply::EXTENDED_RESULT_DATA,
            data::encode_rows(&cols, &rows, 1),
        ));
        self.last = Last {
            function: r.function,
            sqlca: ca,
            lob_failed: false,
        };
        // The block holds the last row: class 2, 700 for a cursor of the
        // engine's, 701 for a result set the server holds, as the
        // primary answers.
        let held = self.rpbs.get(&r.rpb).is_some_and(|x| x.results.is_some());
        let (class, code) = match (end, held) {
            (false, _) => (0, 0),
            (true, false) => (2, 700),
            (true, true) => (2, 701),
        };
        Answer {
            of: r.function,
            class,
            code,
            params: p,
        }
    }

    fn close(&mut self, r: &Req) -> Answer {
        let mut rpb = self.rpb(r);
        let ca = if rpb.results.is_some() {
            rpb.results = None;
            Sqlca::default()
        } else if rpb.open {
            let d = Desc {
                name: rpb.cursor.clone(),
                ..self.desc(Op::Close)
            };
            self.run(d, Vec::new()).sqlca
        } else {
            Sqlca::default()
        };
        rpb.open = false;
        self.rpbs.insert(r.rpb, rpb);
        // The rows' locators end with the cursor, as the primary's do
        // under commitment control too.
        self.lobs.free_where(|o| o == lob::Owner::Row(r.rpb));
        self.finish(r, ca, Vec::new())
    }

    fn transaction(&mut self, r: &Req, commit: bool) -> Answer {
        let mut ca = if self.commit == 0 || self.autocommit {
            Sqlca::default()
        } else {
            let d = Desc {
                text: if commit { "COMMIT" } else { "ROLLBACK" }.into(),
                ..self.desc(Op::Exec)
            };
            self.run(d, Vec::new()).sqlca
        };
        if ca.sqlcode == -7007 {
            ca = Sqlca::default();
        }
        if !ca.is_error() {
            // The unit of work ended: the rows' locators with it.
            self.lobs.free_where(|o| matches!(o, lob::Owner::Row(_)));
        }
        self.finish(r, ca, Vec::new())
    }

    fn send_results(&mut self, r: &Req) -> Answer {
        if self.last.lob_failed {
            return Answer {
                of: self.last.function,
                class: 7,
                code: -401,
                params: lob_failed(r),
            };
        }
        let ca = self.last.sqlca.clone();
        let (class, code) = Self::class_of(&ca);
        Answer {
            of: self.last.function,
            class,
            code,
            params: Self::results(r, &ca, true),
        }
    }

    #[allow(clippy::too_many_lines)]
    fn request(&mut self, f: &Frame) -> Outcome {
        let r = Req::of(f);
        let params = expanded(&f.params).unwrap_or_else(|_| f.params.clone());
        if f.header.server_id == native::SERVER {
            return self.native(f, &r, &params);
        }
        let ans = match r.function {
            id::SET_ATTRIBUTES | id::RETRIEVE_ATTRIBUTES => Some(self.set_attributes(f, &params)),
            id::CREATE_RPB | id::CHANGE_RPB | id::CREATE_RPB_BASED_ON => {
                self.create_rpb(&r, &params);
                None
            }
            id::RESET_RPB => {
                if let Some(x) = self.rpbs.get_mut(&r.rpb) {
                    x.text.clear();
                }
                None
            }
            id::DELETE_RPB => {
                self.lobs
                    .free_where(|o| o == lob::Owner::Marker(r.rpb) || o == lob::Owner::Row(r.rpb));
                if let Some(x) = self.rpbs.remove(&r.rpb)
                    && x.open
                    && x.results.is_none()
                {
                    let d = Desc {
                        name: x.cursor,
                        ..self.desc(Op::Close)
                    };
                    let _ = self.run(d, Vec::new());
                }
                Some(Answer {
                    of: r.function,
                    class: 0,
                    code: 0,
                    params: Vec::new(),
                })
            }
            id::CHANGE_DESCRIPTOR => {
                if let Some(p) = params.iter().find(|p| p.cp == 0x381E || p.cp == 0x3801) {
                    self.descriptors
                        .insert(r.descriptor, format::decode_client(&p.data));
                }
                None
            }
            id::DELETE_DESCRIPTOR => {
                self.descriptors.remove(&r.descriptor);
                None
            }
            id::PREPARE => Some(self.prepare(&r, &params, false)),
            id::PREPARE_DESCRIBE | id::DESCRIBE | id::DESCRIBE_MARKERS => {
                if r.function == id::PREPARE_DESCRIBE {
                    Some(self.prepare(&r, &params, true))
                } else {
                    let rpb = self.rpb(&r);
                    let mut p = Vec::new();
                    if r.wants(ors::DATA_FORMAT) || r.function == id::DESCRIBE {
                        p.push(Param::new(
                            db_reply::SUPER_DATA_FORMAT,
                            format::encode(&rpb.cols, true),
                        ));
                    }
                    if r.wants(ors::MARKER_FORMAT) || r.function == id::DESCRIBE_MARKERS {
                        p.push(Param::new(
                            db_reply::SUPER_MARKER_FORMAT,
                            format::encode(&rpb.markers, false),
                        ));
                    }
                    Some(Answer {
                        of: r.function,
                        class: 0,
                        code: 0,
                        params: p,
                    })
                }
            }
            id::EXECUTE => {
                self.package_statement(&r, &params);
                Some(self.execute(&r, &params))
            }
            id::PREPARE_EXECUTE => {
                let a = self.prepare(&r, &params, false);
                if a.class == 0 {
                    Some(self.execute(&r, &params))
                } else {
                    Some(a)
                }
            }
            id::EXECUTE_IMMEDIATE => Some(self.exec_immediate(&r, &params)),
            id::OPEN_DESCRIBE => {
                self.package_statement(&r, &params);
                Some(self.open(&r, &params, false))
            }
            id::OPEN_DESCRIBE_FETCH => {
                self.package_statement(&r, &params);
                Some(self.open(&r, &params, true))
            }
            id::CREATE_PACKAGE | id::RETURN_PACKAGE | id::CLEAR_PACKAGE | id::DELETE_PACKAGE => {
                Some(self.package_request(&r, &params))
            }
            id::EXECUTE_OPEN_DESCRIBE => {
                self.package_statement(&r, &params);
                let rpb = self.rpb(&r);
                if rpb.select || rpb.call.is_some() {
                    Some(self.open(&r, &params, false))
                } else {
                    Some(self.execute(&r, &params))
                }
            }
            id::FETCH => Some(self.fetch(&r, &params)),
            id::CLOSE => Some(self.close(&r)),
            id::COMMIT => Some(self.transaction(&r, true)),
            id::ROLLBACK => Some(self.transaction(&r, false)),
            id::SEND_RESULTS => Some(self.send_results(&r)),
            id::DELETE_RESULTS | id::TEST_CONNECTION => None,
            id::END => return Outcome::close(),
            id::RETRIEVE_LOB | id::FREE_LOB | id::WRITE_LOB => Some(self.lob_request(&r, &params)),
            _ => Some(self.finish(&r, code(-84, "42612"), Vec::new())),
        };
        match ans {
            Some(a) if r.wants(ors::RETURN_DATA) => Outcome::one(Self::frame(&f.header, &r, a)),
            _ => Outcome::none(),
        }
    }
}

/// Whether a statement is a `CALL`.
fn is_call(text: &str) -> bool {
    text.trim_start()
        .get(..5)
        .is_some_and(|w| w.eq_ignore_ascii_case("CALL ") || w.eq_ignore_ascii_case("CALL	"))
}

/// Its library list parameter.
const LIBRARY_LIST: u16 = 0x3813;

/// An SQLCA with a code and state.
fn code(sqlcode: i32, state: &str) -> Sqlca {
    Sqlca {
        sqlcode,
        sqlstate: state.into(),
        ..Sqlca::default()
    }
}

/// What send results answers for a locator request that failed: the
/// primary's `PWS0001` and an empty SQLCA.
fn lob_failed(r: &Req) -> Vec<Param> {
    let mut v = Vec::new();
    if r.wants(ors::MESSAGE_ID) {
        let mut d = 37u16.to_be_bytes().to_vec();
        d.extend(text::ebcdic("PWS0001"));
        v.push(Param::new(db_reply::MESSAGE_ID, d));
    }
    if r.wants(ors::FIRST_LEVEL_TEXT) {
        let msg = "The LOB locator request could not be done.";
        v.push(Param::new(
            db_reply::FIRST_LEVEL_TEXT,
            short(37, &text::ebcdic(msg)),
        ));
    }
    if r.wants(ors::SECOND_LEVEL_TEXT) {
        let help = "The locator is not held: it was freed, or its cursor or unit of work ended.";
        v.push(Param::new(
            db_reply::SECOND_LEVEL_TEXT,
            short(37, &text::ebcdic(help)),
        ));
    }
    if r.wants(ors::SQLCA) {
        v.push(Param::new(db_reply::SQLCA, Vec::new()));
    }
    v
}

/// The SQLCA of a locator's refusal.
fn refused((sqlcode, state): lob::Refusal) -> Sqlca {
    code(sqlcode, state)
}

/// What an exit program's refusal answers.
fn denied() -> Sqlca {
    Sqlca {
        sqlcode: -551,
        sqlstate: "42501".into(),
        sqlerrmc: "An exit program did not allow the statement.".into(),
        ..Sqlca::default()
    }
}

/// The cursor attributes parameter: not scrollable, read only.
fn cursor_attributes() -> Param {
    let mut d = text::ebcdic("10000");
    d.extend([0; 5]);
    Param::new(db_reply::CURSOR_ATTRIBUTES, d)
}

/// Columns from `DESCRIBE` rows (type, length, name, CCSID); a LOB
/// that can be longer than `threshold` bytes as a locator.
fn cols_of(rows: &[Vec<Value>], threshold: u32) -> Vec<ColType> {
    rows.iter()
        .enumerate()
        .map(|(i, r)| {
            let t = r.first().and_then(|v| v.as_i64().ok()).unwrap_or(449);
            let l = r.get(1).and_then(|v| v.as_i64().ok()).unwrap_or(0);
            let name = r
                .get(2)
                .map(Value::as_text)
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| format!("{:05}", i + 1));
            let mut c = if matches!(t & !1, 404 | 408 | 412) {
                let ccsid = r.get(3).and_then(|v| v.as_i64().ok()).unwrap_or(0);
                ColType::lob(t, l, u16::try_from(ccsid).unwrap_or(0), &name, threshold)
            } else {
                ColType::from_describe(t, l, &name)
            };
            // A named column (not an expression's number) came from a table.
            c.column = !name.chars().all(|ch| ch.is_ascii_digit());
            c.mode = r
                .get(9)
                .and_then(|v| v.as_i64().ok())
                .and_then(|m| u8::try_from(m).ok())
                .unwrap_or(0);
            c
        })
        .collect()
}

/// The rows a fetch asks for: the blocking factor, or the buffer size
/// over the row size.
fn block_rows(params: &[Param], cols: &[ColType]) -> usize {
    if let Some(n) = params
        .iter()
        .find(|p| p.cp == db_request::BLOCKING_FACTOR)
        .and_then(Param::as_u32)
    {
        return (n as usize).max(1);
    }
    let size: usize = cols.iter().map(|c| c.len as usize).sum::<usize>().max(1);
    params
        .iter()
        .find(|p| p.cp == db_request::BUFFER_SIZE)
        .and_then(Param::as_u32)
        .map_or(32, |b| (b as usize / size).max(1))
}

impl<A: Auth, E: Embedded, X: Exits> Handler for Database<A, E, X> {
    fn handle(&mut self, frame: &[u8]) -> Outcome {
        let Ok(f) = Frame::decode(frame) else {
            return Outcome::close();
        };
        if let Some(o) = self.session.common(&f, &mut self.auth) {
            return o;
        }
        if !self.session.started() {
            return Outcome::close();
        }
        self.request(&f)
    }

    /// Work not committed is rolled back; the connection's cursors and
    /// statements go.
    fn finish(&mut self) {
        if self.commit != 0 && !self.autocommit {
            let d = Desc {
                text: "ROLLBACK".into(),
                ..self.desc(Op::Exec)
            };
            let _ = self.run(d, Vec::new());
        }
        let d = self.desc(Op::End);
        let _ = self.run(d, Vec::new());
    }
}
