// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `CPYF TOFILE(*PRINT)`: the from-member's records listed to `QSYSPRT`,
//! spooled under the job running the command, laid out as the V7R5M0
//! oracle prints it (`tools/conformance/oracle/cpyfprt/`): a heading on
//! each page, the file, member and format on the first, the column
//! ruler, each record in lines of 100 by its number (with `*HEX` a zone
//! and a digit line under each), the count and the end mark. The first
//! character of each line is its forms control.

use std::fmt::Write as _;

use ::db::dsp::RecordView;
use ::db::file::FileKind;
use sql::SqlContext;
use store::txn::Txn;

use super::fromview::from_file;
use super::{Params, db, db_err, member_spec, with_txn};
use crate::ipl::system::{System, now_unix};

/// Characters of a record on one line of the listing.
const WIDTH: usize = 100;

/// The overflow line: a line whose spacing would carry it past this
/// one starts a new page.
const OVERFLOW: usize = 60;

/// The records read for the listing.
pub struct Listing {
    /// `LIB/FILE` as the heading names it.
    pub file: String,
    /// The member.
    pub member: String,
    /// The record format and its length.
    pub format: (String, u32),
    /// A logical file or a view: the member number column too.
    pub logical: bool,
    /// The records.
    pub views: Vec<RecordView>,
    /// `OUTFMT(*HEX)`.
    pub hex: bool,
}

/// The texts the listing prints: `QSTXTMSG` identifiers with values.
pub type Words<'a> = dyn FnMut(&str, &[&str]) -> String + 'a;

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

/// The from-member's records for the listing, in a transaction.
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
    let format = desc.formats.first().map_or((String::new(), 0), |f| {
        (f.format.name.to_string(), f.format.record_len)
    });
    let logical = file.is_view() || desc.attr.kind == FileKind::Logical;
    file.done(txn, ctx)?;
    Ok(Listing {
        file: title,
        member: member.name.to_string(),
        format,
        logical,
        views,
        hex,
    })
}

/// Lines a forms control character advances.
fn advance(cc: char) -> usize {
    match cc {
        '0' => 2,
        '-' => 3,
        _ => 1,
    }
}

/// The listing being printed: its lines, the line last printed on, the
/// blank lines waiting to space the next one.
struct Out {
    lines: Vec<String>,
    page: u32,
    pos: usize,
    pending: usize,
    /// The page title (without its page number) and the ruler line.
    heading: (String, String),
}

impl Out {
    /// A page's heading: the title line and the ruler; the first page
    /// has the files between them.
    fn heading(&mut self) {
        self.page += 1;
        self.lines
            .push(format!("1{}{:>10}", self.heading.0, self.page));
        self.pos = 1;
    }

    fn ruler(&mut self) {
        let r = self.heading.1.clone();
        self.put('-', &r);
    }

    fn put(&mut self, cc: char, text: &str) {
        self.pos += advance(cc);
        self.lines.push(format!("{cc}{}", text.trim_end()));
    }

    /// A line; a blank one only spaces the next. A line past the
    /// overflow line goes to a new page, one line further down, under
    /// the ruler when it is a record's (`ruled`).
    fn line(&mut self, cc: char, text: &str, ruled: bool) {
        if text.trim().is_empty() {
            self.pending += advance(cc);
            return;
        }
        let mut total = advance(cc) + std::mem::take(&mut self.pending);
        while total > 3 {
            self.put('-', "");
            total -= 3;
        }
        let mut cc = [' ', ' ', '0', '-'][total];
        if self.pos + advance(cc) > OVERFLOW {
            self.heading();
            if ruled {
                self.ruler();
            }
            cc = if cc == ' ' { '0' } else { '-' };
        }
        self.put(cc, text);
    }
}

/// `label . . . :` with the colon at column `colon`, the label at `at`
/// (columns after the forms control, from 0).
fn label(out: &mut String, at: usize, colon: usize, text: &str) {
    pad(out, at);
    out.push_str(text);
    let end = out.chars().count();
    loop {
        let c = out.chars().count();
        if c >= colon {
            break;
        }
        out.push(if c > end && (colon - c).is_multiple_of(2) {
            '.'
        } else {
            ' '
        });
    }
    out.push_str(":  ");
}

/// `s` padded with blanks to column `at`.
fn pad(s: &mut String, at: usize) {
    while s.chars().count() < at {
        s.push(' ');
    }
}

/// The record bytes as the listing shows them: unprintable bytes blank.
fn shown(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            let c = ccsid::char_of(b);
            if c.is_control() || b < 0x40 { ' ' } else { c }
        })
        .collect()
}

