// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The install matrix (docs/INSTALL.md, docs/RECOVERY.md), after the
//! install suite's DST steps:
//!
//! | Step | What |
//! |---|---|
//! | 8 | a response file on a FAT32 copy of the media: no prompts, two disks mirrored, the answers applied, every licensed program installed, signatures clean |
//! | 9 | `SAVSYS` to a virtual tape, the system disk wiped, the recovery from the tape: LIC, operating system, profiles, configuration |
//! | 10 | an older release's media (`QS400_OLD_ISO`: V1R0M0 under V1R1M0, V1R1M0 under V1R2M0, V1R2M0 under V1R3M0) installed, user data made (a journaled SQL table, spooled files, a SAVLIB with an SQL table in a save file, the audit journal and a profile), upgraded with option 1 to the suite's media: the data kept (the spooled files on their queue too), the release recorded, the older table selected, inserted into, indexed and viewed by SQL, RSTLIB of the older save; from V1R2M0, the older profile at 5250 and through `NetServer` (refused until its password changes), a `VP` entry, `STRTCPSVR *NETSVR` and a file round trip; from V1R3M0 the older profile by substitute at `QPWDLVL` 0, 2, 3 and 4 (TN5250E and the host sign-on server), its tokens sealed once and the host change password from them; the downgrade refused |
//! | 11 | a power pull in the middle of a LIC install, then a clean reinstall |
//! | 14 | option 1, Restore Licensed Internal Code, over step 1's disk with user data: the data kept, the new slot booted |
//! | 15 | a network boot (PXE over QEMU's TFTP): the response file beside the boot file, the payload from the CD; `QSTRUP` starts the `*IP4DHCP` interface and it gets a lease, again after an IPL from the disk alone |

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::error::HarnessError;
use crate::qemu::Launch;
use crate::qemu::session::Session;
use crate::steps::{CMD, SRC_IPL_COMPLETE, StepReport, Suite};

/// The response file of step 8: two blank disks, the first the load
/// source, mirrored; answers for everything else.
pub const RSP_MIRRORED: &str = "QS400-INSTALL-RSP 1
# the harness's two-disk install
lic-option = 2
load-source = vdb
mirror = vdb vdc
language = 2924
system-name = QSINST
ip = 10.0.2.15/24
gateway = 10.0.2.2
date = *CURRENT
time = *CURRENT
qsecofr-password = Quartz1
licpgm = *ALL
start-print-writers = Y
auto-configure = Y
device-naming = *NORMAL
special-environment = *NONE
qstrup = QSYS/QSTRUP
";

/// A FAT32 stick with the media's tree and a response file.
pub(crate) fn rsp_stick(iso: &[u8], rsp: &str) -> Result<Vec<u8>, String> {
    let mut files = crate::media::iso_files(iso)?;
    files.retain(|(p, _)| !p.eq_ignore_ascii_case("QS400/INSTALL.RSP"));
    files.push(("QS400/INSTALL.RSP".into(), rsp.as_bytes().to_vec()));
    crate::media::fat_stick_of(&files)
}

pub(crate) fn blank(path: &PathBuf, bytes: u64) -> Result<(), HarnessError> {
    let f = fs::File::create(path)?;
    f.set_len(bytes)?;
    Ok(())
}

pub(crate) const GIB: u64 = 1024 * 1024 * 1024;

/// One multi-boot step: run `f`, report as `step` does.
pub(crate) fn report(
    name: &'static str,
    start: Instant,
    r: Result<String, (String, String)>,
) -> Result<StepReport, HarnessError> {
    match r {
        Ok(detail) => {
            println!(
                "  PASS {name:<24} {:6.1}s  {detail}",
                start.elapsed().as_secs_f64()
            );
            Ok(StepReport {
                name,
                elapsed: start.elapsed(),
                detail,
            })
        }
        Err((reason, log)) => Err(HarnessError::Failed {
            step: name,
            reason,
            log,
        }),
    }
}

/// The signatures of every QSYS object that carries one check out.
pub(crate) fn signatures_clean(s: &mut Session) -> Result<String, String> {
    let out = s.command(
        "chkobjitg OBJ(QSYS/*ALL) CHKSIG(*SIGNED)",
        Duration::from_mins(10),
    )?;
    if out.contains("CPC39E0") {
        Ok("CHKOBJITG CHKSIG(*SIGNED) clean".into())
    } else if out.contains("CPF39E1") {
        Err(format!("CHKOBJITG:\n{out}"))
    } else {
        // A build from before CHKOBJITG (it lands with the merge).
        let first = out
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default();
        Ok(format!("CHKOBJITG not run: {}", first.trim()))
    }
}

/// The profile the older release makes, its password there and after
/// the upgrade's change (upper case: one case at every `QPWDLVL`).
pub(crate) const OLD_USER: &str = "NSOLD";
pub(crate) const OLD_PW: &str = "OLDPW26X";
pub(crate) const NEW_PW: &str = "NEWPW26X";

/// `VxRyMz` after `created by` in `svc.asp`.
/// From V1R2M0: over V1R1M0 the install added NFS's routing entries
/// 2120 to 2127 to the system's `QSYSWRK` (a V1R2M0 system has them),
/// and the shipped profiles have IBM's UIDs (`QNFSANON` 4294770710,
/// `QSYS` 101).
fn nfs_after_upgrade(s: &mut Session, old: &str) -> Result<String, String> {
    let added = if release_at_least(old, (1, 2, 0)) {
        let sbs = s.command("DSPSBSD SBSD(QSYS/QSYSWRK) OPTION(*RTGE)", CMD)?;
        if !sbs.contains("2120") {
            return Err(format!("QSYSWRK has no routing entry 2120:\n{sbs}"));
        }
        format!("QSYSWRK's NFS entries kept from {old}")
    } else {
        let added = s
            .log
            .lines()
            .find(|l| l.contains("QSYS/QSYSWRK: NFS: added"))
            .and_then(|l| l.split("slic: install: ").nth(1))
            .map(|l| l.trim().to_string())
            .ok_or("the install added no QSYSWRK entries for NFS")?;
        if let Some(n) = (2120..=2127).find(|n| !added.contains(&format!("routing entry {n}"))) {
            return Err(format!("routing entry {n} not added: {added}"));
        }
        if added.contains("not added") {
            return Err(added);
        }
        added
    };
    let mut uids = Vec::new();
    for (p, uid) in [("QNFSANON", "4294770710"), ("QSYS", "101")] {
        let out = s.command(&format!("DSPUSRPRF USRPRF({p})"), CMD)?;
        let shown = out
            .lines()
            .find(|l| l.contains("User ID number"))
            .and_then(|l| l.split_whitespace().last())
            .unwrap_or_default();
        if shown != uid {
            return Err(format!("{p}'s UID is {shown:?}, not {uid}:\n{out}"));
        }
        uids.push(format!("{p} {uid}"));
    }
    Ok(format!("{added}; UIDs {}", uids.join(", ")))
}

