// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The connection trace (`TRCCNN`): named trace tables, each holding
//! the IP packets of every link that pass its `TCPDTA` filter
//! (`TRCTYPE(*IP)`, `*IPV4`, `*IPV6`) and the plain data of TLS
//! sessions the system's TLS stack runs (`*SSL`), up to `SIZE` bytes,
//! wrapping or stopping when full (`TRCFULL`). `SET(*ON)` starts a
//! table, `*OFF` ends it and writes it, `*END` ends it and discards it.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::filter::Filter;
use super::msg;
use crate::cmntrc::frame;
use crate::msg::Msg;

/// `TRCTYPE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrcType {
    /// `*IP`: IPv4 and IPv6.
    Ip,
    /// `*IPV4`.
    Ip4,
    /// `*IPV6`.
    Ip6,
    /// `*SSL`: the plain data of the system's TLS sessions.
    Ssl,
}

impl TrcType {
    /// From the special value or the letter it maps to.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_uppercase().as_str() {
            "*IP" | "I" => TrcType::Ip,
            "*IPV4" | "4" => TrcType::Ip4,
            "*IPV6" | "6" => TrcType::Ip6,
            "*SSL" | "S" => TrcType::Ssl,
            _ => return None,
        })
    }

    /// The special value.
    pub fn name(self) -> &'static str {
        match self {
            TrcType::Ip => "*IP",
            TrcType::Ip4 => "*IPV4",
            TrcType::Ip6 => "*IPV6",
            TrcType::Ssl => "*SSL",
        }
    }
}

/// What a record holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A frame of a link.
    Frame {
        /// The kernel link (`eth0`).
        link: String,
    },
    /// Plain data of a TLS session.
    Tls {
        /// The job that ran the session (`number/user/name`).
        job: String,
        /// This system's address and port.
        local: String,
        /// The peer's address and port.
        remote: String,
    },
}

/// One record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rec {
    /// Microseconds since the epoch.
    pub time: u64,
    /// Sent by this system, else received.
    pub sent: bool,
    /// The length seen (frame on the wire, or the TLS record's data).
    pub len: u32,
    /// What it is.
    pub kind: Kind,
    /// The bytes kept.
    pub data: Vec<u8>,
}

impl Rec {
    /// The storage a record takes against `SIZE`.
    pub fn size(&self) -> u64 {
        32 + self.data.len() as u64
    }
}

/// Where a table is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Collecting.
    Active,
    /// Full with `TRCFULL(*STOPTRC)`.
    Stopped,
    /// The capture failed.
    Failed,
}

/// A trace table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    /// `TRCTBL`.
    pub name: String,
    /// `TRCTYPE`.
    pub types: Vec<TrcType>,
    /// `TRCFULL(*WRAP)`.
    pub wrap: bool,
    /// `SIZE` in bytes.
    pub size: u64,
    /// `TCPDTA`.
    pub filter: Filter,
    /// The profile that started it.
    pub user: String,
    /// The job that started it.
    pub job: String,
    /// Started, microseconds since the epoch.
    pub started: u64,
    /// Ended or stopped.
    pub ended: Option<u64>,
    /// Its status.
    pub status: Status,
    /// Why the capture failed.
    pub failure: Option<String>,
    /// The records, oldest first.
    pub records: VecDeque<Rec>,
    /// Records numbered so far.
    pub numbered: u64,
    /// Storage the records take.
    pub used: u64,
    /// Records the filter dropped.
    pub dropped: u64,
}

impl Table {
    /// A new, active table.
    #[allow(clippy::too_many_arguments)] // the command's parameters
    pub fn new(
        name: &str,
        types: Vec<TrcType>,
        wrap: bool,
        size: u64,
        filter: Filter,
        user: &str,
        job: &str,
        started: u64,
    ) -> Self {
        Self {
            name: name.to_ascii_uppercase(),
            types,
            wrap,
            size,
            filter,
            user: user.to_string(),
            job: job.to_string(),
            started,
            ended: None,
            status: Status::Active,
            failure: None,
            records: VecDeque::new(),
            numbered: 0,
            used: 0,
            dropped: 0,
        }
    }

    /// Whether frames of IP `version` (4 or 6) are wanted.
    pub fn wants_ip(&self, version: u8) -> bool {
        self.types.iter().any(|t| {
            matches!(
                (t, version),
                (TrcType::Ip, _) | (TrcType::Ip4, 4) | (TrcType::Ip6, 6)
            )
        })
    }

    /// Whether frames are wanted at all.
    pub fn wants_frames(&self) -> bool {
        self.types.iter().any(|t| *t != TrcType::Ssl)
    }

    /// Whether TLS data is wanted.
    pub fn wants_tls(&self) -> bool {
        self.types.contains(&TrcType::Ssl)
    }

