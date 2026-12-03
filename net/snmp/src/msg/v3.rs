// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! v3 messages (RFC 3412 §6): the global header, the security
//! parameters as bytes for the security model, the scoped PDU in the
//! clear or encrypted.

use super::{MIN_MAX_SIZE, MsgError, USM_MODEL, Version, peek_version};
use crate::ber::{Reader, Writer, tag};
use crate::pdu::{AnyPdu, Pdu, PduType};

/// `msgFlags`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MsgFlags {
    /// `authFlag`.
    pub auth: bool,
    /// `privFlag`.
    pub privacy: bool,
    /// `reportableFlag`.
    pub reportable: bool,
}

impl MsgFlags {
    /// The flags byte.
    #[must_use]
    pub fn byte(self) -> u8 {
        u8::from(self.auth) | (u8::from(self.privacy) << 1) | (u8::from(self.reportable) << 2)
    }

    /// The flags of a byte; the reserved bits are ignored.
    ///
    /// # Errors
    /// [`MsgError::Invalid`] for privacy without authentication (RFC
    /// 3412 §7.2 step 5).
    pub fn from_byte(b: u8) -> Result<Self, MsgError> {
        let f = Self {
            auth: b & 1 != 0,
            privacy: b & 2 != 0,
            reportable: b & 4 != 0,
        };
        if f.privacy && !f.auth {
            return Err(MsgError::Invalid("privacy without authentication"));
        }
        Ok(f)
    }

    /// The flags a message carrying `kind` is sent with: reportable for
    /// a confirmed PDU (RFC 3412 §6.4).
    #[must_use]
    pub fn for_pdu(kind: PduType, auth: bool, privacy: bool) -> Self {
        Self {
            auth,
            privacy,
            reportable: kind.is_confirmed(),
        }
    }
}

/// `msgGlobalData`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeaderData {
    /// `msgID`, 0 to 2^31-1.
    pub msg_id: i32,
    /// `msgMaxSize`, 484 to 2^31-1: the largest message the sender takes.
    pub max_size: i32,
    /// `msgFlags`.
    pub flags: MsgFlags,
    /// `msgSecurityModel`; QS/400 has USM (3) only.
    pub security_model: i32,
}

/// `ScopedPDU`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedPdu {
    /// `contextEngineID`.
    pub context_engine_id: Vec<u8>,
    /// `contextName`.
    pub context_name: Vec<u8>,
    /// The PDU (never v1's trap).
    pub pdu: Pdu,
}

impl ScopedPdu {
    /// Writes it.
    pub fn encode(&self, w: &mut Writer) {
        w.constructed(tag::SEQUENCE, |w| {
            w.octets(tag::OCTET_STRING, &self.context_engine_id);
            w.octets(tag::OCTET_STRING, &self.context_name);
            AnyPdu::Pdu(self.pdu.clone()).encode(w);
        });
    }

    /// Its bytes alone (the plaintext privacy encrypts).
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::new();
        self.encode(&mut w);
        w.into_bytes()
    }

    /// Reads one.
    ///
    /// # Errors
    /// [`MsgError`] for bad BER or a v1 trap.
    pub fn decode(r: &mut Reader<'_>) -> Result<Self, MsgError> {
        let mut s = r.sequence(tag::SEQUENCE)?;
        let context_engine_id = s.octets(tag::OCTET_STRING)?.to_vec();
        let context_name = s.octets(tag::OCTET_STRING)?.to_vec();
        let pdu = match AnyPdu::decode(&mut s)? {
            AnyPdu::Pdu(p) => p,
            AnyPdu::TrapV1(_) => return Err(MsgError::NotInVersion),
        };
        s.finish()?;
        Ok(Self {
            context_engine_id,
            context_name,
            pdu,
        })
    }

    /// Reads one from decrypted bytes, which may end in padding.
    ///
    /// # Errors
    /// As [`ScopedPdu::decode`].
    pub fn decode_padded(plain: &[u8]) -> Result<Self, MsgError> {
        // Two levels down: the message and its encrypted octet string.
        Self::decode(&mut Reader::at(plain, 0, 2))
    }
}

