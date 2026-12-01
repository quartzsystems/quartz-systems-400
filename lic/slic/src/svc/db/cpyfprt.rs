// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `CPYF TOFILE(*PRINT)`: the from-member's records listed to `QSYSPRT`,
//! spooled under the job running the command.

use std::fmt::Write as _;

use ::db::dsp::RecordView;
use sql::SqlContext;
use store::txn::Txn;

use super::fromview::from_file;
use super::{Params, db, db_err, member_spec, with_txn};
use crate::ipl::system::{System, now_unix};

/// Characters of a record on one line of the listing.
const WIDTH: usize = 100;

/// The listing, ready for the printer.
pub struct Listing {
    /// Its lines.
    pub lines: Vec<String>,
    /// The records listed.
    pub records: usize,
}

/// Whether `TOFILE` is `*PRINT`.
#[must_use]
pub fn wanted(p: &Params) -> bool {
    p.pos_or(1, "TOFILE")
        .is_ok_and(|t| t.eq_ignore_ascii_case("*PRINT"))
}

/// `OUTFMT`: whether `*HEX`; any other word than `*CHAR` refused.
pub fn hex(p: &Params) -> Result<bool, String> {
    match p.upper("OUTFMT").as_deref() {
        None | Some("*CHAR") => Ok(false),
        Some("*HEX") => Ok(true),
        Some(o) => Err(format!("CPF0001 CPYF: OUTFMT({o}) is not *CHAR or *HEX.")),
    }
}

/// A record number keyword; `*START` and `*END` are none.
fn rcd(p: &Params, name: &str) -> Result<Option<u64>, String> {
    match p.kw(name) {
        Some(v) if v.starts_with('*') => Ok(None),
        _ => p.num(name),
    }
}

/// The from-member's records as the listing, in a transaction.
pub fn read(txn: &mut Txn<'_>, ctx: &SqlContext, p: &Params) -> Result<Listing, String> {
    let hex = hex(p)?;
    let from = p.pos_or(0, "FROMFILE")?;
    let spec = member_spec(p, "FROMMBR")?;
    let fromrcd = rcd(p, "FROMRCD")?.unwrap_or(1);
    let torcd = rcd(p, "TORCD")?;
    let max = rcd(p, "NBRRCDS")?.map_or(usize::MAX, |n| usize::try_from(n).unwrap_or(usize::MAX));
    let file = from_file(txn, ctx, &from)?;
    let id = file.id;
    let desc = ::db::file::describe(txn, id).map_err(|e| db_err(&e))?;
    let member = ::db::util::member_of(&desc, spec).map_err(|e| db_err(&e))?;
    let mut views =
        ::db::dsp::dsppfm(txn, id, spec, fromrcd, max, false).map_err(|e| db_err(&e))?;
    if let Some(to) = torcd {
        views.retain(|v| v.rrn <= to);
    }
    let title = file
        .title
        .clone()
        .unwrap_or_else(|| format!("{}/{}", desc.library_name, desc.name()));
    file.done(txn, ctx)?;
    Ok(listing(&title, &member.name.to_string(), &views, hex))
}

/// The lines: a heading, a ruler, each record by its number in pieces
/// of [`WIDTH`] (with `*HEX`, a zone and a digit line under each), and
/// the count.
fn listing(file: &str, member: &str, views: &[RecordView], hex: bool) -> Listing {
    let mut lines = vec![
        format!(
            " Copy file listing   {:<40} {}",
            format!("{file} member {member}"),
            ::db::dsp::timestamp(now_unix())
        ),
        String::new(),
    ];
    let longest = views.iter().map(|v| v.bytes.len()).max().unwrap_or(0);
    lines.push(format!(" RCDNBR  {}", ruler(longest.clamp(1, WIDTH))));
    for v in views {
        let chars: Vec<char> = v.text().chars().collect();
        for (i, piece) in v.bytes.chunks(WIDTH).enumerate() {
            let at = i * WIDTH;
            let text: String = chars[at..at + piece.len()].iter().collect();
            let nbr = if i == 0 {
                v.rrn.to_string()
            } else {
                String::new()
            };
            lines.push(format!(" {nbr:>6}  {text}"));
            if hex {
                let mut zone = String::with_capacity(piece.len());
                let mut digit = String::with_capacity(piece.len());
                for b in piece {
                    let _ = write!(zone, "{:X}", b >> 4);
                    let _ = write!(digit, "{:X}", b & 0x0F);
                }
                lines.push(format!("         {zone}"));
                lines.push(format!("         {digit}"));
            }
        }
    }
    lines.push(String::new());
    lines.push(format!(" {} records listed.", views.len()));
    Listing {
        lines,
        records: views.len(),
    }
}

