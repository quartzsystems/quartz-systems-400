// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The channel between the agent `QTMSNMP` and the subagent `QSNMPSA`
//! (docs/SNMP.md §4): QS/400's protocol over a stream (a Unix socket in
//! `/run/qs400/snmpsa.sock`, or [`pipe`] in memory).
//!
//! The subagent connects and registers its subtrees with the timeout it
//! wants (0: `DFTTIMEOUT`); the agent grants at most `MAXTIMEOUT` and
//! forwards requests below those subtrees: `get` an instance, `next`
//! the first instance in a subtree after an OID (which may be before
//! the subtree: the subagent answers from the subtree's start). The
//! subagent answers each by its ID; an answer later than the timeout is
//! dropped and the agent answers `genErr`.
//!
//! A frame is a 4-byte big-endian length and a BER body whose tag says
//! the message.

mod hub;
pub mod pipe;
mod serve;

use std::io::{self, Read, Write};

pub use hub::{Hub, SubRemote};
pub use serve::Subagent;

use crate::ber::smi::{read_varbinds, write_varbinds};
use crate::ber::{BerError, Reader, Writer, tag};
use crate::oid::Oid;
use crate::value::VarBind;

/// Where the agent listens for subagents.
pub const SOCKET: &str = "/run/qs400/snmpsa.sock";

/// The largest frame either side takes.
pub const MAX_FRAME: usize = 1 << 20;

/// Why the channel failed.
#[derive(Debug, thiserror::Error)]
pub enum SubError {
    /// The stream failed.
    #[error("the subagent channel failed: {0}")]
    Io(#[from] io::Error),
    /// A frame did not parse.
    #[error("the subagent channel sent a frame that is not valid: {0}")]
    Frame(String),
    /// The agent refused the registration.
    #[error("the agent refused the registration: {0}")]
    Refused(String),
}

impl From<BerError> for SubError {
    fn from(e: BerError) -> Self {
        Self::Frame(e.to_string())
    }
}

/// One message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubMsg {
    /// Subagent to agent: these subtrees, this timeout in seconds (0:
    /// the agent's default).
    Register {
        /// The timeout asked.
        timeout: u32,
        /// The subtrees.
        roots: Vec<Oid>,
    },
    /// Agent to subagent: registered, with the timeout granted.
    Registered {
        /// Seconds.
        timeout: u32,
    },
    /// Agent to subagent: not registered.
    Refused {
        /// Why.
        why: String,
    },
    /// Agent to subagent: the instance `oid`.
    Get {
        /// The request's ID.
        id: u32,
        /// The instance.
        oid: Oid,
    },
    /// Agent to subagent: the first instance under `root` after `oid`.
    Next {
        /// The request's ID.
        id: u32,
        /// The subtree.
        root: Oid,
        /// The OID to follow.
        oid: Oid,
    },
    /// Subagent to agent: a request's answer. A `get` has one binding
    /// (the value or an exception), a `next` one or none (past the
    /// subtree).
    Answer {
        /// The request's ID.
        id: u32,
        /// The bindings.
        binds: Vec<VarBind>,
    },
    /// Subagent to agent: a request failed.
    Failed {
        /// The request's ID.
        id: u32,
        /// Why.
        why: String,
    },
}

const T_REGISTER: u8 = 0xa0;
const T_REGISTERED: u8 = 0xa1;
const T_REFUSED: u8 = 0xa2;
const T_GET: u8 = 0xa3;
const T_NEXT: u8 = 0xa4;
const T_ANSWER: u8 = 0xa5;
const T_FAILED: u8 = 0xa6;

