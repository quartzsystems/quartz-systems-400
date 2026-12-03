// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Engine IDs (RFC 3411 §5 `SnmpEngineID`), QS/400's default, the text
//! `CHGSNMPA SNMPENGID` takes, and the engine's boots and time (RFC 3414
//! §2.2.2).

use std::fmt;
use std::time::Instant;

use crate::oid::QUARTZ_PEN;
use crate::usm::EngineState;
use crate::usm::params::MAX_BOOTS;

/// The shortest engine ID.
pub const MIN_LEN: usize = 5;
/// The longest engine ID.
pub const MAX_LEN: usize = 32;

/// Why bytes or text are not an engine ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EngineIdError {
    /// Fewer than 5 or more than 32 bytes.
    #[error("an engine ID has 5 to 32 bytes, not {0}")]
    Length(usize),
    /// All zeros or all `ff` (RFC 3411 forbids both).
    #[error("an engine ID may not be all zeros or all ones")]
    Reserved,
    /// Text that is not hexadecimal digits in pairs.
    #[error("the engine ID is not hexadecimal")]
    Hex,
}

/// A checked engine ID.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EngineId(Vec<u8>);

/// What an engine ID's fifth byte says it holds (RFC 3411 §5), when its
/// first bit is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// 1: an IPv4 address.
    Ipv4,
    /// 2: an IPv6 address.
    Ipv6,
    /// 3: a MAC address.
    Mac,
    /// 4: administratively assigned text.
    Text,
    /// 5: administratively assigned octets.
    Octets,
    /// The pre-RFC 3411 form (first bit clear) or another format byte.
    Other,
}

impl EngineId {
    /// Checks bytes as an engine ID.
    ///
    /// # Errors
    /// [`EngineIdError`].
    pub fn new(bytes: Vec<u8>) -> Result<Self, EngineIdError> {
        if !(MIN_LEN..=MAX_LEN).contains(&bytes.len()) {
            return Err(EngineIdError::Length(bytes.len()));
        }
        if bytes.iter().all(|&b| b == 0) || bytes.iter().all(|&b| b == 0xff) {
            return Err(EngineIdError::Reserved);
        }
        Ok(Self(bytes))
    }

    fn with_format(pen: u32, format: u8, data: &[u8]) -> Result<Self, EngineIdError> {
        let mut b = (pen | 0x8000_0000).to_be_bytes().to_vec();
        b.push(format);
        b.extend_from_slice(data);
        Self::new(b)
    }

    /// Format 4: text (1 to 27 bytes) under an enterprise number.
    ///
    /// # Errors
    /// [`EngineIdError::Length`] for empty or long text.
    pub fn text(pen: u32, text: &str) -> Result<Self, EngineIdError> {
        if text.is_empty() {
            return Err(EngineIdError::Length(MIN_LEN));
        }
        Self::with_format(pen, 4, text.as_bytes())
    }

    /// Format 5: octets (1 to 27) under an enterprise number.
    ///
    /// # Errors
    /// [`EngineIdError::Length`].
    pub fn octets(pen: u32, data: &[u8]) -> Result<Self, EngineIdError> {
        if data.is_empty() {
            return Err(EngineIdError::Length(MIN_LEN));
        }
        Self::with_format(pen, 5, data)
    }

    /// Format 1: an IPv4 address.
    #[must_use]
    pub fn ipv4(pen: u32, addr: [u8; 4]) -> Self {
        Self::with_format(pen, 1, &addr).unwrap_or_else(|_| unreachable!("nine bytes"))
    }

    /// Format 3: a MAC address.
    #[must_use]
    pub fn mac(pen: u32, addr: [u8; 6]) -> Self {
        Self::with_format(pen, 3, &addr).unwrap_or_else(|_| unreachable!("eleven bytes"))
    }

    /// QS/400's default (docs/SNMP.md §2): format 4 under Quartz's
    /// enterprise number, the text `QS400-` and the system's serial
    /// number (`QSRLNBR`, trimmed; cut at 27 bytes).
    #[must_use]
    pub fn qs400(serial: &str) -> Self {
        let mut t = format!("QS400-{}", serial.trim());
        t.truncate(MAX_LEN - 5);
        Self::text(QUARTZ_PEN, &t).unwrap_or_else(|_| unreachable!("6 to 27 bytes"))
    }

    /// The ID `CHGSNMPA SNMPENGID` names: hexadecimal digits in pairs,
    /// optionally after `0x` and with `:`, `-` or blanks between pairs.
    ///
    /// # Errors
    /// [`EngineIdError`].
    pub fn parse_hex(text: &str) -> Result<Self, EngineIdError> {
        let t = text.trim();
        let t = t
            .strip_prefix("0x")
            .or_else(|| t.strip_prefix("0X"))
            .unwrap_or(t);
        let digits: Vec<u8> = t
            .bytes()
            .filter(|b| !matches!(b, b':' | b'-' | b' '))
            .collect();
        if !digits.len().is_multiple_of(2) {
            return Err(EngineIdError::Hex);
        }
        let bytes = digits
            .chunks(2)
            .map(|p| {
                let h = |c: u8| char::from(c).to_digit(16).ok_or(EngineIdError::Hex);
                Ok(u8::try_from(h(p[0])? * 16 + h(p[1])?).unwrap_or(0))
            })
            .collect::<Result<Vec<u8>, _>>()?;
        Self::new(bytes)
    }

    /// The bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The format byte's meaning.
    #[must_use]
    pub fn format(&self) -> Format {
        if self.0[0] & 0x80 == 0 {
            return Format::Other;
        }
        match self.0[4] {
            1 => Format::Ipv4,
            2 => Format::Ipv6,
            3 => Format::Mac,
            4 => Format::Text,
            5 => Format::Octets,
            _ => Format::Other,
        }
    }

