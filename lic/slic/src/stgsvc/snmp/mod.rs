// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMP's configuration in the service (docs/SNMP.md section 3):
//! `QUSRSYS/QATOSCFG` read and written through the database, its copy
//! `QATOSCFGBK` written first, the users' keys sealed ([`keys`]); and
//! the agent's two requests, `snmp_config` (1580) and `snmp_boots`
//! (1582), answered to job `QTMSNMP` running as `QTCP` only.

pub(crate) mod keys;
pub(crate) mod host;

use osobjects::snmp::{BACKUP_FILE, CONFIG_FILE, read_records, required_file, write_records};
use snmp::config::Config;
use snmp::config::attrs::MAX_BOOTS;
use snmp::config::record;
use stg::JobInfo;
use stg::snmp::{SnmpAgentConfig, SnmpConfigAsk, SnmpConfigReply, SnmpUserKeys};
use store::obj::ObjectId;
use store::txn::Txn;

use crate::ipl::system::System;

/// The agent's job.
pub const AGENT_JOB: &str = "QTMSNMP";
/// The user it runs as.
pub const AGENT_USER: &str = "QTCP";
/// The configuration cannot be read or written.
pub const CONFIG_FAILED: &str = "TCP4001";
/// The engine's boots are at their maximum.
pub const BOOTS_AT_MAX: &str = "TCP401E";

