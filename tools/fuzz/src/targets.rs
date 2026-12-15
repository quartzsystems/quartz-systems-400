// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Every parser that takes bytes from outside the system, as a fuzz
//! target: `run` must return (any `Err` is fine) and never panic or hang.

use std::io::Cursor;
use std::sync::OnceLock;

/// One fuzz target.
pub struct Target {
    /// Its name on the command line and in `tools/fuzz/corpus/`.
    pub name: &'static str,
    /// What it covers.
    pub what: &'static str,
    /// The code under test.
    pub run: fn(&[u8]),
    /// Seed inputs for an empty corpus.
    pub seeds: &'static [&'static [u8]],
    /// Tokens mutations insert.
    pub dict: &'static [&'static [u8]],
    /// The longest input tried.
    pub max_len: usize,
}

fn text(data: &[u8]) -> String {
    String::from_utf8_lossy(data).into_owned()
}

fn dds(data: &[u8]) {
    let (src, _) = dds::Source::from_text(&text(data));
    let opts = dds::CompileOpts::default();
    let _ = dds::compile_pf(&src, &dds::NoRefs, &opts);
    let _ = dds::compile_lf(&src, &dds::NoRefs, &opts);
    let _ = dds::compile_prtf(&src, &dds::NoRefs, &opts);
}

/// The shipped command definitions, built once.
fn commands() -> &'static cmd::analyze::MemSource {
    static DEFS: OnceLock<cmd::analyze::MemSource> = OnceLock::new();
    DEFS.get_or_init(|| {
        let mut mem = cmd::analyze::MemSource::default();
        for (n, _) in sys_cpps::defs::DEFS {
            if let Ok(o) = sys_cpps::install::object(n, 0) {
                mem.put(o.def);
            }
        }
        mem
    })
}

/// The shipped definitions as a source the analyzer reads.
struct Shipped;

impl cmd::analyze::CmdSource for Shipped {
    fn lookup(
        &mut self,
        name: &str,
        lib: Option<&str>,
    ) -> cmd::error::Result<Option<(cmd::payload::CmdObject, String)>> {
        if lib.is_some_and(|l| l != "QSYS" && l != "*LIBL") {
            return Ok(None);
        }
        Ok(commands()
            .cmds
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, o)| (o.clone(), "QSYS".to_string())))
    }
}

fn cl(data: &[u8]) {
    let mut src = Shipped;
    let mut env = cmd::analyze::Env::new(&mut src);
    env.setting = cmd::analyze::Setting {
        interactive: false,
        program: true,
        exec: false,
        module: false,
        syntax_only: false,
    };
    let opts = cl::Options {
        name: "FUZZ".into(),
        ..cl::Options::default()
    };
    let _ = cl::compile(&text(data), &opts, &mut env, &mut cl::NoFiles);
}

fn rpg(data: &[u8]) {
    let member = rpgfront::Member::from_text("FUZZ", "QRPGLESRC", "FUZZ", &text(data));
    let opts = rpgfront::reader::Options {
        defines: Vec::new(),
        copynest: 32,
    };
    let _ = rpgfront::front(member, &mut rpgfront::NoIncludes, &opts);
}

fn tn5250(data: &[u8]) {
    let _ = tn5250::ds::parse::parse(data);
    let _ = tn5250::record::Record::decode(data);
    let mut p = tn5250::telnet::Parser::new();
    let _ = p.feed(data);
    let mut m = tn5250::screen::ScreenModel::new(false);
    m.field(5, 10, 20, 0x24, "", tn5250::ds::field::Ffw::default(), &[]);
    let _ = m.accept(data);
}

fn qap(data: &[u8]) {
    let mut r = qapd::frames::FrameReader::new();
    r.push(data);
    while let Ok(Some(env)) = r.next_frame() {
        let b = &env.body;
        let _ = ipc::decode::<qap_proto::ops::ifs::ListDirectory>(b);
        let _ = ipc::decode::<qap_proto::ops::ifs::PathRef>(b);
        let _ = ipc::decode::<qap_proto::ops::ifs::ReadFile>(b);
        let _ = ipc::decode::<qap_proto::ops::ifs::FromTo>(b);
        qap_v8(b);
        debug_bodies(b);
    }
    let _ = ipc::decode::<qap_proto::Envelope>(data);
}

/// QAP version 8's request bodies (`Develop`, `Jobs`, `Sql` 12 and 13).
fn qap_v8(b: &[u8]) {
    use qap_proto::ops::{develop as d, jobs as j, sql as s};
    let _ = ipc::decode::<d::SetLibraryList>(b);
    let _ = ipc::decode::<d::ListLibraries>(b);
    let _ = ipc::decode::<d::ListObjects>(b);
    let _ = ipc::decode::<d::DescribeObject>(b);
    let _ = ipc::decode::<d::ListMembers>(b);
    let _ = ipc::decode::<d::ReadMember>(b);
    let _ = ipc::decode::<d::WriteMember>(b);
    let _ = ipc::decode::<d::MemberRef>(b);
    let _ = ipc::decode::<d::CreateMember>(b);
    let _ = ipc::decode::<d::CopyMember>(b);
    let _ = ipc::decode::<d::RenameMember>(b);
    let _ = ipc::decode::<d::ChangeMember>(b);
    let _ = ipc::decode::<d::CompileReply>(b);
    let _ = ipc::decode::<j::ListJobs>(b);
    let _ = ipc::decode::<j::JobLog>(b);
    let _ = ipc::decode::<j::JobRef>(b);
    let _ = ipc::decode::<j::EndJob>(b);
    let _ = ipc::decode::<s::ListRoutines>(b);
    let _ = ipc::decode::<s::ListIndexes>(b);
}

/// The `Debug` service's bodies (QAP version 9).
fn debug_bodies(b: &[u8]) {
    use qap_proto::ops::debug as d;
    let _ = ipc::decode::<d::Start>(b);
    let _ = ipc::decode::<d::AddProgram>(b);
    let _ = ipc::decode::<d::SetBreakpoints>(b);
    let _ = ipc::decode::<d::Resume>(b);
    let _ = ipc::decode::<d::Variables>(b);
    let _ = ipc::decode::<d::Eval>(b);
    let _ = ipc::decode::<d::SetServiceEntry>(b);
    let _ = ipc::decode::<d::Stopped>(b);
    let _ = ipc::decode::<d::DebugEnded>(b);
}

