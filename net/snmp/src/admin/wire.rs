// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The administration's values over QS/400's process messages (feature
//! `wire`, request 1585 `snmp_admin`). The configuration crosses as its
//! `QATOSCFG` records ([`crate::config::record`]); a change as its
//! command.

use ipc::{wire_enum, wire_struct};

use super::{AdminError, Command, Done, ErrorKind, Note, Server, SnmpJob, Status, Verb};

wire_enum!(ErrorKind {
    0 => NotAuthorized,
    1 => NotFound,
    2 => Exists,
    3 => Invalid,
    4 => Unavailable,
    5 => Failed,
});

wire_struct!(Note { msgid, data, text });
wire_struct!(AdminError { kind, note });
wire_struct!(Done { notes });
wire_struct!(SnmpJob {
    name,
    job,
    since,
    ending
});
wire_struct!(Status { jobs, engine_id });

wire_enum!(Server {
    0 => Agent,
    1 => TrapManager,
});

wire_enum!(Verb {
    0 => Chgsnmpa,
    1 => Addcomsnmp,
    2 => Chgcomsnmp,
    3 => Rmvcomsnmp,
    4 => Addusrsnmp,
    5 => Chgusrsnmp,
    6 => Rmvusrsnmp,
    7 => Addvacsnmp,
    8 => Chgvacsnmp,
    9 => Rmvvacsnmp,
});

wire_struct!(Command {
    verb,
    keywords,
    auth,
    privacy
});

#[cfg(test)]
mod tests {
    use ipc::Wire as _;

    use super::*;

    #[test]
    fn values_cross() {
        let c = Command {
            verb: Verb::Chgusrsnmp,
            keywords: "USRNAME('a')".into(),
            auth: Some("pw".into()),
            privacy: None,
        };
        let mut b = Vec::new();
        c.put(&mut b);
        assert_eq!(Command::get(&mut ipc::Dec::new(&b)).unwrap(), c);
        let e = AdminError::new(ErrorKind::Exists, "TCP4008", "Community x already exists.");
        let mut b = Vec::new();
        e.put(&mut b);
        assert_eq!(AdminError::get(&mut ipc::Dec::new(&b)).unwrap(), e);
    }
}
