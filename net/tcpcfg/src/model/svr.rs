// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Servers: each standard server's attributes ([`ServerAttrs`]: the
//! `AUTOSTART` its `CHGxxxA` command sets and a bag of keyword values
//! the server's own code defines), and the user-defined servers of
//! `ADDTCPSVR`/`CHGTCPSVR`/`RMVTCPSVR` (`QATOCSTART`). `STRTCP
//! STRSVR(*YES)` starts every server whose autostart is on.

use crate::addr::bad;
use crate::error::{Error, Result};
use crate::msg;

/// The standard servers and whether a new system starts each with
/// TCP/IP. `*FTP` is off, unlike IBM i (docs/SECURITY.md 12.8); a
/// system installed before keeps the value its `QATOCSTART` holds.
pub const STANDARD: &[(&str, bool)] = &[
    ("*TELNET", true),
    ("*FTP", false),
    ("*SMTP", false),
    ("*LPD", false),
    ("*HTTP", false),
    ("*SNMP", false),
    ("*ROUTED", false),
    ("*BOOTP", false),
    ("*TFTP", false),
    ("*REXEC", false),
    ("*DHCP", false),
    ("*DNS", false),
    ("*POP", false),
    ("*DDM", false),
    ("*NTP", false),
    ("*SSHD", false),
    ("*HOSTSVR", false),
    ("*QAP", false),
    ("*QSI", true),
    ("*NETSVR", false),
    ("*DIRSRV", false),
];

/// One server's attributes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerAttrs {
    /// `*TELNET`, `*FTP`, ...
    pub server: String,
    /// Started by `STRTCP`.
    pub autostart: bool,
    /// The server's own attributes: `(keyword, value)`, in order.
    pub bag: Vec<(String, String)>,
}

impl ServerAttrs {
    /// A value from the bag.
    pub fn get(&self, kwd: &str) -> Option<&str> {
        self.bag
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(kwd))
            .map(|(_, v)| v.as_str())
    }

    /// Set a bag value (replacing one already there).
    pub fn set(&mut self, kwd: &str, value: &str) {
        let k = kwd.to_ascii_uppercase();
        if let Some(slot) = self.bag.iter_mut().find(|(x, _)| *x == k) {
            slot.1 = value.to_string();
        } else {
            self.bag.push((k, value.to_string()));
        }
    }
}

/// A user-defined server (`ADDTCPSVR`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserServer {
    /// `SVRSPCVAL`.
    pub special: String,
    /// `PGM` as `(name, library)`.
    pub pgm: (String, String),
    /// `SVRNAME`.
    pub name: String,
    /// `SVRTYPE`.
    pub kind: String,
    /// `AUTOSTART`.
    pub autostart: bool,
    /// `TEXT`.
    pub text: String,
}

/// Every server's attributes and the user-defined servers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Servers {
    /// The standard servers, in [`STANDARD`]'s order.
    pub attrs: Vec<ServerAttrs>,
    /// The user-defined ones.
    pub user: Vec<UserServer>,
}

impl Default for Servers {
    fn default() -> Self {
        Self {
            attrs: STANDARD
                .iter()
                .map(|(s, a)| ServerAttrs {
                    server: (*s).to_string(),
                    autostart: *a,
                    bag: Vec::new(),
                })
                .collect(),
            user: Vec::new(),
        }
    }
}

impl Servers {
    /// A standard server's attributes.
    pub fn get(&self, server: &str) -> Option<&ServerAttrs> {
        self.attrs
            .iter()
            .find(|a| a.server.eq_ignore_ascii_case(server))
    }

    /// A standard server's attributes, to change; added when a server
    /// agent names one the table does not know yet.
    pub fn get_mut(&mut self, server: &str) -> &mut ServerAttrs {
        let name = server.to_ascii_uppercase();
        if let Some(i) = self.attrs.iter().position(|a| a.server == name) {
            return &mut self.attrs[i];
        }
        self.attrs.push(ServerAttrs {
            server: name,
            autostart: false,
            bag: Vec::new(),
        });
        self.attrs.last_mut().expect("pushed")
    }

    /// The servers `STRTCP` starts: the standard ones with autostart
    /// on, then the user-defined ones.
    pub fn autostart(&self) -> Vec<String> {
        self.attrs
            .iter()
            .filter(|a| a.autostart)
            .map(|a| a.server.clone())
            .chain(
                self.user
                    .iter()
                    .filter(|u| u.autostart)
                    .map(|u| u.special.clone()),
            )
            .collect()
    }

    /// `ADDTCPSVR`.
    pub fn add_user(&mut self, s: UserServer) -> Result<()> {
        if !s.special.starts_with('*') || s.special.len() > 10 {
            return Err(bad("SVRSPCVAL", &s.special));
        }
        if self.get(&s.special).is_some()
            || self
                .user
                .iter()
                .any(|u| u.special.eq_ignore_ascii_case(&s.special))
        {
            return Err(Error::new(
                msg::EXISTS,
                format!("Server {} already exists.", s.special),
            ));
        }
        self.user.push(s);
        Ok(())
    }