fn hostsvr(data: &[u8]) {
    let _ = hostsvr::Frame::decode(data);
    let _ = hostsvr::codec::decode(hostsvr::Dir::Request, data);
    let _ = hostsvr::codec::decode(hostsvr::Dir::Reply, data);
}

fn hostsvr_rmtcmd(data: &[u8]) {
    use hostsvr::rmtcmd::{call_parameters, parameters};
    if let Ok(f) = hostsvr::Frame::decode(data)
        && let Ok(ps) = call_parameters(&f.template, &f.params)
    {
        for p in ps.iter().filter(|p| p.length <= 1 << 20) {
            let _ = p.value();
        }
    }
    let (params, _) = hostsvr::frame::param::split(data);
    let _ = parameters(&params);
}

fn save(data: &[u8]) {
    if let Ok(mut r) = savfmt::Reader::new(Cursor::new(data)) {
        for _ in 0..64 {
            match r.next_object() {
                Ok(Some(_)) => {}
                _ => break,
            }
        }
    }
    let _ = savfmt::read_index(&mut Cursor::new(data));
}

fn ptf(data: &[u8]) {
    let _ = ptf::package::open(data, &[[7u8; 32]]);
    let _ = ptf::PtfHeader::decode(data);
    let _ = ptf::group::verify_signed(&text(data), &[[7u8; 32]]);
}

fn rsp(data: &[u8]) {
    let _ = instmedia::Response::parse(&text(data));
}

fn iso(data: &[u8]) {
    let img = optical::MemImage::new(data.to_vec());
    if let Ok(iso) = optical::IsoImage::open(img) {
        let root = iso.root().clone();
        if let Ok(list) = iso.list(&root) {
            for e in list.iter().take(16) {
                let _ = iso.list(e);
            }
        }
    }
}

fn journal(data: &[u8]) {
    // A receiver's entries one after another, as replay reads them.
    let mut rest = data;
    for _ in 0..64 {
        let Ok(len) = jrn::Entry::announced_len(rest) else {
            break;
        };
        if len == 0 || len > rest.len() {
            break;
        }
        if let Ok(e) = jrn::Entry::decode(&rest[..len]) {
            let _ = jrn::RecordImage::decode(&e.data);
        }
        rest = &rest[len..];
    }
    let _ = jrn::RecordImage::decode(data);
}

fn drda(data: &[u8]) {
    if let Ok(chain) = ddm::wire::dss::decode_chain(data) {
        for d in &chain {
            if let ddm::wire::dss::Payload::Raw(b) = &d.payload {
                let _ = ddm::wire::object::decode_all(b);
            }
        }
    }
    let _ = ddm::wire::object::decode_all(data);
}

fn smtp(data: &[u8]) {
    let _ = mail::smtp::replies(data);
    let _ = mail::Address::parse(&text(data));
}

fn ftp(data: &[u8]) {
    let mut host = ftp::memhost::MemHost::new(&[("BOB", "SECRET")]);
    host.add_library("BOBLIB");
    let mut s = ftp::Session::new(
        host,
        ftp::Config::new(servers::attrs::ftp::FtpAttrs::default(), "QS400T"),
    );
    let mut net = ftp::net::mem::MemNet::default();
    let _ = s.greet(&mut net);
    for line in text(data).lines().take(64) {
        if s.handle(line, &mut net) != ftp::Flow::Continue {
            break;
        }
        let _ = net.take_replies();
    }
}

fn ssh(data: &[u8]) {
    let _ = sshd::transport::read_ident(&mut Cursor::new(data));
    let mut o = sshd::transport::packet::Opener::default();
    let mut c = Cursor::new(data);
    for _ in 0..16 {
        match o.read(&mut c) {
            Ok(p) => {
                let _ = sshd::transport::algo::KexInit::decode(&p);
            }
            Err(_) => break,
        }
    }
    let _ = sshd::transport::algo::KexInit::decode(data);
}

fn nbss(data: &[u8]) {
    let mut buf = data.to_vec();
    while let Ok(Some(_)) = netserver::nbss::take_frame(&mut buf, 1 << 17) {}
    let _ = netserver::nbss::NbName::decode(data);
    let _ = netserver::route::guid_in(data);
}

fn nbdgm(data: &[u8]) {
    use netserver::nbdgm::packet::{Announcement, parse_mailslot};
    use netserver::nbdgm::{AnnounceConfig, Announcer, Datagram};
    use std::net::{Ipv4Addr, SocketAddrV4};
    use std::time::{Duration, Instant};
    if let Ok(d) = Datagram::parse(data) {
        let _ = Datagram::parse(&d.encode());
        if let Ok((_, frame)) = parse_mailslot(&d.data) {
            let _ = Announcement::parse(frame).map(|a| a.encode());
        }
    }
    let _ = parse_mailslot(data);
    // An announcer that has started hears the datagram.
    let me = Ipv4Addr::new(10, 0, 2, 15);
    let mut a = Announcer::new(AnnounceConfig {
        server: "QSTEST".into(),
        workgroup: "WORKGROUP".into(),
        comment: "Quartz".into(),
        printing: true,
        interval: Duration::from_mins(12),
    });
    let now = Instant::now();
    let _ = a.start(now, me);
    a.handle(
        now,
        SocketAddrV4::new(Ipv4Addr::new(10, 0, 2, 2), 138),
        data,
    );
    let _ = a.tick(now + Duration::from_secs(31), me);
}

fn nbns(data: &[u8]) {
    use netserver::nbns::{NameConfig, NameService, Packet};
    use std::net::{Ipv4Addr, SocketAddrV4};
    use std::time::{Duration, Instant};
    if let Ok(p) = Packet::parse(data) {
        let _ = Packet::parse(&p.encode());
    }
    // A service holding its names hears the packet.
    let me = Ipv4Addr::new(10, 0, 2, 15);
    let mut svc = NameService::new(&NameConfig::new("QSTEST", "WORKGROUP"));
    let now = Instant::now();
    let _ = svc.start(now, me);
    for k in 1..=3 {
        let _ = svc.tick(now + Duration::from_secs(k), me);
    }
    let peer = SocketAddrV4::new(Ipv4Addr::new(10, 0, 2, 2), 137);
    for o in svc.handle(peer, data, me) {
        let _ = o.packet.encode();
    }
}