fn with_store<T>(
    system: &mut System,
    f: impl FnOnce(&mut Txn<'_>, ObjectId) -> Result<T, String>,
) -> Result<T, String> {
    // The system's own file: the job that asks need not have authority.
    sec::guard::as_system(|| crate::stgsvc::dumps::with_store(system, f))
}

fn read_file(system: &mut System, file: &str) -> Result<Config, String> {
    let recs = with_store(system, |txn, qsys| {
        let id = required_file(txn, qsys, file)?;
        read_records(txn, id)
    })?;
    record::decode(&recs).map_err(|e| format!("QUSRSYS/{file}: {e}"))
}

/// The configuration: `QATOSCFG`'s, or its copy's when `QATOSCFG` cannot
/// be read.
///
/// # Errors
/// `TCP4001` with why, when neither can be read.
pub fn load(system: &mut System) -> Result<Config, String> {
    match read_file(system, CONFIG_FILE) {
        Ok(c) => Ok(c),
        Err(first) => {
            eprintln!("qsstg: SNMP configuration: {first}; reading the copy");
            read_file(system, BACKUP_FILE).map_err(|e| format!("{CONFIG_FAILED} {first}; {e}"))
        }
    }
}

/// Keep `cfg`, in one transaction: `QATOSCFG` as it was copied to
/// `QATOSCFGBK` first (when it reads; a damaged file does not replace a
/// good copy), then `cfg` written to `QATOSCFG`. A change counts in
/// [`Attributes::change`](snmp::config::Attributes::change), so the
/// agent sees it.
///
/// # Errors
/// `TCP4001` with why.
pub fn save(system: &mut System, cfg: &mut Config) -> Result<(), String> {
    cfg.attrs.change = cfg.attrs.change.wrapping_add(1);
    keep(system, cfg)
}

/// Keep `cfg` as it is (the engine's boots: not a change the agent need
/// read again).
fn keep(system: &mut System, cfg: &Config) -> Result<(), String> {
    let recs = record::encode(cfg).map_err(|e| format!("{CONFIG_FAILED} {e}"))?;
    with_store(system, |txn, qsys| {
        let cfg_id = required_file(txn, qsys, CONFIG_FILE)?;
        let bk_id = required_file(txn, qsys, BACKUP_FILE)?;
        let before = read_records(txn, cfg_id)?;
        if record::decode(&before).is_ok() {
            write_records(txn, bk_id, &before)?;
        }
        write_records(txn, cfg_id, &recs)
    })
    .map_err(|e| format!("{CONFIG_FAILED} {e}"))
}

/// The engine ID the system makes for `SNMPENGID(*SYSGEN)` (RFC 3411
/// `SnmpEngineID`): Quartz Systems' enterprise number with the high bit
/// set, format 4 (text), and the system's name.
#[must_use]
pub fn sysgen_engine_id(system_name: &str) -> Vec<u8> {
    let mut v = (0x8000_0000u32 | snmp::oid::QUARTZ_PEN)
        .to_be_bytes()
        .to_vec();
    v.push(4);
    v.extend(system_name.trim().bytes().take(27));
    v
}

/// The engine ID in effect.
#[must_use]
pub fn engine_id(system: &System, cfg: &Config) -> Vec<u8> {
    cfg.attrs
        .engine_id
        .clone()
        .unwrap_or_else(|| sysgen_engine_id(&system.system_name()))
}

fn is_agent(job: &JobInfo) -> Result<(), String> {
    if job.name.trim().eq_ignore_ascii_case(AGENT_JOB)
        && job.user.trim().eq_ignore_ascii_case(AGENT_USER)
    {
        Ok(())
    } else {
        Err(format!("CPF2189 {AGENT_USER}"))
    }
}

/// What the agent runs with, keys localized, sealed keys left out.
fn agent_config(system: &mut System, cfg: &Config) -> Result<SnmpAgentConfig, String> {
    let engine = engine_id(system, cfg);
    let mut keys = Vec::new();
    if !cfg.users.is_empty() {
        let sealer = crate::stgsvc::certs::sealer(system);
        for u in &cfg.users {
            let Some(s) = sealer.as_ref() else {
                break;
            };
            match keys::agent_keys(keys::maker(), s, &u.name, u.auth, &u.keys, &engine) {
                Ok(Some((auth, privacy))) => keys.push(SnmpUserKeys {
                    user: u.name.clone(),
                    auth,
                    privacy,
                }),
                Ok(None) => {}
                Err(e) => eprintln!("qsstg: SNMP user {}'s keys: {e:?}", u.name),
            }
        }
    }
    let mut bare = cfg.clone();
    for u in &mut bare.users {
        u.keys = snmp::config::user::SealedKeys::default();
    }
    Ok(SnmpAgentConfig {
        change: cfg.attrs.change,
        records: record::encode(&bare).map_err(|e| format!("{CONFIG_FAILED} {e}"))?,
        engine_id: engine,
        keys,
    })
}

/// `snmp_config` (1580).
///
/// # Errors
/// `CPF2189` to any other job; `TCP4001` when the configuration cannot
/// be read.
pub fn config(
    system: &mut System,
    job: &JobInfo,
    ask: SnmpConfigAsk,
) -> Result<SnmpConfigReply, String> {
    is_agent(job)?;
    let cfg = load(system)?;
    if ask.since == Some(cfg.attrs.change) {
        return Ok(SnmpConfigReply::Unchanged);
    }
    Ok(SnmpConfigReply::Config {
        config: agent_config(system, &cfg)?,
    })
}

/// `snmp_boots` (1582): the engine's boots counted and kept; the new
/// count.
///
/// # Errors
/// `CPF2189` to any other job; `TCP401E` at the maximum; `TCP4001`.
pub fn boots(system: &mut System, job: &JobInfo) -> Result<u32, String> {
    is_agent(job)?;
    let mut cfg = load(system)?;
    if cfg.attrs.engine_boots >= MAX_BOOTS - 1 {
        if cfg.attrs.engine_boots < MAX_BOOTS {
            cfg.attrs.engine_boots = MAX_BOOTS;
            keep(system, &cfg)?;
        }
        return Err(BOOTS_AT_MAX.to_string());
    }
    cfg.attrs.engine_boots += 1;
    keep(system, &cfg)?;
    Ok(cfg.attrs.engine_boots)
}

/// `CFGTCPSNMP`'s panel data (`QTOSCOM`): `SNMPCOM` the communities,
/// `SNMPCOM5 name *YES|*NO` one community. `None` for a community that
/// is gone.
///
/// # Errors
/// `TCP4001`.
pub fn panel(
    system: &mut System,
    what: &str,
    args: &[String],
) -> Result<Option<stg::tcp::PanelData>, String> {
    let cfg = load(system)?;
    Ok(panel_data(&cfg, what, args))
}

fn yes(b: bool) -> String {
    if b { "*YES" } else { "*NO" }.into()
}

fn pair(k: &str, v: String) -> (String, String) {
    (k.to_string(), v)
}

fn panel_data(cfg: &Config, what: &str, args: &[String]) -> Option<stg::tcp::PanelData> {
    match what {
        "SNMPCOM" => {
            let rows = cfg
                .communities
                .iter()
                .map(|c| {
                    vec![
                        pair("COMNAME", c.name.clone()),
                        pair("COMASCII", yes(c.ascii)),
                    ]
                })
                .collect();
            Some((Vec::new(), vec![("COMS".into(), rows)]))
        }
        "SNMPCOM5" => {
            let name = args.first().map_or("", String::as_str);
            let ascii = args.get(1).is_none_or(|a| !a.eq_ignore_ascii_case("*NO"));
            let c = cfg.community(name, ascii)?;
            let vars = vec![
                pair("DCOM", c.name.clone()),
                pair("DASCII", yes(c.ascii)),
                pair("DOBJACC", c.access.keyword().into()),
                pair("DLOGSET", c.log_set.keyword().into()),
                pair("DLOGGET", c.log_get.keyword().into()),
            ];
            let mgrs = c
                .managers
                .iter()
                .map(|m| {
                    vec![
                        pair("DADR", m.address.clone()),
                        pair("DMASK", m.mask.clone()),
                    ]
                })
                .collect();
            Some((vars, vec![("MGRS".into(), mgrs)]))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_panels_show_the_communities() {
        let cfg = Config::default();
        let (_, lists) = panel_data(&cfg, "SNMPCOM", &[]).unwrap();
        assert_eq!(lists[0].1[0][0].1, "public");
        let (vars, _) = panel_data(&cfg, "SNMPCOM5", &["public".into(), "*YES".into()]).unwrap();
        assert!(vars.contains(&("DOBJACC".into(), "*READ".into())));
        assert!(panel_data(&cfg, "SNMPCOM5", &["public".into(), "*NO".into()]).is_none());
    }

    use super::*;

    #[test]
    fn sysgen_ids_carry_the_name() {
        let id = sysgen_engine_id("QS400     ");
        assert_eq!(&id[..4], &(0x8000_0000u32 | 0x7ED9).to_be_bytes());
        assert_eq!(id[4], 4);
        assert_eq!(&id[5..], b"QS400");
        assert!((5..=32).contains(&id.len()));
    }

    #[test]
    fn only_the_agent_asks() {
        let mut j = JobInfo {
            name: "QTMSNMP".into(),
            user: "QTCP".into(),
            ..JobInfo::default()
        };
        assert!(is_agent(&j).is_ok());
        j.user = "QSECOFR".into();
        assert_eq!(is_agent(&j), Err("CPF2189 QTCP".into()));
        j.user = "QTCP".into();
        j.name = "QPADEV0001".into();
        assert!(is_agent(&j).is_err());
    }
}
