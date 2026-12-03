// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Walks: GetNext or GetBulk from a subtree's root to its end.

use super::{Client, ClientError, Security};
use crate::msg::Version;
use crate::oid::Oid;
use crate::pdu::ErrorStatus;
use crate::value::{Value, VarBind};

impl Client {
    /// Every object below `root`, in order. With `bulk`, GetBulk asks
    /// that many repetitions at a time (v2c and v3); otherwise GetNext.
    /// The walk ends at the first object outside `root`, at
    /// `endOfMibView`, or at v1's `noSuchName`. `each` sees every
    /// binding as it comes; returning `false` stops the walk.
    ///
    /// # Errors
    /// [`ClientError`]; [`ClientError::NotIncreasing`] when the agent
    /// answers an object not after the one asked.
    pub fn walk(
        &mut self,
        root: &Oid,
        bulk: Option<u16>,
        mut each: impl FnMut(&VarBind) -> bool,
    ) -> Result<usize, ClientError> {
        let v1 = matches!(
            self.security,
            Security::Community {
                version: Version::V1,
                ..
            }
        );
        let bulk = bulk.filter(|_| !v1);
        let mut last = root.clone();
        let mut count = 0;
        loop {
            let asked = std::slice::from_ref(&last);
            let pdu = match bulk {
                Some(n) => self.get_bulk(0, i32::from(n.max(1)), asked)?,
                None => self.get_next(asked)?,
            };
            if pdu.status() == Some(ErrorStatus::NoSuchName) && v1 {
                return Ok(count);
            }
            if pdu.error_status != 0 {
                return Err(ClientError::Status {
                    status: pdu.error_status,
                    index: pdu.error_index,
                });
            }
            if pdu.varbinds.is_empty() {
                return Ok(count);
            }
            for vb in &pdu.varbinds {
                if vb.value == Value::EndOfMibView || !vb.oid.starts_with(root) {
                    return Ok(count);
                }
                if vb.oid <= last {
                    return Err(ClientError::NotIncreasing);
                }
                count += 1;
                if !each(vb) {
                    return Ok(count);
                }
                last = vb.oid.clone();
            }
        }
    }
}