    /// `CHGTCPSVR`: change a user-defined server in place.
    pub fn change_user(&mut self, special: &str, f: impl FnOnce(&mut UserServer)) -> Result<()> {
        let u = self
            .user
            .iter_mut()
            .find(|u| u.special.eq_ignore_ascii_case(special))
            .ok_or_else(|| not_defined(special))?;
        f(u);
        Ok(())
    }

    /// `CHGTCPSVR` of a standard server: only its `AUTOSTART`, and only
    /// for a server `CHGTCPSVR` owns (one without a `CHGxxxA` command of
    /// its own; the caller says which). Any other value given (`PGM`,
    /// `SVRNAME`, `SVRTYPE`, `TEXT`), as `(keyword, value)`, is refused
    /// with IBM's `TCP1626`: the server is not one `ADDTCPSVR` added.
    pub fn change_standard(
        &mut self,
        special: &str,
        autostart: Option<bool>,
        given: &[(&str, &str)],
    ) -> Result<()> {
        if let Some((k, _)) = given.first() {
            return Err(not_added(special, k));
        }
        let a = self
            .attrs
            .iter_mut()
            .find(|a| a.server.eq_ignore_ascii_case(special))
            .ok_or_else(|| not_defined(special))?;
        if let Some(on) = autostart {
            a.autostart = on;
        }
        Ok(())
    }

    /// `RMVTCPSVR`.
    pub fn remove_user(&mut self, special: &str) -> Result<UserServer> {
        let at = self
            .user
            .iter()
            .position(|u| u.special.eq_ignore_ascii_case(special))
            .ok_or_else(|| {
                Error::new(msg::NOT_FOUND, format!("Server {special} is not defined."))
            })?;
        Ok(self.user.remove(at))
    }
}

/// `TCP1623`: no server has the special value.
fn not_defined(special: &str) -> Error {
    Error::new(
        msg::SVR_NOT_DEFINED,
        format!("Server {special} is not defined."),
    )
}

/// `TCP1626`: a server `ADDTCPSVR` did not add; `kwd` is the value it
/// cannot take.
pub fn not_added(special: &str, kwd: &str) -> Error {
    Error::new(
        msg::SVR_NOT_ADDED,
        format!("Server {special} was not added with ADDTCPSVR; {kwd} cannot be changed."),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autostart_list() {
        let mut s = Servers::default();
        assert_eq!(
            s.autostart(),
            vec!["*TELNET".to_string(), "*QSI".to_string()]
        );
        s.get_mut("*ftp").autostart = true;
        assert!(s.autostart().contains(&"*FTP".to_string()));
        s.get_mut("*ftp").autostart = false;
        s.get_mut("*qsi").autostart = false;
        s.get_mut("*NEWSVR").set("port", "9999");
        assert_eq!(s.get("*NEWSVR").unwrap().get("PORT"), Some("9999"));
        s.add_user(UserServer {
            special: "*MYSVR".into(),
            pgm: ("MYPGM".into(), "QGPL".into()),
            name: "my server".into(),
            kind: "TEST".into(),
            autostart: true,
            text: String::new(),
        })
        .unwrap();
        assert_eq!(
            s.autostart(),
            vec!["*TELNET".to_string(), "*MYSVR".to_string()]
        );
        assert!(s.add_user(s.user[0].clone()).is_err());
        s.change_user("*mysvr", |u| u.autostart = false).unwrap();
        assert_eq!(s.autostart().len(), 1);
        s.remove_user("*MYSVR").unwrap();
        assert!(s.remove_user("*MYSVR").is_err());
    }

    #[test]
    fn standard_autostart() {
        let mut s = Servers::default();
        s.change_standard("*netsvr", Some(true), &[]).unwrap();
        assert!(s.autostart().contains(&"*NETSVR".to_string()));
        let e = s
            .change_standard("*NETSVR", Some(false), &[("PGM", "QGPL/X")])
            .unwrap_err();
        assert_eq!(e.msgid, msg::SVR_NOT_ADDED);
        assert!(s.get("*NETSVR").unwrap().autostart, "refused: unchanged");
        s.change_standard("*NETSVR", Some(false), &[]).unwrap();
        assert!(!s.autostart().contains(&"*NETSVR".to_string()));
        assert_eq!(
            s.change_standard("*NOPE", Some(true), &[])
                .unwrap_err()
                .msgid,
            msg::SVR_NOT_DEFINED
        );
        assert_eq!(
            s.change_user("*NOPE", |_| {}).unwrap_err().msgid,
            msg::SVR_NOT_DEFINED
        );
    }
}
