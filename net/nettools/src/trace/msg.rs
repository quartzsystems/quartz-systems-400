// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The messages of `TRCCNN`, `TRCTCPAPP` and `DMPCMNTRC`: IBM's
//! identifiers (`QCPFMSG` `CPC39xx`/`CPF39xx` for the connection trace
//! and the dump, `QTCPMSG` `TCP45xx` for the application trace, as
//! `tools/conformance/oracle/netdiag/` lists them) with our texts. The
//! oracle gave identifiers and layouts only; which identifier carries
//! which meaning is QS/400's reading (`docs/TCPIP.md`, "Diagnostic
//! commands"). The descriptions are in `runtime/msgf/msgs/`.

use crate::msg::{Kind, Msg};

/// `TRCCNN SET(*ON)` done.
pub const CNN_STARTED: &str = "CPC3901";
/// `TRCCNN SET(*OFF)` done: ended and written.
pub const CNN_WRITTEN: &str = "CPC3902";
/// `TRCCNN SET(*END)` done: ended, the data discarded.
pub const CNN_ENDED: &str = "CPC3903";
/// A trace table of the name exists already.
pub const CNN_EXISTS: &str = "CPF39C0";
/// No trace table of the name.
pub const CNN_NOT_FOUND: &str = "CPF39C1";
/// `DMPCMNTRC` done.
pub const DMP_DONE: &str = "CPC3929";
/// The stream file exists and `REPLACE(*NO)` (the IFS message).
pub const DMP_EXISTS: &str = "CPFA0A0";
/// A parameter's value is not one QS/400 supports.
pub const NOT_ALLOWED: &str = "CPD0084";

/// `TRCTCPAPP SET(*ON)` done.
pub const APP_STARTED: &str = "TCP45B2";
/// `TRCTCPAPP SET(*OFF)` done: ended, the listing spooled.
pub const APP_PRINTED: &str = "TCP45B3";
/// `TRCTCPAPP SET(*END)` done: ended, the data discarded.
pub const APP_ENDED: &str = "TCP45B4";
/// `SET(*CHK)`: a trace of the application is active.
pub const APP_ACTIVE: &str = "TCP45B5";
/// `SET(*CHK)`: no trace of the application is active.
pub const APP_INACTIVE: &str = "TCP45B6";
/// A trace of the application is already active.
pub const APP_ALREADY: &str = "TCP4580";
/// No trace of the application is active.
pub const APP_NONE: &str = "TCP4581";
/// A network address is not valid.
pub const APP_BAD_ADDRESS: &str = "TCP4582";
/// `*SERVICE` (or `QIBM_SERVICE_TRACE`) is needed.
pub const APP_NOT_AUTH: &str = "TCP4583";
/// The application is not one this system has.
pub const APP_NOT_HERE: &str = "TCP45B0";

/// Every identifier here, for the message file check.
pub const ALL: &[&str] = &[
    CNN_STARTED,
    CNN_WRITTEN,
    CNN_ENDED,
    CNN_EXISTS,
    CNN_NOT_FOUND,
    DMP_DONE,
    DMP_EXISTS,
    APP_STARTED,
    APP_PRINTED,
    APP_ENDED,
    APP_ACTIVE,
    APP_INACTIVE,
    APP_ALREADY,
    APP_NONE,
    APP_BAD_ADDRESS,
    APP_NOT_AUTH,
    APP_NOT_HERE,
];

/// A value refused: `CPD0084` naming the parameter.
pub fn not_allowed(kwd: &str, why: &str) -> Msg {
    Msg::new(
        NOT_ALLOWED,
        Kind::Escape,
        format!("The value of parameter {kwd} is not allowed: {why}."),
    )
}

/// `TRCCNN` started.
pub fn cnn_started(table: &str) -> Msg {
    Msg::new(
        CNN_STARTED,
        Kind::Comp,
        format!("Connection trace {table} started."),
    )
}

/// `TRCCNN` ended and written to `to`.
pub fn cnn_written(table: &str, to: &str) -> Msg {
    Msg::new(
        CNN_WRITTEN,
        Kind::Comp,
        format!("Connection trace {table} ended and written to {to}."),
    )
}

/// `TRCCNN SET(*END)`.
pub fn cnn_ended(table: &str) -> Msg {
    Msg::new(
        CNN_ENDED,
        Kind::Comp,
        format!("Connection trace {table} ended; its data was discarded."),
    )
}

/// A table of the name exists.
pub fn cnn_exists(table: &str) -> Msg {
    Msg::new(
        CNN_EXISTS,
        Kind::Escape,
        format!("Connection trace {table} exists already; end it first."),
    )
}

/// No table of the name.
pub fn cnn_not_found(table: &str) -> Msg {
    Msg::new(
        CNN_NOT_FOUND,
        Kind::Escape,
        format!("There is no connection trace {table}."),
    )
}

/// The capture could not start.
pub fn cnn_failed(why: &str) -> Msg {
    Msg::new(
        crate::msg::TRC_FAILED,
        Kind::Escape,
        format!("The connection trace could not start: {why}"),
    )
}

