// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Classic pcap (the libpcap file format), as `DMPCMNTRC FORMAT(*PCAP)`
//! writes it: a 24-byte file header, then per packet a 16-byte record
//! header (seconds, microseconds, bytes kept, length on the wire) and
//! the bytes. Written little-endian with microsecond times; the reader
//! takes either byte order and nanosecond files too.

use super::super::cmntrc::Trace;

/// The file header's magic, microsecond times.
pub const MAGIC: u32 = 0xa1b2_c3d4;
/// The magic of a file with nanosecond times.
pub const MAGIC_NS: u32 = 0xa1b2_3c4d;
/// `LINKTYPE_ETHERNET`.
pub const LINKTYPE_ETHERNET: u32 = 1;
/// The largest snapshot length written.
pub const SNAPLEN: u32 = 262_144;

/// One packet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    /// Microseconds since the epoch.
    pub time: u64,
    /// Its length on the wire.
    pub len: u32,
    /// The bytes kept.
    pub data: Vec<u8>,
}

/// A pcap file read back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// The link type.
    pub linktype: u32,
    /// The snapshot length.
    pub snaplen: u32,
    /// The packets in file order.
    pub packets: Vec<Packet>,
}

/// The bytes are not a pcap file.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("not a pcap file: {0}")]
pub struct BadPcap(pub &'static str);

/// A pcap writer into memory.
#[derive(Debug)]
pub struct Writer {
    out: Vec<u8>,
    snaplen: u32,
}

impl Writer {
    /// A file of `linktype` keeping up to `snaplen` bytes a packet.
    pub fn new(linktype: u32, snaplen: u32) -> Self {
        let mut out = Vec::with_capacity(24);
        out.extend_from_slice(&MAGIC.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&snaplen.to_le_bytes());
        out.extend_from_slice(&linktype.to_le_bytes());
        Self { out, snaplen }
    }

    /// Add a packet seen at `time` (microseconds), `len` long on the
    /// wire; at most the snapshot length of `data` is kept.
    pub fn packet(&mut self, time: u64, len: u32, data: &[u8]) {
        let keep = data.len().min(self.snaplen as usize);
        let secs = u32::try_from(time / 1_000_000).unwrap_or(u32::MAX);
        let micros = u32::try_from(time % 1_000_000).unwrap_or(0);
        let incl = u32::try_from(keep).unwrap_or(u32::MAX);
        self.out.extend_from_slice(&secs.to_le_bytes());
        self.out.extend_from_slice(&micros.to_le_bytes());
        self.out.extend_from_slice(&incl.to_le_bytes());
        self.out.extend_from_slice(&len.max(incl).to_le_bytes());
        self.out.extend_from_slice(&data[..keep]);
    }

    /// The file's bytes.
    pub fn finish(self) -> Vec<u8> {
        self.out
    }
}

/// A communications trace as a pcap file of Ethernet frames, in record
/// order.
pub fn from_cmntrc(t: &Trace) -> Vec<u8> {
    let longest = t
        .records
        .iter()
        .map(|r| u32::try_from(r.data.len()).unwrap_or(u32::MAX))
        .max()
        .unwrap_or(0);
    let snaplen = t.header.usrdta.unwrap_or(SNAPLEN).max(longest).min(SNAPLEN);
    let mut w = Writer::new(LINKTYPE_ETHERNET, snaplen.max(64));
    for r in &t.records {
        w.packet(r.time, r.len, &r.data);
    }
    w.finish()
}

/// Read a pcap file.
pub fn read(b: &[u8]) -> Result<File, BadPcap> {
    let head = b.get(..24).ok_or(BadPcap("shorter than its header"))?;
    let magic = |le: bool| {
        let m = [head[0], head[1], head[2], head[3]];
        if le {
            u32::from_le_bytes(m)
        } else {
            u32::from_be_bytes(m)
        }
    };
    let (le, nanos) = match (magic(true), magic(false)) {
        (MAGIC, _) => (true, false),
        (MAGIC_NS, _) => (true, true),
        (_, MAGIC) => (false, false),
        (_, MAGIC_NS) => (false, true),
        _ => return Err(BadPcap("magic")),
    };
    let u32_at = |s: &[u8], at: usize| -> Result<u32, BadPcap> {
        let w: [u8; 4] = s
            .get(at..at + 4)
            .and_then(|x| x.try_into().ok())
            .ok_or(BadPcap("truncated"))?;
        Ok(if le {
            u32::from_le_bytes(w)
        } else {
            u32::from_be_bytes(w)
        })
    };
    let major = u32_at(head, 4)? & 0xffff;
    let major = if le { major } else { u32_at(head, 4)? >> 16 };
    if major != 2 {
        return Err(BadPcap("version"));
    }
    let snaplen = u32_at(head, 16)?;
    let linktype = u32_at(head, 20)?;
    let mut packets = Vec::new();
    let mut at = 24;
    while at < b.len() {
        let rec = b
            .get(at..at + 16)
            .ok_or(BadPcap("truncated record header"))?;
        let secs = u64::from(u32_at(rec, 0)?);
        let frac = u64::from(u32_at(rec, 4)?);
        let incl = u32_at(rec, 8)? as usize;
        let len = u32_at(rec, 12)?;
        if (nanos && frac >= 1_000_000_000) || (!nanos && frac >= 1_000_000) {
            return Err(BadPcap("time fraction"));
        }
        at += 16;
        let data = b.get(at..at + incl).ok_or(BadPcap("truncated packet"))?;
        at += incl;
        packets.push(Packet {
            time: secs * 1_000_000 + if nanos { frac / 1000 } else { frac },
            len,
            data: data.to_vec(),
        });
    }
    Ok(File {
        linktype,
        snaplen,
        packets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmntrc::{CfgType, Direction, Header, Status};

    fn trace() -> Trace {
        let mut t = Trace::new(Header {
            cfgobj: "ETHLINE".into(),
            cfgtype: CfgType::Line,
            ifname: "eth0".into(),
            protocol: "ETHERNET".into(),
            maxstg: 1 << 20,
            wrap: true,
            usrdta: Some(32),
            dir: Direction::Both,
            text: String::new(),
            started: 1_700_000_000_000_000,
            ended: None,
            status: Status::Active,
        });
        t.push(1_700_000_000_123_456, true, &[0xaa; 60]);
        t.push(1_700_000_001_000_001, false, &[0xbb; 20]);
        t
    }

    #[test]
    fn writes_what_it_reads() {
        let b = from_cmntrc(&trace());
        assert_eq!(&b[..4], &[0xd4, 0xc3, 0xb2, 0xa1]);
        let f = read(&b).unwrap();
        assert_eq!(f.linktype, LINKTYPE_ETHERNET);
        assert_eq!(f.snaplen, 64);
        assert_eq!(f.packets.len(), 2);
        assert_eq!(f.packets[0].time, 1_700_000_000_123_456);
        assert_eq!(f.packets[0].len, 60);
        assert_eq!(f.packets[0].data, [0xaa; 32]);
        assert_eq!(f.packets[1].data, [0xbb; 20]);
        assert_eq!(f.packets[1].len, 20);
    }

    #[test]
    fn reads_big_endian_and_nanoseconds() {
        let mut b = Vec::new();
        b.extend_from_slice(&MAGIC_NS.to_be_bytes());
        b.extend_from_slice(&2u16.to_be_bytes());
        b.extend_from_slice(&4u16.to_be_bytes());
        b.extend_from_slice(&[0; 8]);
        b.extend_from_slice(&65535u32.to_be_bytes());
        b.extend_from_slice(&1u32.to_be_bytes());
        b.extend_from_slice(&5u32.to_be_bytes());
        b.extend_from_slice(&7_000u32.to_be_bytes());
        b.extend_from_slice(&2u32.to_be_bytes());
        b.extend_from_slice(&9u32.to_be_bytes());
        b.extend_from_slice(&[1, 2]);
        let f = read(&b).unwrap();
        assert_eq!(f.snaplen, 65535);
        assert_eq!(f.packets[0].time, 5_000_007);
        assert_eq!(f.packets[0].len, 9);
    }

    #[test]
    fn refuses_what_is_not_one() {
        assert_eq!(read(b"short"), Err(BadPcap("shorter than its header")));
        assert_eq!(read(&[0; 24]), Err(BadPcap("magic")));
        let mut b = from_cmntrc(&trace());
        b.pop();
        assert_eq!(read(&b), Err(BadPcap("truncated packet")));
    }
}
