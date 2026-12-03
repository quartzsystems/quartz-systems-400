// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Step 219: statement triggers with transition tables and an `INSTEAD
//! OF` trigger, fired by `RUNSQL` in a TN5250 session's job. The
//! transition tables are files in the job's `QTEMP`, so the trigger runs
//! with the job's `QTEMP` in the storage service: a file the session made
//! there before is still read after.

use super::{LIB, Tn, put, setup, sql, sql_has};
use crate::qemu::session::Session;
use crate::steps::Suite;

/// The table, the log, the view and the three triggers.
const STT: &str = "\
CREATE TABLE SQLQ/STT (ID INT NOT NULL, AMT INT);
CREATE TABLE SQLQ/STTLOG (EVT CHAR(3), N INT, TOTAL INT, OLDTOTAL INT);
CREATE VIEW SQLQ/STTV AS SELECT ID, AMT FROM SQLQ/STT;
CREATE TRIGGER SQLQ/STTI AFTER INSERT ON SQLQ/STT
  REFERENCING NEW TABLE AS NT FOR EACH STATEMENT MODE DB2SQL
  INSERT INTO SQLQ/STTLOG
  SELECT 'INS', COUNT(*), SUM(AMT), -1 FROM NT;
CREATE TRIGGER SQLQ/STTU AFTER UPDATE ON SQLQ/STT
  REFERENCING OLD TABLE AS OT NEW TABLE AS NT
  FOR EACH STATEMENT MODE DB2SQL
  INSERT INTO SQLQ/STTLOG
  SELECT 'UPD', COUNT(*), SUM(AMT), (SELECT SUM(AMT) FROM OT) FROM NT;
CREATE TRIGGER SQLQ/STTV1 INSTEAD OF INSERT ON SQLQ/STTV
  REFERENCING NEW AS N FOR EACH ROW MODE DB2SQL
  INSERT INTO SQLQ/STT VALUES (N.ID, N.AMT * 10);
";

impl Suite {
    /// Step 219: transition tables and `INSTEAD OF` in a real job.
    pub(crate) fn sql_stmt_triggers(&self, s: &mut Session) -> Result<String, String> {
        setup(s)?;
        for t in ["STTV", "STT", "STTLOG"] {
            let kind = if t == "STTV" { "VIEW" } else { "TABLE" };
            let _ = sql(s, &format!("DROP {kind} {LIB}/{t}"))?;
        }
        put(s, "QSQLSRC", "STT", "SQL", STT)?;
        let mut tn = Tn::open(self)?;
        tn.cmd(
            &format!("RUNSQLSTM SRCFILE({LIB}/QSQLSRC) SRCMBR(STT) COMMIT(*NONE)"),
            "",
        )?;
        // A file of the session's own QTEMP, before the triggers.
        tn.cmd("CRTPF FILE(QTEMP/MINE) RCDLEN(20)", "")?;
        tn.cmd(
            "RUNSQL SQL('INSERT INTO QTEMP/MINE VALUES(''SESSIONROW'')') COMMIT(*NONE)",
            "",
        )?;
        for stmt in [
            "INSERT INTO SQLQ/STT VALUES (1, 10), (2, 20)",
            "UPDATE SQLQ/STT SET AMT = AMT + 1",
            "INSERT INTO SQLQ/STTV VALUES (3, 5)",
            "INSERT INTO QTEMP/MINE SELECT ''LOGROWS'' CONCAT TRIM(CHAR(COUNT(*))) FROM SQLQ/STTLOG",
        ] {
            let screen = tn.cmd(&format!("RUNSQL SQL('{stmt}') COMMIT(*NONE)"), "")?;
            if screen.contains("SQL0") || screen.contains("CPF") {
                let _ = tn.close();
                return Err(format!("RUNSQL {stmt}:\n{screen}"));
            }
        }
        let qtemp = tn.cmd("DSPPFM FILE(QTEMP/MINE)", "SESSIONROW")?;
        tn.run("key f3\nsettle 800\nunlock\n")?;
        tn.close()?;
        if !qtemp.contains("LOGROWS3") {
            return Err(format!(
                "QTEMP/MINE lacks the log's count read by the session:\n{qtemp}"
            ));
        }
        let log = sql_has(
            s,
            &format!("SELECT EVT, N, TOTAL, OLDTOTAL FROM {LIB}/STTLOG ORDER BY TOTAL"),
            &["3 row(s)"],
        )?;
        let rows: Vec<String> = log
            .lines()
            .filter(|l| l.contains("INS") || l.contains("UPD"))
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        let want = ["INS 2 30 -1", "UPD 2 32 30", "INS 1 50 -1"];
        if rows.len() != 3 || !rows.iter().zip(want).all(|(r, w)| r.contains(w)) {
            return Err(format!("STTLOG: want {want:?}:\n{log}"));
        }
        sql_has(
            s,
            &format!("SELECT ID, AMT FROM {LIB}/STT WHERE ID = 3"),
            &["50", "1 row(s)"],
        )?;
        Ok(format!(
            "RUNSQL in a TN5250 job: statement triggers read NEW TABLE and OLD TABLE ({}), the view's INSTEAD OF insert wrote 3 x 10, the session's QTEMP file kept and written after",
            rows.join(" | ")
        ))
    }
}
