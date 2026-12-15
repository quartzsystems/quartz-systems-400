// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! What `host` prints: one line a record (`x has address a`, `x mail is
//! handled by 10 m.`), the not-found line and the server preamble.

use super::types::{rcode, rtype};

/// The line `host` prints for a record: owner (without its final dot),
/// type and data in presentation form.
#[must_use]
pub fn line(name: &str, t: u16, data: &str) -> String {
    let n = name;
    let d = data;
    match t {
        rtype::A => format!("{n} has address {d}"),
        rtype::AAAA => format!("{n} has IPv6 address {d}"),
        rtype::CNAME => format!("{n} is an alias for {d}"),
        rtype::MX => format!("{n} mail is handled by {d}"),
        rtype::NS => format!("{n} name server {d}"),
        rtype::PTR => format!("{n} domain name pointer {d}"),
        rtype::TXT => format!("{n} descriptive text {d}"),
        t => format!("{n} has {} record {d}", rtype::name(t)),
    }
}

/// `Using domain server:` and the server's lines.
#[must_use]
pub fn server_preamble(name: &str, addr: &str, port: u16) -> String {
    format!("Using domain server:\nName: {name}\nAddress: {addr}#{port}\nAliases: \n\n")
}

/// `Host x not found: 3(NXDOMAIN)`.
#[must_use]
pub fn not_found(qname: &str, code: u16) -> String {
    format!("Host {qname} not found: {code}({})\n", rcode::name(code))
}

/// `x has no MX record`.
#[must_use]
pub fn no_record(qname: &str, t: u16) -> String {
    format!("{qname} has no {} record\n", rtype::name(t))
}

/// `Trying "x"` before a verbose answer.
#[must_use]
pub fn trying(qname: &str) -> String {
    format!("Trying \"{qname}\"\n")
}

/// `Received N bytes from S#P in T ms` after a verbose answer.
#[must_use]
pub fn received(bytes: usize, server: &str, port: u16, ms: u128) -> String {
    format!("Received {bytes} bytes from {server}#{port} in {ms} ms\n")
}

/// `-C`: the heading of one name server's `SOA`.
#[must_use]
pub fn nameserver(addr: &str) -> String {
    format!("Nameserver {addr}:\n")
}

/// `;; connection timed out; no servers could be reached`.
#[must_use]
pub fn timed_out() -> String {
    ";; connection timed out; no servers could be reached\n".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        assert_eq!(
            line("a.b", rtype::A, "10.0.0.1"),
            "a.b has address 10.0.0.1"
        );
        assert_eq!(
            line("a.b", rtype::MX, "10 m.a.b."),
            "a.b mail is handled by 10 m.a.b."
        );
        assert_eq!(
            line("a.b", 257, "0 issue \"x\""),
            "a.b has CAA record 0 issue \"x\""
        );
        assert_eq!(not_found("x", 3), "Host x not found: 3(NXDOMAIN)\n");
    }
}
