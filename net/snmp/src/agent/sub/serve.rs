// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The subagent's side: `modules::subagent()` over a [`Host`], read at
//! most once a second, answering the agent's requests one at a time.

use std::time::Instant;

use super::{Duplex, SubError, SubMsg, recv, send};
use crate::agent::dispatch::REFRESH;
use crate::mib::host::Host;
use crate::mib::modules::{SUBAGENT_ROOTS, subagent};
use crate::mib::{Tree, TreeError};
use crate::oid::Oid;
use crate::value::{Value, VarBind};

/// The subagent.
pub struct Subagent {
    tree: Tree,
    host: Box<dyn Host + Send>,
    refreshed: Option<Instant>,
    roots: Vec<Oid>,
}

impl Subagent {
    /// The subagent over `host`, registering [`SUBAGENT_ROOTS`].
    ///
    /// # Errors
    /// [`TreeError`] when the modules overlap (a bug).
    pub fn new(host: Box<dyn Host + Send>) -> Result<Self, TreeError> {
        let mut tree = Tree::new();
        for m in subagent() {
            tree.add(m)?;
        }
        Ok(Self {
            tree,
            host,
            refreshed: None,
            roots: SUBAGENT_ROOTS.iter().map(|r| Oid::from_slice(r)).collect(),
        })
    }

    /// The subtrees it registers.
    #[must_use]
    pub fn roots(&self) -> &[Oid] {
        &self.roots
    }

    fn fresh(&mut self) {
        if self.refreshed.is_none_or(|t| t.elapsed() >= REFRESH) {
            self.tree.refresh(&*self.host);
            self.refreshed = Some(Instant::now());
        }
    }

    /// The instance `oid`, or the exception a `GET` answers.
    pub fn get(&mut self, oid: &Oid) -> Value {
        self.fresh();
        // A local tree has no remote subtree: it always answers.
        self.tree.get(oid).unwrap_or(Value::NoSuchInstance)
    }

    /// The first instance under `root` after `oid`; `None` past the
    /// subtree. An `oid` before the subtree starts it from its root.
    pub fn next(&mut self, root: &Oid, oid: &Oid) -> Option<VarBind> {
        self.fresh();
        let from = if oid < root {
            root.clone()
        } else if oid.starts_with(root) {
            oid.clone()
        } else {
            return None;
        };
        let vb = self.tree.next(&from).ok()?;
        (vb.value != Value::EndOfMibView && vb.oid.starts_with(root)).then_some(vb)
    }

    /// Register on `stream` asking `timeout` seconds (0: the agent's
    /// default), then answer until the stream ends. The timeout granted.
    ///
    /// # Errors
    /// [`SubError`]: the stream failed or the agent refused.
    pub fn serve(&mut self, mut stream: impl Duplex, timeout: u32) -> Result<u32, SubError> {
        let mut reader = stream.reader()?;
        send(
            &mut stream,
            &SubMsg::Register {
                timeout,
                roots: self.roots.clone(),
            },
        )?;
        let granted = match recv(&mut *reader)? {
            Some(SubMsg::Registered { timeout }) => timeout,
            Some(SubMsg::Refused { why }) => return Err(SubError::Refused(why)),
            other => {
                return Err(SubError::Frame(format!(
                    "expected an answer, got {other:?}"
                )));
            }
        };
        tracing::info!(timeout = granted, "subagent registered");
        while let Some(m) = recv(&mut *reader)? {
            let answer = match m {
                SubMsg::Get { id, oid } => {
                    let v = self.get(&oid);
                    SubMsg::Answer {
                        id,
                        binds: vec![VarBind::new(oid, v)],
                    }
                }
                SubMsg::Next { id, root, oid } => SubMsg::Answer {
                    id,
                    binds: self.next(&root, &oid).into_iter().collect(),
                },
                other => {
                    tracing::warn!("the agent sent {other:?}");
                    continue;
                }
            };
            send(&mut stream, &answer)?;
        }
        Ok(granted)
    }
}