impl SubMsg {
    /// Its body.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        match self {
            Self::Register { timeout, roots } => w.constructed(T_REGISTER, |w| {
                w.integer(tag::INTEGER, i64::from(*timeout));
                w.constructed(tag::SEQUENCE, |w| {
                    for r in roots {
                        w.oid(tag::OID, r);
                    }
                });
            }),
            Self::Registered { timeout } => w.constructed(T_REGISTERED, |w| {
                w.integer(tag::INTEGER, i64::from(*timeout));
            }),
            Self::Refused { why } => w.constructed(T_REFUSED, |w| {
                w.octets(tag::OCTET_STRING, why.as_bytes());
            }),
            Self::Get { id, oid } => w.constructed(T_GET, |w| {
                w.integer(tag::INTEGER, i64::from(*id));
                w.oid(tag::OID, oid);
            }),
            Self::Next { id, root, oid } => w.constructed(T_NEXT, |w| {
                w.integer(tag::INTEGER, i64::from(*id));
                w.oid(tag::OID, root);
                w.oid(tag::OID, oid);
            }),
            Self::Answer { id, binds } => w.constructed(T_ANSWER, |w| {
                w.integer(tag::INTEGER, i64::from(*id));
                write_varbinds(w, binds);
            }),
            Self::Failed { id, why } => w.constructed(T_FAILED, |w| {
                w.integer(tag::INTEGER, i64::from(*id));
                w.octets(tag::OCTET_STRING, why.as_bytes());
            }),
        }
        w.into_bytes()
    }

    /// Reads a body.
    ///
    /// # Errors
    /// [`SubError::Frame`].
    pub fn decode(b: &[u8]) -> Result<Self, SubError> {
        let mut r = Reader::new(b);
        let t = r
            .peek_tag()
            .ok_or_else(|| SubError::Frame("empty".into()))?;
        let mut m = r.sequence(t)?;
        r.finish()?;
        let uint = |m: &mut Reader<'_>| -> Result<u32, SubError> {
            u32::try_from(m.integer64(tag::INTEGER)?)
                .map_err(|_| SubError::Frame("a number out of range".into()))
        };
        let text = |m: &mut Reader<'_>| -> Result<String, SubError> {
            Ok(String::from_utf8_lossy(m.octets(tag::OCTET_STRING)?).into_owned())
        };
        let msg = match t {
            T_REGISTER => {
                let timeout = uint(&mut m)?;
                let mut s = m.sequence(tag::SEQUENCE)?;
                let mut roots = Vec::new();
                while !s.is_empty() {
                    roots.push(s.oid(tag::OID)?);
                }
                Self::Register { timeout, roots }
            }
            T_REGISTERED => Self::Registered {
                timeout: uint(&mut m)?,
            },
            T_REFUSED => Self::Refused { why: text(&mut m)? },
            T_GET => Self::Get {
                id: uint(&mut m)?,
                oid: m.oid(tag::OID)?,
            },
            T_NEXT => Self::Next {
                id: uint(&mut m)?,
                root: m.oid(tag::OID)?,
                oid: m.oid(tag::OID)?,
            },
            T_ANSWER => Self::Answer {
                id: uint(&mut m)?,
                binds: read_varbinds(&mut m)?,
            },
            T_FAILED => Self::Failed {
                id: uint(&mut m)?,
                why: text(&mut m)?,
            },
            other => return Err(SubError::Frame(format!("tag {other:#04x}"))),
        };
        m.finish()?;
        Ok(msg)
    }
}

/// Write one message as a frame.
///
/// # Errors
/// [`SubError::Io`].
pub fn send(w: &mut dyn Write, m: &SubMsg) -> Result<(), SubError> {
    let body = m.encode();
    let len = u32::try_from(body.len()).map_err(|_| SubError::Frame("too long".into()))?;
    let mut frame = Vec::with_capacity(body.len() + 4);
    frame.extend_from_slice(&len.to_be_bytes());
    frame.extend_from_slice(&body);
    w.write_all(&frame)?;
    w.flush()?;
    Ok(())
}

/// Read one frame's message; `None` at the end of the stream.
///
/// # Errors
/// [`SubError`].
pub fn recv(r: &mut dyn Read) -> Result<Option<SubMsg>, SubError> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let n = usize::try_from(u32::from_be_bytes(len)).unwrap_or(usize::MAX);
    if n > MAX_FRAME {
        return Err(SubError::Frame(format!("{n} bytes")));
    }
    let mut body = vec![0u8; n];
    r.read_exact(&mut body)?;
    SubMsg::decode(&body).map(Some)
}

/// A stream the channel runs over: read on one thread, written on
/// another.
pub trait Duplex: Read + Write + Send + 'static {
    /// A reading handle on the same stream.
    ///
    /// # Errors
    /// The stream's.
    fn reader(&self) -> io::Result<Box<dyn Read + Send>>;

    /// End the stream both ways: the peer and this side's reader see its
    /// end.
    ///
    /// # Errors
    /// The stream's.
    fn shutdown(&self) -> io::Result<()>;
}

impl Duplex for std::net::TcpStream {
    fn reader(&self) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(self.try_clone()?))
    }

    fn shutdown(&self) -> io::Result<()> {
        std::net::TcpStream::shutdown(self, std::net::Shutdown::Both)
    }
}

#[cfg(unix)]
impl Duplex for std::os::unix::net::UnixStream {
    fn reader(&self) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(self.try_clone()?))
    }

    fn shutdown(&self) -> io::Result<()> {
        std::os::unix::net::UnixStream::shutdown(self, std::net::Shutdown::Both)
    }
}

/// The agent's side on a Unix socket: accept subagents at `path` on a
/// thread, each registering on `hub`.
///
/// # Errors
/// The socket could not be made.
#[cfg(unix)]
pub fn listen(
    hub: std::sync::Arc<Hub>,
    path: &std::path::Path,
) -> io::Result<std::thread::JoinHandle<()>> {
    let _ = std::fs::remove_file(path);
    let l = std::os::unix::net::UnixListener::bind(path)?;
    Ok(std::thread::spawn(move || {
        for s in l.incoming() {
            match s {
                Ok(s) => {
                    if let Err(e) = hub.accept(s) {
                        tracing::warn!("subagent not registered: {e}");
                    }
                }
                Err(e) => tracing::warn!("subagent socket: {e}"),
            }
        }
    }))
}

#[cfg(test)]
mod tests;
