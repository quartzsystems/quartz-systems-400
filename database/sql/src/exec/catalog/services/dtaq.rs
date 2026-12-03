// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The data queue and data area services over the store's `*DTAQ` and
//! `*DTAARA` objects (`store::obj::dtaq`, `dtaara`): `DATA_QUEUE_INFO`,
//! `DATA_QUEUE_ENTRIES`, `SEND_DATA_QUEUE` (text, UTF-8, binary),
//! `RECEIVE_DATA_QUEUE`, `CLEAR_DATA_QUEUE` and `DATA_AREA_INFO`, with
//! the errors pub400 gives (`tools/conformance/sql/oracle/probes/
//! services/dq1.out`). A queue keeps no size limits, reclaim or force
//! attributes and no time an entry arrived: those columns are null.

use std::time::{Duration, Instant};

use store::obj::dtaara::{self, DataAreaType, DataAreaValue, Decimal};
use store::obj::dtaq::{self, Entry, KeyOp, Order, Select};
use store::obj::{ObjectId, ops, types};
use store::txn::Txn;

use super::super::super::SqlContext;
use super::objects::libraries;
use super::wmobj::all_of;
use super::{Args, Out};
use crate::error::{Result, SqlError};
use crate::value::Value;

/// SQL0443 with SQLSTATE `42704`: no such object.
fn not_found(what: &str) -> SqlError {
    SqlError::Coded {
        code: -443,
        state: "42704",
        what: format!("{what} was not found"),
    }
}

/// SQL0443 with SQLSTATE `22023`: an argument the service cannot use.
fn bad(what: impl Into<String>) -> SqlError {
    SqlError::Coded {
        code: -443,
        state: "22023",
        what: what.into(),
    }
}

/// An object of `type_code` named `name` in `lib` (a name or `*LIBL`,
/// `*CURLIB` ...): its library's name and the object, the first found.
fn locate(
    txn: &mut Txn<'_>,
    ctx: &SqlContext,
    lib: &str,
    name: &str,
    type_code: u16,
) -> Result<(String, ObjectId)> {
    let shown = format!("{lib}/{name}");
    for l in libraries(txn, ctx, lib)? {
        let Ok(list) = ops::list(txn, l, Some(type_code)) else {
            continue;
        };
        let Some((_, id)) = list.into_iter().find(|(k, _)| k.name.to_string() == name) else {
            continue;
        };
        let (_, lh) = ops::read_header(txn, l)?;
        return Ok((lh.name.to_string(), id));
    }
    Err(not_found(&shown))
}

/// A name argument, upper case; SQL0443 `22023` when null.
fn name_arg(args: &Args, parm: &str) -> Result<String> {
    args.word(parm)
        .filter(|n| !n.is_empty())
        .ok_or_else(|| bad(format!("{parm} must be given")))
}

/// `IGNORE_ERRORS`: `YES` leaves an object not found as no row and the
/// warning SQL0462.
fn ignore_errors(args: &Args) -> Result<bool> {
    match args.word("IGNORE_ERRORS").as_deref() {
        None | Some("NO") => Ok(false),
        Some("YES") => Ok(true),
        Some(v) => Err(bad(format!("IGNORE_ERRORS {v}"))),
    }
}

/// An object not found: an error, or no row and SQL0462 when errors are
/// ignored.
fn missing(e: SqlError, ignore: bool) -> Result<()> {
    match e {
        SqlError::Coded { state: "42704", .. } if ignore => {
            crate::exec::warn::note(crate::exec::warn::NOT_ALL_RETURNED);
            Ok(())
        }
        e => Err(e),
    }
}

// ---- DATA_QUEUE_INFO -------------------------------------------------

/// The view: every data queue.
pub fn queue_view(txn: &mut Txn<'_>, ctx: &SqlContext, out: &mut Out) -> Result<()> {
    for (lib, name, id) in all_of(txn, ctx, types::DTAQ)? {
        let _ = queue_row(txn, &lib, &name, id, out);
    }
    Ok(())
}