fn store_release(asp: &str) -> Option<String> {
    let at = asp.find("created by ")? + "created by ".len();
    let r: String = asp[at..]
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect();
    vrm(&r).map(|_| r)
}

/// `VxRyMz` as numbers.
fn vrm(r: &str) -> Option<(u8, u8, u8)> {
    let rest = r.strip_prefix('V')?;
    let (v, rest) = rest.split_once('R')?;
    let (rr, m) = rest.split_once('M')?;
    Some((v.parse().ok()?, rr.parse().ok()?, m.parse().ok()?))
}

/// Whether release `r` is `at` or later.
fn release_at_least(r: &str, at: (u8, u8, u8)) -> bool {
    vrm(r).is_some_and(|x| x >= at)
}

/// On the older release: a library with a data area, a journaled table
/// with rows, spooled files, a save file holding a `SAVLIB`, the audit
/// journal on and a profile made under it. The ready spooled files.
fn old_user_data(s: &mut Session, old: &str) -> Result<Vec<String>, String> {
    let saved = format!("crtlib LIB(SLIPSAV) TEXT('saved by {old}')");
    let oldsave =
        format!("crtdtaara DTAARA(SLIPSAV/OLDSAVE) TYPE(*CHAR) LEN(20) VALUE('from {old}')");
    let user = format!(
        "crtusrprf USRPRF({OLD_USER}) PASSWORD({OLD_PW}) PWDEXP(*NO) HOMEDIR('/home/{OLD_USER}')"
    );
    for (line, want) in [
        ("crtlib LIB(SLIPUSR) TEXT('user data')", ""),
        (
            "crtdtaara DTAARA(SLIPUSR/KEEPME) TYPE(*CHAR) LEN(20) VALUE('kept value')",
            "",
        ),
        (
            "runsql SQL('CREATE TABLE SLIPUSR.ORDERS (ID INTEGER, ITEM CHAR(10))') COMMIT(*NONE)",
            "",
        ),
        ("crtjrnrcv SLIPUSR/RCV0001", "created"),
        ("crtjrn SLIPUSR/JRN JRNRCV(SLIPUSR/RCV0001)", "created"),
        (
            "strjrnpf SLIPUSR/ORDERS JRN(SLIPUSR/JRN) IMAGES(*BOTH)",
            "started",
        ),
        (
            "runsql SQL('INSERT INTO SLIPUSR.ORDERS VALUES(1, ''bolts'')') COMMIT(*NONE)",
            "",
        ),
        (
            "runsql SQL('INSERT INTO SLIPUSR.ORDERS VALUES(2, ''nuts'')') COMMIT(*NONE)",
            "",
        ),
        ("DSPLIBL OUTPUT(*PRINT)", ""),
        (&saved, ""),
        (&oldsave, ""),
        (
            "runsql SQL('CREATE TABLE SLIPSAV.PARTS (ID INTEGER, NAME CHAR(10))') COMMIT(*NONE)",
            "",
        ),
        (
            "runsql SQL('INSERT INTO SLIPSAV.PARTS VALUES(7, ''gears'')') COMMIT(*NONE)",
            "",
        ),
        ("crtsavf FILE(SLIPUSR/OLDSAVF)", ""),
        (
            "savlib LIB(SLIPSAV) DEV(*SAVF) SAVF(SLIPUSR/OLDSAVF)",
            // V1R1M0 prints its own line, V1R2M0 the catalogue's.
            "from library SLIPSAV",
        ),
        ("dltlib LIB(SLIPSAV)", ""),
        // The audit journal, and a profile whose creation it records.
        ("crtjrnrcv QSYS/AUDRCV0 THRESHOLD(64) AUT(*EXCLUDE)", ""),
        (
            "crtjrn QSYS/QAUDJRN JRNRCV(QSYS/AUDRCV0) MNGRCV(*USER) AUT(*EXCLUDE)",
            "",
        ),
        ("chgsecaud QAUDCTL(*AUDLVL) QAUDLVL(*DFTSET)", ""),
        (&user, ""),
        ("dspaudjrne ENTTYP(CP)", OLD_USER),
        // A virtual display, ONLINE(*YES): varied on after the upgrade's IPL.
        // (Not VRYCFG *OFF: QS/400's VRYCFG clears ONLINE, so the IPL leaves
        // such a device off.)
        (
            "crtdevdsp DEVD(SLIPVRT01) DEVCLS(*VRT) TYPE(3179) MODEL(2) ONLINE(*YES)",
            "",
        ),
        ("WRKCFGSTS CFGTYPE(*DEV)", "SLIPVRT01"),
    ] {
        let out = s.command(line, CMD)?;
        if out.contains("CPF") || !out.contains(want) {
            return Err(format!("{line}:\n{out}"));
        }
    }
    // The ready spooled files, by name, to find again after the upgrade.
    let files = s.command("wrksplf SELECT(*ALL) JOB(QSVCJOB)", CMD)?;
    let names: Vec<String> = files
        .lines()
        .filter(|l| l.contains("RDY"))
        .filter_map(|l| l.split_whitespace().next().map(str::to_string))
        .collect();
    if names.is_empty() {
        return Err(format!("no spooled file before the upgrade:\n{files}"));
    }
    Ok(names)
}

