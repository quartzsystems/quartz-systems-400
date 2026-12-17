// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `QTVTELNET`: the TN5250E server, `*TELNET` of the TCP servers
//! framework (`net/servers`), with `CHGTELNA`'s attributes from the
//! server table: `ALWSSL`, `TIMMRKTIMO` (timing marks, RFC 860) and
//! the exit points `QIBM_QTG_DEVINIT` and `QIBM_QTG_DEVTERM`, whose
//! programs run on the server's main thread. It listens on the telnet
//! port (and on 992 with TLS) and runs one session per connection on
//! its own thread, registered as a `QTVDEVICE` job of user `QTCP`: the
//! negotiation, a virtual display allocated through the storage
//! service, the sign-on display, then the interactive job it starts
//! for the user, whose records it moves between the job's device
//! socket and the connection. When the connection drops, `QDEVRCYACN`
//! says what becomes of the job; a disconnected job comes back when
//! its user signs on again, and ends after `QDSCJOBITV`.
//!
//! A display holds more than one job: a secondary job (`TFRSECJOB`,
//! System Request option 1) signs on beside the first, and group jobs
//! (`TFRGRPJOB`) start beside either. The session moves the display
//! between them: records go to the job it shows, the others' writes
//! are dropped, and a job that gets the display back is reset so it
//! sends its screen whole.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use ipc::chan::Chan;
use regfac::{ExitAnswer, ExitRegistry, ExitRequest};
use servers::attrs::telnet::TelnetAttrs;
use stg::tcp::{TcpOp, TcpReply};
use stg::{Client, JobInfo, Link, Shared};
use tn5250::ds::wdsf::{Model, printer_type_model};
use tn5250::record::Record;
use tn5250::screen::{Read as ModelRead, ScreenModel};
use tn5250::telnet;
use tn5250::telnet::server::{Negotiated, Server};
use wm::ctl::{FromJob, Start, ToJob};
use wm::dev::{self, FromDevice, ToDevice};
use wm::obj::jobd::JobD;
use wm::obj::sbsd::{PoolKind, Sbsd};

use super::apptrc::{self, Dir, Tracer};
use super::spawn::{self, Spawned};
use crate::display;

/// The TLS port.
pub const TLS_PORT: u16 = 992;

/// The certificate application ID of the telnet server.
const TELNET_APP_ID: &str = "QS400_TELNET_SERVER";

/// What a session asks the server's main thread for.
enum Ask {
    /// A job number; the answer comes back on the channel.
    JobNumber(Sender<Result<u32, String>>),
    /// Call an exit point's programs (`QIBM_QTG_DEVINIT`,
    /// `QIBM_QTG_DEVTERM`); they run on the main thread, which holds
    /// the server's runtime job.
    Exit(&'static str, Box<ExitRequest>, Sender<ExitAnswer>),
}

/// The jobs of a display whose connection dropped under `*DSC*`
/// recovery, the one it showed first.
struct Disconnected {
    user: String,
    device: String,
    held: Vec<Held>,
    since: Instant,
}

/// A job a session holds: its process, its device channel, the
/// senders its channel readers deliver through (the next session swaps
/// in its own, so no second reader is started), who signed on and the
/// side of the display it runs on (1 primary, 2 secondary).
struct Held {
    job: Spawned,
    dev_chan: Chan,
    dev_tx: SharedTx,
    ctl_tx: SharedTx,
    signed: sec::signon::SignedOn,
    side: u8,
}

impl Held {
    fn number(&self) -> u32 {
        self.job.start.number
    }

    /// The display is this job's again: it sends its screen whole.
    fn reset(&mut self, device: &str) {
        let _ = self.dev_chan.send(&FromDevice::Reset {
            device: device.to_string(),
        });
    }

    /// Deliver to `tx` from now on.
    fn deliver_to(&self, tx: &Sender<Ev>) {
        *self.dev_tx.lock().expect("sender") = tx.clone();
        *self.ctl_tx.lock().expect("sender") = tx.clone();
    }
}

/// The jobs at a display: the one it shows and the ones waiting.
struct Jobs {
    held: Vec<Held>,
    active: usize,
    /// Group transfers: a job and the job that transferred to it.
    came_from: Vec<(u32, u32)>,
}

impl Jobs {
    fn new(held: Vec<Held>) -> Self {
        Self {
            held,
            active: 0,
            came_from: Vec::new(),
        }
    }

    fn active(&mut self) -> &mut Held {
        &mut self.held[self.active]
    }

    fn active_number(&self) -> u32 {
        self.held[self.active].number()
    }

    fn index(&self, number: u32) -> Option<usize> {
        self.held.iter().position(|h| h.number() == number)
    }

    /// Show job `i` and reset it.
    fn switch(&mut self, i: usize, device: &str) {
        self.active = i;
        self.held[i].reset(device);
    }

    /// A job on the other side of the display: the one it showed last.
    fn other_side(&self) -> Option<usize> {
        let side = self.held[self.active].side;
        self.held.iter().position(|h| h.side != side)
    }

    /// A job that ended leaves; the job to show now when the display
    /// was its, `None` when no job is left or the display stays.
    fn remove(&mut self, number: u32, link: &mut Link) -> Option<usize> {
        let i = self.index(number)?;
        let mut h = self.held.remove(i);
        let _ = h.job.child.wait();
        let _ = link.grp_leave(number);
        let back = self
            .came_from
            .iter()
            .rev()
            .find(|(to, _)| *to == number)
            .map(|(_, from)| *from);
        self.came_from.retain(|(a, b)| *a != number && *b != number);
        if self.held.is_empty() {
            return None;
        }
        if i != self.active {
            if i < self.active {
                self.active -= 1;
            }
            return None;
        }
        let next = back
            .and_then(|n| self.index(n))
            .or_else(|| self.held.iter().position(|o| o.side == h.side))
            .unwrap_or(0);
        Some(next)
    }

    /// Every job, the one shown first.
    fn into_ordered(mut self) -> Vec<Held> {
        let first = self.held.remove(self.active);
        let mut out = vec![first];
        out.extend(self.held);
        out
    }
}

/// Tell the storage service which jobs the display holds.
fn report(link: &mut Link, device: &str, jobs: &Jobs) {
    let mut list: Vec<(u32, String, String, u8)> = Vec::new();
    let a = &jobs.held[jobs.active];
    list.push((
        a.number(),
        a.job.start.user.clone(),
        a.job.start.name.clone(),
        a.side,
    ));
    for (i, h) in jobs.held.iter().enumerate() {
        if i != jobs.active {
            list.push((
                h.number(),
                h.job.start.user.clone(),
                h.job.start.name.clone(),
                h.side,
            ));
        }
    }
    let _ = link.ws_set(device.to_string(), list);
}

/// A sender the reader threads look up before each delivery.
type SharedTx = Arc<Mutex<Sender<Ev>>>;

/// Read a job channel for the sessions, whichever one holds the job.
fn relay<T: ipc::Wire>(
    mut reader: Chan,
    tx: SharedTx,
    number: u32,
    map: impl Fn(T) -> Ev + Send + 'static,
) {
    std::thread::spawn(move || {
        while let Ok(m) = reader.recv::<T>() {
            let ev = map(m);
            let _ = tx.lock().expect("sender").send(ev);
        }
        let _ = tx.lock().expect("sender").send(Ev::JobGone(number));
    });
}

fn disconnected() -> &'static Mutex<Vec<Disconnected>> {
    static LIST: OnceLock<Mutex<Vec<Disconnected>>> = OnceLock::new();
    LIST.get_or_init(|| Mutex::new(Vec::new()))
}

/// The attributes `CHGTELNA` keeps in the server table, read when the
/// server starts.
fn attrs(link: &Shared) -> TelnetAttrs {
    match link.borrow_mut().with(|l| l.tcp(TcpOp::Servers)) {
        TcpReply::Servers { list } => list
            .into_iter()
            .find(|s| s.server == "*TELNET")
            .map(|s| TelnetAttrs::from_bag(&s.bag))
            .unwrap_or_default(),
        _ => TelnetAttrs::default(),
    }
}

/// `TIMMRKTIMO`: how long a connection may be silent before a timing
/// mark goes out, and how long the answer may take.
fn timemark() -> Duration {
    TIMEMARK
        .get()
        .copied()
        .unwrap_or(Duration::from_secs(u64::from(
            servers::attrs::telnet::TIMMRKTIMO_DFT,
        )))
}

static TIMEMARK: OnceLock<Duration> = OnceLock::new();

/// The server's runtime job for exit programs, made when a point first
/// has programs. Its console's control channel goes nowhere: the
/// server's own channel stays with the server.
struct ExitJob {
    console: Option<(crate::console::Console, Chan)>,
}

impl ExitJob {
    /// Call `point`'s programs for `req`. A point without programs
    /// allows at once, without a runtime job.
    fn call(&mut self, link: &Shared, start: &Start, point: &str, req: &ExitRequest) -> ExitAnswer {
        let mut reg = stg::remote::RemoteRegistry::new(Rc::clone(link));
        match reg.programs(point, req.format()) {
            Ok(p) if p.is_empty() => {
                return ExitAnswer {
                    allow: true,
                    outputs: req.parms(),
                    called: Vec::new(),
                    error: None,
                };
            }
            _ => {}
        }
        if self.console.is_none() {
            match Chan::pair() {
                Ok((ours, keep)) => {
                    let c = crate::console::Console::new(ours, link, start);
                    self.console = Some((c, keep));
                }
                Err(e) => {
                    return ExitAnswer {
                        allow: false,
                        outputs: req.parms(),
                        called: Vec::new(),
                        error: Some(e.to_string()),
                    };
                }
            }
        }
        let (c, _) = self.console.as_mut().expect("made");
        regfac::call_exit(&mut reg, c.job(), point, req)
    }
}

