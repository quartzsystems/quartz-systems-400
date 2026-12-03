// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `CHGSNMPA`'s attributes (V7R5M0's parameters), the shipped values
//! the primary shows, and the keyword form its prompt override gives.

use std::fmt::Write as _;

use super::check::{self, MAX_ADDRESSES, reason};
use super::{Access, Refusal};

/// `SYSD`'s value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Description {
    /// `*NONE`: the agent answers QS/400's release text.
    #[default]
    None,
    /// `*SYSGEN`: the system's model, release and serial, made by the
    /// agent.
    SysGen,
    /// The text typed.
    Text(String),
}

/// `SYSCONTACT`'s and `SYSLOC`'s value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Contact {
    /// `*NONE`: empty.
    #[default]
    None,
    /// `*CNTINF`: from the system's contact information (`CHGCNTINF`).
    CntInf,
    /// The text typed.
    Text(String),
}

/// `ALWSNMP v3`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum V3Mode {
    /// `*NO`: SNMP v1 and v2c only.
    #[default]
    No,
    /// `*YES`: v1, v2c and v3.
    Yes,
    /// `*V3ONLY`: v3 only.
    V3Only,
    /// `*V3AGENT`: v3 only, and the agent itself (no subagents' v1 and
    /// v2c traffic).
    V3Agent,
}

impl V3Mode {
    /// From the command's value.
    #[must_use]
    pub fn parse(v: &str) -> Option<Self> {
        match v.trim().to_ascii_uppercase().as_str() {
            "*NO" => Some(Self::No),
            "*YES" => Some(Self::Yes),
            "*V3ONLY" | "*V3" => Some(Self::V3Only),
            "*V3AGENT" | "*V3A" => Some(Self::V3Agent),
            _ => None,
        }
    }

    /// The command's value.
    #[must_use]
    pub fn keyword(self) -> &'static str {
        match self {
            Self::No => "*NO",
            Self::Yes => "*YES",
            Self::V3Only => "*V3ONLY",
            Self::V3Agent => "*V3AGENT",
        }
    }

    /// Whether v1 and v2c messages are taken.
    #[must_use]
    pub fn v1_v2c(self) -> bool {
        matches!(self, Self::No | Self::Yes)
    }

    /// Whether v3 messages are taken.
    #[must_use]
    pub fn v3(self) -> bool {
        !matches!(self, Self::No)
    }
}

/// A trap manager's message type (`TRPMGR`'s fifth element).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrapKind {
    /// `*TRAPV1`: an SNMP v1 trap with the community.
    #[default]
    TrapV1,
    /// `*TRAPV3`: an SNMP v3 trap as the user.
    TrapV3,
    /// `*INFORMV3`: an SNMP v3 inform as the user.
    InformV3,
}

impl TrapKind {
    /// From the command's value or its mapped byte.
    #[must_use]
    pub fn parse(v: &str) -> Option<Self> {
        match v.trim().to_ascii_uppercase().as_str() {
            "*TRAPV1" | "00" => Some(Self::TrapV1),
            "*TRAPV3" | "01" => Some(Self::TrapV3),
            "*INFORMV3" | "02" => Some(Self::InformV3),
            _ => None,
        }
    }

    /// The command's value.
    #[must_use]
    pub fn keyword(self) -> &'static str {
        match self {
            Self::TrapV1 => "*TRAPV1",
            Self::TrapV3 => "*TRAPV3",
            Self::InformV3 => "*INFORMV3",
        }
    }

    /// Whether the name is an SNMP v3 user, not a community.
    #[must_use]
    pub fn v3(self) -> bool {
        !matches!(self, Self::TrapV1)
    }
}

/// One `TRPMGR` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrapManager {
    /// The manager's internet address, as typed.
    pub address: String,
    /// The mask, as typed.
    pub mask: String,
    /// The community (`*TRAPV1`) or the SNMP v3 user.
    pub name: String,
    /// Translate the community to ASCII.
    pub ascii: bool,
    /// The message type.
    pub kind: TrapKind,
}