/// After the upgrade from `old` to `new`: the products, the user data,
/// the older SQL table used by SQL, the older save restored.
fn upgraded_checks(
    s: &mut Session,
    old: &str,
    new: &str,
    spooled: &[String],
) -> Result<String, String> {
    let checks: [(&str, &[&str]); 18] = [
        // The products installed, by Quartz's IDs and IBM's.
        ("dspsfwrsc", &["QS00999", "QS00SS1", "QS00WDS", new]),
        ("chkprdopt PRDID(5770SS1)", &["QS00SS1"]),
        ("chkprdopt PRDID(QS00WDS) OPTION(31)", &["QS00WDS"]),
        ("dspptf LICPGM(5770SS1)", &["QS00SS1"]),
        ("svc.dtaara get SLIPUSR/KEEPME", &["kept value"]),
        ("dsppfm FILE(SLIPUSR/ORDERS)", &["bolts", "nuts"]),
        ("dspjrn JRN(SLIPUSR/JRN)", &["PT", "ORDERS"]),
        (
            "svc.sql SELECT TABLE_NAME FROM QSYS2/SYSTABLES WHERE TABLE_SCHEMA = 'SLIPUSR' AND TABLE_TYPE = 'T';",
            &["ORDERS", "1 row(s)"],
        ),
        (
            "svc.sql SELECT ITEM FROM SLIPUSR/ORDERS WHERE ID = 2;",
            &["nuts", "1 row(s)"],
        ),
        (
            "runsql SQL('INSERT INTO SLIPUSR.ORDERS VALUES(3, ''washers'')') COMMIT(*NONE)",
            &[],
        ),
        (
            "runsql SQL('CREATE INDEX SLIPUSR.ORDERSIX ON SLIPUSR.ORDERS (ITEM)') COMMIT(*NONE)",
            &[],
        ),
        (
            "runsql SQL('CREATE VIEW SLIPUSR.ORDERSV AS SELECT ID, ITEM FROM SLIPUSR.ORDERS WHERE ID > 1') COMMIT(*NONE)",
            &[],
        ),
        (
            "svc.sql SELECT COUNT(*) FROM SLIPUSR/ORDERS;",
            &["3", "1 row(s)"],
        ),
        (
            "svc.sql SELECT ITEM FROM SLIPUSR/ORDERSV ORDER BY ITEM;",
            &["nuts", "washers", "2 row(s)"],
        ),
        (
            "svc.sql SELECT TABLE_NAME, TABLE_TYPE FROM QSYS2/SYSTABLES WHERE TABLE_SCHEMA = 'SLIPUSR' AND TABLE_NAME LIKE 'ORDERS%' ORDER BY TABLE_NAME;",
            &["ORDERSV", "2 row(s)"],
        ),
        (
            "svc.sql SELECT INDEX_NAME, TABLE_NAME FROM QSYS2/SYSINDEXES WHERE INDEX_SCHEMA = 'SLIPUSR';",
            &["ORDERSIX", "ORDERS", "1 row(s)"],
        ),
        (
            "rstlib SAVLIB(SLIPSAV) DEV(*SAVF) SAVF(SLIPUSR/OLDSAVF)",
            &["restored to library SLIPSAV"],
        ),
        (
            "svc.sql SELECT ID, NAME FROM SLIPSAV/PARTS;",
            &["gears", "1 row(s)"],
        ),
    ];
    for (line, wants) in checks {
        let out = s.command(line, CMD)?;
        let ibm_id = ["5770999", "5770SS1", "5770WDS"]
            .iter()
            .any(|i| out.contains(i));
        if out.contains("CPF") || out.contains("SQLSTATE") || ibm_id {
            return Err(format!("{line}: failed after the upgrade:\n{out}"));
        }
        if let Some(w) = wants.iter().find(|w| !out.contains(**w)) {
            return Err(format!("{line}: no {w} after the upgrade:\n{out}"));
        }
    }
    let v = s.command(
        "svc.sql SELECT ITEM FROM SLIPUSR/ORDERSV WHERE ITEM = 'bolts';",
        CMD,
    )?;
    if !v.contains("0 row(s)") {
        return Err(format!(
            "the view over the {old} table does not select:\n{v}"
        ));
    }
    let files = s.command("wrksplf SELECT(*ALL) JOB(QSVCJOB)", CMD)?;
    if let Some(f) = spooled.iter().find(|f| !files.contains(f.as_str())) {
        return Err(format!("spooled file {f} lost in the upgrade:\n{files}"));
    }
    let v = s.command("svc.dtaara get SLIPSAV/OLDSAVE", CMD)?;
    if !v.contains(&format!("from {old}")) {
        return Err(format!("RSTLIB of the {old} save lost the data:\n{v}"));
    }
    let devs = s.command("WRKCFGSTS CFGTYPE(*DEV)", CMD)?;
    if !devs
        .lines()
        .any(|l| l.starts_with("SLIPVRT01") && l.contains("VARIED ON"))
    {
        return Err(format!(
            "SLIPVRT01, ONLINE(*YES) on {old}, is not varied on:\n{devs}"
        ));
    }
    Ok(format!(
        "{old} installed, upgraded to {new}; its products shown as QS00999, QS00SS1 and \
         QS00WDS and found by 5770SS1; the data area, the journaled table and its entries, \
         the spooled files kept; the {old} SQL table selected, inserted into, indexed and \
         viewed; RSTLIB of a {old} SAVLIB with its SQL table; a virtual display \
         described on {old} varied on by the upgrade's IPL"
    ))
}

impl Suite {
    pub(crate) fn skipped(&self, name: &str) -> bool {
        self.only
            .as_ref()
            .is_some_and(|p| !p.iter().any(|p| name.starts_with(p.as_str())))
    }

    /// Steps 8 to 11. `installed` is step 1's disk.
    pub(crate) fn install_matrix(
        &self,
        installed: &PathBuf,
    ) -> Result<Vec<StepReport>, HarnessError> {
        Ok(vec![
            self.rsp_mirrored()?,
            self.savsys_recovery(installed)?,
            self.slip_install(installed)?,
            self.pulled_install()?,
        ])
    }

