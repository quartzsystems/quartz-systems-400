// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A change as the configuration command that makes it: the verb, the
//! item's values in keyword form (as the commands' prompt overrides give
//! them) and the passwords apart, so they are never printed.

use std::fmt::Write as _;

use super::{Change, Server};
use crate::config::attrs::quote;
use crate::config::user::Secret;
use crate::config::{Attributes, User};

/// A configuration command, or a start or end of the agent's jobs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)] // the command names
pub enum Verb {
    Chgsnmpa,
    Addcomsnmp,
    Chgcomsnmp,
    Rmvcomsnmp,
    Addusrsnmp,
    Chgusrsnmp,
    Rmvusrsnmp,
    Addvacsnmp,
    Chgvacsnmp,
    Rmvvacsnmp,
}

impl Verb {
    /// The command's name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Chgsnmpa => "CHGSNMPA",
            Self::Addcomsnmp => "ADDCOMSNMP",
            Self::Chgcomsnmp => "CHGCOMSNMP",
            Self::Rmvcomsnmp => "RMVCOMSNMP",
            Self::Addusrsnmp => "ADDUSRSNMP",
            Self::Chgusrsnmp => "CHGUSRSNMP",
            Self::Rmvusrsnmp => "RMVUSRSNMP",
            Self::Addvacsnmp => "ADDVACSNMP",
            Self::Chgvacsnmp => "CHGVACSNMP",
            Self::Rmvvacsnmp => "RMVVACSNMP",
        }
    }
}

/// A command: the verb, its keywords and the passwords it carries.
#[derive(Clone, PartialEq, Eq)]
pub struct Command {
    /// The command.
    pub verb: Verb,
    /// Every parameter but the passwords, in keyword form.
    pub keywords: String,
    /// `AUTPWD`; `None` leaves it out (`*SAME` for `CHGUSRSNMP`).
    pub auth: Option<String>,
    /// `PVYPWD`; as `auth`.
    pub privacy: Option<String>,
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The passwords are never printed.
        write!(f, "{} {}", self.verb.name(), self.keywords)?;
        if self.auth.is_some() {
            f.write_str(" AUTPWD(...)")?;
        }
        if self.privacy.is_some() {
            f.write_str(" PVYPWD(...)")?;
        }
        Ok(())
    }
}

impl Command {
    /// The CL command string, passwords included.
    #[must_use]
    pub fn text(&self) -> String {
        let mut s = format!("{} {}", self.verb.name(), self.keywords);
        if let Some(p) = &self.auth {
            let _ = write!(s, " AUTPWD({})", quote(p));
        }
        if let Some(p) = &self.privacy {
            let _ = write!(s, " PVYPWD({})", quote(p));
        }
        s
    }
}

impl Server {
    /// The command that starts it (`forward`: `FWDTRP`).
    #[must_use]
    pub fn start_command(self, forward: bool) -> String {
        match self {
            Self::Agent => "STRTCPSVR SERVER(*SNMP)".into(),
            Self::TrapManager => {
                format!("STRTRPMGR FWDTRP({})", if forward { "*YES" } else { "*NO" })
            }
        }
    }

    /// The command that ends it.
    #[must_use]
    pub fn end_command(self) -> &'static str {
        match self {
            Self::Agent => "ENDTCPSVR SERVER(*SNMP)",
            Self::TrapManager => "ENDTRPMGR",
        }
    }
}

/// `CHGSNMPA`'s keywords for `a`: every value, the engine ID `*SYSGEN`
/// when the system makes it; the boots left out, as the agent counts
/// them and a stale count must not go back.
fn attributes(a: &Attributes) -> String {
    let mut s = a.keyword_form();
    if let Some(at) = s.find(" SNMPENGB(") {
        let end = s[at + 1..].find(')').map_or(s.len(), |e| at + 1 + e + 1);
        s.replace_range(at..end, "");
    }
    if a.engine_id.is_none() {
        s.push_str(" SNMPENGID(*SYSGEN)");
    }
    s
}

fn secret(s: &Secret) -> Option<String> {
    match s {
        Secret::Absent => None,
        Secret::Given(t) => Some(t.clone()),
    }
}

/// A user's keywords for `ADDUSRSNMP` (with `KEYTYPE`) or `CHGUSRSNMP`
/// (which has none: the passwords follow the key type last given).
fn user(u: &User, add: bool) -> String {
    let mut s = format!(
        "USRNAME({}) AUTPCL({}) PVYPCL({})",
        quote(&u.name),
        u.auth.keyword(),
        u.privacy.keyword()
    );
    if add {
        let _ = write!(s, " KEYTYPE({})", u.key_type.keyword());
    }
    let _ = write!(
        s,
        " STGTYPE({}) LOGSET({}) LOGGET({})",
        u.storage.keyword(),
        u.log_set.keyword(),
        u.log_get.keyword()
    );
    s
}