/// The table function: one queue by library and name, no patterns.
pub fn queue_info(txn: &mut Txn<'_>, ctx: &SqlContext, args: &Args, out: &mut Out) -> Result<()> {
    let ignore = ignore_errors(args)?;
    let lib = name_arg(args, "DATA_QUEUE_LIBRARY")?;
    let name = name_arg(args, "DATA_QUEUE_NAME")?;
    match locate(txn, ctx, &lib, &name, types::DTAQ) {
        Ok((lib, id)) => queue_row(txn, &lib, &name, id, out),
        Err(e) => missing(e, ignore),
    }
}

fn queue_row(txn: &mut Txn<'_>, lib: &str, name: &str, id: ObjectId, out: &mut Out) -> Result<()> {
    let a = dtaq::describe(txn, id)?;
    let (_, h) = ops::read_header(txn, id)?;
    out.row();
    out.text("DATA_QUEUE_LIBRARY", lib);
    out.text("DATA_QUEUE_NAME", name);
    out.text("DATA_QUEUE_TYPE", "STANDARD");
    out.int("MAXIMUM_MESSAGE_LENGTH", a.max_entry_len);
    let (seq, key) = match a.order {
        Order::Fifo => ("FIFO", None),
        Order::Lifo => ("LIFO", None),
        Order::Keyed { key_len } => ("KEYED", Some(key_len)),
    };
    out.text("SEQUENCE", seq);
    if let Some(k) = key {
        out.int("KEY_LENGTH", k);
    }
    out.yes("INCLUDE_SENDER_ID", a.sender_id);
    out.int("CURRENT_MESSAGES", a.entry_count);
    // Locks on a queue are not checked by its operations.
    out.text("ENFORCE_DATA_QUEUE_LOCKS", "NO");
    out.text_or_null("TEXT_DESCRIPTION", &ccsid::decode_trimmed(&h.text));
    Ok(())
}

// ---- Keys and entries --------------------------------------------------

/// The key comparison `KEY_ORDER` names.
fn key_op(word: &str) -> Result<KeyOp> {
    Ok(match word {
        "EQ" => KeyOp::Eq,
        "NE" => KeyOp::Ne,
        "GE" => KeyOp::Ge,
        "GT" => KeyOp::Gt,
        "LE" => KeyOp::Le,
        "LT" => KeyOp::Lt,
        w => return Err(bad(format!("KEY_ORDER {w}"))),
    })
}

/// `KEY_DATA` in the job's CCSID, of the queue's key length exactly.
fn key_bytes(args: &Args, order: Order) -> Result<Option<Vec<u8>>> {
    let Some(text) = args.text("KEY_DATA") else {
        return Ok(None);
    };
    let Order::Keyed { key_len } = order else {
        return Err(bad("KEY_DATA is for a keyed data queue"));
    };
    let b =
        ccsid::to_ebcdic(&text).map_err(|_| bad("KEY_DATA has characters CCSID 37 cannot hold"))?;
    if b.len() != usize::from(key_len) {
        return Err(bad(format!(
            "KEY_DATA of {} bytes for keys of {key_len}",
            b.len()
        )));
    }
    Ok(Some(b))
}

/// The key condition `KEY_DATA` and `KEY_ORDER` give: both or neither.
fn key_select(args: &Args, order: Order) -> Result<Option<(KeyOp, Vec<u8>)>> {
    let key = key_bytes(args, order)?;
    let op = args.word("KEY_ORDER");
    match (key, op) {
        (Some(k), Some(o)) => Ok(Some((key_op(&o)?, k))),
        (None, None) => Ok(None),
        _ => Err(bad("KEY_DATA and KEY_ORDER go together")),
    }
}

/// The 26-byte sender of this job: name, user, number in CP037.
fn sender(ctx: &SqlContext) -> Option<[u8; 26]> {
    let q = ctx.registers.job_name.as_deref()?;
    let mut parts = q.split('/');
    let (number, user, name) = (parts.next()?, parts.next()?, parts.next()?);
    let mut s = [ccsid::SPACE; 26];
    ccsid::encode_fixed(name, &mut s[..10]).ok()?;
    ccsid::encode_fixed(user, &mut s[10..20]).ok()?;
    ccsid::encode_fixed(number, &mut s[20..]).ok()?;
    Some(s)
}

