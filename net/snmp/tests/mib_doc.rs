// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! docs/SNMP.md §10's tables are the modules' (`QS400_UPDATE_SNMP_DOC=1`
//! rewrites them).

use std::path::PathBuf;

const BEGIN: &str = "<!-- mib-objects: generated -->\n";
const END: &str = "<!-- mib-objects: end -->";

#[test]
fn section_10_is_current() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/SNMP.md");
    let raw = std::fs::read_to_string(&path).unwrap();
    let crlf = raw.contains("\r\n");
    let text = raw.replace("\r\n", "\n");
    let a = text.find(BEGIN).expect("the begin marker") + BEGIN.len();
    let b = text.find(END).expect("the end marker");
    let want = snmp::mib::doc::tables();
    if std::env::var_os("QS400_UPDATE_SNMP_DOC").is_some() {
        let mut out = format!("{}{want}{}", &text[..a], &text[b..]);
        if crlf {
            out = out.replace('\n', "\r\n");
        }
        std::fs::write(&path, out).unwrap();
        return;
    }
    assert!(
        text[a..b] == want,
        "docs/SNMP.md §10 is stale: QS400_UPDATE_SNMP_DOC=1 cargo test -p snmp --test mib_doc"
    );
}
