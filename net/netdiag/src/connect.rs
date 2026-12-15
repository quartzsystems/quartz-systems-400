// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The connection test (a QS/400 addition): a TCP connection to a port
//! within a time-out and, when asked, a TLS handshake over it through
//! the system's TLS engine (`net/tls`), which reports the protocol and
//! cipher agreed and the peer's certificate. The certificate is shown,
//! not judged: any is accepted, the handshake's signatures are still
//! checked. Nothing is sent after the handshake.

use std::net::{IpAddr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use crate::engines::{Names, target};
use crate::jobs::Sink;
use crate::model::{Connect, Family, Line};
use crate::msg;

/// `secs` since 1970 as `YYYY-MM-DD`.
fn date(secs: u64) -> String {
    x509kit::x509::iso_date(secs)
        .split('T')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// Connect and, when asked, shake hands, telling `out` the results.
pub fn run(c: &Connect, names: &dyn Names, out: &Sink) -> Result<(), Line> {
    let t = target(names, &c.host, Family::Any)?;
    let wait = Duration::from_secs(u64::from(c.timeout.max(1)));
    let to = SocketAddr::new(t.addr, c.port);
    let shown = t.name.clone().unwrap_or_else(|| t.addr.to_string());
    out.fact("Address", t.addr.to_string());
    let began = Instant::now();
    let mut s = match TcpStream::connect_timeout(&to, wait) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
            return Err(Line::new(
                msg::CONNECT_TIMEOUT,
                format!(
                    "Nothing answered on {shown} port {} within {} seconds.",
                    c.port, c.timeout
                ),
            ));
        }
        Err(e) => {
            return Err(Line::new(
                msg::CONNECT_FAILED,
                format!("The connection to {shown} port {} failed: {e}.", c.port),
            ));
        }
    };
    let ms = began.elapsed().as_millis();
    out.fact("Connected in", format!("{ms} ms"));
    if let Ok(local) = s.local_addr() {
        out.fact("Local address", local.to_string());
    }
    out.line(Line::new(
        msg::CONNECTED,
        format!("Connected to {shown} port {} in {ms} ms.", c.port),
    ));
    if !c.tls || out.stopped() {
        return Ok(());
    }
    let _ = s.set_read_timeout(Some(wait));
    let _ = s.set_write_timeout(Some(wait));
    handshake(&mut s, &c.host, t.addr, &shown, out)
}

fn tls_failed(shown: &str, why: impl std::fmt::Display) -> Line {
    Line::new(
        msg::TLS_FAILED,
        format!("The TLS handshake with {shown} failed: {why}."),
    )
}

/// The TLS handshake over `s` and what it agreed.
fn handshake(
    s: &mut TcpStream,
    host: &str,
    addr: IpAddr,
    shown: &str,
    out: &Sink,
) -> Result<(), Line> {
    let config = tls::config::http_client_config(true).map_err(|e| tls_failed(shown, e))?;
    let name = if host.parse::<IpAddr>().is_ok() {
        addr.to_string()
    } else {
        host.to_string()
    };
    let server = tls::config::server_name(&name).map_err(|e| tls_failed(shown, e))?;
    let mut engine =
        tls::engine::Engine::client(config, server).map_err(|e| tls_failed(shown, e))?;
    let began = Instant::now();
    engine.complete_io(s).map_err(|e| tls_failed(shown, e))?;
    let ms = began.elapsed().as_millis();
    let session = engine
        .session()
        .ok_or_else(|| tls_failed(shown, "no session was agreed"))?;
    let cipher = session.suite.map_or_else(
        || format!("0x{:04X}", session.suite_code),
        tls::suites::IbmSuite::iana_name,
    );
    let protocol = session.protocol.name().trim_start_matches('*').to_string();
    out.fact("TLS protocol", protocol.clone());
    out.fact("Cipher suite", cipher.clone());
    out.fact("Handshake", format!("{ms} ms"));
    match session
        .peer_certs
        .first()
        .map(|d| x509kit::x509::CertInfo::from_der(d))
    {
        Some(Ok(info)) => {
            out.fact("Certificate subject", info.subject.clone());
            out.fact("Certificate issuer", info.issuer.clone());
            out.fact("Valid from", date(info.not_before));
            out.fact("Valid until", date(info.not_after));
            if !info.san.is_empty() {
                out.fact("Alternative names", info.san.join(", "));
            }
            out.fact("SHA-256 fingerprint", info.sha256_colons());
        }
        Some(Err(e)) => out.fact("Certificate", format!("not readable: {e}")),
        None => out.fact("Certificate", "none sent"),
    }
    engine.close();
    let mut bye = Vec::new();
    if engine.take_output(&mut bye).is_ok() {
        let _ = std::io::Write::write_all(s, &bye);
    }
    out.line(Line::new(
        msg::TLS_DONE,
        format!("The TLS handshake with {shown} completed: {protocol}, {cipher}."),
    ));
    Ok(())
}