    fn push(&mut self, r: Rec) -> bool {
        if self.status != Status::Active {
            return false;
        }
        let need = r.size();
        while self.used + need > self.size {
            if !self.wrap || self.records.is_empty() {
                self.status = Status::Stopped;
                self.ended = Some(r.time);
                return false;
            }
            if let Some(old) = self.records.pop_front() {
                self.used -= old.size();
            }
        }
        self.used += need;
        self.numbered += 1;
        self.records.push_back(r);
        true
    }

    /// A frame seen on `ifname` (its line description `line`, when it has
    /// one) at `time`. Returns `false` once the table no longer collects.
    pub fn frame(
        &mut self,
        time: u64,
        sent: bool,
        ifname: &str,
        lind: Option<&str>,
        bytes: &[u8],
        len: u32,
    ) -> bool {
        if self.status != Status::Active {
            return false;
        }
        let version = match frame::parse(bytes).map(|f| f.ethertype) {
            Some(frame::ETH_IP | frame::ETH_ARP) => 4,
            Some(frame::ETH_IPV6) => 6,
            _ => 0,
        };
        if version == 0 || !self.wants_ip(version) || !self.filter.keeps(bytes, sent, lind) {
            self.dropped += 1;
            return true;
        }
        self.push(Rec {
            time,
            sent,
            len,
            kind: Kind::Frame {
                link: ifname.to_string(),
            },
            data: bytes.to_vec(),
        })
    }

    /// Plain data a TLS session sent or received. Only the ports and
    /// addresses of `TCPDTA` apply.
    #[allow(clippy::too_many_arguments)] // one record's fields
    pub fn tls(
        &mut self,
        time: u64,
        sent: bool,
        job: &str,
        local: std::net::SocketAddr,
        remote: std::net::SocketAddr,
        data: &[u8],
    ) -> bool {
        if self.status != Status::Active || !self.wants_tls() {
            return self.status == Status::Active;
        }
        let f = &self.filter;
        let within = |r: Option<(u16, u16)>, p: u16| r.is_none_or(|(a, b)| (a..=b).contains(&p));
        let keep = f.protocol.is_none_or(|p| p == super::filter::Protocol::Tcp)
            && f.local.is_none_or(|a| a == local.ip())
            && f.remote.is_none_or(|a| a == remote.ip())
            && within(f.local_port, local.port())
            && within(f.remote_port, remote.port());
        if !keep {
            self.dropped += 1;
            return true;
        }
        self.push(Rec {
            time,
            sent,
            len: u32::try_from(data.len()).unwrap_or(u32::MAX),
            kind: Kind::Tls {
                job: job.to_string(),
                local: local.to_string(),
                remote: remote.to_string(),
            },
            data: data.to_vec(),
        })
    }

    /// The number of the first record kept.
    pub fn first_number(&self) -> u64 {
        self.numbered - self.records.len() as u64 + 1
    }
}

/// A table and the flag that stops its capture.
#[derive(Clone, Debug)]
pub struct Entry {
    /// The table.
    pub table: Arc<Mutex<Table>>,
    /// Set to end the capture.
    pub stop: Arc<AtomicBool>,
}