/// A message's text for the sign-on display, from its message file
/// over the link (there is no job yet).
fn say(link: &mut Link, m: &uim::engine::LineMsg) -> String {
    if let Some(t) = &m.text {
        return t.clone();
    }
    let file = sysapi::param::file_of(&m.id);
    link.describe(m.id.clone(), file.into(), "*LIBL".into())
        .ok()
        .flatten()
        .map_or_else(|| m.fallback(), |d| d.format(&d.data_of(&m.data)))
}

/// Run the server job. Never returns.
pub fn run(mut ctl: Chan, link: &Shared, start: &Start) -> ! {
    let a = attrs(link);
    let port = port_of(&start.rqsdta).unwrap_or(a.port);
    let _ = TIMEMARK.set(Duration::from_secs(u64::from(a.timmrktimo)));
    let host = link
        .borrow_mut()
        .with(|l| l.sysval("QSYSNAME".into()))
        .map_or_else(
            || "QS400".to_string(),
            |v| ccsid::from_ebcdic(&v.data).trim().to_string(),
        );
    let _ = SYSTEM.set(host.clone());
    let (ask_tx, ask_rx) = mpsc::channel::<Ask>();
    if a.plain() {
        match bind(port) {
            Ok(l) => {
                eprintln!("qsjob: QTVTELNET listening on port {port}");
                accept_loop(l, None, &ask_tx, &host);
                v6_loop(port, None, &ask_tx, &host);
            }
            Err(e) => crate::start::end(&mut ctl, &format!("port {port}: {e}")),
        }
    }
    if a.secure() {
        // Over the job's own link: a second link saying hello with the
        // job's number is refused.
        let tls = super::tls::app_server_config(&mut link.borrow_mut(), TELNET_APP_ID, &host)
            .and_then(|cfg| bind(TLS_PORT).map(|l| (l, cfg)).map_err(|e| e.to_string()));
        match tls {
            Ok((l, cfg)) => {
                eprintln!("qsjob: QTVTELNET listening on port {TLS_PORT} (TLS)");
                accept_loop(l, Some(Arc::clone(&cfg)), &ask_tx, &host);
                v6_loop(TLS_PORT, Some(cfg), &ask_tx, &host);
            }
            Err(e) => {
                super::netsvc::tls_not_started(link, "QTVTELNET", "TELNET", TLS_PORT, &e);
            }
        }
    }
    // The parent (the job that ran STRTCPSVR) may end long before the
    // server: only an explicit End from it counts, else ENDJOB and
    // ENDSBS reach the server through the subsystem's state.
    let mut ctl_reader = ctl.try_clone().expect("ctl");
    let (end_tx, end_rx) = mpsc::channel::<bool>();
    std::thread::spawn(move || {
        while let Ok(m) = ctl_reader.recv::<ToJob>() {
            if let ToJob::End { immediate } = m {
                let _ = end_tx.send(immediate);
                return;
            }
        }
    });
    let me = start.number;
    stg::remote::status(link, wm::job::Status::Selw, "");
    let mut last_sweep = Instant::now();
    let mut exits = ExitJob { console: None };
    loop {
        match ask_rx.recv_timeout(Duration::from_millis(500)) {
            Ok(Ask::JobNumber(reply)) => {
                let n = link.borrow_mut().with(Client::job_number);
                let _ = reply.send(n);
            }
            Ok(Ask::Exit(point, req, reply)) => {
                let _ = reply.send(exits.call(link, start, point, &req));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if end_rx.try_recv().is_ok() {
            break;
        }
        let state = link.borrow_mut().with(Client::sbs_state);
        if state.ending.is_some() || state.end_jobs.iter().any(|(n, _)| *n == me) {
            break;
        }
        if last_sweep.elapsed() >= Duration::from_secs(30) {
            last_sweep = Instant::now();
            let minutes = link
                .borrow_mut()
                .with(|l| l.sysval("QDSCJOBITV".into()))
                .map(|v| ccsid::from_ebcdic(&v.data).trim().to_string())
                .and_then(|s| s.parse::<u64>().ok());
            sweep(minutes);
        }
    }
    end_disconnected();
    let _ = ctl.send(&FromJob::Ending {
        reason: "ENDTCPSVR".into(),
    });
    std::process::exit(0)
}

/// End every job kept for a later sign-on.
pub(super) fn end_disconnected() {
    for d in disconnected().lock().expect("list").drain(..) {
        for h in d.held {
            end_job(h.job);
        }
    }
}

fn accept_loop(
    listener: TcpListener,
    tls: Option<Arc<rustls::ServerConfig>>,
    ask_tx: &Sender<Ask>,
    host: &str,
) {
    let ask_tx = ask_tx.clone();
    let host = host.to_string();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(stream) = conn else {
                continue;
            };
            let ask = ask_tx.clone();
            let host = host.clone();
            let tls = tls.clone();
            std::thread::spawn(move || {
                if let Err(e) = session(stream, tls, &ask, &host) {
                    eprintln!("qsjob: QTVDEVICE: {e}");
                }
            });
        }
    });
}

/// The same port on IPv6 beside the IPv4 socket; a system without IPv6
/// serves IPv4 only, said on the job's log line.
fn v6_loop(port: u16, tls: Option<Arc<rustls::ServerConfig>>, ask_tx: &Sender<Ask>, host: &str) {
    match servers::listen::bind_v6(port) {
        Ok(l) => {
            eprintln!("qsjob: QTVTELNET listening on port {port} (IPv6)");
            accept_loop(l, tls, ask_tx, host);
        }
        Err(e) => eprintln!("qsjob: QTVTELNET: port {port} on IPv6: {e}"),
    }
}

/// `PORT(n)` in the request data.
fn port_of(rqsdta: &str) -> Option<u16> {
    rqsdta
        .to_ascii_uppercase()
        .split_once("PORT(")
        .and_then(|(_, r)| r.split(')').next())
        .and_then(|n| n.trim().parse().ok())
}

fn bind(port: u16) -> std::io::Result<TcpListener> {
    let mut last = None;
    for _ in 0..20 {
        match TcpListener::bind(("0.0.0.0", port)) {
            Ok(l) => return Ok(l),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }
    Err(last.expect("tried"))
}

/// Disconnected jobs past `QDSCJOBITV` end.
pub(super) fn sweep(minutes: Option<u64>) {
    let Some(m) = minutes else {
        return;
    };
    let limit = Duration::from_secs(m * 60);
    let expired: Vec<Disconnected> = {
        let mut list = disconnected().lock().expect("list");
        let (gone, keep): (Vec<_>, Vec<_>) =
            list.drain(..).partition(|d| d.since.elapsed() >= limit);
        *list = keep;
        gone
    };
    for d in expired {
        for h in d.held {
            end_job(h.job);
        }
    }
}

fn end_job(mut job: Spawned) {
    let _ = job.chan.send(&ToJob::End { immediate: false });
    std::thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if matches!(job.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = job.child.kill();
    });
}

/// What a session's threads report to it.
enum Ev {
    /// Bytes from the connection.
    Tcp(Vec<u8>),
    /// The connection ended.
    TcpGone,
    /// A job (by number) wrote to its display.
    Write(u32, u8, Vec<u8>),
    /// A job released the display.
    Release,
    /// A job's control channel: it is ending, or something else.
    Job(u32, FromJob),
    /// A job's channels closed.
    JobGone(u32),
}

/// The connection, plain or TLS, owned by its I/O thread.
enum Stream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ServerConnection, TcpStream>>),
    /// The console's local socket from `slic`.
    Local(UnixStream),
}

impl Stream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Tls(s) => s.read(buf),
            Self::Local(s) => s.read(buf),
        }
    }

    fn write_all(&mut self, b: &[u8]) -> std::io::Result<()> {
        match self {
            Self::Plain(s) => s.write_all(b),
            Self::Tls(s) => s.write_all(b),
            Self::Local(s) => s.write_all(b),
        }
    }

    fn shutdown(&mut self) {
        match self {
            Self::Plain(s) => {
                let _ = s.shutdown(std::net::Shutdown::Both);
            }
            Self::Local(s) => {
                let _ = s.shutdown(std::net::Shutdown::Both);
            }
            Self::Tls(s) => {
                s.conn.send_close_notify();
                let _ = s.flush();
                let _ = s.sock.shutdown(std::net::Shutdown::Both);
            }
        }
    }
}

/// The session's side of the connection: bytes out go on `out`, bytes
/// in arrive as `Ev::Tcp` on the event channel.
struct Transport {
    out: Sender<Vec<u8>>,
}

impl Transport {
    fn send(&self, bytes: Vec<u8>) -> Result<(), String> {
        self.out
            .send(bytes)
            .map_err(|_| "the connection is closed".to_string())
    }