/// `msgData`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScopedPduData {
    /// `plaintext`.
    Plain(ScopedPdu),
    /// `encryptedPDU`.
    Encrypted(Vec<u8>),
}

/// A v3 message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V3Message {
    /// `msgGlobalData`.
    pub header: HeaderData,
    /// `msgSecurityParameters`: the security model's bytes.
    pub security_parameters: Vec<u8>,
    /// `msgData`.
    pub data: ScopedPduData,
}

impl V3Message {
    /// The message's bytes.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.constructed(tag::SEQUENCE, |w| {
            w.integer(tag::INTEGER, Version::V3.number());
            w.constructed(tag::SEQUENCE, |w| {
                let h = &self.header;
                w.integer(tag::INTEGER, i64::from(h.msg_id));
                w.integer(tag::INTEGER, i64::from(h.max_size));
                w.octets(tag::OCTET_STRING, &[h.flags.byte()]);
                w.integer(tag::INTEGER, i64::from(h.security_model));
            });
            w.octets(tag::OCTET_STRING, &self.security_parameters);
            match &self.data {
                ScopedPduData::Plain(s) => s.encode(w),
                ScopedPduData::Encrypted(e) => w.octets(tag::OCTET_STRING, e),
            }
        });
        w.into_bytes()
    }

    /// Reads a v3 message.
    ///
    /// # Errors
    /// [`MsgError`].
    pub fn decode(raw: &[u8]) -> Result<Self, MsgError> {
        Self::decode_with_offset(raw).map(|(m, _)| m)
    }

    /// Reads a v3 message and says where its security parameters' bytes
    /// start in `raw` (USM zeroes its digest there to check it).
    ///
    /// # Errors
    /// [`MsgError`].
    pub fn decode_with_offset(raw: &[u8]) -> Result<(Self, usize), MsgError> {
        if peek_version(raw)? != Version::V3 {
            return Err(MsgError::NotInVersion);
        }
        let mut r = Reader::new(raw);
        let mut m = r.sequence(tag::SEQUENCE)?;
        m.integer64(tag::INTEGER)?;
        let mut g = m.sequence(tag::SEQUENCE)?;
        let msg_id = g.integer(tag::INTEGER)?;
        let max_size = g.integer(tag::INTEGER)?;
        let flags = g.octets(tag::OCTET_STRING)?;
        let security_model = g.integer(tag::INTEGER)?;
        g.finish()?;
        let (sp, sp_off) = m.expect(tag::OCTET_STRING)?;
        let data = match m.peek_tag() {
            Some(tag::OCTET_STRING) => {
                ScopedPduData::Encrypted(m.octets(tag::OCTET_STRING)?.to_vec())
            }
            _ => ScopedPduData::Plain(ScopedPdu::decode(&mut m)?),
        };
        m.finish()?;
        if msg_id < 0 {
            return Err(MsgError::Invalid("msgID below zero"));
        }
        if max_size < MIN_MAX_SIZE {
            return Err(MsgError::Invalid("msgMaxSize below 484"));
        }
        let [flag] = flags else {
            return Err(MsgError::Invalid("msgFlags not one byte"));
        };
        let flags = MsgFlags::from_byte(*flag)?;
        if security_model < 1 {
            return Err(MsgError::Invalid("msgSecurityModel below 1"));
        }
        if security_model != USM_MODEL {
            return Err(MsgError::UnknownSecurityModel(security_model));
        }
        if matches!(&data, ScopedPduData::Encrypted(_)) && !flags.privacy {
            return Err(MsgError::Invalid("encrypted data without privFlag"));
        }
        if matches!(&data, ScopedPduData::Plain(_)) && flags.privacy {
            return Err(MsgError::Invalid("plain data with privFlag"));
        }
        Ok((
            Self {
                header: HeaderData {
                    msg_id,
                    max_size,
                    flags,
                    security_model,
                },
                security_parameters: sp.to_vec(),
                data,
            },
            sp_off,
        ))
    }
}