fn smb(data: &[u8]) {
    use netserver::fuzzing as f;
    f::frame(data);
    f::header(data);
    f::spnego(data);
    f::ntlm(data);
    f::lease_context(data);
    f::create_name(data);
    f::aapl_context(data);
    f::copychunk(data);
    f::ea_list(data);
    f::lease_ack(data);
    f::durable_context(data);
    f::durable_ask(data);
    f::rpc_pdu(data);
    f::rpc_association(data);
    f::srvsvc_request(data);
    f::spoolss_request(data);
}

/// An SMB 3.1.1 NEGOTIATE in its frame: five dialects, the preauth,
/// encryption and signing contexts (`tests/smb_seeds.rs` has more).
pub const SMB_NEGOTIATE_SEED: &[u8] =
    b"\x00\x00\x00\xbc\xfe\x53\x4d\x42\x40\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01\x00\x00\x00\
      \x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\
      \x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\
      \x00\x00\x24\x00\x05\x00\x01\x00\x00\x00\x44\x00\x00\x00\x00\x01\x02\x03\x04\x05\x06\x07\
      \x08\x09\x0a\x0b\x0c\x0d\x0e\x0f\x70\x00\x00\x00\x03\x00\x00\x00\x02\x02\x10\x02\x00\x03\
      \x02\x03\x11\x03\x00\x00\x01\x00\x26\x00\x00\x00\x00\x00\x01\x00\x20\x00\x01\x00\x11\x11\
      \x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\
      \x11\x11\x11\x11\x11\x11\x11\x11\x00\x00\x02\x00\x06\x00\x00\x00\x00\x00\x02\x00\x02\x00\
      \x01\x00\x00\x00\x08\x00\x04\x00\x00\x00\x00\x00\x01\x00\x01\x00";

/// The one profile `smbconn`'s server knows: its name and password.
const SMB_USER: (&str, &str) = ("QSFUZZ", "Fuzz-400");

/// A profile sign-on as the storage service checks it: `NTLMv2` against
/// the NT hash (`security/ntlm`).
struct FuzzSignOn;

impl netserver::signon::SignOn for FuzzSignOn {
    fn sign_on(
        &self,
        r: &netserver::signon::SignOnRequest,
    ) -> Result<netserver::signon::SignedOn, netserver::signon::Refusal> {
        use netserver::signon::{Refusal, SignedOn};
        let _ = ntlm::parse_blob(&r.nt_response);
        if !r.user.eq_ignore_ascii_case(SMB_USER.0) {
            return Err(Refusal::NoSuchUser);
        }
        let hash = ntlm::nt_hash(SMB_USER.1);
        let key = ntlm::verify_ntlmv2(
            &hash,
            &r.user,
            &r.domain,
            &r.server_challenge,
            &r.nt_response,
        )
        .ok_or(Refusal::WrongPassword {
            disabled_now: false,
        })?;
        Ok(SignedOn {
            profile: SMB_USER.0.into(),
            guest: false,
            session_base_key: Some(key),
        })
    }
}

/// No print shares, so nothing prints.
struct NoPrinter;

impl netserver::print::Printer for NoPrinter {
    fn open(
        &self,
        _: &str,
        _: &netserver::print::OutQueue,
        _: &str,
    ) -> Result<Box<dyn netserver::print::PrintJob>, netserver::print::PrintError> {
        Err(netserver::print::PrintError::NoQueue)
    }
}

/// `NetServer` built as `QZLSFILE` builds it, with the shipped attributes
/// and no shares: everything before a tree connect.
pub fn smb_server() -> &'static netserver::NetServer {
    static SERVER: OnceLock<netserver::NetServer> = OnceLock::new();
    SERVER.get_or_init(|| {
        let printer: std::sync::Arc<dyn netserver::print::Printer> = std::sync::Arc::new(NoPrinter);
        netserver::NetServer::build(
            &netserver::NetServerConfig::default(),
            Box::new(|| Box::new(ifs::client::Unavailable(ifs::errno::Errno::ENOTSUP))),
            std::sync::Arc::new(FuzzSignOn),
            &printer,
        )
        .expect("NetServer builds")
    })
}

fn smbconn(data: &[u8]) {
    let _ = smb_server().fuzz_connection(data);
}

fn smbmsg(data: &[u8]) {
    netserver::fuzzing::messages(data);
    let _ = ntlm::parse_blob(data);
    let _ = ntlm::verify_ntlmv2(&[7; 16], "QSFUZZ", "WORKGROUP", &[1; 8], data);
}

fn nfsrpc(data: &[u8]) {
    nfs::fuzzing::rpc(data);
}

fn nfsrpcb(data: &[u8]) {
    nfs::fuzzing::rpcb(data);
}

fn nfsmount(data: &[u8]) {
    nfs::fuzzing::mount(data);
}

fn nfsnlm(data: &[u8]) {
    nfs::fuzzing::nlm(data);
}

fn nfsnsm(data: &[u8]) {
    nfs::fuzzing::nsm(data);
}

fn nfs3(data: &[u8]) {
    nfs::fuzzing::nfs3(data);
}

fn nfs4(data: &[u8]) {
    nfs::fuzzing::nfs4(data);
}

fn tls_client() -> &'static std::sync::Arc<tls::rustls::ClientConfig> {
    static CFG: OnceLock<std::sync::Arc<tls::rustls::ClientConfig>> = OnceLock::new();
    CFG.get_or_init(|| {
        tls::config::client_config(
            &tls::policy::TlsPolicy::default(),
            tls::rustls::RootCertStore::empty(),
            None,
            tls::config::ServerAuthMode::Passthru,
        )
        .expect("client configuration")
    })
}