    fn rsp_mirrored(&self) -> Result<StepReport, HarnessError> {
        let name = "8 response file mirrored";
        let start = Instant::now();
        if self.skipped(name) {
            return Ok(StepReport {
                name,
                elapsed: Duration::ZERO,
                detail: "skipped".into(),
            });
        }
        let iso = fs::read(self.iso.as_ref().expect("checked in new"))?;
        let stick = self.out_dir.join("rsp-stick.img");
        let disk = rsp_stick(&iso, RSP_MIRRORED).map_err(|reason| HarnessError::Failed {
            step: name,
            reason,
            log: String::new(),
        })?;
        fs::write(&stick, disk)?;
        let (a, b) = (
            self.out_dir.join("rsp-a.img"),
            self.out_dir.join("rsp-b.img"),
        );
        blank(&a, 4 * GIB)?;
        blank(&b, 4 * GIB)?;
        let launch = Launch {
            image: Some(stick),
            cdrom: None,
            cdrom_first: false,
            extra_disks: vec![a, b],
            ..self.launch.clone()
        };
        let mut s = Session::spawn(&launch)?;
        let r = (|| -> Result<String, String> {
            s.expect("slic: install: answers from the response file", self.boot_timeout)?;
            s.expect("SRC C6004090", Duration::from_mins(5))?;
            s.expect("SRC C6004100", self.boot_timeout * 2)?;
            s.expect("mirrored with", Duration::from_mins(2))?;
            s.expect("SRC C6004130", Duration::from_mins(15))?;
            s.expect("SRC C6004160", Duration::from_mins(15))?;
            s.expect("slic: install: ADDTCPIFC INTNETADR('10.0.2.15') LIND(ETH0)", Duration::from_mins(5))?;
            s.expect("slic: install: ADDTCPRTE RTEDEST(*DFTROUTE) NEXTHOP('10.0.2.2')", CMD)?;
            s.expect("slic: install: response file applied", Duration::from_mins(5))?;
            s.expect(SRC_IPL_COMPLETE, Duration::from_mins(5))?;
            s.expect(crate::PROMPT, CMD)?;
            let asp = s.command("svc.asp", CMD)?;
            if !asp.contains("protection: mirrored") {
                return Err(format!("not mirrored:\n{asp}"));
            }
            let name = s.command("svc.sysval QSYSNAME", CMD)?;
            if !name.contains("QSINST") {
                return Err(format!("system name not applied: {name}"));
            }
            let sw = s.command("dspsfwrsc", CMD)?;
            if !sw.contains("QS00WDS") {
                return Err(format!("the licensed programs are not installed:\n{sw}"));
            }
            // The response file's ip and gateway, as ADDTCPIFC and ADDTCPRTE.
            let ifc = s.command("svc.tcp ifc", CMD)?;
            if !ifc.lines().any(|l| l.starts_with("ifc 10.0.2.15 ")) {
                return Err(format!("the response file's interface is missing:\n{ifc}"));
            }
            let rte = s.command("svc.tcp rte", CMD)?;
            if !rte.contains("10.0.2.2") {
                return Err(format!("the response file's default route is missing:\n{rte}"));
            }
            let sig = signatures_clean(&mut s)?;
            Ok(format!(
                "no prompts; unit pair mirrored; QSYSNAME QSINST; 10.0.2.15/24 via 10.0.2.2; QS00WDS installed; {sig}"
            ))
        })()
        .map_err(|e| (e, s.log.clone()));
        s.command("pwrdwn", CMD).ok();
        s.wait_exit(Duration::from_secs(30));
        report(name, start, r)
    }