/// The listing or the stream file could not be written.
pub fn write_failed(why: &str) -> Msg {
    Msg::new(
        crate::msg::TRC_FAILED,
        Kind::Escape,
        format!("The trace could not be written: {why}"),
    )
}

/// `*SERVICE` missing for `TRCCNN` or `DMPCMNTRC`.
pub fn cnn_not_auth() -> Msg {
    Msg::new(
        crate::msg::TRC_NOT_AUTH,
        Kind::Escape,
        "Tracing needs *SERVICE special authority or the QIBM_SERVICE_TRACE function.",
    )
}

/// `DMPCMNTRC` done.
pub fn dumped(obj: &str, ty: &str, path: &str) -> Msg {
    Msg::new(
        DMP_DONE,
        Kind::Comp,
        format!("Communications trace of {obj} type {ty} dumped to {path}."),
    )
}

/// The stream file exists.
pub fn dump_exists(path: &str) -> Msg {
    Msg::new(
        DMP_EXISTS,
        Kind::Escape,
        format!("{path} exists already."),
    )
}

/// `TRCTCPAPP` started.
pub fn app_started(app: &str) -> Msg {
    Msg::new(
        APP_STARTED,
        Kind::Comp,
        format!("Trace of TCP/IP application {app} started."),
    )
}

/// `TRCTCPAPP SET(*OFF)` done.
pub fn app_printed(app: &str) -> Msg {
    Msg::new(
        APP_PRINTED,
        Kind::Comp,
        format!("Trace of TCP/IP application {app} ended; its listing is in QSYSPRT."),
    )
}

/// `TRCTCPAPP SET(*END)` done.
pub fn app_ended(app: &str) -> Msg {
    Msg::new(
        APP_ENDED,
        Kind::Comp,
        format!("Trace of TCP/IP application {app} ended; its data was discarded."),
    )
}

/// `SET(*CHK)`, active.
pub fn app_active(app: &str, records: usize) -> Msg {
    Msg::new(
        APP_ACTIVE,
        Kind::Comp,
        format!("A trace of TCP/IP application {app} is active and holds {records} records."),
    )
}

/// `SET(*CHK)`, inactive.
pub fn app_inactive(app: &str) -> Msg {
    Msg::new(
        APP_INACTIVE,
        Kind::Comp,
        format!("No trace of TCP/IP application {app} is active."),
    )
}

/// Already active.
pub fn app_already(app: &str) -> Msg {
    Msg::new(
        APP_ALREADY,
        Kind::Escape,
        format!("A trace of TCP/IP application {app} is active already."),
    )
}

/// None active.
pub fn app_none(app: &str) -> Msg {
    Msg::new(
        APP_NONE,
        Kind::Escape,
        format!("No trace of TCP/IP application {app} is active."),
    )
}

/// An address not valid.
pub fn app_bad_address(addr: &str) -> Msg {
    Msg::new(
        APP_BAD_ADDRESS,
        Kind::Escape,
        format!("Network address {addr} is not valid."),
    )
}

/// `*SERVICE` missing for `TRCTCPAPP`.
pub fn app_not_auth() -> Msg {
    Msg::new(
        APP_NOT_AUTH,
        Kind::Escape,
        "Tracing a TCP/IP application needs *SERVICE special authority or the QIBM_SERVICE_TRACE function.",
    )
}

/// The application is not on this system.
pub fn app_not_here(app: &str) -> Msg {
    Msg::new(
        APP_NOT_HERE,
        Kind::Escape,
        format!("TCP/IP application {app} cannot be traced on this system."),
    )
}

/// Why a value is refused, for [`not_allowed`].
pub mod why {
    /// `SET(*FORMAT)`: QS/400 never spools an unformatted trace.
    pub const FORMAT: &str = "SET(*FORMAT) formats a spooled trace, and this system keeps \
         traces in memory; end the trace with SET(*OFF) for its listing";
    /// `TRCTYPE(*SSL)`.
    pub const SSL: &str = "the TLS sessions of this system cannot be traced yet";
    /// A watch parameter.
    pub const WATCH: &str = "this system has no watch support";
    /// `TRCPGM`.
    pub const TRCPGM: &str = "this system calls no trace program";
    /// `SIZE` over 1 GiB.
    pub const SIZE: &str = "a trace holds at most 1 GB on this system";
    /// A `TRCTCPAPP` parameter the traced applications do not use.
    pub const APP_PARM: &str = "the application traces of this system do not select by it";
    /// `ADLTRC` other than `*NONE`.
    pub const ADLTRC: &str = "this system starts no additional traces";
    /// `CCSID` of characters this system cannot show.
    pub const CCSID: &str = "the characters of this CCSID cannot be shown";
    /// A `TCPDTA` element.
    pub fn filter(e: &crate::trace::filter::FilterError) -> String {
        e.to_string()
    }
}

/// The trace failed or its table was full and stopped; `why` the cause.
pub fn cnn_stopped(table: &str, why: &str) -> Msg {
    Msg::new(
        crate::msg::TRC_FAILED,
        Kind::Diag,
        format!("Connection trace {table} stopped collecting: {why}"),
    )
}
