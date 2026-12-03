// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMP's objects (docs/SNMP.md section 3): the log model files
//! `QSYS/QATOSLOG` and `QATOSLO4` (part of the operating system), and
//! the configuration `QUSRSYS/QATOSCFG` with its copy `QATOSCFGBK` and
//! the subagent queue `QUSRSYS/QSNMPSAQ` (the system's own, made by the
//! storage service when missing, so at the first IPL and on a system
//! upgraded from V1R1M0 alike).

pub mod log;

use dds::{CompileOpts, NoRefs, PfDefinition, Source, compile_pf};
use qsname::{MemberSpec, Name};
use store::obj::library::Library;
use store::obj::ops::CreateParams;
use store::obj::{ObjectId, dtaq, types};
use store::txn::Txn;

/// The log model files and their DDS sources.
pub const MODELS: &[(&str, &str)] = &[
    ("QATOSLOG", include_str!("../../dds/QATOSLOG.dds")),
    ("QATOSLO4", include_str!("../../dds/QATOSLO4.dds")),
];

/// The configuration's DDS: `QATOSCFG` and `QATOSCFGBK` both.
const CONFIG_DDS: &str = include_str!("../../dds/QATOSCFG.dds");

/// The library of the configuration.
pub const CONFIG_LIB: &str = "QUSRSYS";
/// The configuration file.
pub const CONFIG_FILE: &str = "QATOSCFG";
/// Its copy, written first on every change.
pub const BACKUP_FILE: &str = "QATOSCFGBK";
/// The subagent queue.
pub const SUBAGENT_QUEUE: &str = "QSNMPSAQ";
/// The longest entry of the subagent queue.
const QUEUE_ENTRY: u32 = 1024;

fn compile(name: &str, src: &str) -> Result<PfDefinition, String> {
    let (source, _) = Source::from_text(src);
    let c = compile_pf(&source, &NoRefs, &CompileOpts::default());
    c.definition.ok_or_else(|| format!("{name}: {}", c.listing))
}

/// The configuration files' definition.
///
/// # Errors
/// The DDS does not compile.
pub fn config_definition() -> Result<PfDefinition, String> {
    compile(CONFIG_FILE, CONFIG_DDS)
}

fn find(txn: &mut Txn<'_>, lib: ObjectId, name: &str, ty: u16) -> Result<Option<ObjectId>, String> {
    let n = Name::parse(name).map_err(|e| e.to_string())?;
    Library::load(txn, lib)
        .and_then(|l| l.lookup(txn, ty, n))
        .map_err(|e| e.to_string())
}

/// The log model files missing from `QSYS`, created; how many.
///
/// # Errors
/// A store error, or a DDS source that does not compile.
pub fn install_models(txn: &mut Txn<'_>, qsys: ObjectId, now: u64) -> Result<usize, String> {
    let mut made = 0;
    for (name, src) in MODELS {
        if find(txn, qsys, name, types::FILE)?.is_some() {
            continue;
        }
        let def = compile(name, src)?;
        let n = Name::parse(name).map_err(|e| e.to_string())?;
        db::file::create_pf(
            txn,
            qsys,
            n,
            &def,
            &db::file::CreateFileOpts {
                text: "SNMP log model file".into(),
                now,
                owner: "QSYS".into(),
                ..db::file::CreateFileOpts::default()
            },
        )
        .map_err(|e| format!("{name}: {e}"))?;
        made += 1;
    }
    Ok(made)
}

/// `QUSRSYS`.
///
/// # Errors
/// The library is missing.
pub fn config_library(txn: &mut Txn<'_>, qsys: ObjectId) -> Result<ObjectId, String> {
    wm::obj::library(txn, qsys, CONFIG_LIB).map_err(|e| format!("{CONFIG_LIB}: {e}"))
}

/// A configuration file of `QUSRSYS`, if it exists.
///
/// # Errors
/// A store error.
pub fn config_file(
    txn: &mut Txn<'_>,
    qsys: ObjectId,
    file: &str,
) -> Result<Option<ObjectId>, String> {
    let lib = config_library(txn, qsys)?;
    find(txn, lib, file, types::FILE)
}