fn tls_records(data: &[u8]) {
    let name = tls::config::server_name("fuzz.example").expect("name");
    let Ok(mut e) = tls::engine::Engine::client(tls_client().clone(), name) else {
        return;
    };
    let mut out = Vec::new();
    let _ = e.take_output(&mut out);
    for chunk in data.chunks(512) {
        if e.feed(chunk).is_err() || e.process().is_err() {
            break;
        }
        let mut buf = [0u8; 1024];
        let _ = e.read_plain(&mut buf);
        let _ = e.take_output(&mut out);
    }
}

/// A certificate import: a PKCS#12 file, or a PEM bundle with an
/// encrypted key, under the password the seeds use.
fn pkcs12(data: &[u8]) {
    let _ = x509kit::bundle::read_pkcs12(data, "fuzz");
    let _ = x509kit::bundle::read_pem(&text(data), Some("fuzz"));
}

fn ebcdic(data: &[u8]) {
    let _ = ccsid::from_ebcdic(data);
    let _ = ccsid::to_ebcdic(&text(data));
    let ids = ccsid::conv::supported();
    if data.len() >= 2 && !ids.is_empty() {
        let from = ids[usize::from(data[0]) % ids.len()];
        let to = ids[usize::from(data[1]) % ids.len()];
        let _ = ccsid::conv::convert(from, to, &data[2..]);
    }
}

/// `TRCCNN`'s `TCPDTA` as a command string writes it, then the rest as a
/// frame the filter judges, sent and received.
fn trccnn_filter(data: &[u8]) {
    let cut = data.iter().position(|b| *b == b'\n').unwrap_or(data.len());
    let text = String::from_utf8_lossy(&data[..cut]);
    if let Ok(f) = nettools::trace::filter::Filter::parse_text(&text) {
        let frame = data.get(cut + 1..).unwrap_or_default();
        let _ = f.keeps(frame, true, Some("ETHLINE"));
        let _ = f.keeps(frame, false, None);
    }
}

