**FREE
//; cmd: CRTSQLRPGI OBJ({lib}/{name}) SRCFILE({lib}/QRPGLESRC) COMMIT(*NONE) OUTPUT(*PRINT)
//; with: SQL072P
//; with: SQL072Q
//; setup: CRTSQLRPGI OBJ({lib}/SQL072P) SRCFILE({lib}/QRPGLESRC) COMMIT(*CHG) OUTPUT(*NONE)
//; setup: CRTSQLRPGI OBJ({lib}/SQL072Q) SRCFILE({lib}/QRPGLESRC) COMMIT(*CHG) OUTPUT(*NONE)
//; cleanup: DLTPGM PGM({lib}/SQL072P)
//; cleanup: DLTPGM PGM({lib}/SQL072Q)
//; cleanup: ENDJRNPF FILE({lib}/EMPT) JRN({lib}/QSJRN)
//; cleanup: DLTJRN JRN({lib}/QSJRN)
//; cleanup: DLTJRNRCV JRNRCV({lib}/QSRCV1) DLTOPT(*IGNINQMSG)
//; sqlfile: EMPT
//; post: CRTJRNRCV JRNRCV({lib}/QSRCV1)
//; post: CRTJRN JRN({lib}/QSJRN) JRNRCV({lib}/QSRCV1)
//; post: STRJRNPF FILE({lib}/EMPT) JRN({lib}/QSJRN) IMAGES(*BOTH)
ctl-opt dftactgrp(*no) actgrp(*new);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
dcl-pr newgrp extpgm('SQL072P');
  id int(10) const;
end-pr;
dcl-pr named extpgm('SQL072Q');
  id int(10) const;
end-pr;
dcl-pr qcmdexc extpgm('QCMDEXC');
  cmd char(100) const;
  len packed(15:5) const;
end-pr;
dcl-s n int(10);
// The end of an activation group commits its changes when it ends
// normally and rolls them back when it ends abnormally.
newgrp(10);
exec sql select count(*) into :n from EMPT where ID >= 10;
line = 'new ' + %char(sqlcode) + ' ' + %char(n);
write QSYSPRT line;
named(11);
qcmdexc('RCLACTGRP ACTGRP(QSA072)': 100);
exec sql select count(*) into :n from EMPT where ID >= 10;
line = 'normal ' + %char(sqlcode) + ' ' + %char(n);
write QSYSPRT line;
named(12);
qcmdexc('RCLACTGRP ACTGRP(QSA072) OPTION(*ABNORMAL)': 100);
exec sql select count(*) into :n from EMPT where ID >= 10;
line = 'abnormal ' + %char(sqlcode) + ' ' + %char(n);
write QSYSPRT line;
exec sql delete from EMPT where ID >= 10;
*inlr = *on;
