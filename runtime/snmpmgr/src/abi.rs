// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! One `sysv64` entry per export: C linkage (`ABI.md` §1), an `int` as
//! `i64`, a pointer as the fat pointer's `u128`, and an `i64` pad where
//! a pointer would start in the last argument register (`_pad`). A test
//! checks every entry's arguments against the shipped headers.

use crate::api::{dpi, v1, v3};

macro_rules! entries {
    ($( $export:literal => $name:ident ( $($a:ident : $t:ty),* ) -> $r:ty = $f:path [ $($arg:expr),* ] ; )*) => {
        $(
            #[allow(clippy::too_many_arguments, clippy::used_underscore_binding)]
            extern "sysv64" fn $name(env: *mut codegen::abi::Env, _argc: i64, _od: i64, $($a: $t),*) -> $r {
                let j = mi::storage::job_of(env);
                $f(j, $($arg),*)
            }
        )*

        /// Every built entry: export name, code address, argument types.
        #[must_use]
        pub fn table() -> Vec<(&'static str, usize, &'static str)> {
            vec![ $( ($export, $name as *const () as usize, concat!($(stringify!($t), " "),*)) ),* ]
        }
    };
}

entries! {
    "snmpGet" => e_get(p: u128, _pad: i64, h: u128, t: i64, c: u128, l: i64) -> i64 = v1::get[p, h, t, c, l];
    "snmpGetnext" => e_get_next(p: u128, _pad: i64, h: u128, t: i64, c: u128, l: i64) -> i64 = v1::get_next[p, h, t, c, l];
    "snmpSet" => e_set(p: u128, _pad: i64, h: u128, t: i64, c: u128, l: i64) -> i64 = v1::set[p, h, t, c, l];
    "snmpDiscover_v3" => e_discover(h: u128, t: i64, cb: u128) -> i64 = v3::discover[h, t, cb];
    "snmpFreeAuthCB_v3" => e_free_cb(cb: u128) -> i64 = v3::free_auth_cb[cb];
    "snmpGet_v3" => e_get_v3(p: u128, _pad: i64, h: u128, t: i64, u: u128, cb: u128) -> i64 = v3::get[p, h, t, u, cb];
    "snmpGetbulk_v3" => e_bulk_v3(p: u128, _pad: i64, h: u128, t: i64, u: u128, cb: u128, r: u128) -> i64 = v3::get_bulk[p, h, t, u, cb, r];
    "snmpGetnext_v3" => e_next_v3(p: u128, _pad: i64, h: u128, t: i64, u: u128, cb: u128) -> i64 = v3::get_next[p, h, t, u, cb];
    "snmpSet_v3" => e_set_v3(p: u128, _pad: i64, h: u128, t: i64, u: u128, cb: u128) -> i64 = v3::set[p, h, t, u, cb];
    "snmpSetContext_v3" => e_context(c: u128, _pad: i64, cb: u128) -> i64 = v3::set_context[c, cb];
}

extern "sysv64" fn r_int(env: *mut codegen::abi::Env, _argc: i64, _od: i64) -> i64 {
    dpi::int(mi::storage::job_of(env))
}

extern "sysv64" fn r_ptr(env: *mut codegen::abi::Env, _argc: i64, _od: i64) -> u128 {
    dpi::pointer(mi::storage::job_of(env))
}

extern "sysv64" fn r_void(env: *mut codegen::abi::Env, _argc: i64, _od: i64) -> i64 {
    dpi::void(mi::storage::job_of(env))
}

/// `QTOSSAPI`'s exports and their (refusing) entries.
#[must_use]
pub fn dpi_table() -> Vec<(&'static str, usize)> {
    let mut v = Vec::new();
    v.extend(dpi::INT.iter().map(|n| (*n, r_int as *const () as usize)));
    v.extend(dpi::PTR.iter().map(|n| (*n, r_ptr as *const () as usize)));
    v.extend(dpi::VOID.iter().map(|n| (*n, r_void as *const () as usize)));
    v
}

/// Every exported procedure of both service programs with its code
/// address, by IBM's name.
#[must_use]
pub fn procedures() -> Vec<(&'static str, usize)> {
    let mut v: Vec<(&'static str, usize)> = table().into_iter().map(|(n, a, _)| (n, a)).collect();
    v.extend(dpi_table());
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::{QTOMEAPI_H, QTOSSAPI_H, abi_types, protos};

    /// Every built function's entry takes what its prototype gives, pads
    /// included; every DPI function is refused; nothing is missing.
    #[test]
    fn entries_match_the_headers() {
        let built = table();
        let me = protos(QTOMEAPI_H);
        assert_eq!(me.len(), built.len());
        for p in &me {
            let (_, _, sig) = built
                .iter()
                .find(|(n, _, _)| *n == p.name)
                .unwrap_or_else(|| panic!("{} has no entry", p.name));
            let got: Vec<&str> = sig.split_whitespace().collect();
            assert_eq!(got, abi_types(p), "{}", p.name);
        }
        let dpi = protos(QTOSSAPI_H);
        let refused: Vec<&str> = dpi_table().into_iter().map(|(n, _)| n).collect();
        assert_eq!(dpi.len(), refused.len());
        for p in &dpi {
            assert!(refused.contains(&p.name.as_str()), "{}", p.name);
            let kind = if p.ret.contains('*') {
                dpi::PTR
            } else if p.ret == "void" {
                dpi::VOID
            } else {
                dpi::INT
            };
            assert!(
                kind.contains(&p.name.as_str()),
                "{} returns {}",
                p.name,
                p.ret
            );
        }
    }
}