/// `*...+....1....+....2`, `n` columns.
fn ruler(n: usize) -> String {
    (1..=n)
        .map(|i| match i {
            1 => '*',
            _ if i % 10 == 0 => char::from(b'0' + u8::try_from((i / 10) % 10).unwrap_or(0)),
            _ if i % 5 == 0 => '+',
            _ => '.',
        })
        .collect()
}

/// The listing spooled to `QSYSPRT` under the running job.
pub fn spool(system: &mut System, l: &Listing) -> Result<String, String> {
    let report = crate::svc::security::print_as(system, "QSYSPRT", "", &l.lines, false)?;
    Ok(format!("{} records copied to *PRINT.\n{report}", l.records))
}

/// `cpyf FROMFILE(LIB/F) TOFILE(*PRINT) [OUTFMT(*CHAR|*HEX)]` on the
/// console's or the asking job's line.
pub fn cpyf(system: &mut System, p: &Params) -> Result<String, String> {
    hex(p)?;
    let l = {
        let (store, ctx) = db(system)?;
        with_txn(store, |txn| read(txn, ctx, p))?
    };
    spool(system, &l)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use blockdev::{BlockDev, MemBlockDev};
    use qsname::Name;
    use store::obj::ops::{self, NameContext};
    use store::obj::{CreateParams, types};
    use store::{FormatParams, Store, StoreConfig};

    use crate::ipl::system::System;
    use crate::svc::db::{Params, files};

    const NOW: u64 = 1_767_225_600;

    /// A system with QGPL/T (two records), the shipped output queues and
    /// job 123 of BOB running the commands.
    pub(crate) fn system() -> System {
        let d = Arc::new(MemBlockDev::with_seed(16384, 11));
        let params = FormatParams {
            asp_number: 1,
            asp_uuid: [4; 16],
            unit_uuids: vec![[5; 16]],
            unit_serials: Vec::new(),
            wal_pages: 128,
            now: NOW,
        };
        let mut store = Store::format(
            vec![Box::new(d) as Box<dyn BlockDev>],
            &params,
            StoreConfig::default(),
        )
        .unwrap();
        let mut t = store.begin().unwrap();
        let qsys = ops::bootstrap(&mut t, NOW, "QS400").unwrap();
        let mut qgpl = None;
        for lib in ["QGPL", "QUSRSYS", "QSPL", "QSYS2"] {
            let id = ops::create(
                &mut t,
                &CreateParams {
                    library: qsys,
                    name: Name::parse(lib).unwrap(),
                    type_code: types::LIB,
                    attribute: String::new(),
                    text: String::new(),
                    owner: "QSYS".into(),
                    system: "QS400".into(),
                    now: NOW,
                    by_system: true,
                },
            )
            .unwrap();
            qgpl.get_or_insert(id);
        }
        let stamp = wm::obj::Stamp {
            owner: "QSYS".into(),
            system: "QS400".into(),
            now: NOW,
        };
        wm::obj::shipped::install(&mut t, qsys, &stamp).unwrap();
        t.commit().unwrap();
        let qgpl = qgpl.unwrap();
        let mut ctx = sql::SqlContext::new(
            qsys,
            store::obj::JobHandle(1),
            NameContext {
                curlib: Some(qgpl),
                libl: vec![qsys, qgpl],
            },
        );
        ctx.now = Some(NOW);
        let run = sql::RunOpts {
            naming: sql::Naming::Sql,
            ..sql::RunOpts::default()
        };
        let r = sql::runsqlstm(
            &mut store,
            &mut ctx,
            "CREATE TABLE QGPL.T (C CHAR(5));\
             INSERT INTO QGPL.T VALUES ('ABC'), ('XYZ')",
            &run,
        )
        .unwrap();
        assert_eq!(r.errors, 0, "{}", r.listing);
        let mut system = System::new(
            crate::platform::console::Outputs::open(),
            crate::ipl::cmdline::Boot::parse(""),
        );
        system.storage = Some(crate::ipl::storage::Storage {
            store,
            qsys: Some(qsys),
            fresh: false,
            recovery: store::Recovery::default(),
            devices: Vec::new(),
            resume: None,
        });
        system.jobs.add(wm::table::JobInfo {
            name: "QPADEV0001".into(),
            user: "BOB".into(),
            number: 123,
            handle: 123,
            ..wm::table::JobInfo::default()
        });
        system.current_job = 123;
        system
    }

    /// The text of each spooled file: name, owner, the lines.
    fn spooled(system: &mut System) -> Vec<(String, String, String)> {
        let ids: Vec<u32> = system.spool.files.keys().copied().collect();
        ids.into_iter()
            .map(|id| {
                let (a, data) = crate::stgsvc::spool::data(system, id).unwrap();
                let (pages, _) = ::spool::scs::decode(&data);
                (a.name, a.job.1, ::spool::view::text(&pages))
            })
            .collect()
    }

    #[test]
    fn cpyf_to_print_spools_one_file_for_the_job() {
        let mut system = system();
        let out = files::cpyf(
            &mut system,
            &Params::parse("cpyf FROMFILE(QGPL/T) TOFILE(*PRINT)"),
        )
        .unwrap();
        assert!(out.contains("2 records"), "{out}");
        let s = spooled(&mut system);
        assert_eq!(s.len(), 1, "{s:?}");
        let (name, user, text) = &s[0];
        assert_eq!((name.as_str(), user.as_str()), ("QSYSPRT", "BOB"));
        assert!(text.contains("QGPL/T"), "{text}");
        let rows: Vec<&str> = text
            .lines()
            .filter(|l| l.contains("ABC") || l.contains("XYZ"))
            .collect();
        assert_eq!(rows.len(), 2, "{text}");
        assert!(rows[0].trim_start().starts_with("1 "), "{text}");
        assert!(!text.contains("CCC"), "no hex in *CHAR: {text}");
    }

    #[test]
    fn outfmt_hex_adds_zone_and_digit_lines() {
        let mut system = system();
        files::cpyf(
            &mut system,
            &Params::parse("cpyf FROMFILE(QGPL/T) TOFILE(*PRINT) OUTFMT(*HEX)"),
        )
        .unwrap();
        let s = spooled(&mut system);
        assert_eq!(s.len(), 1);
        let text = &s[0].2;
        // 'ABC  ' is C1 C2 C3 40 40: zones CCC44, digits 12300.
        let lines: Vec<&str> = text.lines().collect();
        let at = lines.iter().position(|l| l.contains("ABC")).unwrap();
        assert_eq!(lines[at + 1].trim(), "CCC44", "{text}");
        assert_eq!(lines[at + 2].trim(), "12300", "{text}");
    }

    #[test]
    fn a_bad_outfmt_is_an_escape_and_spools_nothing() {
        let mut system = system();
        let e = files::cpyf(
            &mut system,
            &Params::parse("cpyf FROMFILE(QGPL/T) TOFILE(*PRINT) OUTFMT(*BIN)"),
        )
        .unwrap_err();
        assert!(
            crate::cpp::leading_msgid(&e).is_some_and(|id| id.starts_with("CPF")),
            "{e}"
        );
        assert!(spooled(&mut system).is_empty());
    }

    /// The rows of `q` as text, through the console's SQL.
    fn query(system: &mut System, q: &str) -> String {
        let (store, ctx) = crate::svc::db::db(system).unwrap();
        let mut txn = store.begin().unwrap();
        let out = sql::prepare(q, sql::Naming::Sql)
            .unwrap()
            .execute(&mut txn, ctx, &[])
            .unwrap();
        txn.abort();
        match out {
            sql::Outcome::Rows(rs) => rs.render(),
            o => panic!("{o:?}"),
        }
    }

    /// The files QTEMP holds.
    pub(crate) fn qtemp_files(system: &mut System) -> Vec<String> {
        let (store, ctx) = crate::svc::db::db(system).unwrap();
        let mut txn = store.begin().unwrap();
        let n = ctx.qtemp_library(&mut txn).map_or(Vec::new(), |lib| {
            store::obj::library::Library::load(&mut txn, lib)
                .unwrap()
                .list(&mut txn, Some(store::obj::types::FILE))
                .unwrap()
                .iter()
                .map(|(k, _)| format!("{k:?}"))
                .collect()
        });
        txn.abort();
        n
    }

    #[test]
    fn a_catalog_view_copies_to_print() {
        let mut system = system();
        let out = files::cpyf(
            &mut system,
            &Params::parse("cpyf FROMFILE(QSYS2/SYSTABLES) TOFILE(*PRINT)"),
        )
        .unwrap();
        assert!(out.contains("records copied"), "{out}");
        let s = spooled(&mut system);
        assert_eq!(s.len(), 1, "{s:?}");
        let (name, user, text) = &s[0];
        assert_eq!((name.as_str(), user.as_str()), ("QSYSPRT", "BOB"));
        assert!(text.contains("QSYS2/SYSTABLES member SYSTABLES"), "{text}");
        assert!(
            text.lines().any(|l| l.contains("QGPL") && l.contains('T')),
            "{text}"
        );
        assert_eq!(qtemp_files(&mut system), Vec::<String>::new());
    }

    #[test]
    fn a_catalog_view_copies_to_a_new_file() {
        let mut system = system();
        let out = files::cpyf(
            &mut system,
            &Params::parse(
                "cpyf FROMFILE(QSYS2/SYSTABLES) TOFILE(QGPL/TABS) CRTFILE(*YES) \
                 TOMBR(*FROMMBR)",
            ),
        )
        .unwrap();
        assert!(out.contains("file created"), "{out}");
        assert!(!out.starts_with("0 "), "{out}");
        let rows = query(
            &mut system,
            "SELECT TABLE_NAME FROM QGPL.TABS WHERE TABLE_SCHEMA = 'QGPL'",
        );
        assert!(rows.lines().any(|l| l.trim() == "T"), "{rows}");
        assert_eq!(qtemp_files(&mut system), Vec::<String>::new());
    }

    #[test]
    fn a_catalog_view_copies_to_an_import_file() {
        let mut system = system();
        files::cpytoimpf(
            &mut system,
            &Params::parse("cpytoimpf FROMFILE(QSYS2/SYSTABLES) TOSTMF(OUT)"),
        )
        .unwrap();
        let text = &system.svc.xfer["OUT"];
        assert!(text.lines().any(|l| l.contains("QGPL")), "{text}");
        assert_eq!(qtemp_files(&mut system), Vec::<String>::new());
    }

    #[test]
    fn a_name_that_is_no_file_or_view_is_an_escape() {
        let mut system = system();
        for to in ["TOFILE(*PRINT)", "TOFILE(QGPL/X) CRTFILE(*YES)"] {
            let e = files::cpyf(
                &mut system,
                &Params::parse(&format!("cpyf FROMFILE(QSYS2/NOSUCH) {to}")),
            )
            .unwrap_err();
            assert!(crate::cpp::leading_msgid(&e).is_some(), "{e}");
        }
        assert!(spooled(&mut system).is_empty());
    }
}