/// The columns an entry fills, as `DATA_QUEUE_ENTRIES` and
/// `RECEIVE_DATA_QUEUE` show it.
fn entry_cols(out: &mut Out, e: &Entry, keyed: bool) {
    out.text("MESSAGE_DATA", ccsid::from_ebcdic(&e.data));
    out.text(
        "MESSAGE_DATA_UTF8",
        String::from_utf8_lossy(&e.data).into_owned(),
    );
    out.set("MESSAGE_DATA_BINARY", Value::Bin(e.data.clone()));
    if keyed {
        out.text("KEY_DATA", ccsid::from_ebcdic(&e.key));
    }
    if e.sender != [ccsid::SPACE; 26] {
        let part = |r: std::ops::Range<usize>| ccsid::decode_trimmed(&e.sender[r]);
        out.text(
            "SENDER_JOB_NAME",
            format!("{}/{}/{}", part(20..26), part(10..20), part(0..10)),
        );
    }
}

// ---- DATA_QUEUE_ENTRIES ----------------------------------------------------

/// `DATA_QUEUE_ENTRIES(DATA_QUEUE, DATA_QUEUE_LIBRARY, SELECTION_TYPE,
/// KEY_DATA, KEY_ORDER)`: the entries left in place, in queue order.
pub fn entries(txn: &mut Txn<'_>, ctx: &SqlContext, args: &Args, out: &mut Out) -> Result<()> {
    let name = name_arg(args, "DATA_QUEUE")?;
    let lib = args
        .word("DATA_QUEUE_LIBRARY")
        .unwrap_or_else(|| "*LIBL".into());
    let (lib, id) = locate(txn, ctx, &lib, &name, types::DTAQ)?;
    let a = dtaq::describe(txn, id)?;
    let keyed = matches!(a.order, Order::Keyed { .. });
    let selection = args.word("SELECTION_TYPE").unwrap_or_else(|| "ALL".into());
    let cond = key_select(args, a.order)?;
    let all = dtaq::entries(txn, id)?;
    let picked: Vec<&Entry> = match (selection.as_str(), &cond) {
        ("ALL", None) => all.iter().collect(),
        ("FIRST", None) if !keyed => all.first().into_iter().collect(),
        ("LAST", None) if !keyed => all.last().into_iter().collect(),
        ("KEY", Some((op, key))) => all.iter().filter(|e| op.matches(&e.key, key)).collect(),
        ("ALL" | "FIRST" | "LAST" | "KEY", _) => {
            return Err(bad(format!(
                "SELECTION_TYPE {selection} with this queue and key"
            )));
        }
        (s, _) => return Err(bad(format!("SELECTION_TYPE {s}"))),
    };
    for (i, e) in picked.into_iter().enumerate() {
        out.row();
        out.int("ORDINAL_POSITION", i + 1);
        out.text("DATA_QUEUE_LIBRARY", lib.as_str());
        out.text("DATA_QUEUE", name.as_str());
        entry_cols(out, e, keyed);
    }
    Ok(())
}

// ---- RECEIVE_DATA_QUEUE ----------------------------------------------------

/// `RECEIVE_DATA_QUEUE(DATA_QUEUE, DATA_QUEUE_LIBRARY, REMOVE,
/// WAIT_TIME, KEY_DATA, KEY_ORDER)`: one entry, taken unless `REMOVE`
/// is `NO`; none when nothing comes within `WAIT_TIME` seconds (-1
/// waits as long as it takes).
pub fn receive(txn: &mut Txn<'_>, ctx: &SqlContext, args: &Args, out: &mut Out) -> Result<()> {
    let name = name_arg(args, "DATA_QUEUE")?;
    let lib = args
        .word("DATA_QUEUE_LIBRARY")
        .unwrap_or_else(|| "*LIBL".into());
    let remove = match args.word("REMOVE").as_deref() {
        None | Some("YES") => true,
        Some("NO") => false,
        Some(v) => {
            return Err(SqlError::Coded {
                code: -802,
                state: "22023",
                what: format!("REMOVE {v}"),
            });
        }
    };
    let wait = wait_time(args)?;
    let (_, id) = locate(txn, ctx, &lib, &name, types::DTAQ)?;
    let a = dtaq::describe(txn, id)?;
    let keyed = matches!(a.order, Order::Keyed { .. });
    let cond = key_select(args, a.order)?;
    if keyed && cond.is_none() {
        return Err(bad("a keyed data queue is received from by key"));
    }
    let start = Instant::now();
    loop {
        let select = match &cond {
            Some((op, key)) => Select::Key(*op, key),
            None => Select::Next,
        };
        let got = if remove {
            dtaq::receive(txn, id, &select)?
        } else {
            dtaq::peek(txn, id, &select)?
        };
        if let Some(e) = got {
            out.row();
            entry_cols(out, &e, keyed);
            return Ok(());
        }
        if wait.is_some_and(|w| start.elapsed() >= w) || !ctx.wait_for_others(txn)? {
            return Ok(());
        }
    }
}

