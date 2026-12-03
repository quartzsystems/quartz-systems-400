// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMP's panels (`QTOSCOM`): `CFGTCPSNMP` option 2 against the
//! primary's capture (`golden/snmp/`). Option 5 has no capture; it is
//! checked for what it shows.

mod tcpcommon;
mod wmcommon;

use tcpcommon::{compare_file, golden_dir, shipped};
use uim::render::{ListState, MapDialog, Options, render};

fn opts() -> Options {
    Options {
        system: "SYSNAME".into(),
        ..Options::default()
    }
}

fn communities(names: &[&str]) -> ListState {
    ListState {
        rows: names
            .iter()
            .map(|n| {
                vec![
                    ("COMNAME".to_string(), (*n).to_string()),
                    ("COMASCII".to_string(), "*YES".to_string()),
                ]
            })
            .collect(),
        top: 0,
        total: Some(names.len()),
        complete: true,
    }
}

#[test]
fn cfgtcpsnmp_2_communities() {
    let g = shipped("QTOSCOM");
    let mut d = MapDialog::new();
    d.set_list("COMS", communities(&["public"]));
    let s = render(&g, "WRKCOM", &d, &opts()).unwrap();
    let path = golden_dir().join("../../snmp/cfgtcpsnmp-2-communities.txt");
    compare_file(&path, &s);
    // The add entry and the community's option.
    wmcommon::fields_on_row("snmp/cfgtcpsnmp-2-communities", &s, 7);
    wmcommon::fields_on_row("snmp/cfgtcpsnmp-2-communities", &s, 8);
}

#[test]
fn no_communities() {
    let g = shipped("QTOSCOM");
    let mut d = MapDialog::new();
    d.set_list("COMS", communities(&[]));
    let s = render(&g, "WRKCOM", &d, &opts()).unwrap();
    assert!(
        s.text_rows()
            .iter()
            .any(|r| r.contains("(No communities defined)"))
    );
}

#[test]
fn option_5_shows_the_community() {
    let g = shipped("QTOSCOM");
    let mut d = MapDialog::new();
    for (k, v) in [
        ("DCOM", "public"),
        ("DASCII", "*YES"),
        ("DOBJACC", "*READ"),
        ("DLOGSET", "*SNMPATR"),
        ("DLOGGET", "*SNMPATR"),
    ] {
        d.set(k, v);
    }
    d.set_list(
        "MGRS",
        ListState {
            rows: vec![vec![
                ("DADR".into(), "10.1.2.0".into()),
                ("DMASK".into(), "255.255.255.0".into()),
            ]],
            top: 0,
            total: Some(1),
            complete: true,
        },
    );
    let s = render(&g, "DSPCOM", &d, &opts()).unwrap();
    let rows = s.text_rows();
    assert!(rows[0].contains("Display Community for SNMP"));
    for want in [
        "Community name",
        "public",
        "Translate community name",
        "Object access",
        "*READ",
        "10.1.2.0",
        "255.255.255.0",
    ] {
        assert!(
            rows.iter().any(|r| r.contains(want)),
            "{want} missing:\n{}",
            rows.join("\n")
        );
    }
}
