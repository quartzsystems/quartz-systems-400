// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The live diagnostics over a source in memory: the views as the
//! service sends them, the trace's commands and their messages.

use std::cell::RefCell;

use netdiag::Diag;
use netdiag::model::{ConnFilter, Line, Refusal, TraceStart, Why};
use stg::tcp::PanelData;
use sysapi::netsts::Neighbor;
use tcpcfg::resolver::HostConfig;

use super::{LiveDiag, Source};

fn row(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

#[derive(Default)]
struct Fake {
    commands: RefCell<Vec<String>>,
}

impl Source for Fake {
    fn host_config(&self, _user: &str) -> Option<HostConfig> {
        None
    }

    fn netstat(&self, _user: &str, what: &str, args: Vec<String>) -> Result<PanelData, Refusal> {
        Ok(match what {
            "CNN" => (
                Vec::new(),
                vec![(
                    "CNNS".into(),
                    vec![
                        row(&[
                            ("CTYPE", "*TCP"),
                            ("CLADR", "*"),
                            ("CLPORTN", "23"),
                            ("CRADR", "*"),
                            ("CRPORTN", "*"),
                            ("CSTATE", "Listen"),
                            ("CUSER", "QTCP"),
                            ("CIDLE", "000:01:00"),
                            ("CKEY", "k23"),
                        ]),
                        row(&[
                            ("CTYPE", "*TCP"),
                            ("CLADR", "10.0.0.5"),
                            ("CLPORTN", "23"),
                            ("CRADR", "10.0.0.9"),
                            ("CRPORTN", "50000"),
                            ("CSTATE", "Established"),
                            ("CUSER", "QTCP"),
                            ("CKEY", "k23b"),
                        ]),
                    ],
                )],
            ),
            "CNN6" => (
                Vec::new(),
                vec![(
                    "CNN6S".into(),
                    vec![row(&[
                        ("ZTYPE", "*UDP"),
                        ("ZLADR", "*"),
                        ("ZLPORTN", "161"),
                        ("ZRADR", "*"),
                        ("ZRPORTN", "*"),
                        ("ZSTATE", "*UDP"),
                        ("ZUSER", "QTCP"),
                        ("ZKEY", "k161"),
                    ])],
                )],
            ),
            "CNN8" => (
                Vec::new(),
                vec![(
                    "JOBS".into(),
                    vec![row(&[
                        ("JNAME", "QTVTELNET"),
                        ("JUSER", "QTCP"),
                        ("JNBR", &format!("{:0>6}", args[0].len())),
                    ])],
                )],
            ),
            "NBR" => {
                let n = |a: &str, nud: u16, line: &str| {
                    Neighbor {
                        addr: a.parse().ok(),
                        lladdr: vec![0, 0x1b, 0x21, 1, 2, 3],
                        line: line.into(),
                        nud,
                        age: Some(9),
                        ..Neighbor::default()
                    }
                    .to_row()
                };
                let ok = matches!(args[0].as_str(), "*ALL" | "ETHLIN01" | "ETHLIN02");
                (
                    row(&[("LINEOK", if ok { "1" } else { "0" })]),
                    vec![(
                        "NBRS".into(),
                        vec![
                            n("10.0.0.1", 0x02, "ETHLIN01"),
                            n("10.0.0.2", 0x04, "ETHLIN02"),
                            n("224.0.0.1", 0x40, "ETHLIN01"),
                        ],
                    )],
                )
            }
            _ => return Err(super::netstat_refused("", "")),
        })
    }

    fn command(&self, _user: &str, line: &str) -> Result<(Line, String), Line> {
        self.commands.borrow_mut().push(line.to_string());
        if line.starts_with("CHKCMNTRC") {
            return Ok((
                Line::new("CPF39A5", "x"),
                "CPF39A5 Communications trace ETHLIN01 type *LIN is Active.\nCPF39A5 Communications trace ETHLIN02 type *LIN is Stopped.\n".into(),
            ));
        }
        if line.starts_with("ENDCMNTRC CFGOBJ(ETHLIN09)") {
            return Err(Line::new(
                "CPF39B1",
                "There is no trace of ETHLIN09 type *LIN.",
            ));
        }
        if line.starts_with("DLTCMNTRC") {
            return Err(Line::new("CPF39A8", "Needs *SERVICE."));
        }
        Ok((Line::new("CPF39A0", "started"), String::new()))
    }

    fn take_file(&self, _user: &str, _path: &str) -> Result<Vec<u8>, Refusal> {
        Ok(vec![0xd4, 0xc3, 0xb2, 0xa1])
    }
}

fn diag() -> LiveDiag<Fake> {
    LiveDiag {
        src: Fake::default(),
    }
}

#[test]
fn connections_both_views_with_their_jobs() {
    let d = diag();
    let all = d.connections("U", &ConnFilter::default()).unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].job, "000003/QTCP/QTVTELNET");
    assert_eq!(all[2].local_port, "161");
    let listen = d
        .connections(
            "U",
            &ConnFilter {
                state: "listen".into(),
                ..ConnFilter::default()
            },
        )
        .unwrap();
    assert_eq!(listen.len(), 2);
}

#[test]
fn neighbours_by_line() {
    let d = diag();
    assert_eq!(d.lines("U").unwrap(), ["ETHLIN01", "ETHLIN02"]);
    let all = d.neighbours("U", "*ALL").unwrap();
    assert_eq!(all.len(), 2, "the multicast entry is not listed");
    assert_eq!(all[0].mac, "00:1B:21:01:02:03");
    assert_eq!(all[0].state, "Complete");
    assert_eq!(d.neighbours("U", "ETHLIN02").unwrap()[0].state, "Stale");
    let e = d.neighbours("U", "NOSUCH").unwrap_err();
    assert_eq!((e.why, e.id.as_str()), (Why::NotFound, "TCP9509"));
}

#[test]
fn the_trace_is_its_commands() {
    let d = diag();
    let t = d.traces("QSECOFR").unwrap();
    assert_eq!(t.len(), 2);
    assert_eq!(
        (t[1].line.as_str(), t[1].status.as_str()),
        ("ETHLIN02", "Stopped")
    );
    let ok = d
        .start_trace(
            "QSECOFR",
            &TraceStart {
                line: "ETHLIN01".into(),
                size: "4M".into(),
                wrap: false,
            },
        )
        .unwrap();
    assert_eq!(ok.id, "CPF39A0");
    let e = d.end_trace("QSECOFR", "ETHLIN09").unwrap_err();
    assert_eq!(e.why, Why::NotFound);
    let e = d.delete_trace("QSECOFR", "ETHLIN01").unwrap_err();
    assert_eq!(e.why, Why::NotAuthorized);
    d.dump_trace("QSECOFR", "ETHLIN01", "/tmp/x.pcap").unwrap();
    let cmds = d.src.commands.borrow().clone();
    assert!(
        cmds[1]
            .starts_with("STRCMNTRC CFGOBJ(ETHLIN01) CFGTYPE(*LIN) MAXSTG(4M) TRCFULL(*STOPTRC)")
    );
    assert!(
        cmds.last()
            .unwrap()
            .contains("TOSTMF('/tmp/x.pcap') REPLACE(*YES) FORMAT(*PCAP)")
    );
    assert_eq!(d.take_dump("QSECOFR", "/tmp/x.pcap").unwrap().len(), 4);
}
