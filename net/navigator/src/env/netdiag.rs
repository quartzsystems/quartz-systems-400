// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Network diagnostics: ping, trace route, DNS lookup and the connection
//! test as runs the page follows, the connection and neighbour tables,
//! and the communications trace, through `netdiag::Diag` as the
//! signed-on user. The running system answers in the `NAVIGATOR` job
//! (`work/qsjob/src/work/netdiag/`), the fixture with `netdiag`'s
//! sample.

use qsweb::msg::{Kind, Message};

pub use netdiag::api::{Diag, dump_path};
pub use netdiag::check;
pub use netdiag::model::{
    Answer, ConnFilter, Connection, Fact, Hop, Kind as ToolKind, Line, Neighbour, Refusal, Run,
    State, Tool, Trace, TraceStart, Why,
};

/// A refusal as the message row the pages show.
#[must_use]
pub fn message(r: &Refusal) -> Message {
    Message::new(Kind::Error, &r.id, &r.text)
}

/// A command's completion as the message row the pages show.
#[must_use]
pub fn done(l: &Line) -> Message {
    Message::new(Kind::Done, &l.id, &l.text)
}