    fn savsys_recovery(&self, installed: &PathBuf) -> Result<StepReport, HarnessError> {
        let name = "9 SAVSYS and recovery";
        let start = Instant::now();
        if self.skipped(name) {
            return Ok(StepReport {
                name,
                elapsed: Duration::ZERO,
                detail: "skipped".into(),
            });
        }
        let system = self.out_dir.join("savsys-system.img");
        fs::copy(installed, &system)?;
        let tape = self.out_dir.join("savsys-tape.img");
        blank(&tape, GIB)?;
        // The installed system saves itself to the tape.
        let save = Launch {
            image: Some(system.clone()),
            cdrom: None,
            cdrom_first: false,
            extra_disks: vec![tape.clone()],
            ..self.launch.clone()
        };
        let mut s = Session::spawn(&save)?;
        let r = (|| -> Result<String, String> {
            s.expect(SRC_IPL_COMPLETE, self.boot_timeout * 2)?;
            s.expect(crate::PROMPT, CMD)?;
            let made = s.command(
                "CRTUSRPRF USRPRF(RECOVER1) PASSWORD(Secret12) TEXT('kept by SAVSYS')",
                CMD,
            )?;
            if made.contains("CPF") {
                return Err(format!("CRTUSRPRF: {made}"));
            }
            // User data for the recovery's RSTLIB and RST.
            s.command("crtlib LIB(RCVUSR) TEXT('user data')", CMD)?;
            s.command(
                "crtdtaara DTAARA(RCVUSR/KEEPME) TYPE(*CHAR) LEN(20) VALUE('kept value')",
                CMD,
            )?;
            s.command("svc.ifs mkdir /rcvdata", CMD)?;
            s.command("svc.ifs put /rcvdata/note.txt kept in the IFS", CMD)?;
            // A virtual tape over an image catalog, as any save uses.
            let long = Duration::from_mins(15);
            for (line, want) in [
                (
                    "CRTDEVTAP DEVD(TAPVRT01) RSRCNAME(*VRT)",
                    "Device description TAPVRT01 is made",
                ),
                (
                    "CRTIMGCLG IMGCLG(SAVSYS) DIR('/savsys') TYPE(*TAP)",
                    "Image catalog SAVSYS is made in QUSRSYS",
                ),
                (
                    "ADDIMGCLGE IMGCLG(SAVSYS) FROMFILE(*NEW) TOFILE(SYS001) VOLNAM(SYS001) IMGSIZ(900)",
                    "has a new entry",
                ),
                (
                    "LODIMGCLG IMGCLG(SAVSYS) DEV(TAPVRT01)",
                    "Image catalog SAVSYS is ready on device TAPVRT01",
                ),
                (
                    "VRYCFG CFGOBJ(TAPVRT01) CFGTYPE(*DEV) STATUS(*ON)",
                    "CPC2605",
                ),
                // SAVSYS needs the restricted state.
                ("ENDSBS SBS(*ALL) OPTION(*IMMED)", "ending"),
                ("SAVSYS DEV(TAPVRT01)", "The system was saved on"),
                ("CHKTAP DEV(TAPVRT01)", "system save (SAVSYS)"),
                ("SAVLIB LIB(*NONSYS) DEV(TAPVRT01)", "were saved on"),
                (
                    "SAV DEV('/QSYS.LIB/TAPVRT01.DEVD') OBJ(('/*') ('/QSYS.LIB' *OMIT) ('/savsys' *OMIT))",
                    "objects were saved on",
                ),
                ("svc.vrtout TAPVRT01 /dev/vdb", "bytes copied"),
            ] {
                let out = s.command(line, long)?;
                if !out.contains(want) {
                    return Err(format!("{line}: no {want}:\n{out}"));
                }
                if line.starts_with("ENDSBS") {
                    for _ in 0..120 {
                        let w = s.command("wrksbs", CMD)?;
                        if !w.contains("ACTIVE") && !w.contains("ENDING") {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(500));
                    }
                }
            }
            let labels = s.command("DSPTAP DEV(TAPVRT01) DATA(*LABELS)", CMD)?;
            for want in ["QS400MANIFEST", "RCVUSR", "QSAVIFS"] {
                if !labels.contains(want) {
                    return Err(format!("DSPTAP: no {want}:\n{labels}"));
                }
            }
            // The file rows of the system save: the manifest and its payloads.
            let rows = labels
                .lines()
                .filter(|l| l.trim_start().starts_with(|c: char| c.is_ascii_digit()))
                .filter(|l| {
                    ["QS400", "QSAVSECDTA", "QSAVCFG"]
                        .iter()
                        .any(|w| l.contains(w))
                })
                .count();
            Ok(rows.to_string())
        })();
        let files = match r {
            Ok(n) => n,
            Err(e) => return report(name, start, Err((e, s.log.clone()))),
        };
        s.command("pwrdwn", CMD).ok();
        s.wait_exit(Duration::from_secs(30));
        drop(s);
        // Wiped: a blank system disk, the media, the tape.
        blank(&system, 4 * GIB)?;
        let recover = Launch {
            image: Some(system.clone()),
            cdrom: self.iso.clone(),
            cdrom_first: true,
            extra_disks: vec![tape],
            ..self.launch.clone()
        };
        let mut s = Session::spawn(&recover)?;
        let r = (|| -> Result<String, String> {
            s.expect("Selection", self.boot_timeout)?;
            s.send("4")?;
            s.expect("the LIC from the system save on TAPVRT01", Duration::from_mins(2))?;
            s.expect("SRC C6004090", Duration::from_mins(5))?;
            s.expect("SRC C6004100", self.boot_timeout * 2)?;
            s.expect("SRC C6004130", Duration::from_mins(15))?;
            let users = s.expect("authorization lists", Duration::from_mins(5))?;
            s.expect("user data: ", Duration::from_mins(5))?;
            s.expect("SRC C6004150", Duration::from_mins(5))?;
            // The storage service restores the user data from the tape.
            s.expect("recovery: user data from TAPVRT01", self.boot_timeout * 2)?;
            let restores = s.expect("qsstg: RSTAUT:", Duration::from_mins(15))?;
            s.expect(SRC_IPL_COMPLETE, Duration::from_mins(5))?;
            s.expect(crate::PROMPT, CMD)?;
            let p = s.command("DSPUSRPRF USRPRF(RECOVER1)", CMD)?;
            if !p.contains("RECOVER1") || p.contains("CPF2204") {
                return Err(format!("the profile did not come back:\n{p}"));
            }
            let lib = s.command("svc.dtaara get RCVUSR/KEEPME", CMD)?;
            if !lib.contains("kept value") {
                return Err(format!("RSTLIB did not bring RCVUSR back:\n{lib}\n{restores}"));
            }
            let ifs = s.command("svc.ifs cat /rcvdata/note.txt", CMD)?;
            if !ifs.contains("kept in the IFS") {
                return Err(format!("RST did not bring /rcvdata back:\n{ifs}\n{restores}"));
            }
            let last = users
                .lines()
                .rev()
                .find(|l| l.contains("RSTUSRPRF"))
                .and_then(|l| l.split("RSTUSRPRF: ").nth(1))
                .unwrap_or_default()
                .trim()
                .to_string();
            let rst = |w: &str| {
                restores
                    .lines()
                    .find_map(|l| l.split(&format!("qsstg: {w}: ")).nth(1))
                    .unwrap_or_default()
                    .trim()
                    .to_string()
            };
            Ok(format!(
                "SAVSYS, SAVLIB *NONSYS and SAV on TAPVRT01 over an image catalog ({files} system save files); \
                 wiped; recovered: {last}; RSTLIB: {}; RST: {}; RECOVER1, RCVUSR and /rcvdata back",
                rst("RSTLIB"),
                rst("RST")
            ))
        })()
        .map_err(|e| (e, s.log.clone()));
        s.command("pwrdwn", CMD).ok();
        s.wait_exit(Duration::from_secs(30));
        report(name, start, r)
    }