    /// The enterprise number in the first four bytes.
    #[must_use]
    pub fn enterprise(&self) -> u32 {
        u32::from_be_bytes([self.0[0], self.0[1], self.0[2], self.0[3]]) & 0x7fff_ffff
    }
}

impl fmt::Display for EngineId {
    /// Lower-case hexadecimal, as `CHGSNMPA` shows it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in &self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for EngineId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "EngineId({self})")
    }
}

/// The boots count reached 2147483647: the engine must stop until it
/// gets a new ID or count (RFC 3414 §2.2.2; `TCP401E`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the engine boots count is at its maximum")]
pub struct BootsExhausted;

/// The boots count for a start, from the count kept since the last.
///
/// # Errors
/// [`BootsExhausted`] when it would reach 2147483647.
pub fn next_boots(kept: u32) -> Result<u32, BootsExhausted> {
    match kept.checked_add(1) {
        Some(n) if n < MAX_BOOTS => Ok(n),
        _ => Err(BootsExhausted),
    }
}

/// An engine's ID, boots and clock.
#[derive(Clone, Debug)]
pub struct Engine {
    id: EngineId,
    boots: u32,
    started: Instant,
}

impl Engine {
    /// An engine that started now with `boots`.
    #[must_use]
    pub fn new(id: EngineId, boots: u32) -> Self {
        Self {
            id,
            boots,
            started: Instant::now(),
        }
    }

    /// The ID.
    #[must_use]
    pub fn id(&self) -> &EngineId {
        &self.id
    }

    /// Boots and time now.
    #[must_use]
    pub fn state(&self) -> EngineState {
        self.state_after(self.started.elapsed().as_secs())
    }

    /// Boots and time `secs` after the start: at 2^31-1 seconds the time
    /// starts again from 0 and boots counts one more (§2.2.2); boots stop
    /// at 2147483647.
    #[must_use]
    pub fn state_after(&self, secs: u64) -> EngineState {
        let period = u64::from(MAX_BOOTS) + 1;
        let boots = (u64::from(self.boots) + secs / period).min(u64::from(MAX_BOOTS));
        EngineState {
            id: self.id.0.clone(),
            boots: u32::try_from(boots).unwrap_or(MAX_BOOTS),
            time: u32::try_from(secs % period).unwrap_or(0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qs400_default() {
        let id = EngineId::qs400("Q0001234  ");
        let mut want = vec![0x80, 0x00, 0x7e, 0xd9, 0x04];
        want.extend_from_slice(b"QS400-Q0001234");
        assert_eq!(id.as_bytes(), want);
        assert_eq!(id.format(), Format::Text);
        assert_eq!(id.enterprise(), QUARTZ_PEN);
        assert_eq!(id.to_string(), "80007ed90451533430302d5130303031323334");
        // A long serial is cut to the 32-byte limit.
        assert_eq!(EngineId::qs400(&"9".repeat(40)).as_bytes().len(), 32);
    }

    #[test]
    fn formats_and_limits() {
        assert_eq!(EngineId::ipv4(8072, [10, 0, 0, 1]).format(), Format::Ipv4);
        assert_eq!(EngineId::mac(8072, [1; 6]).format(), Format::Mac);
        assert_eq!(
            EngineId::octets(8072, &[7; 27]).unwrap().as_bytes().len(),
            32
        );
        assert_eq!(
            EngineId::octets(8072, &[7; 28]),
            Err(EngineIdError::Length(33))
        );
        assert_eq!(EngineId::new(vec![1; 4]), Err(EngineIdError::Length(4)));
        assert_eq!(EngineId::new(vec![0; 8]), Err(EngineIdError::Reserved));
        assert_eq!(EngineId::new(vec![0xff; 8]), Err(EngineIdError::Reserved));
        assert_eq!(
            EngineId::new(vec![1, 2, 3, 4, 5]).unwrap().format(),
            Format::Other
        );
    }

    #[test]
    fn configured_text() {
        let id = EngineId::parse_hex("0x80001F8880:59 dc-48 61 45").unwrap();
        assert_eq!(id.to_string(), "80001f888059dc486145");
        assert_eq!(EngineId::parse_hex("80001f8"), Err(EngineIdError::Hex));
        assert_eq!(EngineId::parse_hex("80001g8880"), Err(EngineIdError::Hex));
        assert_eq!(EngineId::parse_hex("8000"), Err(EngineIdError::Length(2)));
        assert_eq!(
            EngineId::parse_hex(&"01".repeat(33)),
            Err(EngineIdError::Length(33))
        );
    }

    #[test]
    fn boots_and_time() {
        assert_eq!(next_boots(0), Ok(1));
        assert_eq!(next_boots(MAX_BOOTS - 2), Ok(MAX_BOOTS - 1));
        assert_eq!(next_boots(MAX_BOOTS - 1), Err(BootsExhausted));
        assert_eq!(next_boots(u32::MAX), Err(BootsExhausted));
        let e = Engine::new(EngineId::qs400("X"), 4);
        let s = e.state_after(100);
        assert_eq!((s.boots, s.time), (4, 100));
        assert_eq!(s.id, e.id().as_bytes());
        let s = e.state_after(u64::from(MAX_BOOTS) + 5);
        assert_eq!((s.boots, s.time), (5, 4));
        let s = e.state_after(u64::MAX);
        assert_eq!(s.boots, MAX_BOOTS);
        assert!(e.state().time < 5);
    }
}