/// The listing's lines, its words from `words`, printed at `when`
/// (date and time).
#[must_use]
pub fn lines(l: &Listing, words: &mut Words<'_>, when: (&str, &str)) -> Vec<String> {
    let mut title = format!("  {} {}  QS/400", release::PRODUCT_ID, release::RELEASE);
    pad(&mut title, 33);
    title.push_str(&words("TXT0E40", &[]));
    pad(&mut title, 54);
    // The file and member, centered in 34 columns.
    let names = format!("{}  {}", l.file, l.member);
    pad(&mut title, 54 + 34usize.saturating_sub(names.len()) / 2);
    title.push_str(&names);
    pad(&mut title, 99);
    let _ = write!(title, "{} {}", when.0, when.1);
    pad(&mut title, 118);
    title.push_str(&words("TXT0E32", &[]));
    let mut ruler = String::new();
    if l.logical {
        let _ = write!(ruler, "  {}", words("TXT0E47", &[]));
    }
    pad(&mut ruler, 12);
    let _ = write!(ruler, "{:>6}  {}", words("TXT0E46", &[]), ruler_of());
    let mut out = Out {
        lines: Vec::new(),
        page: 0,
        pos: 0,
        pending: 0,
        heading: (title, ruler),
    };
    out.heading();
    let mut from = String::new();
    label(&mut from, 2, 22, &words("TXT0E41", &[]));
    let _ = write!(from, "{:<26}", l.file);
    label(&mut from, 51, 63, &words("TXT0E42", &[]));
    let _ = write!(from, "{:<20}", l.member);
    label(&mut from, 86, 110, &words("TXT0E43", &[]));
    from.push_str(&l.format.0);
    out.put('-', &from);
    let mut len = String::new();
    label(&mut len, 2, 22, &words("TXT0E44", &[]));
    let _ = write!(len, "{}", l.format.1);
    out.put(' ', &len);
    let mut to = String::new();
    label(&mut to, 2, 22, &words("TXT0E45", &[]));
    to.push_str("*PRINT");
    out.put(' ', &to);
    out.ruler();
    for v in &l.views {
        let chars: Vec<char> = shown(&v.bytes).chars().collect();
        for (i, piece) in v.bytes.chunks(WIDTH).enumerate() {
            let at = i * WIDTH;
            let text: String = chars[at..at + piece.len()].iter().collect();
            let nbr = match (i, l.logical) {
                (0, true) => format!("{:>6}{:>12}", 1, v.rrn),
                (0, false) => format!("{:>18}", v.rrn),
                _ => String::new(),
            };
            // A record starts two lines down; its next pieces one, or
            // two under hexadecimal lines.
            let cc = if i == 0 || l.hex { '0' } else { ' ' };
            out.line(cc, &format!("{nbr:<18}  {text}"), true);
            if l.hex {
                let mut zone = String::with_capacity(piece.len());
                let mut digit = String::with_capacity(piece.len());
                for b in piece {
                    let _ = write!(zone, "{:X}", b >> 4);
                    let _ = write!(digit, "{:X}", b & 0x0F);
                }
                out.line(' ', &format!("{:20}{zone}", ""), true);
                out.line(' ', &format!("{:20}{digit}", ""), true);
            }
        }
    }
    let n = l.views.len().to_string();
    out.line('-', &format!("  {}", words("TXT0E48", &[&n, "0"])), false);
    out.line('-', &format!("{:30}{}", "", END), false);
    out.lines
}

/// The end mark under the count.
const END: &str = "* * * * *   E N D   O F   C O M P U T E R   P R I N T O U T   * * * * *";

/// `*...+... 1 ...+... 2`, a hundred columns.
fn ruler_of() -> String {
    (1..=WIDTH)
        .map(|i| match i % 10 {
            _ if i == 1 => '*',
            0 => char::from(b'0' + u8::try_from((i / 10) % 10).unwrap_or(0)),
            9 | 1 => ' ',
            5 => '+',
            _ => '.',
        })
        .collect()
}

