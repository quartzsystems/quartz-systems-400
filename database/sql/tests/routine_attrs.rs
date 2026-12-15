// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The built-in services' `SYSROUTINES` rows against pub400's capture
//! (`tools/conformance/sql/oracle/probes/services/rtn1.out`):
//! `routine_attrs.txt` is what the capture says, and the view shows it.
//! `QS400_UPDATE_SHAPES=1` rewrites the file.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use blockdev::{BlockDev, MemBlockDev};
use qsname::Name;
use sql::{Naming, Outcome, SqlContext, prepare};
use store::obj::ops::{self, NameContext};
use store::obj::{CreateParams, JobHandle, types};
use store::{FormatParams, Store, StoreConfig};

/// The columns the file keeps: IBM's attributes of each routine. The
/// names, kinds and counts are the shapes'; the times, IBM's object
/// version comment, external program names and internal binaries are
/// not QS/400's to state.
const KEPT: &[&str] = &[
    "ROUTINE_DEFINER",
    "ROUTINE_BODY",
    "EXTERNAL_LANGUAGE",
    "PARAMETER_STYLE",
    "IS_DETERMINISTIC",
    "SQL_DATA_ACCESS",
    "SQL_PATH",
    "MAX_DYNAMIC_RESULT_SETS",
    "FUNCTION_ORIGIN",
    "FUNCTION_TYPE",
    "EXTERNAL_ACTION",
    "IS_NULL_CALL",
    "SCRATCH_PAD",
    "FINAL_CALL",
    "PARALLELIZABLE",
    "DBINFO",
    "IS_USER_DEFINED_CAST",
    "CARDINALITY",
    "FENCED",
    "COMMIT_ON_RETURN",
    "NEW_SAVEPOINT_LEVEL",
    "DEBUG_MODE",
    "ROUNDING_MODE",
];

/// Columns computed from the shapes, compared with the capture too.
const COMPUTED: &[&str] = &[
    "ROUTINE_SCHEMA",
    "ROUTINE_NAME",
    "ROUTINE_TYPE",
    "NUMBER_OF_RESULTS",
    "IN_PARMS",
    "OUT_PARMS",
    "INOUT_PARMS",
    "SOURCE_SPECIFIC_SCHEMA",
    "SOURCE_SPECIFIC_NAME",
    "IASP_NUMBER",
    "ROUTINE_TEXT",
    "PARM_SIGNATURE",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A capture row's values as written: `'text'` (quotes kept), `NULL`, a number.
fn cells(line: &str) -> Vec<String> {
    let body = &line[2..line.len() - 2];
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let chars: Vec<char> = body.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            if quoted && chars.get(i + 1) == Some(&'\'') {
                cur.push_str("''");
                i += 2;
                continue;
            }
            quoted = !quoted;
        }
        if !quoted && body[..].chars().skip(i).take(3).collect::<String>() == " | " {
            out.push(std::mem::take(&mut cur));
            i += 3;
            continue;
        }
        cur.push(c);
        i += 1;
    }
    out.push(cur);
    out
}

/// The capture's columns and rows.
fn capture() -> (Vec<String>, Vec<Vec<String>>) {
    let text = std::fs::read_to_string(
        root().join("tools/conformance/sql/oracle/probes/services/rtn1.out"),
    )
    .expect("the capture");
    let cols = text
        .lines()
        .filter_map(|l| l.strip_prefix("# "))
        .map(|l| l.split(' ').next().unwrap_or_default().to_string())
        .collect();
    let rows = text
        .lines()
        .filter(|l| l.starts_with("| "))
        .map(cells)
        .collect();
    (cols, rows)
}

fn at(cols: &[String], name: &str) -> usize {
    cols.iter()
        .position(|c| c == name)
        .expect("a captured column")
}

fn unquote(v: &str) -> String {
    v.trim_matches('\'').replace("''", "'")
}

fn generate() -> String {
    let (cols, rows) = capture();
    let mut out = String::new();
    for r in &rows {
        out.push_str(&unquote(&r[at(&cols, "SPECIFIC_SCHEMA")]));
        out.push('\t');
        out.push_str(&unquote(&r[at(&cols, "SPECIFIC_NAME")]));
        for k in KEPT {
            out.push('\t');
            out.push_str(k);
            out.push('=');
            out.push_str(&r[at(&cols, k)]);
        }
        out.push('\n');
    }
    out
}

