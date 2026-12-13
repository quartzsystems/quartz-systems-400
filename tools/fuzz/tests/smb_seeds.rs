// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The `smbconn` and `smbmsg` corpora hold valid messages of the surface
//! before sign-on: what `NetServer` answers each with is checked here, so a
//! seed that stops being valid is noticed. `QS400_UPDATE_SEEDS=1` writes the
//! missing ones.

use std::path::Path;

use fuzz::engine::run_one;
use fuzz::targets::{SMB_NEGOTIATE_SEED, TARGETS, smb_server};
use sha2::{Digest, Sha256};

const SUCCESS: u32 = 0;
const MORE_PROCESSING: u32 = 0xC000_0016;

/// An SMB2 header: command, `MessageId`, `SessionId`, flags, `NextCommand`.
fn header(command: u16, message_id: u64, session: u64, flags: u32, next: u32) -> Vec<u8> {
    let mut h = b"\xfeSMB".to_vec();
    h.extend(64u16.to_le_bytes());
    h.extend(0u16.to_le_bytes()); // CreditCharge
    h.extend(0u32.to_le_bytes()); // Status
    h.extend(command.to_le_bytes());
    h.extend(8u16.to_le_bytes()); // CreditRequest
    h.extend(flags.to_le_bytes());
    h.extend(next.to_le_bytes());
    h.extend(message_id.to_le_bytes());
    h.extend(0u32.to_le_bytes()); // Reserved
    h.extend(0u32.to_le_bytes()); // TreeId
    h.extend(session.to_le_bytes());
    h.extend([0; 16]);
    h
}

/// `payload` behind its 4-byte frame header.
fn frame(payload: &[u8]) -> Vec<u8> {
    let mut f = u32::try_from(payload.len()).unwrap().to_be_bytes().to_vec();
    f.extend(payload);
    f
}

/// A NEGOTIATE for SMB 2.0.2 and 2.1 (no contexts).
fn negotiate_21() -> Vec<u8> {
    let mut m = header(0, 0, 0, 0, 0);
    m.extend(36u16.to_le_bytes());
    m.extend(2u16.to_le_bytes());
    m.extend(1u16.to_le_bytes()); // SecurityMode: signing enabled
    m.extend(0u16.to_le_bytes());
    m.extend(0u32.to_le_bytes());
    m.extend([0x42; 16]);
    m.extend([0; 8]);
    m.extend(0x0202u16.to_le_bytes());
    m.extend(0x0210u16.to_le_bytes());
    m
}

/// The NTLM NEGOTIATE message: signature, type 1, flags (unicode, NTLM,
/// sign, seal, extended security, key exchange, 128-bit), no names.
fn ntlm_negotiate() -> Vec<u8> {
    let mut n = b"NTLMSSP\x00".to_vec();
    n.extend(1u32.to_le_bytes());
    n.extend(0xE208_8235u32.to_le_bytes());
    n.extend([0; 16]);
    n
}

/// DER: `tag`, a length, `body`.
fn der(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut d = vec![tag];
    let n = body.len();
    if n < 0x80 {
        d.push(u8::try_from(n).unwrap());
    } else {
        d.push(0x82);
        d.extend(u16::try_from(n).unwrap().to_be_bytes());
    }
    d.extend(body);
    d
}

/// SPNEGO's `NegTokenInit` offering NTLMSSP with `token` (RFC 4178).
fn spnego_init(token: &[u8]) -> Vec<u8> {
    const SPNEGO: &[u8] = &[0x06, 0x06, 0x2b, 0x06, 0x01, 0x05, 0x05, 0x02];
    const NTLMSSP: &[u8] = &[
        0x06, 0x0a, 0x2b, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x02, 0x0a,
    ];
    let mech_types = der(0xa0, &der(0x30, NTLMSSP));
    let mech_token = der(0xa2, &der(0x04, token));
    let mut seq = mech_types;
    seq.extend(mech_token);
    let init = der(0xa0, &der(0x30, &seq));
    let mut app = SPNEGO.to_vec();
    app.extend(init);
    der(0x60, &app)
}

/// A `SESSION_SETUP` carrying `token`, `MessageId` `id`.
fn session_setup(id: u64, token: &[u8]) -> Vec<u8> {
    let mut m = header(1, id, 0, 0, 0);
    m.extend(25u16.to_le_bytes());
    m.push(0); // Flags
    m.push(1); // SecurityMode
    m.extend(0u32.to_le_bytes());
    m.extend(0u32.to_le_bytes());
    m.extend(88u16.to_le_bytes()); // SecurityBufferOffset
    m.extend(u16::try_from(token.len()).unwrap().to_le_bytes());
    m.extend(0u64.to_le_bytes());
    m.extend(token);
    m
}