/// A configuration file of `QUSRSYS`, which must exist.
///
/// # Errors
/// A store error, or the file is missing.
pub fn required_file(txn: &mut Txn<'_>, qsys: ObjectId, file: &str) -> Result<ObjectId, String> {
    config_file(txn, qsys, file)?.ok_or_else(|| format!("{CONFIG_LIB}/{file} is missing"))
}

/// Every record of `file`'s first member, in arrival order.
///
/// # Errors
/// A database error.
pub fn read_records(txn: &mut Txn<'_>, file: ObjectId) -> Result<Vec<Vec<u8>>, String> {
    let m = db::Member::open_by(txn, file, MemberSpec::First).map_err(|e| e.to_string())?;
    Ok(m.scan(txn, 1, usize::MAX)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|s| s.record)
        .collect())
}

/// `file`'s first member cleared and `recs` written to it.
///
/// # Errors
/// A database error.
pub fn write_records(txn: &mut Txn<'_>, file: ObjectId, recs: &[Vec<u8>]) -> Result<(), String> {
    let mut m = db::Member::open_by(txn, file, MemberSpec::First).map_err(|e| e.to_string())?;
    m.clear(txn).map_err(|e| e.to_string())?;
    let nulls = vec![0u8; usize::from(m.format().null_map_len)];
    for r in recs {
        m.write_new(txn, r, &nulls).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The configuration files and the subagent queue that are missing,
/// created; the files with the shipped configuration (the `public`
/// community, the attributes' defaults). How many objects were made.
///
/// # Errors
/// A store or database error.
pub fn install_config(
    txn: &mut Txn<'_>,
    qsys: ObjectId,
    stamp: &wm::obj::Stamp,
) -> Result<usize, String> {
    let lib = config_library(txn, qsys)?;
    let shipped = ::snmp::config::record::encode(&::snmp::config::Config::default())
        .map_err(|e| format!("{CONFIG_FILE}: {e}"))?;
    let mut made = 0;
    for (file, text) in [
        (BACKUP_FILE, "SNMP configuration, copy"),
        (CONFIG_FILE, "SNMP configuration"),
    ] {
        if find(txn, lib, file, types::FILE)?.is_some() {
            continue;
        }
        let def = config_definition()?;
        let n = Name::parse(file).map_err(|e| e.to_string())?;
        let id = db::file::create_pf(
            txn,
            lib,
            n,
            &def,
            &db::file::CreateFileOpts {
                text: text.into(),
                owner: "QSYS".into(),
                system: stamp.system.clone(),
                now: stamp.now,
                ..db::file::CreateFileOpts::default()
            },
        )
        .map_err(|e| format!("{file}: {e}"))?;
        write_records(txn, id, &shipped)?;
        made += 1;
    }
    if find(txn, lib, SUBAGENT_QUEUE, types::DTAQ)?.is_none() {
        let p = CreateParams {
            library: lib,
            name: Name::parse(SUBAGENT_QUEUE).map_err(|e| e.to_string())?,
            type_code: types::DTAQ,
            attribute: String::new(),
            text: "SNMP subagent queue".into(),
            owner: "QSYS".into(),
            system: stamp.system.clone(),
            now: stamp.now,
            by_system: true,
        };
        dtaq::create(txn, &p, types::DTAQ, dtaq::Order::Fifo, QUEUE_ENTRY, false)
            .map_err(|e| format!("{SUBAGENT_QUEUE}: {e}"))?;
        made += 1;
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sources_compile() {
        for (name, src) in MODELS {
            compile(name, src).expect("compiles");
        }
        let cfg = config_definition().expect("compiles");
        assert_eq!(cfg.format.record_len, 300);
        let shipped =
            ::snmp::config::record::encode(&::snmp::config::Config::default()).expect("encodes");
        assert!(shipped.iter().all(|r| r.len() == 300));
    }

    #[test]
    fn the_log_layouts_are_v7r5m0s() {
        let def = compile("QATOSLOG", MODELS[0].1).expect("compiles");
        let names: Vec<String> = def
            .format
            .fields
            .iter()
            .map(|f| f.name.to_string())
            .collect();
        assert_eq!(names.len(), 21);
        assert_eq!(names.last().map(String::as_str), Some("SNENGID"));
        let def = compile("QATOSLO4", MODELS[1].1).expect("compiles");
        assert_eq!(def.format.fields.len(), 23);
    }
}