    #[allow(clippy::too_many_lines)] // one QEMU scenario, three boots
    fn slip_install(&self, installed: &PathBuf) -> Result<StepReport, HarnessError> {
        let name = "10 slip install";
        let start = Instant::now();
        if self.skipped(name) {
            return Ok(StepReport {
                name,
                elapsed: Duration::ZERO,
                detail: "skipped".into(),
            });
        }
        // The system upgraded is installed from an older release's media
        // (`QS400_OLD_ISO`: V1R0M0 under the suite's V1R1M0, V1R1M0 under
        // a build claiming V1R2M0 with `QS400_RELEASE`); the suite's media
        // upgrades it.
        let Some(older) = std::env::var_os("QS400_OLD_ISO").map(PathBuf::from) else {
            println!("  SKIP {name:<24}  QS400_OLD_ISO names no older release's media");
            return Ok(StepReport {
                name,
                elapsed: Duration::ZERO,
                detail: "skipped: QS400_OLD_ISO not set".into(),
            });
        };
        let _ = installed;
        let system = self.out_dir.join("slip-system.img");
        blank(&system, 4 * GIB)?;
        let old_media = Launch {
            image: Some(system.clone()),
            cdrom: Some(older.clone()),
            cdrom_first: true,
            extra_disks: Vec::new(),
            ..self.launch.clone()
        };
        let mut s = Session::spawn(&old_media)?;
        if let Err(e) = self.automatic_install(&mut s) {
            return report(
                name,
                start,
                Err((format!("older release's install: {e}"), s.log.clone())),
            );
        }
        s.command("pwrdwn", CMD).ok();
        s.wait_exit(Duration::from_secs(30));
        drop(s);
        let disk = Launch {
            image: Some(system.clone()),
            cdrom: None,
            cdrom_first: false,
            extra_disks: Vec::new(),
            ..self.launch.clone()
        };
        let mut s = Session::spawn(&disk)?;
        let r = (|| -> Result<(String, Vec<String>), String> {
            s.expect(SRC_IPL_COMPLETE, self.boot_timeout * 2)?;
            s.expect(crate::PROMPT, CMD)?;
            let asp = s.command("svc.asp", CMD)?;
            let old =
                store_release(&asp).ok_or_else(|| format!("svc.asp names no release:\n{asp}"))?;
            let spooled = old_user_data(&mut s, &old)?;
            Ok((old, spooled))
        })();
        let (old, spooled) = match r {
            Ok(v) => v,
            Err(e) => return report(name, start, Err((e, s.log.clone()))),
        };
        s.command("pwrdwn", CMD).ok();
        s.wait_exit(Duration::from_secs(30));
        drop(s);
        let upgrade = Launch {
            image: Some(system.clone()),
            cdrom: self.iso.clone(),
            cdrom_first: true,
            ..disk.clone()
        };
        let mut s = Session::spawn(&upgrade)?;
        let r = (|| -> Result<String, String> {
            self.restore_lic(&mut s, &format!(" over {old}"))?;
            // `slic: install: upgrade to VxRyMz over ...`
            let new = s
                .log
                .rfind("slic: install: upgrade to ")
                .and_then(|i| s.log[i..].split_whitespace().nth(4).map(str::to_string))
                .ok_or_else(|| format!("the media is no upgrade over {old}"))?;
            let tr = self.os_over(&mut s, &format!("Upgrade from {old} to {new}"))?;
            let asp = s.command("svc.asp", CMD)?;
            if store_release(&asp).as_deref() != Some(new.as_str()) {
                return Err(format!("the store does not record {new}:\n{asp}"));
            }
            let mut detail = upgraded_checks(&mut s, &old, &new, &spooled)?;
            if release_at_least(&new, (1, 2, 0)) {
                // Over V1R1M0 the install added NetServer's entries to the
                // system's QSERVER; a V1R2M0 system has them.
                detail.push_str("; ");
                if !release_at_least(&old, (1, 2, 0)) {
                    let added = s
                        .log
                        .lines()
                        .find(|l| l.contains("QSYS/QSERVER: NetServer: added"))
                        .and_then(|l| l.split("slic: install: ").nth(1))
                        .map(|l| l.trim().to_string())
                        .ok_or("the install added no QSERVER entries")?;
                    detail.push_str(&added);
                    detail.push_str("; ");
                }
                if release_at_least(&new, (1, 3, 0)) {
                    // Before the clear password at 5250, which would heal.
                    detail.push_str(&self.tokens_after_upgrade(&mut s, &old)?);
                    detail.push_str("; ");
                }
                detail.push_str(&self.netserver_after_upgrade(&mut s, &old, &new)?);
                detail.push_str("; ");
                detail.push_str(&nfs_after_upgrade(&mut s, &old)?);
                detail.push_str("; ");
                detail.push_str(&self.dir_after_upgrade(&mut s)?);
            }
            let sig = signatures_clean(&mut s)?;
            let last = tr
                .lines()
                .rev()
                .find(|l| l.contains("objects ("))
                .and_then(|l| l.rsplit(": ").next())
                .unwrap_or_default()
                .trim()
                .to_string();
            Ok(format!("{detail}; {last}; {sig}"))
        })()
        .map_err(|e| (e, s.log.clone()));
        s.command("pwrdwn", CMD).ok();
        s.wait_exit(Duration::from_secs(30));
        drop(s);
        let detail = match r {
            Ok(d) => d,
            Err(e) => return report(name, start, Err(e)),
        };
        // The older media over it now: refused.
        let back = Launch {
            cdrom: Some(older),
            ..upgrade
        };
        let mut s = Session::spawn(&back)?;
        let r = (|| -> Result<String, String> {
            s.expect("Selection", self.boot_timeout)?;
            for (l, want) in [
                ("2", "Install Licensed Internal Code"),
                ("1", "Current load source"),
            ] {
                s.send(l)?;
                s.expect(want, CMD)?;
            }
            // Option 1 asks nothing more; the release rule refuses.
            s.send("1")?;
            s.expect("SRC A6004080", CMD)?;
            s.expect("cannot be installed over release", CMD)?;
            Ok(format!("{detail}; {old} over it refused"))
        })()
        .map_err(|e| (e, s.log.clone()));
        s.kill();
        report(name, start, r)
    }