/// `LCLTRPMGR`: the trap manager on this system.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalTrapManager {
    /// Start it with the agent.
    pub start: bool,
    /// Forward the traps it receives to `TRPMGR`'s managers.
    pub forward: bool,
    /// The SNMP v3 user it receives as; `None` for `*NONE`.
    pub user: Option<String>,
    /// The address informs are sent to it at; `None` for `*NONE`.
    pub inform_address: Option<String>,
}

/// `ADLINF`'s values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddInfo {
    /// `*ASPNBR`: an ASP's number in its storage description.
    AspNbr,
    /// `*SYSD`: the system description in the host resources' text.
    Sysd,
}

impl AddInfo {
    /// The command's value.
    #[must_use]
    pub fn keyword(self) -> &'static str {
        match self {
            Self::AspNbr => "*ASPNBR",
            Self::Sysd => "*SYSD",
        }
    }

    /// From the command's value or its mapped number.
    #[must_use]
    pub fn parse(v: &str) -> Option<Self> {
        match v.trim().to_ascii_uppercase().as_str() {
            "*ASPNBR" | "1" => Some(Self::AspNbr),
            "*SYSD" | "2" => Some(Self::Sysd),
            _ => None,
        }
    }
}

/// The attributes.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // one per yes-or-no parameter
pub struct Attributes {
    /// `SYSD`.
    pub sysd: Description,
    /// `SYSCONTACT`.
    pub contact: Contact,
    /// `SYSLOC`.
    pub location: Contact,
    /// `SNDAUTTRP`.
    pub auth_traps: bool,
    /// `AUTOSTART`: the agent starts with TCP/IP.
    pub autostart: bool,
    /// `OBJACC`: what a community with `*SNMPATR` allows.
    pub access: Access,
    /// `LOGSET`.
    pub log_set: bool,
    /// `LOGGET`.
    pub log_get: bool,
    /// `LOGTRP`.
    pub log_trap: bool,
    /// `TRPMGR`; empty for `*NONE`.
    pub trap_managers: Vec<TrapManager>,
    /// `LCLTRPMGR`.
    pub local_trap_manager: LocalTrapManager,
    /// `ALWSNMP v3`.
    pub v3: V3Mode,
    /// `DFTTIMEOUT`, seconds.
    pub default_timeout: u16,
    /// `MAXTIMEOUT`, seconds.
    pub max_timeout: u16,
    /// `SNMPENGID`; `None` for `*SYSGEN`.
    pub engine_id: Option<Vec<u8>>,
    /// `SNMPENGB`.
    pub engine_boots: u32,
    /// `BLKSIZE`: the storage pools' and disk units' allocation units in
    /// the host resources' storage table, bytes; 0 for `*DFT`.
    pub block_size: (u32, u32),
    /// `ADLINF`; empty for `*DFT`.
    pub additional: Vec<AddInfo>,
    /// `STCTIMITV`, seconds.
    pub stats_interval: u16,
    /// `ALWDUPID` (V7R1M0's; V7R5M0 keeps it, not prompted).
    pub allow_dup_ids: bool,
    /// Counted at each change of the configuration, so a running agent
    /// sees that it must read it again (not a parameter).
    pub change: u64,
}

impl Default for Attributes {
    /// As shipped (the primary's values, oracle README).
    fn default() -> Self {
        Self {
            sysd: Description::None,
            contact: Contact::None,
            location: Contact::None,
            auth_traps: true,
            autostart: false,
            access: Access::Read,
            log_set: false,
            log_get: false,
            log_trap: false,
            trap_managers: Vec::new(),
            local_trap_manager: LocalTrapManager::default(),
            v3: V3Mode::No,
            default_timeout: DEFAULT_TIMEOUT,
            max_timeout: MAX_TIMEOUT,
            engine_id: None,
            engine_boots: 0,
            block_size: (0, 0),
            additional: Vec::new(),
            stats_interval: STATS_INTERVAL,
            allow_dup_ids: false,
            change: 0,
        }
    }
}

/// `DFTTIMEOUT(*DFT)`.
pub const DEFAULT_TIMEOUT: u16 = 5;
/// `MAXTIMEOUT(*DFT)`.
pub const MAX_TIMEOUT: u16 = 60;
/// `STCTIMITV(*DFT)`.
pub const STATS_INTERVAL: u16 = 30;
/// The most engine boots (RFC 3414 §2.2.2).
pub const MAX_BOOTS: u32 = 2_147_483_647;

