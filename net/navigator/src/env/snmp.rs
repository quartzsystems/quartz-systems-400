// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SNMP agent: its attributes, communities, `SNMPv3` users, VACM
//! rules and trap managers, and the agent's and trap manager's jobs,
//! through the administration the storage service answers
//! (`snmp::admin::SnmpAdmin`, request `snmp_admin`) as the signed-on
//! user: every change is the configuration command itself, so the
//! command checks the authority (`*IOSYSCFG`), validates and words the
//! refusal.

use qsweb::msg::{Kind, Message};
pub use snmp::admin::{
    AdminError, Change, Done, ErrorKind, Note, Server, SnmpAdmin, SnmpJob, Status, View,
};

/// A note as the message row the pages show.
#[must_use]
pub fn note(kind: Kind, n: &Note) -> Message {
    Message::new(kind, &n.msgid, &n.text)
}

/// A refusal as the message row the pages show.
#[must_use]
pub fn message(e: &AdminError) -> Message {
    note(Kind::Error, &e.note)
}

/// A change's answer: its last message (the completion), as done.
#[must_use]
pub fn done(d: &Done) -> Message {
    d.notes.last().map_or_else(
        || Message::new(Kind::Done, "TCP401F", "The SNMP configuration was changed."),
        |n| note(Kind::Done, n),
    )
}
