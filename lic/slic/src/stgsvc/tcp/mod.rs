// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! TCP/IP in the storage service: the configuration (the `QUSRSYS`
//! files, [`store`]) cached with the run-time state (`tcpcfg::State`),
//! the kernel reached through `tcpcfg::net::kernel::Kernel`, and the
//! answers to the `tcp` request (`stg::tcp`). The configuration
//! commands (`crate::cpp::tcpcmd`) change it through [`change`] and
//! [`operate`].

pub mod leases;
pub mod netstat;
pub mod store;

use std::cell::RefCell;

use stg::tcp::{ServerInfo, TcpOp, TcpReply};
use tcpcfg::apply::{self, Ctx, StartOpts};
use tcpcfg::files::Table;
use tcpcfg::line::{Described, KernelNames, LineState};
use tcpcfg::msg::{self, Note};
use tcpcfg::net::NetOps;
use tcpcfg::net::kernel::Kernel;
use tcpcfg::{Config, State};

use crate::ipl::system::{System, now_unix};

/// The configuration, the state and the kernel.
pub struct Runtime {
    /// The configuration as the files hold it.
    pub cfg: Config,
    /// What runs.
    pub st: State,
    /// The kernel.
    pub net: Kernel,
    /// The DHCP leases as last written ([`leases`]).
    saved: std::collections::BTreeMap<String, dhcp::Lease>,
}

thread_local! {
    /// The service is one thread; the runtime lives here between
    /// requests, loaded on first use.
    static RT: RefCell<Option<Runtime>> = const { RefCell::new(None) };
}

/// Read the configuration once it is loaded, without the store; `None`
/// before the first use or while the runtime is out.
pub fn loaded<T>(f: impl FnOnce(&Config) -> T) -> Option<T> {
    RT.with(|r| r.try_borrow().ok()?.as_ref().map(|rt| f(&rt.cfg)))
}

/// Run `f` with the runtime, loading the configuration on first use.
pub fn with<T>(
    system: &mut System,
    f: impl FnOnce(&mut System, &mut Runtime) -> T,
) -> Result<T, String> {
    let taken = RT.with(|r| r.borrow_mut().take());
    let mut rt = if let Some(rt) = taken {
        rt
    } else {
        let saved = leases::load(system);
        Runtime {
            cfg: store::load(system)?,
            st: State {
                kept: saved.clone(),
                ..State::default()
            },
            net: Kernel::new(),
            saved,
        }
    };
    let out = f(system, &mut rt);
    if rt.st.kept != rt.saved {
        leases::save(system, &rt.st.kept);
        rt.saved.clone_from(&rt.st.kept);
    }
    RT.with(|r| *r.borrow_mut() = Some(rt));
    Ok(out)
}

/// The lines TCP/IP sees: the line descriptions with their status
/// (`super::cmn`), varied on as `VRYCFG` does; a name no description
/// has is a kernel link's (`LIND(ETH0)` is `eth0`).
fn lines<'a>(system: &'a mut System, net: &mut Kernel) -> Described<'a> {
    let kernel = KernelNames::new(net.links().unwrap_or_default().into_iter().map(|l| l.name));
    Described::new(
        Box::new(super::cmn::line_info),
        Box::new(move |n| super::cmn::vary_line(system, n, true, true, None).map(|_| ())),
        kernel,
    )
}

/// Whether line `lind` exists for TCP/IP: described, or a kernel link.
pub fn line_exists(system: &mut System, lind: &str) -> bool {
    let mut net = Kernel::new();
    lines(system, &mut net).exists(lind)
}

/// Interfaces follow their lines at once (after a vary off), not at
/// the next `QTCPWRK` tick.
pub fn follow_lines(system: &mut System) {
    match operate(system, |c| Ok(apply::refresh(c))) {
        Ok(notes) => {
            for n in notes {
                eprintln!("qsstg: {}", n.line());
            }
        }
        Err(e) => eprintln!("qsstg: TCP/IP after a vary: {}", e.text),
    }
}

