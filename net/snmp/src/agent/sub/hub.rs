// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The agent's side: the subagent connected now, its subtrees, and a
//! [`Remote`] per subtree that asks it and waits at most its timeout.
//! One subagent at a time; a new one replaces the old.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use super::{Duplex, SubError, SubMsg, recv, send};
use crate::mib::{Remote, RemoteError};
use crate::oid::Oid;
use crate::value::{Value, VarBind};

/// An answer as the reader hands it to the waiting request.
type Reply = Result<Vec<VarBind>, String>;

/// One connected subagent.
pub struct Conn {
    writer: Mutex<Box<dyn Duplex>>,
    pending: Mutex<HashMap<u32, Sender<Reply>>>,
    next: AtomicU32,
    timeout: Duration,
    alive: AtomicBool,
}

impl Conn {
    fn call(&self, make: impl FnOnce(u32) -> SubMsg) -> Result<Vec<VarBind>, RemoteError> {
        if !self.alive.load(Ordering::Acquire) {
            return Err(RemoteError::Gone);
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        if let Ok(mut p) = self.pending.lock() {
            p.insert(id, tx);
        }
        let sent = self
            .writer
            .lock()
            .map_err(|_| RemoteError::Gone)
            .and_then(|mut w| send(&mut **w, &make(id)).map_err(|_| RemoteError::Gone));
        if let Err(e) = sent {
            self.forget(id);
            return Err(e);
        }
        match rx.recv_timeout(self.timeout) {
            Ok(Ok(b)) => Ok(b),
            Ok(Err(why)) => Err(RemoteError::Failed(why)),
            Err(RecvTimeoutError::Timeout) => {
                self.forget(id);
                Err(RemoteError::Timeout)
            }
            Err(RecvTimeoutError::Disconnected) => Err(RemoteError::Gone),
        }
    }

    fn forget(&self, id: u32) {
        if let Ok(mut p) = self.pending.lock() {
            p.remove(&id);
        }
    }

    fn deliver(&self, id: u32, r: Reply) {
        let tx = self.pending.lock().ok().and_then(|mut p| p.remove(&id));
        if let Some(tx) = tx {
            let _ = tx.send(r);
        } else {
            tracing::debug!(id, "a subagent answer came after its timeout");
        }
    }

    fn close(&self) {
        self.alive.store(false, Ordering::Release);
        if let Ok(mut p) = self.pending.lock() {
            p.clear();
        }
        if let Ok(w) = self.writer.lock() {
            let _ = w.shutdown();
        }
    }
}

#[derive(Default)]
struct Current {
    conn: Option<Arc<Conn>>,
    roots: Vec<Oid>,
}

/// Where subagents register.
pub struct Hub {
    current: Mutex<Current>,
    generation: AtomicU64,
    default_timeout: AtomicU32,
    max_timeout: AtomicU32,
}

impl Hub {
    /// A hub granting `default` seconds to a subagent that asks none, at
    /// most `max` (`DFTTIMEOUT`, `MAXTIMEOUT`).
    #[must_use]
    pub fn new(default: u32, max: u32) -> Arc<Self> {
        Arc::new(Self {
            current: Mutex::new(Current::default()),
            generation: AtomicU64::new(0),
            default_timeout: AtomicU32::new(default),
            max_timeout: AtomicU32::new(max),
        })
    }

    /// New timeouts (`CHGSNMPA`), for the next registration.
    pub fn set_timeouts(&self, default: u32, max: u32) {
        self.default_timeout.store(default, Ordering::Relaxed);
        self.max_timeout.store(max, Ordering::Relaxed);
    }

    /// Moves on at each registration and disconnection.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// The subtrees registered now, each with its remote.
    #[must_use]
    pub fn remotes(&self) -> Vec<(Oid, Box<dyn Remote>)> {
        let Ok(c) = self.current.lock() else {
            return Vec::new();
        };
        let Some(conn) = &c.conn else {
            return Vec::new();
        };
        c.roots
            .iter()
            .map(|r| {
                let remote: Box<dyn Remote> = Box::new(SubRemote {
                    conn: Arc::clone(conn),
                    root: r.clone(),
                });
                (r.clone(), remote)
            })
            .collect()
    }

    /// Whether a subagent is connected.
    #[must_use]
    pub fn connected(&self) -> bool {
        self.current.lock().is_ok_and(|c| c.conn.is_some())
    }