    /// After an upgrade to a release with `NetServer`: the older
    /// release's profile signs on at the console's 5250 display; before
    /// V1R3M0 it is refused by `NetServer` (`CPIB68D`) until its password
    /// is changed, from V1R3M0 that sign-on sealed its NT hash;
    /// a wrong password writes a `VP` entry; `STRTCPSVR` starts the
    /// server jobs and a file goes in and out through the share.
    fn netserver_after_upgrade(
        &self,
        s: &mut Session,
        old: &str,
        new: &str,
    ) -> Result<String, String> {
        use crate::netsvrstep::{share_for, smbtest_as};
        // The profile from the older release signs on at 5250.
        let screen = crate::phase5::console_sign_on_as(s, OLD_USER, OLD_PW, OLD_PW)?;
        if !screen.contains("Main Menu") && !screen.contains("Command Entry") {
            return Err(format!("{OLD_USER} did not sign on:\n{screen}"));
        }
        crate::phase6::entry(s, "signoff")?;
        crate::phase5::screen_wait(s, "Sign On")?;
        // The older release's audit entries display.
        let cp = s.command("dspaudjrne ENTTYP(CP)", CMD)?;
        if !cp.contains(OLD_USER) {
            return Err(format!(
                "dspaudjrne CP: no {OLD_USER} entry from {old}:\n{cp}"
            ));
        }
        crate::tcp::guest_address(s)?;
        share_for(s, OLD_USER)?;
        let started = self.netsvr_start(s)?;
        let port = crate::tcp::forward_port(self, crate::tcp::GUEST, 445)?;
        let good = ["--only", "signon-good", "--no-bad-signon"];
        let healed = release_at_least(new, (1, 3, 0));
        if healed {
            // The 5250 sign-on with the clear password sealed its NT hash.
            smbtest_as(port, OLD_USER, OLD_PW, &good)?;
        } else {
            // No NT hash in an older release's profile: refused, CPIB68D.
            match smbtest_as(port, OLD_USER, OLD_PW, &good) {
                Ok(out) => return Err(format!("{OLD_USER} signed on with no NT hash:\n{out}")),
                Err(e) if e.contains("fail signon-good") => {}
                Err(e) => return Err(e),
            }
            let opr = s.command("DSPMSG MSGQ(QSYSOPR)", CMD)?;
            if !opr.contains("CPIB68D") && !opr.contains("has no password NetServer can check") {
                return Err(format!("QSYSOPR has no CPIB68D:\n{opr}"));
            }
        }
        let chg = s.command(
            &format!("CHGUSRPRF USRPRF({OLD_USER}) PASSWORD({NEW_PW})"),
            CMD,
        )?;
        if chg.contains("CPF") {
            return Err(format!("CHGUSRPRF:\n{chg}"));
        }
        smbtest_as(port, OLD_USER, NEW_PW, &good)?;
        // A wrong password: refused, and a VP entry under *AUTFAIL.
        let wrong = smbtest_as(port, OLD_USER, NEW_PW, &["--only", "signon-wrong-password"])?;
        if !wrong.contains("ok signon-wrong-password") {
            return Err(format!("signon-wrong-password did not run:\n{wrong}"));
        }
        let vp = s.command("dspaudjrne ENTTYP(VP)", CMD)?;
        if !vp.contains("VP") || vp.contains("CPF") {
            return Err(format!("dspaudjrne VP: no entry:\n{vp}"));
        }
        let files = smbtest_as(
            port,
            OLD_USER,
            NEW_PW,
            &[
                "--only",
                "signon-good,scratch-dir,file-round-trip,cleanup",
                "--no-bad-signon",
            ],
        )?;
        if !files.contains("ok file-round-trip") {
            return Err(format!("file-round-trip did not run:\n{files}"));
        }
        let netsvr = if healed {
            "signed on by NetServer with the password it had (healed at 5250), again after \
             CHGUSRPRF PASSWORD()"
        } else {
            "refused by NetServer (CPIB68D) until CHGUSRPRF PASSWORD(), then signed on"
        };
        Ok(format!(
            "{OLD_USER} from {old} signed on at 5250, {netsvr}; a wrong password a VP entry; \
             {old}'s CP entries displayed; {started}; a file round trip through the share"
        ))
    }

    /// Option 1 from the media's IPL menu: no load source choice, no
    /// confirmation; `kind` is slic's line for the release rule's answer.
    fn restore_lic(&self, s: &mut Session, kind: &str) -> Result<(), String> {
        s.expect("Selection", self.boot_timeout)?;
        s.send("2")?;
        s.expect("Install Licensed Internal Code", CMD)?;
        s.send("1")?;
        s.expect("Install Licensed Internal Code (LIC)", CMD)?;
        s.expect("Current load source", CMD)?;
        self.snap("install-lic-options");
        s.send("1")?;
        s.expect(kind, Duration::from_mins(1))?;
        s.expect("SRC C6004060", Duration::from_mins(2))?;
        s.expect("SRC C6004090", Duration::from_mins(2))?;
        Ok(())
    }

    /// After a LIC restore: the re-IPL finds the operating system install
    /// pending, DST installs it from the optical media (`confirm` on its
    /// confirmation), the IPL completes. Returns the text before the
    /// install's summary line.
    fn os_over(&self, s: &mut Session, confirm: &str) -> Result<String, String> {
        s.expect("SRC C6004100", self.boot_timeout * 2)?;
        s.expect("Dedicated Service Tools (DST) Sign On", self.boot_timeout)?;
        for l in ["type QSECOFR", "key tab", "type Quartz1", "key enter"] {
            s.send(l)?;
        }
        if s.expect("Use Dedicated Service Tools (DST)", CMD).is_err() {
            // Step 3 did not run: the shipped password, then the change.
            for l in ["type QSECOFR", "key tab", "type QSECOFR", "key enter"] {
                s.send(l)?;
            }
            s.expect("Change Service Tools User Password", CMD)?;
            for l in [
                "key tab",
                "type QSECOFR",
                "key tab",
                "type Quartz1",
                "key tab",
                "type Quartz1",
                "key enter",
            ] {
                s.send(l)?;
            }
            s.expect("Use Dedicated Service Tools (DST)", CMD)?;
        }
        s.send("2")?;
        s.expect("Install Device Type Selection", CMD)?;
        s.send("2")?;
        s.expect(confirm, CMD)?;
        s.send("key f10")?;
        s.expect("Select a Language Group", CMD)?;
        s.send("1")?;
        s.expect("Confirm Language Feature Selection", CMD)?;
        s.send("key f10")?;
        s.expect("Install option", CMD)?;
        s.send("key enter")?;
        s.expect("SRC C6004140", Duration::from_mins(15))?;
        let tr = s.expect("modules translated again", CMD)?;
        s.expect("IPL Options", self.boot_timeout)?;
        s.send("key enter")?;
        s.expect("Set Major System Options", CMD)?;
        s.send("key enter")?;
        s.expect(SRC_IPL_COMPLETE, Duration::from_mins(5))?;
        s.expect(crate::PROMPT, CMD)?;
        Ok(tr)
    }