#[test]
fn the_attributes_file_is_the_capture() {
    let path = root().join("database/sql/src/exec/catalog/services/routine_attrs.txt");
    let want = generate();
    if std::env::var_os("QS400_UPDATE_SHAPES").is_some() {
        std::fs::write(&path, &want).expect("write");
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        have.replace("\r\n", "\n") == want,
        "routine_attrs.txt differs from the capture (QS400_UPDATE_SHAPES=1 rewrites it)"
    );
}

fn store_and_ctx() -> (Store, SqlContext) {
    let d = Arc::new(MemBlockDev::with_seed(16384, 13));
    let params = FormatParams {
        asp_number: 1,
        asp_uuid: [4; 16],
        unit_uuids: vec![[5; 16]],
        unit_serials: Vec::new(),
        wal_pages: 128,
        now: 1_767_225_600,
    };
    let mut store = Store::format(
        vec![Box::new(d) as Box<dyn BlockDev>],
        &params,
        StoreConfig::default(),
    )
    .unwrap();
    let mut t = store.begin().unwrap();
    let qsys = ops::bootstrap(&mut t, 1_767_225_600, "QS400").unwrap();
    let lib = ops::create(
        &mut t,
        &CreateParams {
            library: qsys,
            name: Name::parse("QSTEST").unwrap(),
            type_code: types::LIB,
            attribute: String::new(),
            text: String::new(),
            owner: "QSECOFR".into(),
            system: "QS400".into(),
            now: 1_767_225_600,
            by_system: false,
        },
    )
    .unwrap();
    t.commit().unwrap();
    let mut ctx = SqlContext::new(
        qsys,
        JobHandle(1),
        NameContext {
            curlib: Some(lib),
            libl: vec![lib],
        },
    );
    ctx.now = Some(1_767_225_600);
    ctx.user = "QSECOFR".into();
    (store, ctx)
}

/// An engine value in the capture's form.
fn shown(v: &sql::value::Value) -> String {
    use sql::value::Value as V;
    match v {
        V::Null => "NULL".into(),
        V::Str(s) => format!("'{}'", s.replace('\'', "''")),
        V::Bin(b) => {
            let mut out = String::from("X'");
            for x in b {
                let _ = write!(out, "{x:02X}");
            }
            out + "'"
        }
        other => other.to_string().trim().to_string(),
    }
}

#[test]
fn sysroutines_shows_the_captured_attributes() {
    let (cols, rows) = capture();
    let names: Vec<&str> = KEPT.iter().chain(COMPUTED).copied().collect();
    let (mut store, mut ctx) = store_and_ctx();
    let text = format!(
        "SELECT SPECIFIC_SCHEMA, SPECIFIC_NAME, {} FROM QSYS2.SYSROUTINES \
         WHERE SPECIFIC_SCHEMA IN ('QSYS2', 'SYSTOOLS') ORDER BY 1, 2",
        names.join(", ")
    );
    let p = prepare(&text, Naming::Sql).unwrap();
    let mut t = store.begin().unwrap();
    let Outcome::Rows(rs) = p.execute(&mut t, &mut ctx, &[]).unwrap() else {
        panic!("rows");
    };
    t.abort();
    let mut wrong = Vec::new();
    let mut seen = 0;
    for r in &rows {
        let key = (
            unquote(&r[at(&cols, "SPECIFIC_SCHEMA")]),
            unquote(&r[at(&cols, "SPECIFIC_NAME")]),
        );
        let Some(ours) = rs.rows.iter().find(|o| {
            shown(&o[0]) == format!("'{}'", key.0) && shown(&o[1]) == format!("'{}'", key.1)
        }) else {
            wrong.push(format!("{key:?}: not listed"));
            continue;
        };
        seen += 1;
        for (i, n) in names.iter().enumerate() {
            let want = &r[at(&cols, n)];
            let got = shown(&ours[i + 2]);
            if &got != want {
                wrong.push(format!("{key:?} {n}: {got} where pub400 has {want}"));
            }
        }
    }
    // Services the attribute capture predates, captured elsewhere with
    // fewer columns: DNS_LOOKUP_IP in tools/conformance/oracle/netdiag/
    // sql-services.txt (a scalar function, QSQDNSLKIP) and SYSTOOLS.PING
    // (shapes_net.txt).
    let later = rs
        .rows
        .iter()
        .filter(|o| {
            (shown(&o[0]) == "'QSYS2'" && shown(&o[1]) == "'QSQDNSLKIP'")
                || (shown(&o[0]) == "'SYSTOOLS'" && shown(&o[1]) == "'PING'")
        })
        .count();
    assert_eq!(later, 2, "DNS_LOOKUP_IP and PING are listed");
    assert_eq!(
        seen + later,
        rs.rows.len(),
        "every listed service is captured"
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