/// Run an engine step over the runtime.
pub fn operate(
    system: &mut System,
    f: impl FnOnce(&mut Ctx<'_>) -> tcpcfg::Result<Vec<Note>>,
) -> tcpcfg::Result<Vec<Note>> {
    with(system, |sys, rt| {
        let mut l = lines(sys, &mut rt.net);
        let mut c = Ctx {
            cfg: &rt.cfg,
            st: &mut rt.st,
            net: &mut rt.net,
            lines: &mut l,
            now: now_unix(),
        };
        f(&mut c)
    })
    .map_err(|e| tcpcfg::Error::new("CPF9898", e))?
}

/// The last subsystem ended: TCP/IP ends with the restricted state, as
/// on IBM i (its servers ended with their subsystems). The startup
/// program's `STRTCP` starts it again.
pub fn restricted(system: &mut System) {
    match operate(system, apply::end_tcp) {
        Ok(notes) => {
            netstat::ended(system);
            for n in notes {
                eprintln!("qsstg: {}", n.line());
            }
        }
        // Not active: nothing to end.
        Err(e) if e.msgid == msg::NOT_ACTIVE => {}
        Err(e) => eprintln!("qsstg: TCP/IP at the restricted state: {}", e.text),
    }
}

/// A configuration change: `f` changes a copy; the table is written
/// back, the copy becomes the configuration and, when TCP/IP is
/// active, the change is applied. `f`'s text and the notes come back.
pub fn change(
    system: &mut System,
    table: Table,
    f: impl FnOnce(&mut Config) -> tcpcfg::Result<String>,
) -> tcpcfg::Result<(String, Vec<Note>)> {
    let mut next =
        with(system, |_, rt| rt.cfg.clone()).map_err(|e| tcpcfg::Error::new("CPF9898", e))?;
    let text = f(&mut next)?;
    store::save(system, &next, table).map_err(|e| tcpcfg::Error::new("CPF9898", e))?;
    let notes = with(system, |sys, rt| {
        rt.cfg = next;
        let mut l = lines(sys, &mut rt.net);
        let mut c = Ctx {
            cfg: &rt.cfg,
            st: &mut rt.st,
            net: &mut rt.net,
            lines: &mut l,
            now: now_unix(),
        };
        apply::on_change(&mut c, table)
    })
    .map_err(|e| tcpcfg::Error::new("CPF9898", e))?;
    Ok((text, notes))
}

/// The configuration as it is.
pub fn config(system: &mut System) -> Result<Config, String> {
    with(system, |_, rt| rt.cfg.clone())
}

fn done(notes: Vec<Note>, servers: Vec<String>) -> TcpReply {
    TcpReply::Done { notes, servers }
}

/// Answer a `tcp` request.
pub fn request(system: &mut System, op: TcpOp) -> TcpReply {
    match answer(system, op) {
        Ok(r) => r,
        Err(e) => TcpReply::Failed {
            note: Note::diag("CPF9898", e),
        },
    }
}

#[allow(clippy::too_many_lines)] // one arm per operation
fn answer(system: &mut System, op: TcpOp) -> Result<TcpReply, String> {
    // What the DHCP clients hold now, for the displays.
    if matches!(
        op,
        TcpOp::Snapshot | TcpOp::Panel { .. } | TcpOp::Netstat { .. } | TcpOp::Report { .. }
    ) {
        let _ = operate(system, |c| Ok(apply::refresh_dhcp(c)));
    }
    Ok(match op {
        TcpOp::Start {
            strsvr,
            strifc,
            strip6,
        } => {
            // STRTCP reads the files afresh: they may have been changed
            // by other means.
            let cfg = store::load(system)?;
            let r = with(system, |sys, rt| {
                rt.cfg = cfg;
                let mut l = lines(sys, &mut rt.net);
                let mut c = Ctx {
                    cfg: &rt.cfg,
                    st: &mut rt.st,
                    net: &mut rt.net,
                    lines: &mut l,
                    now: now_unix(),
                };
                apply::start_tcp(&mut c, StartOpts { strifc, strip6 }).map(|n| {
                    (
                        n,
                        if strsvr {
                            rt.cfg.servers.autostart()
                        } else {
                            Vec::new()
                        },
                    )
                })
            })?;
            match r {
                Ok((notes, servers)) => {
                    netstat::started(system);
                    done(notes, servers)
                }
                Err(e) => TcpReply::failed(&e),
            }
        }
        TcpOp::End { endsvr, ending, .. } => {
            if ending {
                let servers = with(system, |_, rt| {
                    if rt.st.tcp == tcpcfg::state::TcpStatus::Inactive {
                        return Err(tcpcfg::Error::new(msg::NOT_ACTIVE, "TCP/IP is not active."));
                    }
                    let all: Vec<String> = rt
                        .cfg
                        .servers
                        .attrs
                        .iter()
                        .map(|a| a.server.clone())
                        .chain(rt.cfg.servers.user.iter().map(|u| u.special.clone()))
                        .collect();
                    Ok(if endsvr { all } else { Vec::new() })
                })?;
                match servers {
                    Ok(s) => done(vec![Note::info(msg::ENDING, "TCP/IP ending.")], s),
                    Err(e) => TcpReply::failed(&e),
                }
            } else {
                match operate(system, apply::end_tcp) {
                    Ok(n) => {
                        netstat::ended(system);
                        done(n, Vec::new())
                    }
                    Err(e) => TcpReply::failed(&e),
                }
            }
        }
        TcpOp::Tick => match operate(system, |c| Ok(apply::refresh(c))) {
            Ok(n) => done(n, Vec::new()),
            Err(e) => TcpReply::failed(&e),
        },
        TcpOp::Snapshot => TcpReply::Snapshot {
            snap: with(system, |_, rt| rt.st.snapshot(&rt.cfg))?,
        },
        // CFGTCPSNMP's panels, from the SNMP configuration.
        TcpOp::Panel { what, args } if what.starts_with("SNMP") => {
            use crate::cpp::snmpcmd::message_text;
            let failed = |id: &str, data: &[&str]| TcpReply::Failed {
                note: Note::diag(id, message_text(id, data)),
            };
            match crate::stgsvc::snmp::panel(system, &what, &args) {
                Ok(Some(data)) => TcpReply::Panel { data },
                Ok(None) => failed("TCP4009", &[args.first().map_or("", String::as_str)]),
                Err(e) => {
                    eprintln!("qsstg: SNMP configuration: {e}");
                    failed(crate::stgsvc::snmp::CONFIG_FAILED, &[])
                }
            }
        }
        TcpOp::Panel { what, args } => {
            let data = with(system, |_, rt| {
                tcpcfg::panel::data(&rt.cfg, &rt.st, &what, &args)
            })?;
            match data {
                Some(data) => TcpReply::Panel { data },
                None => TcpReply::Failed {
                    note: Note::diag(
                        msg::NOT_FOUND,
                        format!("The entry was not found: {}", args.join(" ")),
                    ),
                },
            }
        }
        TcpOp::HostConfig => TcpReply::HostConfig {
            cfg: with(system, |_, rt| {
                tcpcfg::resolver::HostConfig::from_config(&rt.cfg)
            })?,
        },
        TcpOp::PortRules => TcpReply::PortRules {
            rules: with(system, |_, rt| tcpcfg::resolver::port_rules(&rt.cfg))?,
        },
        TcpOp::Services => TcpReply::Services {
            table: with(system, |_, rt| tcpcfg::resolver::services(&rt.cfg))?,
        },
        TcpOp::Servers => TcpReply::Servers {
            list: with(system, |_, rt| {
                rt.cfg
                    .servers
                    .attrs
                    .iter()
                    .map(|a| ServerInfo {
                        server: a.server.clone(),
                        autostart: a.autostart,
                        bag: servers::attrs::smtp::public_bag(&a.bag),
                    })
                    .collect()
            })?,
        },
        TcpOp::SetServer {
            server,
            autostart,
            bag,
        } => {
            let r = change(system, Table::Servers, |cfg| {
                let a = cfg.servers.get_mut(&server);
                if let Some(on) = autostart {
                    a.autostart = on;
                }
                for (k, v) in &bag {
                    if k.eq_ignore_ascii_case(servers::attrs::smtp::HOSTAUTH) {
                        continue;
                    }
                    a.set(k, v);
                }
                Ok(String::new())
            });
            match r {
                Ok((_, notes)) => done(notes, Vec::new()),
                Err(e) => TcpReply::failed(&e),
            }
        }
        TcpOp::Netstat { what, args } => match netstat::panel(system, &what, &args) {
            Ok(data) => TcpReply::Panel { data },
            Err(e) => TcpReply::Failed {
                note: Note::diag(msg::NOT_FOUND, e),
            },
        },
        TcpOp::EndCnn { key } => match netstat::end(system, &key) {
            Ok(note) => done(vec![note], Vec::new()),
            Err(note) => TcpReply::Failed { note },
        },
        TcpOp::Report { what } => TcpReply::Lines {
            lines: with(system, |_, rt| {
                apply::report(&rt.cfg, &rt.st, &mut rt.net, &what)
            })?,
        },
    })
}

/// `svc.tcp [ifc|rte|port|attr|host]`: what the kernel has against
/// the configuration, one line each.
pub fn console(system: &mut System, line: &str) -> crate::svc::Out {
    let what = line
        .split_whitespace()
        .nth(1)
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(what.as_str(), "" | "ifc" | "rte" | "port" | "attr" | "host") {
        return Err("svc.tcp [ifc|rte|port|attr|host]\n".into());
    }
    with(system, |_, rt| {
        apply::report(&rt.cfg, &rt.st, &mut rt.net, &what)
    })
    .map(|lines| {
        lines.iter().fold(String::new(), |mut s, l| {
            s.push_str(l);
            s.push('\n');
            s
        })
    })
    .map_err(|e| format!("CPF9898 {e}\n"))
}