/// The listing spooled to `QSYSPRT` under the running job.
pub fn spool(system: &mut System, l: &Listing) -> Result<String, String> {
    let (date, time) = wm::joblog::stamp_of(now_unix().saturating_mul(1_000_000));
    let time: String = time.chars().take(8).collect();
    let lines = lines(
        l,
        &mut |id, v| crate::stgsvc::msgs::text(system, id, v),
        (&date, &time),
    );
    let report = crate::svc::security::print_as(system, "QSYSPRT", "", &lines, true)?;
    Ok(format!(
        "{} records copied to *PRINT.\n{report}",
        l.views.len()
    ))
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
        for lib in ["QGPL", "QUSRSYS", "QSPL", "QSYS2", "CPYPRTLIB"] {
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
             INSERT INTO QGPL.T VALUES ('ABC'), ('XYZ');\
             CREATE TABLE CPYPRTLIB.CPYPRT (NAME CHAR(10) NOT NULL, \
             AMT DECIMAL(7, 2) NOT NULL);\
             INSERT INTO CPYPRTLIB.CPYPRT VALUES ('ALPHA', 123.45), ('BETA', -6.70), \
             ('GAMMA', 0);\
             CREATE TABLE CPYPRTLIB.CPYWIDE (TXT CHAR(150) NOT NULL, \
             AMT DECIMAL(5, 0) NOT NULL);\
             INSERT INTO CPYPRTLIB.CPYWIDE VALUES (REPEAT('ABCDEFGHIJ', 15), 12345), \
             ('SHORT', -1)",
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
        assert!(text.contains("QSYS2/SYSTABLES  SYSTABLES"), "{text}");
        assert!(text.contains("MBRNBR"), "{text}");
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

    /// The oracle's capture `name` (`tools/conformance/oracle/cpyfprt/`),
    /// the account's library as `CPYPRTLIB`, without pub400's footer
    /// and the blank lines that space to it.
    fn capture(name: &str) -> Vec<String> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tools/conformance/oracle/cpyfprt")
            .join(format!("{name}.txt"));
        let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
        let mut out: Vec<String> = Vec::new();
        for l in text.lines() {
            if l.contains("pub400.com") {
                while out.last().is_some_and(|p| p.len() == 1) {
                    out.pop();
                }
                continue;
            }
            out.push(l.replace("{lib}", "CPYPRTLIB"));
        }
        while out.last().is_some_and(|p| p.len() == 1) {
            out.pop();
        }
        out
    }

    /// A line with what is the system's own masked: the product, release
    /// and level, the date and time of a heading; the count line's words
    /// (IBM's message there, ours here).
    fn masked(l: &str) -> String {
        if l.contains(" records ") {
            return format!("{}#", l.chars().take(3).collect::<String>());
        }
        let mut c: Vec<char> = l.chars().collect();
        if l.starts_with('1') {
            for i in (3..25).chain(100..117) {
                if let Some(x) = c.get_mut(i) {
                    *x = '#';
                }
            }
        }
        c.into_iter().collect()
    }

    /// The texts from the shipped message files.
    fn words(id: &str, v: &[&str]) -> String {
        let d = msgf::MsgLookup::describe(&mut msgf::BuiltinMsgs::new(), id, "QSTXTMSG", "*LIBL")
            .unwrap();
        d.format(&d.data_of(v))
    }

    /// The records of a `*HEX` capture, from its zone and digit lines:
    /// a record starts at a line with its number.
    fn records_of(capture: &[String]) -> Vec<::db::dsp::RecordView> {
        let hex = |l: &str| -> Option<Vec<u8>> {
            let s: String = l.chars().skip(21).collect();
            (l.len() > 21 && s.chars().all(|c| c.is_ascii_hexdigit())).then(|| {
                s.bytes()
                    .map(|b| u8::from_str_radix(&char::from(b).to_string(), 16).unwrap())
                    .collect()
            })
        };
        let mut out: Vec<::db::dsp::RecordView> = Vec::new();
        let mut i = 0;
        while i + 1 < capture.len() {
            // A piece: its character line (none when blank), its zones
            // and its digits.
            let (skip, z, d) = match (hex(&capture[i]), capture.get(i + 1).and_then(|l| hex(l))) {
                (Some(z), Some(d)) => (2, z, d),
                (None, Some(z)) => {
                    let Some(d) = capture.get(i + 2).and_then(|l| hex(l)) else {
                        i += 1;
                        continue;
                    };
                    (3, z, d)
                }
                _ => {
                    i += 1;
                    continue;
                }
            };
            let numbered = skip == 3
                && capture[i]
                    .chars()
                    .skip(1)
                    .take(18)
                    .any(|c| c.is_ascii_digit());
            if numbered {
                out.push(::db::dsp::RecordView {
                    rrn: out.len() as u64 + 1,
                    deleted: false,
                    bytes: Vec::new(),
                });
            }
            let r = out.last_mut().unwrap();
            r.bytes.extend(z.iter().zip(&d).map(|(z, d)| z << 4 | d));
            i += skip;
        }
        out
    }

    /// Our listing of `line` over the oracle's record bytes (QS/400's
    /// packed fields carry their own sign), as of the capture's day.
    fn ours(system: &mut System, line: &str, bytes: &[::db::dsp::RecordView]) -> Vec<String> {
        let (store, ctx) = crate::svc::db::db(system).unwrap();
        let mut l =
            crate::svc::db::with_txn(store, |txn| super::read(txn, ctx, &Params::parse(line)))
                .unwrap();
        assert_eq!(l.views.len(), bytes.len());
        for (v, b) in l.views.iter_mut().zip(bytes) {
            assert_eq!(v.bytes.len(), b.bytes.len());
            v.bytes.clone_from(&b.bytes);
        }
        super::lines(&l, &mut words, ("12/01/26", "00:41:09"))
    }

    fn same(want: &[String], got: &[String]) {
        let want: Vec<String> = want.iter().map(|l| masked(l)).collect();
        let got: Vec<String> = got.iter().map(|l| masked(l)).collect();
        assert_eq!(want.join("\n"), got.join("\n"));
    }

    #[test]
    fn the_listing_lines_up_with_the_oracles() {
        let mut system = system();
        for (file, cap) in [("CPYPRT", "cpyf"), ("CPYWIDE", "cpyf-wide")] {
            let hex = capture(&format!("{cap}-hex"));
            let bytes = records_of(&hex);
            for (fmt, name) in [
                ("*CHAR", format!("{cap}-char")),
                ("*HEX", format!("{cap}-hex")),
            ] {
                let line = format!("cpyf FROMFILE(CPYPRTLIB/{file}) TOFILE(*PRINT) OUTFMT({fmt})");
                same(&capture(&name), &ours(&mut system, &line, &bytes));
            }
        }
    }

    /// The view's two records rebuilt from the capture: the pieces of
    /// 100 that hold anything (the rest are blank), from its lines.
    #[test]
    fn a_views_pages_break_as_the_oracles() {
        let want = capture("cpyf-systables");
        let piece = |at: usize| -> Vec<char> {
            let mut s: Vec<char> = want[at].chars().skip(21).collect();
            s.resize(100, ' ');
            s
        };
        // The capture's line of each piece: the first record's on
        // pages 1 and 2, the second's on page 2.
        let pieces = [1, 2, 3, 4, 44, 46, 49, 50, 51];
        let lines = [
            [5, 6, 7, 8, 22, 23, 24, 25, 28],
            [29, 30, 31, 32, 46, 47, 48, 49, 50],
        ];
        let views = lines
            .iter()
            .enumerate()
            .map(|(r, at)| {
                let mut text = vec![' '; 5100];
                for (p, l) in pieces.iter().zip(at) {
                    let start = (p - 1) * 100;
                    text[start..start + 100].copy_from_slice(&piece(*l));
                }
                text.truncate(5098);
                ::db::dsp::RecordView {
                    rrn: r as u64 + 1,
                    deleted: false,
                    bytes: text
                        .iter()
                        .map(|&c| ccsid::byte_of(c).unwrap_or(0x40))
                        .collect(),
                }
            })
            .collect();
        let l = super::Listing {
            file: "QSYS2/SYSTABLES".into(),
            member: "SYSTABLES".into(),
            format: ("SYSTABLES".into(), 5098),
            logical: true,
            views,
            hex: false,
        };
        same(
            &want,
            &super::lines(&l, &mut words, ("12/01/26", "00:41:31")),
        );
    }

    #[test]
    fn the_heading_centers_the_file_and_member() {
        for (cap, file, member) in [
            ("heading-a", "CPYPRTLIB/A", "A"),
            ("heading-abcdefghij", "CPYPRTLIB/ABCDEFGHIJ", "ABCDEFGHIJ"),
            ("heading-sysviews", "QSYS2/SYSVIEWS", "SYSVIEWS"),
            ("cpyf-systables", "QSYS2/SYSTABLES", "SYSTABLES"),
        ] {
            let l = super::Listing {
                file: file.into(),
                member: member.into(),
                format: (member.into(), 5),
                logical: false,
                views: Vec::new(),
                hex: false,
            };
            let got = super::lines(&l, &mut words, ("12/01/26", "00:41:09"));
            assert_eq!(masked(&capture(cap)[0]), masked(&got[0]), "{cap}");
        }
    }
}