/// Every target.
pub const TARGETS: &[Target] = &[
    Target {
        name: "dds",
        what: "DDS source: physical, logical and printer files",
        run: dds,
        seeds: &[b"     A          R REC\n     A            NAME          10A\n     A          K NAME\n"],
        dict: &[b"     A", b" R ", b" K ", b"PFILE(", b"JOIN(", b"COLHDG(", b"EDTCDE(", b"VALUES(", b" S ", b" O "],
        max_len: 4096,
    },
    Target {
        name: "cl",
        what: "CL source through the analyzer and the CL compiler",
        run: cl,
        seeds: &[b"PGM PARM(&A)\nDCL VAR(&A) TYPE(*CHAR) LEN(10)\nIF COND(&A *EQ 'X') THEN(DO)\nCHGVAR VAR(&A) VALUE('Y')\nENDDO\nENDPGM\n"],
        dict: &[b"PGM", b"DCL ", b"CHGVAR ", b"%SST(", b"%BIN(", b"MONMSG ", b"DOFOR ", b"SELECT", b"WHEN ", b"*CAT", b"+\n"],
        max_len: 4096,
    },
    Target {
        name: "rpg",
        what: "ILE RPG source through the reader and the parser",
        run: rpg,
        seeds: &[b"**free\ndcl-s x int(10);\nx = 1;\ndsply x;\n*inlr = *on;\n"],
        dict: &[b"**free", b"dcl-s ", b"dcl-ds ", b"dcl-proc ", b"/copy ", b"/if defined(", b"     C", b"     D", b"     F", b"     H"],
        max_len: 4096,
    },
    Target {
        name: "sql",
        what: "SQL statements, SQL PL bodies and SQL/JSON paths, parsed",
        run: crate::sql::parse,
        seeds: crate::sql::SEEDS,
        dict: crate::sql::DICT,
        max_len: 4096,
    },
    Target {
        name: "sqlrun",
        what: "SQL statements run against a store in memory",
        run: crate::sql::run,
        seeds: crate::sql::SEEDS,
        dict: crate::sql::DICT,
        max_len: 2048,
    },
    Target {
        name: "tn5250",
        what: "the 5250 data stream, records and telnet negotiation",
        run: tn5250,
        seeds: &[b"\x04\x11\x40\x52\x1D\xF0\x13\x01\x02"],
        dict: &[b"\x04", b"\x11", b"\x1D", b"\x13", b"\xFF\xFA", b"\xFF\xF0", b"\xFF\xEF"],
        max_len: 2048,
    },
    Target {
        name: "qap",
        what: "QAP frames and request bodies",
        run: qap,
        seeds: &[b"\x00\x00\x00\x10\x01\x00\x00\x00\x01\x00\x01\x00\x01\x00\x00\x00\x00\x00\x00\x00"],
        dict: &[b"\x00\x00\x00\x00", b"\xFF\xFF\xFF\xFF"],
        max_len: 4096,
    },
    Target {
        name: "hostsvr",
        what: "host server datastreams, both directions",
        run: hostsvr,
        seeds: &[b"\x00\x00\x00\x28\x00\x00\xE0\x09\x00\x00\x00\x00\x00\x00\x00\x01\x00\x08\x70\x03\x00\x00\x00\x0A\x11\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00"],
        dict: &[b"\xE0\x04", b"\xE0\x08", b"\xE0\x09", b"\x38\x01", b"\x11\x01"],
        max_len: 4096,
    },
    Target {
        name: "hostsvr-rmtcmd",
        what: "remote command program call parameters and their limits",
        run: hostsvr_rmtcmd,
        seeds: &[b"\x00\x00\x00\x37\x00\x00\xE0\x08\x00\x00\x00\x00\x00\x00\x00\x01\x00\x17\x10\x03\xD8\xE6\xC3\xD9\xE2\xE5\xC1\xD3\x40\x40\xD8\xE2\xE8\xE2\x40\x40\x40\x40\x40\x40\x03\x00\x01\x00\x00\x00\x0C\x11\x03\x00\x00\x00\x04\x00\x0B"],
        dict: &[b"\x11\x03", b"\x10\x03", b"\x1B", b"\x00\x0B", b"\x00\x0C", b"\x00\x15", b"\xFF\xFF\xFF\xFF"],
        max_len: 4096,
    },
    Target {
        name: "save",
        what: "save streams: the media header, records, the index",
        run: save,
        seeds: &[b"QS400SAV\x00\x01"],
        dict: &[b"QS400SAV", b"\x00\x00\x00\x00"],
        max_len: 16384,
    },
    Target {
        name: "ptf",
        what: "PTF packages, headers and signed groups",
        run: ptf,
        seeds: &[b"QS400PTF\x00\x01"],
        dict: &[b"QS400PTF", b"SIGNATURE "],
        max_len: 8192,
    },
    Target {
        name: "rsp",
        what: "the install response file",
        run: rsp,
        seeds: &[b"QS400-INSTALL-RSP 1\nlanguage=2924\n"],
        dict: &[b"QS400-INSTALL-RSP 1\n", b"=", b"\n", b"[", b"]"],
        max_len: 4096,
    },
    Target {
        name: "iso",
        what: "ISO 9660 images with Joliet and Rock Ridge",
        run: iso,
        seeds: &[],
        dict: &[b"CD001", b"\x01CD001\x01", b"\x02CD001\x01", b"\xFFCD001\x01", b"RR", b"PX", b"NM"],
        max_len: 64 * 2048,
    },
    Target {
        name: "journal",
        what: "journal receiver entries and record images, as replay reads them",
        run: journal,
        seeds: &[],
        dict: &[b"\x00\x00\x00\x40", b"PT", b"UP", b"DL"],
        max_len: 8192,
    },
    Target {
        name: "drda",
        what: "DDM and DRDA data stream structures and objects",
        run: drda,
        seeds: &[b"\x00\x0A\xD0\x01\x00\x01\x00\x04\x10\x41"],
        dict: &[b"\xD0\x01", b"\xD0\x03", b"\xD0\x41", b"\x10\x41", b"\x14\x04", b"\x24\x12"],
        max_len: 8192,
    },
    Target {
        name: "smtp",
        what: "SMTP replies the mail client reads, and addresses",
        run: smtp,
        seeds: &[b"220 mail ESMTP\r\n250-mail\r\n250-STARTTLS\r\n250 AUTH PLAIN LOGIN\r\n"],
        dict: &[b"250-", b"250 ", b"\r\n", b"STARTTLS", b"AUTH ", b"<", b">", b"@"],
        max_len: 4096,
    },
    Target {
        name: "ftp",
        what: "FTP server sessions from command lines",
        run: ftp,
        seeds: &[b"USER BOB\nPASS SECRET\nSYST\nPWD\nCWD BOBLIB\nLIST\nQUIT\n"],
        dict: &[b"USER ", b"PASS ", b"CWD ", b"SITE ", b"RCMD ", b"NAMEFMT ", b"TYPE ", b"PORT ", b"EPRT ", b"MLSD", b"\n"],
        max_len: 4096,
    },
    Target {
        name: "ssh",
        what: "SSH identification lines, binary packets and KEXINIT",
        run: ssh,
        seeds: &[b"SSH-2.0-OpenSSH_9.6\r\n"],
        dict: &[b"SSH-2.0-", b"\r\n", b"\x14", b"curve25519-sha256", b"ssh-ed25519"],
        max_len: 8192,
    },
    Target {
        name: "nbss",
        what: "NetBIOS session frames and names, the NEGOTIATE ClientGuid routing reads",
        run: nbss,
        seeds: &[b"\x81\x00\x00\x44\x20CACACACACACACACACACACACACACACAAA\x00\x20EEEFEFEFEFEFEFEFEFEFEFEFEFEFEFAA\x00", b"\x85\x00\x00\x00"],
        dict: &[b"\x81", b"\x85", b"\x20", b"\xfeSMB", b"\x24\x00"],
        max_len: 4096,
    },
    Target {
        name: "nbdgm",
        what: "NetBIOS datagrams, the mailslot writes in them and the host announcer's answers",
        run: nbdgm,
        seeds: &[
            b"\x12\x02\x00\x09\x0a\x00\x02\x02\x00\x8a\x00\x9e\x00\x00\x20ENEBFDFEEFFCCACACACACACACACACAAA\x00\x20FHEPFCELEHFCEPFFFACACACACACACAAA\x00\xffSMB\x25\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x11\x00\x00\x04\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x56\x00\x04\x00\x56\x00\x03\x00\x01\x00\x01\x00\x02\x00\x15\x00\\MAILSLOT\\BROWSE\x00\x02\x00M\x00",
            b"\x11\x02\x00\x01\x0a\x00\x02\x0f\x00\x8a\x00\x44\x00\x00",
        ],
        dict: &[b"\xffSMB\x25", b"\\MAILSLOT\\BROWSE\x00", b"\x01\x00\x01\x00\x02\x00", b"\x55\xaa", b"\x20"],
        max_len: 1500,
    },
    Target {
        name: "nbns",
        what: "NetBIOS name service packets and the B-node name service's answers",
        run: nbns,
        seeds: &[b"\x12\x34\x29\x10\x00\x01\x00\x00\x00\x00\x00\x01\x20FBFDFEEFFDFECACACACACACACACACAAA\x00\x00\x20\x00\x01\xc0\x0c\x00\x20\x00\x01\x00\x04\x93\xe0\x00\x06\x00\x00\x0a\x00\x02\x0f", b"\x00\x01\x00\x00\x00\x01\x00\x00\x00\x00\x00\x00\x20CKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\x00\x00\x21\x00\x01"],
        dict: &[b"\xc0\x0c", b"\x00\x20\x00\x01", b"\x00\x21\x00\x01", b"\x29\x10", b"\x20FBFDFEEFFDFE"],
        max_len: 1500,
    },
    Target {
        name: "smb",
        what: "the vendored SMB2/3 server's parsers: header, NTLMSSP, SPNEGO, create contexts, DCE/RPC, srvsvc, spoolss",
        run: smb,
        seeds: &[b"\xfeSMB\x40\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00", b"NTLMSSP\x00\x03\x00\x00\x00"],
        dict: &[b"\xfeSMB", b"NTLMSSP\x00", b"RqLs", b"DHnQ", b"DH2Q", b"\x05\x00\x0b\x03"],
        max_len: 8192,
    },
    Target {
        name: "smbconn",
        what: "one NetServer connection before sign-on: frames, SMB1 and SMB2 NEGOTIATE with contexts, SESSION_SETUP with SPNEGO and NTLM, compounds, transform messages",
        run: smbconn,
        seeds: &[SMB_NEGOTIATE_SEED],
        dict: &[
            b"\xfeSMB",
            b"\xfdSMB",
            b"\xffSMB\x72",
            b"\x00\x00\x00",
            b"\x24\x00",
            b"\x19\x00",
            b"\x11\x03",
            b"NTLMSSP\x00",
            b"\x60\x48\x06\x06\x2b\x06\x01\x05\x05\x02",
            b"\x2b\x06\x01\x04\x01\x82\x37\x02\x02\x0a",
            b"\x85\x00\x00\x00",
        ],
        max_len: 16384,
    },
    Target {
        name: "smbmsg",
        what: "SMB2 NEGOTIATE bodies and context lists, SESSION_SETUP and its tokens, compound chains, transform messages under each cipher, NTLMv2 responses",
        run: smbmsg,
        seeds: &[SMB_NEGOTIATE_SEED],
        dict: &[b"\xfeSMB", b"\xfdSMB", b"\x24\x00", b"\x19\x00", b"\x01\x00\x26\x00", b"NTLMSSP\x00", b"\x01\x01"],
        max_len: 8192,
    },
    Target {
        name: "tls",
        what: "TLS records a client reads from a server",
        run: tls_records,
        seeds: &[b"\x16\x03\x03\x00\x04\x02\x00\x00\x00"],
        dict: &[b"\x16\x03\x03", b"\x15\x03\x03", b"\x17\x03\x03", b"\x14\x03\x03\x00\x01\x01"],
        max_len: 16384,
    },
    Target {
        name: "pkcs12",
        what: "certificate imports: PKCS#12 files (MAC, safes, bags, iteration counts) and PEM bundles",
        run: pkcs12,
        // A file as written here, and the same file whose MAC asks for
        // four billion iterations (refused past the reader's bound).
        seeds: &[
            include_bytes!("../seeds/pkcs12.p12"),
            include_bytes!("../seeds/pkcs12-iterations.p12"),
        ],
        dict: &[b"\x02\x04\xff\xff\xff\xff", b"\x02\x03\x0f\x42\x40", b"\x02\x02\x08\x00"],
        max_len: 8192,
    },
    Target {
        name: "ebcdic",
        what: "CCSID conversions between every supported pair",
        run: ebcdic,
        seeds: &[b"\x00\x01Hello \x0E\x41\x41\x0F"],
        dict: &[b"\x0E", b"\x0F", b"\xFF\xFE"],
        max_len: 4096,
    },
    Target {
        name: "nfsrpc",
        what: "ONC RPC record marking, calls, credentials and the dispatcher",
        run: nfsrpc,
        seeds: &[b"\x80\0\0\x28\0\0\0\x01\0\0\0\0\0\0\0\x02\0\x06\x1a\xe4\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"],
        dict: &[b"\x80\0\0", b"\0\0\0\x02", b"\0\x06\x1a\xe4", b"\0\x01\x86\xa0", b"\0\0\0\x01"],
        max_len: 8192,
    },
    Target {
        name: "nfsrpcb",
        what: "the binder (portmap 2, rpcbind 3 and 4) end to end, and /etc/RPCBTAB",
        run: nfsrpcb,
        seeds: &[b"\x02\x03\0\x01\x86\xa3\0\0\0\x03\0\0\0\x03tcp\0\0\0\0\0\0\0\0\0"],
        dict: &[b"\0\0\0\x03tcp\0", b"\0\0\0\x03udp\0", b"\0\0\0\x0b0.0.0.0.8.1\0", b"\0\x01\x86\xa3"],
        max_len: 16384,
    },
    Target {
        name: "nfsmount",
        what: "MOUNT versions 1 and 3: arguments and results decoded and encoded again",
        run: nfsmount,
        seeds: &[b"\x01\0\0\0\x05/home\0\0\0"],
        dict: &[b"\0\0\0\x01", b"\0\0\0\0"],
        max_len: 4096,
    },
    Target {
        name: "nfsnlm",
        what: "NLM versions 1, 3 and 4 and NSM: arguments and results decoded and encoded again",
        run: nfsnlm,
        seeds: &[b"\x02\0\0\0\0\0\0\0\0\0\0\0\x01\0\0\0\x01a\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"],
        dict: &[b"\0\0\0\x01", b"\0\0\0\0"],
        max_len: 4096,
    },
    Target {
        name: "nfsnsm",
        what: "NSM: arguments and results decoded and encoded again, the status monitor answering calls",
        run: nfsnsm,
        seeds: &[b"\x02\0\0\0\0\x05host1\0\0\0\0\0\0\x09127.0.0.1\0\0\0\0\x01\x86\xb5\0\0\0\x02\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"],
        dict: &[b"\0\0\0\x01", b"\0\0\0\0"],
        max_len: 4096,
    },
    Target {
        name: "nfs3",
        what: "NFS version 3: arguments and results decoded and encoded again, the server answering calls",
        run: nfs3,
        seeds: &[
            b"\x01\0\0\0\x08abcdefgh",
            b"\x03\x20\0\0\0\x20\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\xaa\0\0\0\x01f\0\0\0",
        ],
        dict: &[b"\0\0\0\x01", b"\0\0\0\0", b"\0\0\0\x40"],
        max_len: 8192,
    },
    Target {
        name: "nfs4",
        what: "NFS version 4 compounds and callback compounds decoded and encoded again",
        run: nfs4,
        seeds: &[b"\0\0\0\0\0\0\0\x01\0\0\0\x03\0\0\0\x18\0\0\0\x0a\0\0\0\x09\0\0\0\x01\0\0\0\x03"],
        dict: &[b"\0\0\0\x18", b"\0\0\0\x35", b"\0\0\0\x2a", b"\0\0\0\x2b", b"\0\0\x27\x3c", b"\0\0\0\x01"],
        max_len: 16384,
    },
    Target {
        name: "nfsexports",
        what: "/etc/exports, /etc/netgroup, EXPORTFS flags, export and MOUNT option lists",
        run: nfs::exports::fuzz,
        seeds: &[
            b"\x00/home/joe -ro,access=a:b HOSTOPT a:819:*ASCII:*ASYNC\n",
            b"\x01-I -O 'ro,anon=0' -V",
            b"\x02lab (gamma,,) servers\nservers (-,root,)\n",
            b"\x03rw,soft,vers=4.1,actimeo=10",
            b"\x04ro,rw=a:@10.0.0.0/8,root,anon=-1,vers=3:4",
        ],
        dict: &[
            b"HOSTOPT", b"access=", b"rw=", b"root", b"anon=", b"@10.0.0.0/8", b"-O", b"\\\n",
            b"(,,)",
        ],
        max_len: 4096,
    },
    Target {
        name: "nfscli",
        what: "what an NFS server answers the client: replies, v3, MOUNT, NLM, NSM, v4 compounds and attributes",
        run: nfs::client::fuzz::fuzz,
        seeds: &[
            b"\x01\x01\0\0\0\0\0\0\0\x01",
            b"\x05\0\0\0\0\0\0\0\0\0\0\0\x01\0\0\0\x09\0\0\0\0\0\0\0\x01\0\0\0\x10\0\0\0\x08\0\0\0\0\0\0\0\x05",
            b"\x06\0\0\0\x02\0\0\0\x12\0\0\0\x02\0\0\0\0",
        ],
        dict: &[b"\0\0\0\x09", b"\0\0\0\x1a", b"\0\0\0\x35", b"\0\0\0\x01", b"\0\0\0\x02"],
        max_len: 16384,
    },
    Target {
        name: "ldapber",
        what: "the BER subset LDAP reads: tags, lengths, nesting, integers, booleans",
        run: ldap::fuzzing::ber,
        seeds: &[b"\x30\x08\x31\x03\x01\x01\xff\x04\x01A", b"\x04\x81\x80"],
        dict: &[b"\x30\x80", b"\x84\x7f\xff\xff\xff", b"\x02\x09", b"\x24\x03"],
        max_len: 4096,
    },
    Target {
        name: "ldapmsg",
        what: "LDAPv3 messages: every protocol operation, controls and their typed values",
        run: ldap::fuzzing::msg,
        seeds: &[
            b"\x30\x11\x02\x01\x01\x60\x0c\x02\x01\x03\x04\x04cn=a\x80\x01x",
            b"\x30\x05\x02\x01\x03\x42\x00",
        ],
        dict: &[b"\x60", b"\x63", b"\x64", b"\x65", b"\x77", b"\xa0", b"\x87\x0bobjectClass"],
        max_len: 8192,
    },
    Target {
        name: "ldapfilter",
        what: "search filters: RFC 4515 strings (first byte even) and BER (odd), extensible match",
        run: ldap::fuzzing::filter,
        seeds: &[b"\x00(&(cn=a*b)(!(sn:dn:2.5.13.2:=x)))", b"\x01\xa3\x07\x04\x02cn\x04\x01a"],
        dict: &[b"(&", b"(|", b"(!", b"=*", b":dn:", b":=", b"\\2a", b"~=", b">=", b"<="],
        max_len: 4096,
    },
    Target {
        name: "ldapdn",
        what: "distinguished names (RFC 4514): escapes, #hex values, multi-valued RDNs, IBM spacing",
        run: ldap::fuzzing::dn,
        seeds: &[b"cn=a\\2C b+sn=#04024869, dc=x", b"OS400-SYS=SYSTEM"],
        dict: &[b"\\", b"#", b"+", b",", b";", b"\"", b"OID.", b"="],
        max_len: 2048,
    },
    Target {
        name: "ldif",
        what: "LDIF (RFC 2849): content and change records, folding, base64, URLs, controls, charset",
        run: ldap::fuzzing::ldif,
        seeds: &[b"version: 1\ndn: cn=a\ncn:: YQ==\n\ndn: cn=b\nchangetype: modify\nadd: cn\ncn: x\n-\n"],
        dict: &[b"\ndn: ", b"\nchangetype: ", b"::", b":<", b"\n ", b"\n-\n", b"control: ", b"charset: "],
        max_len: 8192,
    },
    Target {
        name: "ldapschema",
        what: "RFC 4512 schema descriptions of every kind and IBMAttributeTypes (first byte picks)",
        run: ldap::fuzzing::schema,
        seeds: &[b"\x00( 2.5.4.3 NAME ( 'cn' 'commonName' ) SUP name )"],
        dict: &[b"NAME", b"SUP", b"MUST", b"MAY", b"SYNTAX", b"X-", b"$", b"DBNAME(", b"\\27"],
        max_len: 4096,
    },
    Target {
        name: "ldapurl",
        what: "LDAP URLs (RFC 4516): host, DN, attributes, scope, filter, extensions",
        run: ldap::fuzzing::url,
        seeds: &[b"ldap://h:389/dc=x?cn,sn?sub?(cn=a)?!e-bindname=cn=a%2Cdc=x"],
        dict: &[b"ldap://", b"ldaps://", b"[::1]", b"%2C", b"?", b"!", b"=", b"sub"],
        max_len: 2048,
    },
    Target {
        name: "dirsrvconf",
        what: "the directory server's instance list and ibmslapd.conf: read, checked, changed and read again",
        run: dirsrv::config::fuzz,
        seeds: &[
            b"\x00version: 1\n\ndn: cn=QUSRDIR, CN=IDS INSTANCES\ncn: QUSRDIR\nids-instanceAutostart: 1\nobjectClass: ids-instance\n",
            b"\x01# c\nversion: 1\n\ndn: cn=Configuration\ncn: Configuration\nibm-slapdAdminDN: cn=Administrator\nibm-slapdPort: 389\nibm-slapdPwEncryption: ssha512\n\ndn: cn=SSL, cn=Configuration\nibm-slapdSecurity: none\n",
            b"\x01dn: CN=CONFIGURATION\nibm-slapdAdminPW:: e1NTSEE1MTJ9eA==\nibm-slapdNoSuch: 1\n folded\n",
        ],
        dict: &[
            b"dn: ", b"cn=Configuration", b"ibm-slapd", b"::", b"\n ", b"\n\n", b"version: 1\n",
            b"objectClass: ids-instance\n", b"# ",
        ],
        max_len: 8192,
    },
    Target {
        name: "qsipart",
        what: "the partition service channel: frames in pieces, both ports' messages both ways, console updates on a grid",
        run: qsipart::fuzzing::frames,
        seeds: &[
            b"\x07QI\x04\x01\x04\x00\xff\xfe\x01\x00\x00\x00",
            b"\x3cQI\x03\x03\x00\x00\xfc\xfcQI\x02\x03\x01\x00\xfc\xfc\x01",
        ],
        dict: &[b"QI", b"\x02\x01", b"\x02\x02", b"\x03\x02", b"\x02\x03", b"\x01\x01", b"\x02\x01\x00\x00", b"\xff\xff"],
        max_len: 65536,
    },
    Target {
        name: "qsisess-frames",
        what: "QSI's session: frames in pieces into a console and a managed session after the hello, every envelope and qsi::any",
        run: qsisess::fuzzing::frames,
        seeds: qsisess::fuzzing::FRAMES_SEEDS,
        dict: qsisess::fuzzing::DICT,
        max_len: 131_072,
    },
    Target {
        name: "qsisess-handshake",
        what: "QSI's session: bytes from the first one on, the hello and what may follow it",
        run: qsisess::fuzzing::handshake,
        seeds: qsisess::fuzzing::HANDSHAKE_SEEDS,
        dict: qsisess::fuzzing::DICT,
        max_len: 8192,
    },
    Target {
        name: "qsisess-streams",
        what: "QSI's session: scripts of stream operations on two connected sessions, raw frames injected, credit checked",
        run: qsisess::fuzzing::streams,
        seeds: qsisess::fuzzing::STREAMS_SEEDS,
        dict: &[],
        max_len: 4096,
    },
    Target {
        name: "qsisvr-preauth",
        what: "the QSI server before authentication: a console not pinned, a pairing password out; request scripts, raw frames, pairings right and wrong",
        run: qsisvr::fuzzing::pre_auth,
        seeds: qsisvr::fuzzing::SEEDS,
        dict: qsisvr::fuzzing::DICT,
        max_len: 8192,
    },
    Target {
        name: "qsisvr-postauth",
        what: "the QSI server after authentication: a pinned console's requests of every family over a system in memory, raw frames, events",
        run: qsisvr::fuzzing::post_auth,
        seeds: qsisvr::fuzzing::SEEDS,
        dict: qsisvr::fuzzing::DICT,
        max_len: 8192,
    },
    Target {
        name: "snmpber",
        what: "the BER subset SNMP reads: lengths, nesting, integers by width, OIDs, the application types and exceptions",
        run: snmp::fuzzing::ber,
        seeds: snmp::fuzzing::MSG_SEEDS,
        dict: &[b"\x30\x80", b"\x84\x7f\xff\xff\xff", b"\x02\x05\x00", b"\x06\x01", b"\x46\x09", b"\x82\x00"],
        max_len: 4096,
    },
    Target {
        name: "snmpmsg",
        what: "SNMP messages: v1 and v2c with every PDU, v3 headers, security parameters and scoped PDUs",
        run: snmp::fuzzing::msg,
        seeds: snmp::fuzzing::MSG_SEEDS,
        dict: &[b"\xa0", b"\xa4", b"\xa5", b"\xa8", b"\x02\x01\x03", b"\x04\x01\x07", b"\x40\x04"],
        max_len: 8192,
    },
    Target {
        name: "snmpusm",
        what: "USM's inbound processing with one user (SHA-1, AES-128), as agent and as manager, and the Reports it builds",
        run: snmp::fuzzing::usm,
        seeds: snmp::fuzzing::MSG_SEEDS,
        dict: &[b"\x04\x04fuzz", b"\x04\x01\x07", b"\x04\x0c", b"\x04\x08", b"\x02\x01\x01"],
        max_len: 4096,
    },
    Target {
        name: "snmptext",
        what: "SNMP text: dotted OIDs, ADDVACSNMP object identifiers and special values, engine IDs in hex",
        run: snmp::fuzzing::text,
        seeds: snmp::fuzzing::TEXT_SEEDS,
        dict: &[b".", b"*", b"0x", b":", b"4294967295"],
        max_len: 512,
    },
    Target {
        name: "trccnn-filter",
        what: "TRCCNN's TCPDTA filter: the value as written, then frames judged by it",
        run: trccnn_filter,
        seeds: &[
            b"*TCP (21) (1024 65535) '10.1.1.1' *N ETHLINE\n",
            b"*UDP *N (53) *N '::1/64'\n",
            b"*ICMP\n\x00\x11\x22\x33\x44\x55\x66\x77\x88\x99\xaa\xbb\x08\x00\x45\x00\x00\x1c",
        ],
        dict: &[b"*TCP", b"*UDP", b"*ICMP", b"*N", b"(", b")", b"'", b"/", b"::", b"65535"],
        max_len: 2048,
    },
    Target {
        name: "dns-response",
        what: "DNS messages from a name server: header, names with compression, every record type the tools print, EDNS and TSIG; printed as dig prints them and written again",
        run: nettools::dns::fuzzing::response,
        seeds: nettools::dns::fuzzing::SEEDS,
        dict: &[b"\xc0\x0c", b"\xc0", b"\x00\x29", b"\x00\xfa", b"\x00\x06", b"\x00\x10", b"\x3f"],
        max_len: 4096,
    },
    Target {
        name: "netdiag-form",
        what: "Navigator's network diagnostics forms: ping, trace route, DNS lookup, connection test, trace and connection filters",
        run: netdiag::fuzzing::form,
        seeds: netdiag::fuzzing::SEEDS,
        dict: &[b"\nhost=", b"\nport=", b"*IP6", b"*UDP", b"%", b"::", b"'", b"(", b")"],
        max_len: 1024,
    },
];

/// The target named `name`.
pub fn find(name: &str) -> Option<&'static Target> {
    TARGETS.iter().find(|t| t.name == name)
}