/// `WAIT_TIME` in seconds: `None` to wait as long as it takes.
fn wait_time(args: &Args) -> Result<Option<Duration>> {
    let secs = match args.get("WAIT_TIME") {
        Value::Null => 0.0,
        v => v
            .as_decimal()
            .ok()
            .and_then(|d| d.to_string().parse::<f64>().ok())
            .ok_or_else(|| bad("WAIT_TIME"))?,
    };
    if secs < 0.0 {
        if (secs + 1.0).abs() < f64::EPSILON {
            return Ok(None);
        }
        return Err(bad(format!("WAIT_TIME {secs}")));
    }
    Ok(Some(Duration::from_secs_f64(secs)))
}

// ---- SEND_DATA_QUEUE and CLEAR_DATA_QUEUE ----------------------------------

/// `SEND_DATA_QUEUE(MESSAGE_DATA, DATA_QUEUE, DATA_QUEUE_LIBRARY,
/// KEY_DATA, ASYNCHRONOUS)` and its `_UTF8` and `_BINARY` forms: the
/// data in the job's CCSID, as UTF-8, or as given.
fn send(txn: &mut Txn<'_>, ctx: &SqlContext, args: &Args, data: &[u8]) -> Result<Vec<Value>> {
    let name = name_arg(args, "DATA_QUEUE")?;
    let lib = args
        .word("DATA_QUEUE_LIBRARY")
        .unwrap_or_else(|| "*LIBL".into());
    match args.word("ASYNCHRONOUS").as_deref() {
        None | Some("NO") => {}
        // Only a DDM data queue sends without waiting; QS/400 keeps none.
        Some(v) => return Err(bad(format!("ASYNCHRONOUS {v} for a local data queue"))),
    }
    let (_, id) = locate(txn, ctx, &lib, &name, types::DTAQ)?;
    let a = dtaq::describe(txn, id)?;
    let key = key_bytes(args, a.order)?;
    if matches!(a.order, Order::Keyed { .. }) && key.is_none() {
        return Err(bad("an entry of a keyed data queue needs KEY_DATA"));
    }
    if data.len() > a.max_entry_len as usize {
        return Err(bad(format!(
            "an entry of {} bytes is longer than the queue's {}",
            data.len(),
            a.max_entry_len
        )));
    }
    dtaq::send(txn, id, &key.unwrap_or_default(), data, sender(ctx))?;
    Ok(Vec::new())
}

fn message(args: &Args) -> Result<&Value> {
    match args.get("MESSAGE_DATA") {
        Value::Null => Err(bad("MESSAGE_DATA must be given")),
        v => Ok(v),
    }
}

/// `SEND_DATA_QUEUE`: the text in CCSID 37.
pub fn send_text(txn: &mut Txn<'_>, ctx: &mut SqlContext, args: &Args) -> Result<Vec<Value>> {
    let data = ccsid::to_ebcdic(&message(args)?.as_text())
        .map_err(|_| bad("MESSAGE_DATA has characters CCSID 37 cannot hold"))?;
    send(txn, ctx, args, &data)
}

/// `SEND_DATA_QUEUE_UTF8`: the text as UTF-8.
pub fn send_utf8(txn: &mut Txn<'_>, ctx: &mut SqlContext, args: &Args) -> Result<Vec<Value>> {
    let data = message(args)?.as_text().into_bytes();
    send(txn, ctx, args, &data)
}

/// `SEND_DATA_QUEUE_BINARY`: the bytes as given.
pub fn send_binary(txn: &mut Txn<'_>, ctx: &mut SqlContext, args: &Args) -> Result<Vec<Value>> {
    let data = message(args)?.as_bytes()?;
    send(txn, ctx, args, &data)
}