/// The SMB1 NEGOTIATE a client opens with, listing `SMB 2.002` and
/// `SMB 2.???` (MS-SMB2 3.3.5.3.1).
fn smb1_negotiate() -> Vec<u8> {
    let mut m = b"\xffSMB\x72".to_vec();
    m.extend([0; 4]); // Status
    m.push(0x18); // Flags
    m.extend(0xc853u16.to_le_bytes()); // Flags2
    m.extend([0; 12]);
    m.extend([0; 2]); // TID
    m.extend(0xfeffu16.to_le_bytes()); // PID
    m.extend([0; 4]); // UID, MID
    m.push(0); // WordCount
    let mut dialects = Vec::new();
    for d in ["NT LM 0.12", "SMB 2.002", "SMB 2.???"] {
        dialects.push(2);
        dialects.extend(d.as_bytes());
        dialects.push(0);
    }
    m.extend(u16::try_from(dialects.len()).unwrap().to_le_bytes());
    m.extend(dialects);
    m
}

/// Each seed, with the statuses `NetServer` answers it with.
fn seeds() -> Vec<(&'static str, Vec<u8>, Vec<u32>)> {
    let ntlm = ntlm_negotiate();
    let mut setup = frame(&negotiate_21());
    setup.extend(frame(&session_setup(1, &spnego_init(&ntlm))));
    let mut raw_ntlm = frame(&negotiate_21());
    raw_ntlm.extend(frame(&session_setup(1, &ntlm)));
    // Two ECHOs in one frame while a sign-on is under way (with no
    // session, established or not, an ECHO closes the connection).
    let mut chain = setup.clone();
    let mut two = header(13, 2, 0, 0, 72);
    two.extend(4u16.to_le_bytes());
    two.extend([0; 6]);
    two.extend(header(13, 3, 0, 0, 0));
    two.extend(4u16.to_le_bytes());
    two.extend([0; 2]);
    chain.extend(frame(&two));
    // A keepalive, then the 3.1.1 NEGOTIATE; then a transform message for a
    // session that does not exist, which closes the connection.
    let mut keepalive = vec![0x85, 0, 0, 0];
    keepalive.extend(SMB_NEGOTIATE_SEED);
    let mut transform = b"\xfdSMB".to_vec();
    transform.extend([0; 16]); // Signature
    transform.extend([0; 16]); // Nonce
    transform.extend(68u32.to_le_bytes()); // OriginalMessageSize
    transform.extend(0u16.to_le_bytes());
    transform.extend(1u16.to_le_bytes()); // Flags: encrypted
    transform.extend(5u64.to_le_bytes()); // SessionId
    transform.extend(header(13, 1, 5, 0, 0));
    transform.extend(4u16.to_le_bytes());
    transform.extend([0; 2]);
    keepalive.extend(frame(&transform));
    vec![
        ("smbconn", SMB_NEGOTIATE_SEED.to_vec(), vec![SUCCESS]),
        ("smbconn", frame(&smb1_negotiate()), vec![SUCCESS]),
        ("smbconn", setup, vec![SUCCESS, MORE_PROCESSING]),
        ("smbconn", raw_ntlm, vec![SUCCESS, MORE_PROCESSING]),
        ("smbconn", chain, vec![SUCCESS, MORE_PROCESSING, SUCCESS]),
        ("smbconn", keepalive, vec![SUCCESS]),
        ("smbmsg", negotiate_21()[64..].to_vec(), vec![]),
        (
            "smbmsg",
            session_setup(1, &spnego_init(&ntlm))[64..].to_vec(),
            vec![],
        ),
        ("smbmsg", two, vec![]),
        ("smbmsg", transform, vec![]),
    ]
}

#[test]
fn the_seeds_are_valid_and_in_the_corpus() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus");
    let update = std::env::var_os("QS400_UPDATE_SEEDS").is_some();
    let mut missing = Vec::new();
    for (target, s, want) in seeds() {
        if target == "smbconn" {
            assert_eq!(smb_server().fuzz_connection(&s), want, "{s:02x?}");
        }
        let t = TARGETS.iter().find(|t| t.name == target).unwrap();
        assert!(run_one(t, &s).is_none(), "{target} panics on a seed");
        let name = hex::encode(&Sha256::digest(&s)[..8]);
        let path = dir.join(target).join(&name);
        if path.is_file() {
            continue;
        }
        if update {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &s).unwrap();
        } else {
            missing.push(format!("{target}/{name}"));
        }
    }
    assert!(
        missing.is_empty(),
        "seeds missing (QS400_UPDATE_SEEDS=1): {missing:?}"
    );
}
