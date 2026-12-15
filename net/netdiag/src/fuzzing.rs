// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The forms' inputs as outside bytes, for the fuzzer (`netdiag-form`):
//! the first line names the form, each line after it is `field=value`.
//! Whatever is accepted must check again to itself, and its equivalent
//! command must be one line.

use crate::check;
use crate::model::Tool;

/// Seeds: one of each form.
pub const SEEDS: &[&[u8]] = &[
    b"ping\nhost=router.example\npackets=5\nlength=256\nwait=1\nfamily=*IP4\n",
    b"route\nhost=10.0.10.1\nprobe=*UDP\nhops=30\nprobes=3\nlookup=*NO\n",
    b"lookup\nname=example.com\ntype=MX\nserver=10.0.10.2\ntcp=1\n",
    b"connect\nhost=router.example\nport=443\ntimeout=10\ntls=1\n",
    b"trace\nline=ETHLIN01\nsize=1M\nfull=*WRAP\n",
    b"cnn\nport=23\nremote=10.0.\nstate=listen\n",
];

/// One input.
pub fn form(data: &[u8]) {
    let text = String::from_utf8_lossy(data);
    let mut lines = text.lines();
    let kind = lines.next().unwrap_or_default().trim().to_string();
    let fields: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let get = |k: &str| {
        fields
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    match kind.as_str() {
        "trace" => {
            if let Ok(t) = check::trace_start(&get) {
                assert!(!t.command().contains(['\n', '\r']));
            }
        }
        "cnn" => {
            let _ = check::conn_filter(&get);
        }
        k => {
            if let Ok(t) = check::tool(k, &get) {
                let again: Tool = check::again(&t).expect("an accepted tool checks again");
                assert_eq!(again, t);
                assert!(!t.command().contains(['\n', '\r']));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn seeds_run() {
        for s in super::SEEDS {
            super::form(s);
        }
    }
}