/// `CLEAR_DATA_QUEUE(DATA_QUEUE, DATA_QUEUE_LIBRARY, KEY_DATA,
/// KEY_ORDER)`: every entry, or a keyed queue's entries whose keys
/// compare as asked.
pub fn clear(txn: &mut Txn<'_>, ctx: &mut SqlContext, args: &Args) -> Result<Vec<Value>> {
    let name = name_arg(args, "DATA_QUEUE")?;
    let lib = args
        .word("DATA_QUEUE_LIBRARY")
        .unwrap_or_else(|| "*LIBL".into());
    let (_, id) = locate(txn, ctx, &lib, &name, types::DTAQ)?;
    let a = dtaq::describe(txn, id)?;
    match key_select(args, a.order)? {
        None => dtaq::clear(txn, id)?,
        Some((op, key)) => while dtaq::receive(txn, id, &Select::Key(op, &key))?.is_some() {},
    }
    Ok(Vec::new())
}

// ---- DATA_AREA_INFO ----------------------------------------------------------

/// The view: every data area.
pub fn area_view(txn: &mut Txn<'_>, ctx: &SqlContext, out: &mut Out) -> Result<()> {
    for (lib, name, id) in all_of(txn, ctx, types::DTAARA)? {
        let _ = area_row(txn, &lib, &name, id, out);
    }
    Ok(())
}

/// The table function: one data area by name, no patterns.
pub fn area_info(txn: &mut Txn<'_>, ctx: &SqlContext, args: &Args, out: &mut Out) -> Result<()> {
    let ignore = ignore_errors(args)?;
    let name = name_arg(args, "DATA_AREA_NAME")?;
    if matches!(name.as_str(), "*LDA" | "*GDA" | "*PDA") {
        // The job's own areas live in the job, not the store.
        return Err(super::unreachable_here(&format!("the data area {name}")));
    }
    let lib = args
        .word("DATA_AREA_LIBRARY")
        .unwrap_or_else(|| "*LIBL".into());
    match locate(txn, ctx, &lib, &name, types::DTAARA) {
        Ok((lib, id)) => area_row(txn, &lib, &name, id, out),
        Err(e) => missing(e, ignore),
    }
}

fn area_row(txn: &mut Txn<'_>, lib: &str, name: &str, id: ObjectId, out: &mut Out) -> Result<()> {
    let (kind, _) = dtaara::describe(txn, id)?;
    let value = dtaara::read(txn, id)?;
    let (_, h) = ops::read_header(txn, id)?;
    let sequence = db::sqlinf::load(txn, id)
        .ok()
        .flatten()
        .is_some_and(|i| i.kind == db::sqlinf::Kind::Sequence);
    let (ty, len, scale) = match kind {
        DataAreaType::Char { len } => ("*CHAR", u32::from(len), None),
        DataAreaType::Dec { digits, decimals } => ("*DEC", u32::from(digits), Some(decimals)),
        DataAreaType::Lgl => ("*LGL", 1, None),
    };
    let text = match (&value, scale) {
        (DataAreaValue::Char(s), _) => {
            let mut s = s.clone();
            while s.chars().count() < len as usize {
                s.push(' ');
            }
            s
        }
        (DataAreaValue::Dec(v), d) => Decimal {
            scaled: *v,
            decimals: d.unwrap_or(0),
        }
        .to_string(),
        (DataAreaValue::Lgl(b), _) => if *b { "1" } else { "0" }.to_string(),
    };
    out.row();
    out.text("DATA_AREA_LIBRARY", lib);
    out.text("DATA_AREA_NAME", name);
    out.text("DATA_AREA_TYPE", ty);
    out.int("LENGTH", len);
    if let Some(d) = scale {
        out.int("DECIMAL_POSITIONS", d);
    }
    out.set(
        "DATA_AREA_BINARY_VALUE",
        ccsid::to_ebcdic(&text).map_or(Value::Null, Value::Bin),
    );
    out.text("DATA_AREA_VALUE", text);
    out.yes("SQL_SEQUENCE", sequence);
    out.text_or_null("TEXT_DESCRIPTION", &ccsid::decode_trimmed(&h.text));
    Ok(())
}