/// The block sizes `BLKSIZE` allows for storage pools and disk units.
pub const POOL_BLOCKS: &[u32] = &[
    4096, 8192, 16384, 32768, 65536, 131_072, 262_144, 524_288, 1_048_576,
];
/// The block sizes `BLKSIZE` allows for disk units.
pub const DISK_BLOCKS: &[u32] = &[1024, 2048, 4096, 8192, 16384, 32768];

/// A quoted CL string.
pub(super) fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn yes(b: bool) -> &'static str {
    if b { "*YES" } else { "*NO" }
}

impl Attributes {
    /// The checks `CHGSNMPA` makes across parameters, after each value
    /// is set: text, the trap managers, the timeouts, the local trap
    /// manager's user against `users`.
    ///
    /// # Errors
    /// The first refusal.
    pub fn validate(&self, users: &[&str]) -> Result<(), Refusal> {
        if let Description::Text(t) = &self.sysd {
            check::display_text("SYSD", t)?;
        }
        if let Contact::Text(t) = &self.contact {
            check::display_text("SYSCONTACT", t)?;
        }
        if let Contact::Text(t) = &self.location {
            check::display_text("SYSLOC", t)?;
        }
        if self.default_timeout > self.max_timeout {
            return Err(Refusal::new(
                check::TIMEOUT_NOT_VALID,
                &[
                    &self.default_timeout.to_string(),
                    &self.max_timeout.to_string(),
                ],
            ));
        }
        if self.trap_managers.len() > MAX_ADDRESSES {
            return Err(Refusal::parm("TRPMGR", reason::TWICE));
        }
        let mut seen = Vec::new();
        for t in &self.trap_managers {
            let a = check::address(&t.address)?;
            let m = check::mask(a, &t.mask)?;
            if t.kind.v3() {
                check::user_name("TRPMGR", &t.name)?;
                if !users.contains(&t.name.as_str()) {
                    return Err(Refusal::parm("TRPMGR", reason::NO_SUCH_USER));
                }
            } else {
                check::community(&t.name, t.ascii)?;
            }
            let key = (a, m, t.name.clone());
            if seen.contains(&key) {
                return Err(Refusal::new(check::TRPMGR_TWICE, &["", "", &t.address]));
            }
            seen.push(key);
        }
        let l = &self.local_trap_manager;
        if let Some(u) = &l.user {
            check::user_name("LCLTRPMGR", u)?;
            if !users.contains(&u.as_str()) {
                return Err(Refusal::parm("LCLTRPMGR", reason::NO_SUCH_USER));
            }
        }
        if let Some(a) = &l.inform_address {
            check::address(a)?;
        }
        if let Some(id) = &self.engine_id
            && !(5..=32).contains(&id.len())
        {
            return Err(Refusal::parm("SNMPENGID", reason::ENGINE_ID));
        }
        Ok(())
    }