impl Entry {
    /// The table, locked.
    pub fn lock(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The system's connection traces.
#[derive(Debug, Default)]
pub struct Registry {
    entries: Vec<(Entry, bool)>,
    generated: u32,
}

impl Registry {
    /// The table named `name`; `*GEN` is the last one started with a
    /// generated name.
    pub fn get(&self, name: &str) -> Option<&Entry> {
        let n = name.trim().to_ascii_uppercase();
        if n == "*GEN" || n.is_empty() {
            return self.entries.iter().rev().find(|(_, g)| *g).map(|(e, _)| e);
        }
        self.entries
            .iter()
            .find(|(e, _)| e.lock().name == n)
            .map(|(e, _)| e)
    }

    /// Every table, in start order.
    pub fn all(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().map(|(e, _)| e)
    }

    /// Whether any table wants TLS data.
    pub fn wants_tls(&self) -> bool {
        self.all()
            .any(|e| e.lock().status == Status::Active && e.lock().wants_tls())
    }

    /// The name `*GEN` makes: `QTRCCNN` and a sequence number.
    fn generate(&mut self) -> String {
        loop {
            self.generated += 1;
            let n = format!("QTRCCNN{:03}", self.generated % 1000);
            if !self.entries.iter().any(|(e, _)| e.lock().name == n) {
                return n;
            }
        }
    }

    /// `SET(*ON)`: a new active table (its name generated for `*GEN`).
    pub fn start(&mut self, mut t: Table) -> Result<(Entry, Msg), Msg> {
        let generated = t.name == "*GEN" || t.name.is_empty();
        if generated {
            t.name = self.generate();
        } else if self.entries.iter().any(|(e, _)| e.lock().name == t.name) {
            return Err(msg::cnn_exists(&t.name));
        }
        let done = msg::cnn_started(&t.name);
        let e = Entry {
            table: Arc::new(Mutex::new(t)),
            stop: Arc::new(AtomicBool::new(false)),
        };
        self.entries.push((e.clone(), generated));
        Ok((e, done))
    }

    /// `SET(*OFF)` and `SET(*END)`: the table taken out, its capture
    /// stopped, ended at `now` unless it stopped before.
    pub fn take(&mut self, name: &str, now: u64) -> Result<Table, Msg> {
        let e = self
            .get(name)
            .cloned()
            .ok_or_else(|| msg::cnn_not_found(name.trim()))?;
        e.stop.store(true, Ordering::SeqCst);
        self.entries
            .retain(|(x, _)| !Arc::ptr_eq(&x.table, &e.table));
        let mut t = e.lock().clone();
        if t.ended.is_none() {
            t.ended = Some(now);
        }
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::filter::tests::ipv4;

    pub(crate) fn table(types: Vec<TrcType>, size: u64, wrap: bool) -> Table {
        Table::new(
            "*GEN",
            types,
            wrap,
            size,
            Filter::default(),
            "QSECOFR",
            "000123/QSECOFR/QPADEV0001",
            1_700_000_000_000_000,
        )
    }

    #[test]
    fn types_select_frames() {
        let f = ipv4(1, [10, 0, 0, 1], 0, [10, 0, 0, 2], 0);
        let mut t = table(vec![TrcType::Ip6], 1 << 20, true);
        t.frame(1, true, "eth0", None, &f, 42);
        assert!(t.records.is_empty());
        assert_eq!(t.dropped, 1);
        let mut t = table(vec![TrcType::Ip4], 1 << 20, true);
        t.frame(1, true, "eth0", None, &f, 42);
        assert_eq!(t.records.len(), 1);
        assert_eq!(
            t.records[0].kind,
            Kind::Frame {
                link: "eth0".into()
            }
        );
        let mut t = table(vec![TrcType::Ssl], 1 << 20, true);
        assert!(!t.wants_frames());
        t.frame(1, true, "eth0", None, &f, 42);
        assert!(t.records.is_empty());
    }

    #[test]
    fn wraps_and_stops() {
        let f = vec![0u8; 14];
        let mut ip = f.clone();
        ip[12] = 0x08;
        let mut t = table(vec![TrcType::Ip], 100, true);
        for i in 0..5 {
            t.frame(i, true, "lo", None, &ip, 14);
        }
        assert_eq!(t.records.len(), 2);
        assert_eq!(t.first_number(), 4);
        let mut t = table(vec![TrcType::Ip], 100, false);
        let mut n = 0;
        while t.frame(n, true, "lo", None, &ip, 14) {
            n += 1;
        }
        assert_eq!(t.status, Status::Stopped);
        assert_eq!(t.records.len(), 2);
    }

    #[test]
    fn tls_records_filtered_by_port() {
        let mut t = table(vec![TrcType::Ssl], 1 << 20, true);
        t.filter = Filter::parse_text("*TCP (990)").unwrap();
        let l = "10.0.0.1:990".parse().unwrap();
        let r = "10.0.0.2:50000".parse().unwrap();
        t.tls(5, false, "1/QTCP/QTFTP", l, r, b"USER x\r\n");
        t.tls(6, false, "1/QTCP/QTFTP", r, l, b"no");
        assert_eq!(t.records.len(), 1);
        assert_eq!(t.records[0].data, b"USER x\r\n");
    }

    #[test]
    fn registry_names_and_takes() {
        let mut r = Registry::default();
        let (_, m) = r.start(table(vec![TrcType::Ip], 1000, true)).unwrap();
        assert_eq!(m.id, "CPC3901");
        assert!(m.text.contains("QTRCCNN001"));
        let mut named = table(vec![TrcType::Ssl], 1000, true);
        named.name = "MYTRACE".into();
        r.start(named.clone()).unwrap();
        assert!(r.wants_tls());
        assert_eq!(r.start(named).unwrap_err().id, "CPF39C0");
        assert_eq!(r.get("*GEN").unwrap().lock().name, "QTRCCNN001");
        let t = r.take("mytrace", 9).unwrap();
        assert_eq!(t.ended, Some(9));
        assert!(!r.wants_tls());
        assert_eq!(r.take("MYTRACE", 9).unwrap_err().id, "CPF39C1");
        assert_eq!(r.take("*GEN", 10).unwrap().name, "QTRCCNN001");
        assert_eq!(r.take("*GEN", 10).unwrap_err().id, "CPF39C1");
    }
}