    /// Step 14: option 1 with the suite's own media over step 1's disk.
    /// User data first; then the LIC restored onto the load source and
    /// the operating system slip-installed; the disk alone boots the new
    /// slot with the data intact.
    pub(crate) fn restore_in_place(&self, installed: &PathBuf) -> Result<StepReport, HarnessError> {
        let name = "14 restore LIC in place";
        let start = Instant::now();
        if self.skipped(name) {
            return Ok(StepReport {
                name,
                elapsed: Duration::ZERO,
                detail: "skipped".into(),
            });
        }
        let Some(iso) = self.iso.clone() else {
            return Ok(StepReport {
                name,
                elapsed: Duration::ZERO,
                detail: "skipped: no media".into(),
            });
        };
        let system = self.out_dir.join("restore-system.img");
        fs::copy(installed, &system)?;
        let disk = Launch {
            image: Some(system.clone()),
            cdrom: None,
            cdrom_first: false,
            extra_disks: Vec::new(),
            ..self.launch.clone()
        };
        let mut s = Session::spawn(&disk)?;
        let r = (|| -> Result<(), String> {
            s.expect(SRC_IPL_COMPLETE, self.boot_timeout * 2)?;
            s.expect(crate::PROMPT, CMD)?;
            s.command("crtlib LIB(RSTLICUSR) TEXT('user data')", CMD)?;
            s.command("svc.obj crt *DTAARA RSTLICUSR/KEEPME kept", CMD)?;
            Ok(())
        })();
        if let Err(e) = r {
            return report(name, start, Err((e, s.log.clone())));
        }
        s.command("pwrdwn", CMD).ok();
        s.wait_exit(Duration::from_secs(30));
        drop(s);
        let media = Launch {
            cdrom: Some(iso),
            cdrom_first: true,
            ..disk.clone()
        };
        let mut s = Session::spawn(&media)?;
        let r = (|| -> Result<String, String> {
            self.restore_lic(&mut s, "slip install of ")?;
            self.os_over(&mut s, "Slip install of ")?;
            // The new LIC went into the other slot, now the default, and
            // into the first as well once the operating system was in.
            let how = if s.log.contains("slot A written as well") {
                "both slots written (firmware not told)"
            } else if s.log.contains("Licensed Internal Code copied from slot") {
                "new slot the default, copied into the other"
            } else {
                return Err("neither the new slot's copy nor the fallback was logged".into());
            };
            let kept = s.command("svc.obj ls RSTLICUSR", CMD)?;
            if !kept.contains("KEEPME") {
                return Err(format!("user data lost:\n{kept}"));
            }
            Ok(how.to_string())
        })()
        .map_err(|e| (e, s.log.clone()));
        s.command("pwrdwn", CMD).ok();
        s.wait_exit(Duration::from_secs(30));
        drop(s);
        let how = match r {
            Ok(h) => h,
            Err(e) => return report(name, start, Err(e)),
        };
        // The disk alone: the IPL completes from the restored LIC.
        let mut s = Session::spawn(&disk)?;
        let r = (|| -> Result<String, String> {
            s.expect("slic: slot ", self.boot_timeout)?;
            let slot = s.expect(", mode", CMD)?;
            s.expect(SRC_IPL_COMPLETE, self.boot_timeout * 2)?;
            s.expect(crate::PROMPT, CMD)?;
            let kept = s.command("svc.obj ls RSTLICUSR", CMD)?;
            if !kept.contains("KEEPME") {
                return Err(format!("user data lost after the IPL from disk:\n{kept}"));
            }
            let check = s.command("svc.chkstg", Duration::from_secs(300))?;
            if !check.contains(": 0 bad") {
                return Err(format!("svc.chkstg:\n{check}"));
            }
            Ok(format!(
                "option 1, no prompts; {how}; IPL from disk in slot {}; RSTLICUSR/KEEPME kept; chkstg clean",
                slot.trim(),
            ))
        })()
        .map_err(|e| (e, s.log.clone()));
        s.command("pwrdwn", CMD).ok();
        s.wait_exit(Duration::from_secs(30));
        report(name, start, r)
    }

    fn pulled_install(&self) -> Result<StepReport, HarnessError> {
        let name = "11 power pull mid-install";
        let start = Instant::now();
        if self.skipped(name) {
            return Ok(StepReport {
                name,
                elapsed: Duration::ZERO,
                detail: "skipped".into(),
            });
        }
        let target = self.out_dir.join("pull.img");
        blank(&target, 4 * GIB)?;
        let media = Launch {
            image: Some(target.clone()),
            cdrom: self.iso.clone(),
            cdrom_first: true,
            extra_disks: Vec::new(),
            ..self.launch.clone()
        };
        let mut s = Session::spawn(&media)?;
        let r = (|| -> Result<(), String> {
            s.expect("Selection", self.boot_timeout)?;
            s.send("4")?;
            s.expect("SRC C6004001", Duration::from_mins(1))?;
            std::thread::sleep(Duration::from_millis(1500));
            Ok(())
        })();
        s.kill();
        drop(s);
        if let Err(e) = r {
            return report(name, start, Err((e, String::new())));
        }
        let mut s = Session::spawn(&media)?;
        let r = (|| -> Result<String, String> {
            s.expect("Selection", self.boot_timeout)?;
            s.send("4")?;
            s.expect("SRC C6004090", Duration::from_mins(5))?;
            s.expect("SRC C6004190", Duration::from_mins(15))?;
            s.expect(SRC_IPL_COMPLETE, Duration::from_mins(5))?;
            s.expect(crate::PROMPT, CMD)?;
            let chk = s.command("svc.chkstg", Duration::from_mins(5))?;
            if !chk.contains(": 0 bad") {
                return Err(format!("chkstg:\n{chk}"));
            }
            Ok("pulled during the LIC install; the reinstall reached sign-on; chkstg clean".into())
        })()
        .map_err(|e| (e, s.log.clone()));
        s.command("pwrdwn", CMD).ok();
        s.wait_exit(Duration::from_secs(30));
        report(name, start, r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_response_file_parses() {
        let r = instmedia::Response::parse(RSP_MIRRORED).unwrap();
        assert_eq!(r.mirror, vec![("vdb".to_string(), "vdc".to_string())]);
        assert_eq!(r.licpgm, instmedia::rsp::Licpgms::All);
    }
}