    fn record(&self, opcode: u8, data: Vec<u8>) -> Result<(), String> {
        self.send(telnet::record(&Record::new(opcode, data).encode()))
    }
}

/// Telnet's timing mark (RFC 860): `IAC DO TIMING-MARK`.
const DO_TM: [u8; 3] = [0xFF, 0xFD, 0x06];

/// `bytes` without the client's answers to a timing mark (`IAC WILL
/// TM`, `IAC WONT TM`), and whether there was one. A doubled `IAC` is
/// data.
fn strip_tm(bytes: &[u8]) -> (Vec<u8>, bool) {
    let mut out = Vec::with_capacity(bytes.len());
    let mut seen = false;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0xFF && i + 1 < bytes.len() {
            if bytes[i + 1] == 0xFF {
                out.extend_from_slice(&bytes[i..i + 2]);
                i += 2;
                continue;
            }
            if matches!(bytes[i + 1], 0xFB | 0xFC) && bytes.get(i + 2) == Some(&0x06) {
                seen = true;
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    (out, seen)
}

/// The I/O thread: writes what the session sends, reads what arrives.
/// A connection silent for `TIMMRKTIMO` gets a timing mark; one that
/// does not answer within as long again is gone.
fn io_thread(mut s: Stream, out_rx: &Receiver<Vec<u8>>, ev_tx: &Sender<Ev>) {
    let mut buf = vec![0u8; 65536];
    let mark = timemark();
    let mut heard = Instant::now();
    let mut asked: Option<Instant> = None;
    loop {
        match asked {
            Some(at) if at.elapsed() >= mark => {
                eprintln!(
                    "qsjob: QTVDEVICE: no answer to the timing mark in {}s",
                    mark.as_secs()
                );
                let _ = ev_tx.send(Ev::TcpGone);
                s.shutdown();
                return;
            }
            None if heard.elapsed() >= mark => {
                if s.write_all(&DO_TM).is_err() {
                    let _ = ev_tx.send(Ev::TcpGone);
                    return;
                }
                asked = Some(Instant::now());
            }
            _ => {}
        }
        loop {
            match out_rx.try_recv() {
                Ok(b) => {
                    if s.write_all(&b).is_err() {
                        let _ = ev_tx.send(Ev::TcpGone);
                        return;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    s.shutdown();
                    return;
                }
            }
        }
        match s.read(&mut buf) {
            Ok(0) => {
                let _ = ev_tx.send(Ev::TcpGone);
                return;
            }
            Ok(n) => {
                heard = Instant::now();
                asked = None;
                let (bytes, _) = strip_tm(&buf[..n]);
                if !bytes.is_empty() && ev_tx.send(Ev::Tcp(bytes)).is_err() {
                    s.shutdown();
                    return;
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => {
                let _ = ev_tx.send(Ev::TcpGone);
                return;
            }
        }
    }
}

/// Ask a display's client for another device name, as other systems do
/// when the one named is in use or not valid: the new name, or `None`
/// when the client offers none, the same one, or goes.
fn device_again(
    server: &mut Server,
    tr: &Transport,
    ev_rx: &Receiver<Ev>,
    old: &str,
) -> Result<Option<String>, String> {
    let before = server.env_answers;
    tr.send(server.ask_device())?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while server.env_answers == before {
        match ev_rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Ev::Tcp(bytes)) => {
                let (reply, _) = server.feed(&bytes);
                if !reply.is_empty() {
                    tr.send(reply)?;
                }
            }
            Ok(Ev::TcpGone) | Err(_) => return Ok(None),
            Ok(_) => {}
        }
    }
    let new = server
        .negotiated
        .var("DEVNAME")
        .unwrap_or_default()
        .to_ascii_uppercase();
    Ok((!new.is_empty() && new != old).then_some(new))
}

/// The system name the start-up response carries, set when the server
/// starts.
static SYSTEM: OnceLock<String> = OnceLock::new();

/// The start-up response record (RFC 4777): the code, the system and
/// the device.
fn startup_response(code: &str, device: &str) -> Vec<u8> {
    let system = SYSTEM.get().map_or("QS400", String::as_str);
    telnet::record(&tn5250::startup::encode(code, system, device))
}

/// One connection, start to end.
fn session(
    stream: TcpStream,
    tls: Option<Arc<rustls::ServerConfig>>,
    ask: &Sender<Ask>,
    host: &str,
) -> Result<(), String> {
    stream.set_nodelay(true).map_err(|e| e.to_string())?;
    let peer = stream
        .peer_addr()
        .map(|a| a.to_string())
        .unwrap_or_default();
    let addrs = (
        stream
            .peer_addr()
            .map(|a| a.ip().to_string())
            .unwrap_or_default(),
        stream
            .local_addr()
            .map(|a| a.ip().to_string())
            .unwrap_or_default(),
    );
    let local = stream
        .local_addr()
        .map(|a| a.to_string())
        .unwrap_or_default();
    let secure = tls.is_some();
    let s = match tls {
        None => {
            stream
                .set_read_timeout(Some(Duration::from_millis(50)))
                .map_err(|e| e.to_string())?;
            Stream::Plain(stream)
        }
        Some(cfg) => {
            let mut conn = rustls::ServerConnection::new(cfg).map_err(|e| e.to_string())?;
            let mut tcp = stream;
            while conn.is_handshaking() {
                conn.complete_io(&mut tcp)
                    .map_err(|e| format!("{peer}: TLS handshake: {e}"))?;
            }
            tcp.set_read_timeout(Some(Duration::from_millis(50)))
                .map_err(|e| e.to_string())?;
            Stream::Tls(Box::new(rustls::StreamOwned::new(conn, tcp)))
        }
    };
    // The session is a job of its own in the active job table.
    let (tx, rx) = mpsc::channel();
    ask.send(Ask::JobNumber(tx)).map_err(|e| e.to_string())?;
    let number = rx.recv().map_err(|e| e.to_string())??;
    let mut link = {
        let chan = Chan::connect(Path::new(stg::SOCKET)).map_err(|e| e.to_string())?;
        let mut l = Link::over(chan);
        l.hello(JobInfo {
            name: "QTVDEVICE".into(),
            user: "QTCP".into(),
            number,
            kind: 'B',
            subtype: ' ',
            subsystem: "QSYSWRK".into(),
            pid: std::process::id(),
            handle: u64::from(number),
            jobd: "QSYS/QSYSJOBD".into(),
            class: "QSYS/QSYSCLS20".into(),
            pool: "*BASE".into(),
            ..JobInfo::default()
        })
        .map_err(|e| e.to_string())??;
        l
    };
    let at = Conn {
        peer: &peer,
        addrs: &addrs,
        secure,
        ask: Some(ask),
    };
    // TRCTCPAPP APP(*TELNET): the connection's start and end.
    let mut trace = Tracer::new(apptrc::TELNET, &format!("{number:06}/QTCP/QTVDEVICE"));
    trace.ends(&peer, &local);
    let how = if secure { "TLS" } else { "TCP" };
    trace.record(&mut link, Dir::Event, &format!("CONNECT {how} {peer}"));
    let r = serve(s, &at, &mut link, host);
    let end = match &r {
        Ok(()) => "END".to_string(),
        Err(e) => format!("END {e}"),
    };
    trace.record(&mut link, Dir::Event, &end);
    trace.finish(&mut link);
    r
}

/// The console's session (`docs/TN5250.md`, "The console as a
/// client"): the same negotiation and device over a local socket from
/// `slic`, always for `QSCONSOLE`, with the console job's own link and
/// no exit programs.
pub(super) fn console_session(
    stream: UnixStream,
    link: &mut Link,
    host: &str,
) -> Result<(), String> {
    stream
        .set_read_timeout(Some(Duration::from_millis(50)))
        .map_err(|e| e.to_string())?;
    let none = (String::new(), String::new());
    let at = Conn {
        peer: "console",
        addrs: &none,
        secure: false,
        ask: None,
    };
    serve(Stream::Local(stream), &at, link, host)
}

/// Where a connection comes from: the peer, its addresses, TLS, and
/// the server's main thread (`None` for the console, which runs no
/// exit programs).
struct Conn<'a> {
    peer: &'a str,
    addrs: &'a (String, String),
    secure: bool,
    ask: Option<&'a Sender<Ask>>,
}

/// A connection's negotiation, its device, then the device's sign-on
/// and jobs until it goes.
#[allow(clippy::too_many_lines)] // the negotiation, then the device
fn serve(s: Stream, at: &Conn<'_>, link: &mut Link, host: &str) -> Result<(), String> {
    let peer = at.peer;
    let console = at.ask.is_none();
    let (ev_tx, ev_rx) = mpsc::channel::<Ev>();
    let (out_tx, out_rx) = mpsc::channel::<Vec<u8>>();
    {
        let ev_tx = ev_tx.clone();
        std::thread::spawn(move || io_thread(s, &out_rx, &ev_tx));
    }
    let tr = Transport { out: out_tx };
    let seed = sec::random::bytes::<8>()
        .map_err(|e| format!("{peer}: no seed for password substitutes: {e}"))?;
    let mut server = Server::new(seed);
    tr.send(server.opening())?;
    let deadline = Instant::now() + Duration::from_secs(30);
    while !server.done {
        let ev = ev_rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| format!("{peer}: negotiation timed out"))?;
        match ev {
            Ev::Tcp(bytes) => {
                let (reply, _records) = server.feed(&bytes);
                if !reply.is_empty() {
                    tr.send(reply)?;
                }
            }
            Ev::TcpGone => return Err(format!("{peer}: closed during negotiation")),
            _ => {}
        }
    }
    let neg = server.negotiated.clone();
    let mut requested = neg.var("DEVNAME").unwrap_or_default().to_ascii_uppercase();
    let mut desc = exit_session(&neg, &requested, at.addrs, at.secure);
    // The exit program is told whether the client's password checked
    // out before it decides (`INIT0100` connection description).
    desc.secure.0 = at.ask.is_some() && verify_client(&neg, seed, link);
    // An exit program that ran decides automatic sign-on, whatever
    // QRMTSIGN says; `Some` holds the profile, library, program and menu.
    let mut exit_decides = false;
    let mut exit_user: Option<(String, String, String, String)> = None;
    let printer = printer_type_model(&neg.terminal_type).is_some();
    if let Some(ask) = at.ask {
        // The console display is the console's, never a network session's.
        if requested == display::CONSOLE_DEVICE {
            if printer {
                let _ = tr.send(startup_response(
                    tn5250::startup::code::NOT_VALID,
                    &requested,
                ));
                return Err(format!("{peer}: {requested} is the console"));
            }
            match device_again(&mut server, &tr, &ev_rx, &requested)? {
                Some(n) if n != display::CONSOLE_DEVICE => {
                    requested = n;
                    desc.device.clone_from(&requested);
                }
                _ => return Err(format!("{peer}: {requested} is the console")),
            }
        }
        // QIBM_QTG_DEVINIT: the exit programs may refuse the connection
        // or name its device.
        let init = exit(ask, DEVINIT, ExitRequest::DevInit(desc.clone()));
        if !init.allow {
            return Err(format!("{peer}: refused by the {DEVINIT} exit program"));
        }
        let out = regfac::formats::telnet::init_out(&init.outputs);
        if !init.called.is_empty() && !out.device.is_empty() {
            requested = out.device.to_ascii_uppercase();
            desc.device.clone_from(&requested);
        }
        if !init.called.is_empty() {
            exit_decides = true;
            if out.autosignon && !out.user.0.trim().is_empty() {
                exit_user = Some(out.user.clone());
            } else {
                eprintln!(
                    "qsjob: QTVTELNET: {peer}: {DEVINIT} gave no automatic sign-on (flag {}, user '{}'{})",
                    out.autosignon,
                    out.user.0.trim(),
                    init.error
                        .as_ref()
                        .map_or_else(String::new, |e| format!(", {e}"))
                );
            }
        }
        if let Some((ptype, pmodel)) = printer_type_model(&neg.terminal_type) {
            let r = printer_session(
                &tr,
                &mut server,
                link,
                &ev_rx,
                &requested,
                ptype,
                pmodel,
                peer,
            );
            let _ = exit(ask, DEVTERM, ExitRequest::DevTerm(desc));
            return r;
        }
    } else {
        // The console's device is free whenever its session starts: the
        // jobs it kept are taken back by signing on again.
        requested = display::CONSOLE_DEVICE.to_string();
        let _ = link.device_status(requested.clone(), 1);
    }
    let model = Model::from_terminal_type(&neg.terminal_type).unwrap_or_default();
    let (devtype, devmodel) = model.device_type_model();
    let kbdtype = neg.var("KBDTYPE").unwrap_or_else(|| "USB".into());
    let allocate = |link: &mut Link, name: &str| {
        link.device_allocate(
            name.to_string(),
            devtype.into(),
            devmodel.into(),
            kbdtype.clone(),
        )
        .map_err(|e| e.to_string())
    };
    // A display gets no start-up response record, as other systems send
    // none: a device in use or not valid is asked for again once, then
    // the connection closes.
    let device = match allocate(link, &requested)? {
        Ok(d) => d,
        Err(code) if !requested.is_empty() && !console => {
            match device_again(&mut server, &tr, &ev_rx, &requested)? {
                Some(n) => {
                    requested = n;
                    desc.device.clone_from(&requested);
                    allocate(link, &requested)?.map_err(|c| format!("{peer}: no device: {c}"))?
                }
                None => return Err(format!("{peer}: no device: {code}")),
            }
        }
        Err(code) => return Err(format!("{peer}: no device: {code}")),
    };
    // QRMTSIGN: *VERIFY and *SAMEPRF sign on automatically; *FRCSIGNON,
    // *REJECT and a pass-through program show the sign-on display (IBM's
    // Telnet table), unless an exit program decided.
    let rmtsign = link
        .sysval("QRMTSIGN".into())
        .ok()
        .flatten()
        .map(|v| ccsid::from_ebcdic(&v.data).trim().to_ascii_uppercase())
        .unwrap_or_default();
    let auto = if console {
        None
    } else if exit_decides {
        exit_user.and_then(|u| exit_signon(link, &u, &device))
    } else if rmtsign.starts_with("*VERIFY") || rmtsign.starts_with("*SAMEPRF") {
        auto_signon(&neg, seed, link, &device, at.secure)
    } else {
        None
    };
    if auto.is_none() && !console && (exit_decides || neg.var("USER").is_some()) {
        eprintln!(
            "qsjob: QTVTELNET: {peer}: the sign-on display (QRMTSIGN {rmtsign}, exit program {exit_decides})"
        );
    }
    let r = serve_device(
        &tr,
        &mut server,
        link,
        &ev_rx,
        &ev_tx,
        &device,
        model,
        host,
        auto,
        peer,
    );
    // A device whose job waits disconnected stays in recovery pending.
    let kept = disconnected()
        .lock()
        .expect("list")
        .iter()
        .any(|d| d.device == device);
    if !kept {
        let _ = link.device_status(device.clone(), 1);
    }
    desc.device = device;
    if let Some(ask) = at.ask {
        let _ = exit(ask, DEVTERM, ExitRequest::DevTerm(desc));
    }
    r
}

/// The telnet exit points.
const DEVINIT: &str = "QIBM_QTG_DEVINIT";
/// The session-end point.
const DEVTERM: &str = "QIBM_QTG_DEVTERM";

/// The session as the exit programs see it.
fn exit_session(
    neg: &Negotiated,
    device: &str,
    addrs: &(String, String),
    secure: bool,
) -> regfac::formats::telnet::Session {
    let upper = |v: &str| neg.var(v).unwrap_or_default().to_ascii_uppercase();
    let num = |v: &str, d: i32| neg.var(v).and_then(|s| s.trim().parse().ok()).unwrap_or(d);
    regfac::formats::telnet::Session {
        user: (
            upper("USER"),
            upper("IBMCURLIB"),
            upper("IBMPROGRAM"),
            upper("IBMIMENU"),
        ),
        device: device.to_string(),
        keyboard: upper("KBDTYPE"),
        code_page: (num("CODEPAGE", 37), num("CHARSET", 697)),
        addrs: addrs.clone(),
        ws_type: neg.terminal_type.clone(),
        secure: (neg.var_bytes("IBMSUBSPW").is_some(), secure),
        env: Vec::new(),
    }
}

/// Call a point's programs on the server's main thread. When the
/// server cannot answer in time, the request is refused.
fn exit(ask: &Sender<Ask>, point: &'static str, req: ExitRequest) -> ExitAnswer {
    let fallback = ExitAnswer {
        allow: false,
        outputs: req.parms(),
        called: Vec::new(),
        error: Some(format!("{point}: the server did not answer")),
    };
    let (tx, rx) = mpsc::channel();
    if ask.send(Ask::Exit(point, Box::new(req), tx)).is_err() {
        return fallback;
    }
    rx.recv_timeout(Duration::from_secs(60)).unwrap_or(fallback)
}

/// A printer session: the named printer device, its writer started,
/// and the writer's print records (RFC 2877, built by
/// `tn5250::print`) carried to the client and the client's responses
/// back, until the connection drops. The writer of a session that
/// ended earlier may still be ending: it is waited for, then started.
#[allow(clippy::too_many_arguments)]
fn printer_session(
    tr: &Transport,
    server: &mut Server,
    link: &mut Link,
    ev_rx: &Receiver<Ev>,
    requested: &str,
    devtype: &str,
    model: &str,
    peer: &str,
) -> Result<(), String> {
    let device = match link
        .device_allocate(
            requested.to_string(),
            devtype.into(),
            model.into(),
            String::new(),
        )
        .map_err(|e| e.to_string())?
    {
        Ok(d) => d,
        Err(code) => {
            let _ = tr.send(startup_response(&code[..4.min(code.len())], requested));
            return Err(format!("{peer}: no printer device: {code}"));
        }
    };
    tr.send(startup_response(tn5250::startup::code::STARTED, &device))?;
    let path = dev::socket(&device);
    let _ = std::fs::create_dir_all(dev::DIR);
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).map_err(|e| format!("{path}: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    start_writer(link, &device)?;
    let mut writer: Option<Chan> = None;
    let r = loop {
        if writer.is_none() {
            match listener.accept() {
                Ok((c, _)) => {
                    c.set_nonblocking(false).map_err(|e| e.to_string())?;
                    c.set_read_timeout(Some(Duration::from_millis(50)))
                        .map_err(|e| e.to_string())?;
                    writer = Some(Chan::new(c));
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => break Err(e.to_string()),
            }
        }
        if let Some(w) = writer.as_mut() {
            match w.recv::<ToDevice>() {
                Ok(ToDevice::Print { record }) => tr.send(telnet::record(&record))?,
                Ok(ToDevice::Write { opcode, data }) => tr.record(opcode, data)?,
                Err(ipc::WireError::Io(ref e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Ok(ToDevice::Release) | Err(_) => writer = None,
            }
        }
        match ev_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(Ev::Tcp(bytes)) => {
                let (reply, records) = server.feed(&bytes);
                if !reply.is_empty() {
                    tr.send(reply)?;
                }
                // The client's responses go to the writer as they came.
                for record in records {
                    if let Some(w) = writer.as_mut() {
                        let _ = w.send(&FromDevice::Printed { record });
                    }
                }
            }
            Ok(Ev::TcpGone) | Err(mpsc::RecvTimeoutError::Disconnected) => break Ok(()),
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    };
    if let Some(mut w) = writer.take() {
        let _ = w.send(&FromDevice::Gone);
    }
    let _ = std::fs::remove_file(&path);
    let _ = link.exec(format!("ENDWTR WTR({device}) OPTION(*IMMED)"));
    let _ = link.device_status(device, 1);
    r
}

/// Start writer `device` for a printer session. A writer of that name
/// that is ending (its session's `ENDWTR`) is waited for, up to 30
/// seconds; one that runs on serves this session from its next file.
fn start_writer(link: &mut Link, device: &str) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let started = link
            .exec(format!("STRPRTWTR DEV({device}) WTR({device})"))
            .map_err(|e| e.to_string())?;
        let first = started.text.lines().next().unwrap_or("").to_string();
        if !first.starts_with("CPF3313") {
            if first.starts_with("CPF") {
                eprintln!("qsjob: QTVDEVICE: {device}: {}", started.text.trim());
            }
            return Ok(());
        }
        let ending = link
            .wtr_list()
            .map_err(|e| e.to_string())?
            .iter()
            .any(|w| w.0 == device && w.2 == "END");
        if !ending || Instant::now() >= deadline {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Whether the client sent `USER` with an RFC 4777 substitute that is
/// the profile's password (checked, nothing changed).
fn verify_client(neg: &Negotiated, seed: [u8; 8], link: &mut Link) -> bool {
    let (Some(user), Some(cs), Some(sub)) = (
        neg.var("USER"),
        neg.var_bytes("IBMRSEED"),
        neg.var_bytes("IBMSUBSPW"),
    ) else {
        return false;
    };
    let Ok(client_seed) = <[u8; 8]>::try_from(cs) else {
        return false;
    };
    let proof = sec::signon::Substitute {
        server_seed: seed,
        client_seed,
        substitute: sub.to_vec(),
    };
    link.telnet_verify(user.to_ascii_uppercase(), proof)
        .unwrap_or(false)
}

/// An exit program's automatic sign-on: its profile signed on without a
/// password, its program, menu and library taken as the sign-on
/// display's fields would be.
fn exit_signon(
    link: &mut Link,
    user: &(String, String, String, String),
    device: &str,
) -> Option<sec::signon::SignedOn> {
    let (prf, curlib, pgm, menu) = user;
    match link.telnet_exit_signon(prf.trim().to_ascii_uppercase(), device.to_string()) {
        Ok(Ok(mut s)) => {
            apply_typed(
                &mut s,
                &[
                    String::new(),
                    String::new(),
                    pgm.clone(),
                    menu.clone(),
                    curlib.clone(),
                ],
            );
            Some(s)
        }
        Ok(Err(r)) => {
            eprintln!(
                "qsjob: QTVTELNET: the exit program's sign-on of {}: {} {}",
                prf.trim(),
                r.msgid,
                r.text
            );
            None
        }
        Err(e) => {
            eprintln!(
                "qsjob: QTVTELNET: the exit program's sign-on of {}: {e}",
                prf.trim()
            );
            None
        }
    }
}

/// RFC 4777: the user's substitute checked against the password
/// store; the signed-on user when it matched. An empty seed carries
/// Access for Web's ticket (64 hex characters, used up either way) or
/// the password itself, either accepted only over TLS. A refusal goes
/// to `QSYSOPR` with its reason; the client gets the sign-on display.
fn auto_signon(
    neg: &Negotiated,
    seed: [u8; 8],
    link: &mut Link,
    device: &str,
    tls: bool,
) -> Option<sec::signon::SignedOn> {
    let user = neg.var("USER")?.to_ascii_uppercase();
    match try_auto_signon(neg, seed, link, device, tls, &user) {
        Ok(s) => Some(s),
        Err(why) => {
            let text = format!("Automatic sign-on of {user} at device {device} refused: {why}.");
            eprintln!("qsjob: QTVTELNET: {text}");
            let m = wm::obj::msgq::QMsg {
                kind: wm::obj::msgq::MsgKind::Info,
                severity: 20,
                msgid: servers::msg::AUTO_SIGNON_REFUSED.into(),
                msgf: ("QTCPMSG".into(), "QSYS".into()),
                // &1 the user, &2 the device, &3 the reason.
                data: cmd::error::data(&[(&user, 10), (device, 10), (&why, 128)]),
                text,
                ..wm::obj::msgq::QMsg::default()
            };
            if let Err(e) = link.msgq_send("*SYSOPR".into(), m) {
                eprintln!("qsjob: QSYSOPR: {e}");
            }
            None
        }
    }
}

fn try_auto_signon(
    neg: &Negotiated,
    seed: [u8; 8],
    link: &mut Link,
    device: &str,
    tls: bool,
    user: &str,
) -> Result<sec::signon::SignedOn, String> {
    let refused = |r: sec::signon::Refused| format!("{} {}", r.msgid, r.text.trim());
    let client_seed = neg.var_bytes("IBMRSEED").ok_or("no IBMRSEED")?;
    let sub = neg.var_bytes("IBMSUBSPW").ok_or("no IBMSUBSPW")?;
    if client_seed.is_empty() {
        // A ticket is never tried as a password: a refused one would
        // count as a wrong password and in the end disable the profile.
        if let Some(ticket) = qapd::tickets::parse_hex(sub) {
            return link
                .telnet_ticket(user.to_string(), ticket.0.to_vec(), device.to_string(), tls)
                .map_err(|e| e.to_string())?
                .map_err(|r| format!("the ticket: {}", refused(r)));
        }
        if !tls {
            return Err("a password without a seed is accepted only over TLS".into());
        }
        let password = clear_password(sub);
        return link
            .sign_on(user.to_string(), password, device.to_string(), false)
            .map_err(|e| e.to_string())?
            .map_err(refused);
    }
    let cs: [u8; 8] = client_seed
        .try_into()
        .map_err(|_| format!("a client seed of {} bytes", client_seed.len()))?;
    let proof = sec::signon::Substitute {
        server_seed: seed,
        client_seed: cs,
        substitute: sub.to_vec(),
    };
    link.sign_on_substitute(user.to_string(), device.to_string(), proof)
        .map_err(|e| e.to_string())?
        .map_err(refused)
}

/// A password sent without a seed: ASCII as the other environment
/// values are, or EBCDIC from a client that encodes it so.
fn clear_password(b: &[u8]) -> String {
    if b.iter().all(|c| (0x20..0x7F).contains(c)) {
        String::from_utf8_lossy(b).into_owned()
    } else {
        ccsid::from_ebcdic(b)
    }
}

/// The sign-on display and the jobs behind it, until the connection
/// goes.
#[allow(clippy::too_many_arguments)] // the session's parts
fn serve_device(
    tr: &Transport,
    server: &mut Server,
    link: &mut Link,
    ev_rx: &Receiver<Ev>,
    ev_tx: &Sender<Ev>,
    device: &str,
    model: Model,
    host: &str,
    mut auto: Option<sec::signon::SignedOn>,
    peer: &str,
) -> Result<(), String> {
    let mut message = String::new();
    loop {
        link.device_status(device.to_string(), 2)
            .map_err(|e| e.to_string())??;
        let signed = if let Some(s) = auto.take() {
            s
        } else {
            let mut stash = VecDeque::new();
            let shown = sign_on_display(
                tr, server, link, ev_rx, device, model, host, &message, false, &mut stash,
            )?;
            let SignOn::Signed(s) = shown else {
                return Ok(());
            };
            *s
        };
        message.clear();
        link.device_status(device.to_string(), 3)
            .map_err(|e| e.to_string())??;
        let at = Place {
            tr,
            device,
            model,
            host,
            peer,
        };
        // A job that cannot start (no subsystem takes the device) is
        // said on the sign-on display; a connection that went ends there.
        match run_job(&at, server, link, ev_rx, ev_tx, &signed) {
            Ok(Outcome::SignedOff(m)) => message = m,
            Ok(Outcome::ConnectionGone) => return Ok(()),
            Err(e) => {
                eprintln!("qsjob: QTVDEVICE: {peer}: {e}");
                message = say(link, &crate::panels::line(&e));
            }
        }
    }
}

enum Outcome {
    SignedOff(String),
    ConnectionGone,
}

/// How a sign-on display ended.
enum SignOn {
    /// A user signed on.
    Signed(Box<sec::signon::SignedOn>),
    /// F3 or F12 on a secondary job's sign-on.
    Cancelled,
    /// The connection went away.
    Gone,
}

/// Where a session's jobs run: the connection and the display.
struct Place<'a> {
    tr: &'a Transport,
    device: &'a str,
    model: Model,
    host: &'a str,
    peer: &'a str,
}

/// `QPWDLVL`, a binary system value (4 bytes, big-endian).
fn password_level(link: &mut Link) -> Option<u8> {
    let v = link.sysval("QPWDLVL".into()).ok().flatten()?;
    level_of(v.kind, &v.data)
}

/// The libraries the sign-on display file is looked for in: the system
/// library list (`QSYSLIBL`), with `QSYS` last when it is not on it.
fn sign_on_libraries(link: &mut Link) -> Vec<String> {
    let mut v: Vec<String> = link
        .sysval("QSYSLIBL".into())
        .ok()
        .flatten()
        .map(|v| {
            ccsid::from_ebcdic(&v.data)
                .split_whitespace()
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if !v.iter().any(|l| l == "QSYS") {
        v.push("QSYS".into());
    }
    v
}

pub(crate) fn level_of(kind: sysapi::SysValKind, data: &[u8]) -> Option<u8> {
    let n = match kind {
        sysapi::SysValKind::Bin => i32::from_be_bytes(data.get(..4)?.try_into().ok()?),
        sysapi::SysValKind::Char => ccsid::from_ebcdic(data).trim().parse().ok()?,
    };
    u8::try_from(n).ok()
}

/// Show the sign-on display until a sign-on is accepted. A secondary
/// job's (`cancel`) leaves with F3 or F12; the jobs' events that arrive
/// meanwhile wait in `stash`.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_lines)] // the display, its help and the checks of one sign-on
fn sign_on_display(
    tr: &Transport,
    server: &mut Server,
    link: &mut Link,
    ev_rx: &Receiver<Ev>,
    device: &str,
    model: Model,
    host: &str,
    message: &str,
    cancel: bool,
    stash: &mut VecDeque<Ev>,
) -> Result<SignOn, String> {
    let subsystem = subsystem_for(link, device).map_or_else(|| "QINTER".into(), |(s, _)| s);
    let long = password_level(link).is_some_and(|l| l >= 2);
    let mut m = ScreenModel::new(model.wide());
    let mut message = message.to_string();
    // The sign-on is the shipped display file, QDSIGNON2 from password
    // level 2, the first found on the system library list (a secondary
    // language library ahead of QSYS gives its sign-on); the interim
    // panel stands in when the file is missing.
    let file = if long { "QDSIGNON2" } else { "QDSIGNON" };
    let mut rt = sign_on_libraries(link)
        .into_iter()
        .find_map(|lib| {
            link.dsp_open(file.into(), lib, "*JOB".into())
                .ok()
                .and_then(Result::ok)
        })
        .and_then(|(b, _)| dspf::decode(&b).ok())
        .map(|df| dspf::rt::Runtime::new(df, model.wide()));
    let env = sign_on_env(link, host);
    // Help or F1 on the sign-on: the help specification's module, full
    // screen, until the next key.
    let mut help: Option<dspf::help::HelpSpec> = None;
    loop {
        if let Some(h) = help.as_ref()
            && let Some(screen) = sign_on_help(h, model.wide())
        {
            m = ScreenModel::new(model.wide());
            display::uim::apply(&screen, &mut m);
        } else if let Some(rt) = rt.as_mut() {
            let rec = rt.file().record("SIGNON").cloned();
            let Some(rec) = rec else {
                return Err("QDSIGNON has no SIGNON format".into());
            };
            let out = display::dds::out_buffer(
                &rec,
                &[
                    ("QSYSNAME", host),
                    ("SBSNAME", &subsystem),
                    ("DEVNAME", device),
                ],
            );
            rt.write(&mut m, &env, "SIGNON", &out, &[])
                .map_err(|e| e.to_string())?;
            if !message.is_empty() {
                m.error_line(&message, tn5250::ds::attr::WHITE);
                m.alarm();
            }
        } else {
            let p = wm::panels::sign_on(host, &subsystem, device, long, &message);
            display::render(&p, &mut m);
        }
        let out = m.render(ModelRead::MdtFields);
        tr.record(out.opcode, out.data)?;
        let rec = loop {
            match ev_rx.recv() {
                Ok(Ev::Tcp(bytes)) => {
                    let (reply, records) = server.feed(&bytes);
                    if !reply.is_empty() {
                        tr.send(reply)?;
                    }
                    if let Some(r) = records.into_iter().find_map(|b| Record::decode(&b).ok()) {
                        break r;
                    }
                }
                Ok(Ev::TcpGone) | Err(_) => return Ok(SignOn::Gone),
                Ok(other) => stash.push_back(other),
            }
        };
        let Some(inb) = m.accept(&rec.data) else {
            continue;
        };
        let key = display::key_of(rec.flags, inb.aid);
        if help.take().is_some() {
            m = ScreenModel::new(model.wide());
            continue;
        }
        if matches!(key, Some(1 | wm::dev::key::HELP))
            && let Some(h) = rt.as_ref().and_then(|r| r.help_at(inb.row, inb.col))
        {
            help = Some(h);
            continue;
        }
        if cancel && matches!(key, Some(3 | 12)) {
            return Ok(SignOn::Cancelled);
        }
        if key != Some(0) {
            continue;
        }
        let v: Vec<String> = match rt.as_mut() {
            Some(rt) => match rt.input(&mut m, &env, "SIGNON", inb.aid, (inb.row, inb.col)) {
                Ok(input) => rt.file().record("SIGNON").map_or_else(Vec::new, |rec| {
                    ["USERID", "PASSWRD", "PROGRAM", "MENU", "CURLIB"]
                        .iter()
                        .map(|n| display::dds::in_text(rec, &input.record, n).unwrap_or_default())
                        .collect()
                }),
                Err(p) => {
                    message = p.to_string();
                    continue;
                }
            },
            None => m.values(),
        };
        let user = v.first().map_or("", |s| s.trim()).to_ascii_uppercase();
        let password = v.get(1).map_or("", |s| s.trim()).to_string();
        if user.is_empty() {
            message = say(link, &uim::engine::LineMsg::error("CPD9BB7", &[]));
            continue;
        }
        let checked = link
            .sign_on(
                user,
                password,
                device.to_string(),
                device == display::CONSOLE_DEVICE,
            )
            .map_err(|e| e.to_string())?;
        match checked {
            Ok(mut s) => {
                apply_typed(&mut s, &v);
                return Ok(SignOn::Signed(Box::new(s)));
            }
            Err(r) => message = r.text,
        }
    }
}

/// The sign-on's help module as a full-screen help display, from the
/// shipped panel group (the sign-on runs before any job can open one).
fn sign_on_help(h: &dspf::help::HelpSpec, wide: bool) -> Option<uim::Screen> {
    let name = h.group.rsplit('/').next().unwrap_or(&h.group);
    let src = uim::shipped::source(name)?;
    let c = uim::compile(
        src,
        &uim::NoImbeds,
        &uim::NoImports,
        &uim::CompileOpts::default(),
    );
    let g = c.group?;
    let opts = uim::render::Options {
        wide,
        ..uim::render::Options::default()
    };
    uim::render_help(&g, &h.module, &opts).ok()
}

/// The sign-on display's environment: the clock and the system's date
/// format, no user yet.
fn sign_on_env(link: &mut Link, host: &str) -> dspf::rt::Env {
    let now = link.now().unwrap_or_default();
    let mut sysval = |name: &str| {
        link.sysval(name.into())
            .ok()
            .flatten()
            .map(|v| ccsid::from_ebcdic(&v.data).trim().to_string())
            .unwrap_or_default()
    };
    let formats = ccsid::nls::Formats::parse(
        &sysval("QDATFMT"),
        &sysval("QDATSEP"),
        &sysval("QTIMSEP"),
        &sysval("QDECFMT"),
    );
    display::dds::env_from(&now, formats, "", host)
}

/// What the sign-on display's fields may change, as `LMTCPB` allows.
fn apply_typed(s: &mut sec::signon::SignedOn, v: &[String]) {
    let typed = |i: usize| {
        v.get(i)
            .map(|f| f.trim().to_ascii_uppercase())
            .filter(|f| !f.is_empty())
    };
    let (program, menu, curlib) = match s.lmtcpb.as_str() {
        "*YES" => (false, false, false),
        "*PARTIAL" => (false, true, false),
        _ => (true, true, true),
    };
    if let (true, Some(m)) = (menu, typed(3)) {
        s.inlmnu = m;
    }
    if let (true, Some(c)) = (curlib, typed(4)) {
        s.curlib = c;
    }
    if let (true, Some(p)) = (program, typed(2)) {
        s.inlpgm = p;
    }
}

/// The active subsystem whose workstation entries take the device: a
/// name entry for it, else a type entry for every device; with the
/// subsystem's description.
/// Whether a work station type entry takes `device`: every display,
/// the virtual ones, their types, or the console for `*CONS`.
fn type_entry_matches(entry: &str, device: &str) -> bool {
    matches!(entry, "*ALL" | "*VRT" | "3179" | "3477")
        || (entry == "*CONS" && device == crate::display::CONSOLE_DEVICE)
}

fn subsystem_for(link: &mut Link, device: &str) -> Option<(String, Sbsd)> {
    let found = active_subsystem_for(link, device);
    if found.is_some() || device != crate::display::CONSOLE_DEVICE {
        return found;
    }
    // The restricted state: the console signs on to the controlling
    // subsystem, which is not active.
    let ctl = link
        .sysval("QCTLSBSD".into())
        .ok()
        .flatten()
        .map(|v| ccsid::from_ebcdic(&v.data))
        .unwrap_or_default();
    let mut parts = ctl.split_whitespace();
    let name = parts.next().unwrap_or("QCTL").to_string();
    let lib = parts.next().unwrap_or("QSYS").to_string();
    let b = link
        .wm_object(format!("{lib}/{name}"), "*SBSD".into())
        .ok()?
        .ok()?;
    Sbsd::decode(&b).ok().map(|d| (name, d))
}

fn active_subsystem_for(link: &mut Link, device: &str) -> Option<(String, Sbsd)> {
    let active = link.sbs_list().ok()?;
    let mut by_type = None;
    for s in active {
        let Ok(Ok(b)) = link.wm_object(format!("QSYS/{}", s.name), "*SBSD".into()) else {
            continue;
        };
        let Ok(d) = Sbsd::decode(&b) else {
            continue;
        };
        if d.wsns.iter().any(|w| {
            w.name == device
                || w.name
                    .strip_suffix('*')
                    .is_some_and(|p| device.starts_with(p))
        }) {
            return Some((s.name, d));
        }
        if by_type.is_none() && d.wsts.iter().any(|w| type_entry_matches(&w.name, device)) {
            by_type = Some((s.name.clone(), d));
        }
    }
    by_type
}

/// Where a sign-on's job runs: job description, class, program, pool.
struct Routed {
    subsystem: String,
    jobd: String,
    class: String,
    program: String,
    pool: String,
}

fn route(link: &mut Link, device: &str, profile_jobd: &str) -> Result<Routed, String> {
    let (sbs, d) = subsystem_for(link, device)
        .ok_or_else(|| format!("CPF1109 no subsystem has a work station entry for {device}"))?;
    let wse = d
        .wsns
        .iter()
        .find(|w| {
            w.name == device
                || w.name
                    .strip_suffix('*')
                    .is_some_and(|p| device.starts_with(p))
        })
        .or_else(|| d.wsts.iter().find(|w| type_entry_matches(&w.name, device)))
        .ok_or_else(|| format!("CPF1109 subsystem {sbs} has no work station entry for {device}"))?;
    let jobd = if wse.jobd.0 == "*USRPRF" && !profile_jobd.is_empty() {
        if profile_jobd.contains('/') {
            profile_jobd.to_string()
        } else {
            format!("QGPL/{profile_jobd}")
        }
    } else if wse.jobd.0.starts_with('*') {
        "QGPL/QDFTJOBD".to_string()
    } else {
        format!("{}/{}", wse.jobd.1, wse.jobd.0)
    };
    let jb = link
        .wm_object(jobd.clone(), "*JOBD".into())
        .map_err(|e| e.to_string())??;
    let jd = JobD::decode(&jb).map_err(|e| e.to_string())?;
    let r = d
        .route(&jd.rtgdta)
        .ok_or_else(|| format!("CPF1226 no routing entry in {sbs} for '{}'", jd.rtgdta))?;
    let kind = d.pool(r.pool).map_or(PoolKind::Base, |p| p.kind);
    Ok(Routed {
        pool: match kind {
            PoolKind::Private => format!("{sbs}/{}", r.pool),
            k => k.name(),
        },
        subsystem: sbs,
        jobd,
        class: format!("{}/{}", r.cls.1, r.cls.0),
        program: format!("{}/{}", r.pgm.1, r.pgm.0),
    })
}

/// Start a job at the display for a sign-on, with readers on its
/// channels delivering to the session.
fn hold(
    link: &mut Link,
    at: &Place<'_>,
    signed: &sec::signon::SignedOn,
    side: u8,
    ev_tx: &Sender<Ev>,
) -> Result<Held, String> {
    let (job, dev_chan) = start_job(link, at.device, at.model, signed.clone())?;
    let n = job.start.number;
    // The job's device channel and control channel, read on threads
    // that outlive this session.
    let dev_tx: SharedTx = Arc::new(Mutex::new(ev_tx.clone()));
    let ctl_tx: SharedTx = Arc::new(Mutex::new(ev_tx.clone()));
    relay::<ToDevice>(
        dev_chan.try_clone().map_err(|e| e.to_string())?,
        Arc::clone(&dev_tx),
        n,
        move |m| match m {
            ToDevice::Write { opcode, data } => Ev::Write(n, opcode, data),
            // A display job sends no printer records.
            ToDevice::Release | ToDevice::Print { .. } => Ev::Release,
        },
    );
    relay::<FromJob>(
        job.chan.try_clone().map_err(|e| e.to_string())?,
        Arc::clone(&ctl_tx),
        n,
        move |m| Ev::Job(n, m),
    );
    Ok(Held {
        job,
        dev_chan,
        dev_tx,
        ctl_tx,
        signed: signed.clone(),
        side,
    })
}

/// Keep the display's jobs for a later sign-on of their user.
fn keep(jobs: Jobs, device: &str) {
    let user = jobs.held[jobs.active].job.start.user.clone();
    disconnected().lock().expect("list").push(Disconnected {
        user,
        device: device.to_string(),
        held: jobs.into_ordered(),
        since: Instant::now(),
    });
}

/// End every job of the display.
fn end_all(jobs: Jobs) {
    for mut h in jobs.held {
        let _ = h.dev_chan.send(&FromDevice::Gone);
        end_job(h.job);
    }
}

/// Start the user's job (or take back the disconnected ones) and move
/// records between the job the display shows and the connection until
/// the last job ends or the connection drops. Secondary and group jobs
/// start and take the display on their jobs' requests.
#[allow(clippy::too_many_lines)] // one arm per event
fn run_job(
    at: &Place<'_>,
    server: &mut Server,
    link: &mut Link,
    ev_rx: &Receiver<Ev>,
    ev_tx: &Sender<Ev>,
    signed: &sec::signon::SignedOn,
) -> Result<Outcome, String> {
    let (tr, device) = (at.tr, at.device);
    let taken = {
        let mut list = disconnected().lock().expect("list");
        list.iter()
            .position(|d| d.user == signed.user)
            .map(|i| list.remove(i))
    };
    let mut jobs = if let Some(d) = taken {
        let _ = link.device_status(d.device.clone(), 1);
        // The readers started by the first session go on; they deliver
        // here now.
        for h in &d.held {
            h.deliver_to(ev_tx);
        }
        let mut jobs = Jobs::new(d.held);
        jobs.active().reset(device);
        jobs
    } else {
        Jobs::new(vec![hold(link, at, signed, 1, ev_tx)?])
    };
    report(link, device, &jobs);
    // `QINACTITV`: minutes without input before `QINACTMSGQ` acts.
    let inactive_after = link
        .sysval("QINACTITV".into())
        .ok()
        .flatten()
        .and_then(|v| ccsid::from_ebcdic(&v.data).trim().parse::<u64>().ok())
        .filter(|m| *m > 0)
        .map(|m| Duration::from_secs(m * 60));
    let mut last_input = Instant::now();
    let mut last_inactive_check = Instant::now();
    let mut last_end_check = Instant::now();
    let mut queue: VecDeque<Ev> = VecDeque::new();
    let outcome = loop {
        // ENDJOB and ENDSBS reach the session's jobs here, each second: no
        // monitor holds them.
        if last_end_check.elapsed() >= Duration::from_secs(1) {
            last_end_check = Instant::now();
            let numbers: Vec<u32> = jobs.held.iter().map(Held::number).collect();
            for (n, immediate) in link.ws_end_requests(numbers).unwrap_or_default() {
                if let Some(i) = jobs.index(n) {
                    let _ = jobs.held[i].job.chan.send(&ToJob::End { immediate });
                }
            }
        }
        let ev = if let Some(e) = queue.pop_front() {
            e
        } else {
            match ev_rx.recv_timeout(Duration::from_secs(1)) {
                Ok(ev) => ev,
                Err(mpsc::RecvTimeoutError::Disconnected) => break Outcome::ConnectionGone,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if last_inactive_check.elapsed() < Duration::from_secs(30) {
                        continue;
                    }
                    last_inactive_check = Instant::now();
                    if inactive_after.is_some_and(|d| last_input.elapsed() >= d) {
                        let action = link.sysval("QINACTMSGQ".into()).ok().flatten().map_or_else(
                            || "*ENDJOB".into(),
                            |v| ccsid::from_ebcdic(&v.data).trim().to_string(),
                        );
                        match action.split_whitespace().next().unwrap_or("*ENDJOB") {
                            "*ENDJOB" => {
                                end_all(jobs);
                                let _ = link.ws_set(device.to_string(), Vec::new());
                                return Ok(Outcome::SignedOff(
                                    "The job ended: the display was inactive too long.".into(),
                                ));
                            }
                            "*DSCJOB" => {
                                keep(jobs, device);
                                return Ok(Outcome::SignedOff(
                                    "Job disconnected after inactivity; sign on again to return to it."
                                        .into(),
                                ));
                            }
                            queue_name => {
                                let (q, lib) = action.split_once(' ').map_or(
                                    (queue_name.to_string(), "QSYS".to_string()),
                                    |(q, l)| (q.to_string(), l.trim().to_string()),
                                );
                                let _ = link.exec(format!(
                                    "SNDMSG MSG('Display {device} has been inactive for the QINACTITV interval.') TOMSGQ({lib}/{q})"
                                ));
                                last_input = Instant::now();
                            }
                        }
                    }
                    continue;
                }
            }
        };
        match ev {
            Ev::Tcp(bytes) => {
                let (reply, records) = server.feed(&bytes);
                if !reply.is_empty() {
                    tr.send(reply)?;
                }
                for b in records {
                    if let Ok(r) = Record::decode(&b) {
                        last_input = Instant::now();
                        let _ = jobs.active().dev_chan.send(&FromDevice::Record {
                            flags: r.flags,
                            opcode: r.opcode,
                            data: r.data,
                        });
                    }
                }
            }
            Ev::TcpGone => {
                let action = link.sysval("QDEVRCYACN".into()).ok().flatten().map_or_else(
                    || "*DSCMSG".into(),
                    |v| ccsid::from_ebcdic(&v.data).trim().to_string(),
                );
                if action.starts_with("*ENDJOB") {
                    end_all(jobs);
                    let _ = link.ws_set(device.to_string(), Vec::new());
                } else {
                    eprintln!(
                        "qsjob: QTVDEVICE: {} dropped; jobs of {} kept ({action})",
                        at.peer, signed.user
                    );
                    let _ = link.device_status(device.to_string(), 4);
                    keep(jobs, device);
                }
                return Ok(Outcome::ConnectionGone);
            }
            // Only the job the display shows writes to it.
            Ev::Write(n, opcode, data) => {
                if n == jobs.active_number() {
                    tr.record(opcode, data)?;
                }
            }
            Ev::Job(n, FromJob::Ending { .. }) | Ev::JobGone(n) => {
                if let Some(next) = jobs.remove(n, link) {
                    jobs.switch(next, device);
                }
                if jobs.held.is_empty() {
                    break Outcome::SignedOff(String::new());
                }
                report(link, device, &jobs);
            }
            Ev::Job(_, FromJob::Disconnect) => {
                // `DSCJOB`: the sign-on display, the jobs kept.
                keep(jobs, device);
                return Ok(Outcome::SignedOff(
                    "Job disconnected; sign on again to return to it.".into(),
                ));
            }
            Ev::Job(n, FromJob::SecondaryJob) if n == jobs.active_number() => {
                if let Some(i) = jobs.other_side() {
                    jobs.switch(i, device);
                    report(link, device, &jobs);
                    continue;
                }
                let side = 3 - jobs.active().side;
                let shown = sign_on_display(
                    tr, server, link, ev_rx, device, at.model, at.host, "", true, &mut queue,
                )?;
                match shown {
                    SignOn::Signed(s) => match hold(link, at, &s, side, ev_tx) {
                        Ok(h) => {
                            jobs.held.push(h);
                            jobs.active = jobs.held.len() - 1;
                            report(link, device, &jobs);
                        }
                        Err(e) => {
                            eprintln!("qsjob: QTVDEVICE: secondary job: {e}");
                            jobs.active().reset(device);
                        }
                    },
                    SignOn::Cancelled => jobs.active().reset(device),
                    SignOn::Gone => queue.push_front(Ev::TcpGone),
                }
            }
            Ev::Job(n, FromJob::GroupTransfer { job }) if n == jobs.active_number() => {
                let target = if job == 0 {
                    jobs.came_from
                        .iter()
                        .rev()
                        .find(|(to, _)| *to == n)
                        .map(|(_, from)| *from)
                } else {
                    Some(job)
                };
                let side = jobs.active().side;
                match target.and_then(|t| jobs.index(t)) {
                    Some(i) if jobs.held[i].side == side && i != jobs.active => {
                        let t = jobs.held[i].number();
                        jobs.came_from.push((t, n));
                        jobs.switch(i, device);
                        report(link, device, &jobs);
                    }
                    _ => jobs.active().reset(device),
                }
            }
            Ev::Job(
                n,
                FromJob::GroupStart {
                    group,
                    name,
                    text,
                    program,
                },
            ) if n == jobs.active_number() => {
                // The new group job: the same user, its program first,
                // Command Entry when it names none; no sign-on panels.
                let mut s = jobs.active().signed.clone();
                s.next = sec::signon::Next::Start;
                s.show_info = false;
                if program.is_empty() {
                    s.inlpgm = "*NONE".into();
                    s.inlmnu = "*NONE".into();
                } else {
                    s.inlpgm = program;
                    s.inlmnu = "*SIGNOFF".into();
                }
                let side = jobs.active().side;
                match hold(link, at, &s, side, ev_tx) {
                    Ok(h) => {
                        let new = h.number();
                        let _ = link.grp_join(group, name, text, new);
                        jobs.came_from.push((new, n));
                        jobs.held.push(h);
                        jobs.active = jobs.held.len() - 1;
                        report(link, device, &jobs);
                    }
                    Err(e) => {
                        eprintln!("qsjob: QTVDEVICE: group job: {e}");
                        jobs.active().reset(device);
                    }
                }
            }
            Ev::Job(_, FromJob::GroupEnd { job }) => {
                if let Some(i) = jobs.index(job) {
                    let _ = jobs.held[i].job.chan.send(&ToJob::End { immediate: false });
                }
            }
            Ev::Job(
                _,
                FromJob::PowerDown {
                    immediate,
                    delay,
                    restart,
                    iplsrc,
                },
            ) => {
                let _ = link.power_down(immediate, delay, restart, iplsrc);
            }
            Ev::Job(_, FromJob::Output { text }) => eprint!("{text}"),
            Ev::Release | Ev::Job(..) => {}
        }
    };
    let _ = link.ws_set(device.to_string(), Vec::new());
    Ok(outcome)
}

/// Spawn the interactive job for a sign-on with the device socket
/// ready for it, and take its connection.
fn start_job(
    link: &mut Link,
    device: &str,
    model: Model,
    mut signed: sec::signon::SignedOn,
) -> Result<(Spawned, Chan), String> {
    let r = route(link, device, &signed.jobd)?;
    let number = link.job_number().map_err(|e| e.to_string())??;
    let path = dev::socket(device);
    let _ = std::fs::create_dir_all(dev::DIR);
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).map_err(|e| format!("{path}: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let program = if signed.inlpgm == "*NONE" {
        String::new()
    } else {
        std::mem::take(&mut signed.inlpgm)
    };
    let _ = model;
    let start = Start {
        name: device.to_string(),
        user: signed.user.clone(),
        number,
        handle: u64::from(number),
        kind: 'I',
        subsystem: r.subsystem,
        role: "INTER".into(),
        jobd: r.jobd,
        class: r.class,
        program: r.program,
        rqsdta: program,
        pool: r.pool,
        lda: Vec::new(),
        signon: Some(signed),
        device: device.to_string(),
    };
    let mut s = spawn::job(start)?;
    spawn::ready(&mut s)?;
    let until = Instant::now() + Duration::from_secs(10);
    let conn = loop {
        match listener.accept() {
            Ok((c, _)) => break c,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() > until {
                    let _ = s.chan.send(&ToJob::End { immediate: true });
                    return Err(format!("job {} did not open its display", s.start.name));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    conn.set_nonblocking(false).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&path);
    Ok((s, Chan::new(conn)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_level_is_binary() {
        use sysapi::SysValKind;
        assert_eq!(level_of(SysValKind::Bin, &2i32.to_be_bytes()), Some(2));
        assert_eq!(level_of(SysValKind::Bin, &0i32.to_be_bytes()), Some(0));
        assert_eq!(level_of(SysValKind::Bin, &[0, 0]), None);
        // Read as text, the binary 3 was no number at all.
        assert_eq!(
            level_of(SysValKind::Char, &ccsid::to_ebcdic("3").unwrap()),
            Some(3)
        );
    }

    #[test]
    fn port_from_request_data() {
        assert_eq!(port_of(""), None);
        assert_eq!(port_of("PORT(2323)"), Some(2323));
    }

    #[test]
    fn timing_mark_answers_are_taken_out() {
        let (b, seen) = strip_tm(&[1, 0xFF, 0xFC, 0x06, 2]);
        assert_eq!((b, seen), (vec![1, 2], true));
        let (b, seen) = strip_tm(&[0xFF, 0xFB, 0x06]);
        assert_eq!((b, seen), (vec![], true));
        // A doubled IAC is data, so what follows it is too.
        let data = [0xFF, 0xFF, 0xFB, 0x06, 0xFF, 0xEF];
        assert_eq!(strip_tm(&data), (data.to_vec(), false));
    }

    #[test]
    fn startup_response_is_a_record() {
        let r = startup_response("I902", "QPADEV0001");
        assert_eq!(&r[r.len() - 2..], &[0xFF, 0xEF]);
        let d = tn5250::startup::decode(&r[..r.len() - 2]).unwrap();
        assert_eq!((d.code.as_str(), d.device.as_str()), ("I902", "QPADEV0001"));
    }
}
