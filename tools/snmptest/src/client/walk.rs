// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Walks of a subtree by `GetNext` or `GetBulk`, checking that every answer
//! moves forward.

use super::Session;
use crate::Error;
use crate::wire::{Oid, Value, Version, status};

/// How a walk asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// `GetNext`, one object at a time.
    Next,
    /// `GetBulk` with this many repetitions.
    Bulk(i64),
}

/// What a walk found and how it asked.
#[derive(Clone, Debug, Default)]
pub struct Walk {
    /// The objects, in order.
    pub rows: Vec<(Oid, Value)>,
    /// Requests sent.
    pub requests: usize,
    /// Whether it ended at `endOfMibView` (or v1's `noSuchName`) rather
    /// than by leaving the subtree.
    pub hit_end: bool,
}

/// Walks `root` (everything under it, not `root` itself).
pub fn walk(s: &mut Session, root: &Oid, how: How) -> Result<Walk, Error> {
    let how = if s.version() == Version::V1 {
        How::Next
    } else {
        how
    };
    let mut w = Walk::default();
    let mut at = root.clone();
    loop {
        let p = match how {
            How::Next => s.get_next(std::slice::from_ref(&at))?,
            How::Bulk(n) => s.get_bulk(0, n, std::slice::from_ref(&at))?,
        };
        w.requests += 1;
        if p.error_status == status::NO_SUCH_NAME && s.version() == Version::V1 {
            w.hit_end = true;
            return Ok(w);
        }
        if p.error_status != 0 {
            return Err(Error::Check(format!(
                "walk at {at}: {} (index {})",
                status::name(p.error_status),
                p.error_index
            )));
        }
        if p.varbinds.is_empty() {
            return Err(Error::Check(format!("walk at {at}: an empty answer")));
        }
        for (o, v) in p.varbinds {
            if v == Value::EndOfMibView {
                w.hit_end = true;
                return Ok(w);
            }
            if o <= at {
                return Err(Error::Check(format!("walk: {o} does not follow {at}")));
            }
            if !o.starts_with(root.arcs()) {
                return Ok(w);
            }
            at = o.clone();
            w.rows.push((o, v));
        }
    }
}