    /// The timeout granted for `asked` seconds.
    fn grant(&self, asked: u32) -> u32 {
        let max = self.max_timeout.load(Ordering::Relaxed).max(1);
        if asked == 0 {
            self.default_timeout.load(Ordering::Relaxed).clamp(1, max)
        } else {
            asked.min(max)
        }
    }

    /// Take a subagent on `stream`: read its registration, answer it,
    /// and read its answers on a thread from then on.
    ///
    /// # Errors
    /// [`SubError`] when it does not register.
    pub fn accept(self: &Arc<Self>, mut stream: impl Duplex) -> Result<(), SubError> {
        let mut reader = stream.reader()?;
        let (asked, roots) = match recv(&mut *reader)? {
            Some(SubMsg::Register { timeout, roots }) => (timeout, roots),
            Some(other) => {
                let why = format!("expected a registration, got {other:?}");
                let _ = send(&mut stream, &SubMsg::Refused { why: why.clone() });
                return Err(SubError::Frame(why));
            }
            None => return Err(SubError::Frame("closed before registering".into())),
        };
        if roots.is_empty() || roots.iter().any(|r| r.len() < 2) {
            let why = "no subtree, or a subtree too short".to_string();
            send(&mut stream, &SubMsg::Refused { why: why.clone() })?;
            return Err(SubError::Refused(why));
        }
        let timeout = self.grant(asked);
        send(&mut stream, &SubMsg::Registered { timeout })?;
        let conn = Arc::new(Conn {
            writer: Mutex::new(Box::new(stream)),
            pending: Mutex::new(HashMap::new()),
            next: AtomicU32::new(1),
            timeout: Duration::from_secs(u64::from(timeout)),
            alive: AtomicBool::new(true),
        });
        if let Ok(mut c) = self.current.lock() {
            if let Some(old) = c.conn.take() {
                old.close();
            }
            c.conn = Some(Arc::clone(&conn));
            c.roots = roots;
        }
        self.generation.fetch_add(1, Ordering::AcqRel);
        let hub: Weak<Self> = Arc::downgrade(self);
        std::thread::spawn(move || read_answers(&mut *reader, &conn, &hub));
        Ok(())
    }

    /// Let the subagent go (the agent is ending).
    pub fn disconnect(&self) {
        let conn = self.current.lock().ok().and_then(|c| c.conn.clone());
        if let Some(c) = conn {
            self.gone(&c);
        }
    }

    fn gone(&self, conn: &Arc<Conn>) {
        conn.close();
        let mut changed = false;
        if let Ok(mut c) = self.current.lock()
            && c.conn.as_ref().is_some_and(|x| Arc::ptr_eq(x, conn))
        {
            c.conn = None;
            c.roots.clear();
            changed = true;
        }
        if changed {
            self.generation.fetch_add(1, Ordering::AcqRel);
        }
    }
}

fn read_answers(r: &mut dyn std::io::Read, conn: &Arc<Conn>, hub: &Weak<Hub>) {
    loop {
        match recv(r) {
            Ok(Some(SubMsg::Answer { id, binds })) => conn.deliver(id, Ok(binds)),
            Ok(Some(SubMsg::Failed { id, why })) => conn.deliver(id, Err(why)),
            Ok(Some(other)) => tracing::warn!("the subagent sent {other:?}"),
            Ok(None) => break,
            Err(e) => {
                tracing::warn!("subagent channel: {e}");
                break;
            }
        }
    }
    match hub.upgrade() {
        Some(h) => h.gone(conn),
        None => conn.close(),
    }
}

/// A subtree the subagent registered.
pub struct SubRemote {
    conn: Arc<Conn>,
    root: Oid,
}

impl Remote for SubRemote {
    fn get(&self, oid: &Oid) -> Result<Value, RemoteError> {
        let b = self.conn.call(|id| SubMsg::Get {
            id,
            oid: oid.clone(),
        })?;
        match b.into_iter().next() {
            Some(vb) if &vb.oid == oid => Ok(vb.value),
            _ => Err(RemoteError::Failed(
                "the answer names another object".into(),
            )),
        }
    }

    fn next(&self, oid: &Oid) -> Result<Option<VarBind>, RemoteError> {
        let b = self.conn.call(|id| SubMsg::Next {
            id,
            root: self.root.clone(),
            oid: oid.clone(),
        })?;
        Ok(b.into_iter().next())
    }
}