    /// The values in keyword form, as `CHGSNMPA`'s prompt override
    /// (`QTOSCATP`) gives them.
    #[must_use]
    pub fn keyword_form(&self) -> String {
        let mut s = String::new();
        let text = |d: Option<&str>, special: &str| match d {
            Some(t) if !t.is_empty() => quote(t),
            Some(_) => "*NONE".to_string(),
            None => special.to_string(),
        };
        let sysd = match &self.sysd {
            Description::None => text(Some(""), ""),
            Description::SysGen => text(None, "*SYSGEN"),
            Description::Text(t) => text(Some(t), ""),
        };
        let contact = |c: &Contact| match c {
            Contact::None => text(Some(""), ""),
            Contact::CntInf => text(None, "*CNTINF"),
            Contact::Text(t) => text(Some(t), ""),
        };
        let _ = write!(
            s,
            "SYSD({sysd}) SYSCONTACT({}) SYSLOC({}) SNDAUTTRP({}) AUTOSTART({}) OBJACC({}) \
             LOGSET({}) LOGGET({}) LOGTRP({})",
            contact(&self.contact),
            contact(&self.location),
            yes(self.auth_traps),
            yes(self.autostart),
            self.access.keyword(),
            yes(self.log_set),
            yes(self.log_get),
            yes(self.log_trap),
        );
        if self.trap_managers.is_empty() {
            s.push_str(" TRPMGR(*NONE)");
        } else {
            s.push_str(" TRPMGR(");
            for (i, t) in self.trap_managers.iter().enumerate() {
                if i > 0 {
                    s.push(' ');
                }
                let _ = write!(
                    s,
                    "({} {} {} {} {})",
                    quote(&t.address),
                    quote(&t.mask),
                    quote(&t.name),
                    yes(t.ascii),
                    t.kind.keyword()
                );
            }
            s.push(')');
        }
        let l = &self.local_trap_manager;
        let _ = write!(
            s,
            " LCLTRPMGR({} {} {} {})",
            yes(l.start),
            yes(l.forward),
            l.user.as_deref().map_or("*NONE".to_string(), quote),
            l.inform_address
                .as_deref()
                .map_or("*NONE".to_string(), quote),
        );
        let _ = write!(
            s,
            " ALWSNMP v3({}) DFTTIMEOUT({}) MAXTIMEOUT({})",
            self.v3.keyword(),
            self.default_timeout,
            self.max_timeout
        );
        if let Some(id) = &self.engine_id {
            let _ = write!(s, " SNMPENGID({})", check::to_hex(id));
        }
        let blk = |n: u32| {
            if n == 0 {
                "*DFT".to_string()
            } else {
                n.to_string()
            }
        };
        let _ = write!(
            s,
            " SNMPENGB({}) BLKSIZE({} {})",
            self.engine_boots,
            blk(self.block_size.0),
            blk(self.block_size.1)
        );
        if self.additional.is_empty() {
            s.push_str(" ADLINF(*DFT)");
        } else {
            let v: Vec<&str> = self.additional.iter().map(|a| a.keyword()).collect();
            let _ = write!(s, " ADLINF({})", v.join(" "));
        }
        let _ = write!(
            s,
            " STCTIMITV({}) ALWDUPID({})",
            self.stats_interval,
            yes(self.allow_dup_ids)
        );
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_values_are_the_primarys() {
        let a = Attributes::default();
        let f = a.keyword_form();
        for want in [
            "SYSD(*NONE)",
            "SYSCONTACT(*NONE)",
            "SYSLOC(*NONE)",
            "SNDAUTTRP(*YES)",
            "AUTOSTART(*NO)",
            "OBJACC(*READ)",
            "LOGSET(*NO)",
            "LOGGET(*NO)",
            "LOGTRP(*NO)",
            "TRPMGR(*NONE)",
            "LCLTRPMGR(*NO *NO *NONE *NONE)",
            "ALWSNMP v3(*NO)",
            "DFTTIMEOUT(5)",
            "MAXTIMEOUT(60)",
            "SNMPENGB(0)",
            "STCTIMITV(30)",
            "ALWDUPID(*NO)",
        ] {
            assert!(f.contains(want), "{want}: {f}");
        }
        assert!(a.validate(&[]).is_ok());
    }

    #[test]
    fn cross_checks() {
        let mut a = Attributes {
            default_timeout: 61,
            ..Attributes::default()
        };
        assert_eq!(a.validate(&[]).unwrap_err().id, check::TIMEOUT_NOT_VALID);
        a.default_timeout = 5;
        let t = TrapManager {
            address: "10.0.0.9".into(),
            mask: "255.255.255.255".into(),
            name: "traps".into(),
            ascii: true,
            kind: TrapKind::TrapV1,
        };
        a.trap_managers = vec![t.clone(), t.clone()];
        assert_eq!(a.validate(&[]).unwrap_err().id, check::TRPMGR_TWICE);
        a.trap_managers = vec![TrapManager {
            kind: TrapKind::InformV3,
            ..t
        }];
        assert_eq!(
            a.validate(&[]).unwrap_err(),
            Refusal::parm("TRPMGR", reason::NO_SUCH_USER)
        );
        assert!(a.validate(&["traps"]).is_ok());
        let f = a.keyword_form();
        assert!(
            f.contains("TRPMGR(('10.0.0.9' '255.255.255.255' 'traps' *YES *INFORMV3))"),
            "{f}"
        );
    }
}