impl Change {
    /// The command that makes the change.
    #[must_use]
    pub fn command(&self) -> Command {
        let plain = |verb, keywords| Command {
            verb,
            keywords,
            auth: None,
            privacy: None,
        };
        match self {
            Self::Attributes(a) => plain(Verb::Chgsnmpa, attributes(a)),
            Self::AddCommunity(c) => plain(Verb::Addcomsnmp, c.keyword_form()),
            Self::ChangeCommunity(c) => plain(Verb::Chgcomsnmp, c.keyword_form()),
            Self::RemoveCommunity { name, ascii } => plain(
                Verb::Rmvcomsnmp,
                format!(
                    "COM({}) ASCIICOM({})",
                    quote(name),
                    if *ascii { "*YES" } else { "*NO" }
                ),
            ),
            Self::AddUser {
                user: u,
                auth,
                privacy,
            }
            | Self::ChangeUser {
                user: u,
                auth,
                privacy,
            } => {
                let add = matches!(self, Self::AddUser { .. });
                Command {
                    verb: if add {
                        Verb::Addusrsnmp
                    } else {
                        Verb::Chgusrsnmp
                    },
                    keywords: user(u, add),
                    auth: secret(auth),
                    privacy: secret(privacy),
                }
            }
            Self::RemoveUser { name } => {
                plain(Verb::Rmvusrsnmp, format!("USRNAME({})", quote(name)))
            }
            Self::AddRule(r) => plain(Verb::Addvacsnmp, r.keyword_form()),
            Self::ChangeRule(r) => plain(Verb::Chgvacsnmp, r.keyword_form()),
            Self::RemoveRule { name } => plain(
                Verb::Rmvvacsnmp,
                format!("RULNAME({})", name.trim().to_ascii_uppercase()),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Community;

    #[test]
    fn attributes_leave_the_boots_out() {
        let mut a = Attributes {
            engine_boots: 41,
            ..Attributes::default()
        };
        let c = Change::Attributes(Box::new(a.clone())).command();
        assert_eq!(c.verb, Verb::Chgsnmpa);
        assert!(!c.keywords.contains("SNMPENGB"), "{}", c.keywords);
        assert!(c.keywords.ends_with(" SNMPENGID(*SYSGEN)"));
        assert!(c.keywords.contains(" BLKSIZE(*DFT *DFT)"));
        a.engine_id = Some(vec![0x80, 0, 0x7e, 0xd9, 4, b'Q']);
        let c = Change::Attributes(Box::new(a)).command();
        assert!(
            c.keywords.contains("SNMPENGID(80007ED90451)"),
            "{}",
            c.keywords
        );
        assert!(!c.keywords.contains("*SYSGEN"));
    }

    #[test]
    fn users_carry_their_passwords_apart() {
        let u = User::new("mon");
        let c = Change::AddUser {
            user: u.clone(),
            auth: Secret::Given("it's long".into()),
            privacy: Secret::Absent,
        }
        .command();
        assert_eq!(
            c.text(),
            "ADDUSRSNMP USRNAME('mon') AUTPCL(*HMACSHA) PVYPCL(*CFBAES) KEYTYPE(*NONLOCALIZED) \
             STGTYPE(*NONVOLATILE) LOGSET(*SNMPATR) LOGGET(*SNMPATR) AUTPWD('it''s long')"
        );
        assert_eq!(
            format!("{c:?}"),
            "ADDUSRSNMP USRNAME('mon') AUTPCL(*HMACSHA) PVYPCL(*CFBAES) KEYTYPE(*NONLOCALIZED) \
             STGTYPE(*NONVOLATILE) LOGSET(*SNMPATR) LOGGET(*SNMPATR) AUTPWD(...)"
        );
        let c = Change::ChangeUser {
            user: u,
            auth: Secret::Absent,
            privacy: Secret::Absent,
        }
        .command();
        assert!(!c.text().contains("KEYTYPE") && !c.text().contains("PWD"));
    }

    #[test]
    fn removals_name_the_key() {
        let c = Change::RemoveCommunity {
            name: "pub lic".into(),
            ascii: false,
        };
        assert_eq!(
            c.command().text(),
            "RMVCOMSNMP COM('pub lic') ASCIICOM(*NO)"
        );
        let c = Change::RemoveRule { name: "r1".into() };
        assert_eq!(c.command().text(), "RMVVACSNMP RULNAME(R1)");
        let c = Change::ChangeCommunity(Community::public()).command();
        assert!(
            c.text()
                .starts_with("CHGCOMSNMP COM('public') ASCIICOM(*YES)")
        );
        assert_eq!(
            Server::TrapManager.start_command(true),
            "STRTRPMGR FWDTRP(*YES)"
        );
    }
}
