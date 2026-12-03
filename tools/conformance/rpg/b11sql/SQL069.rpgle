**FREE
//; cmd: CRTSQLRPGI OBJ({lib}/{name}) SRCFILE({lib}/QRPGLESRC) COMMIT(*NONE) OUTPUT(*PRINT)
//; sqlfile: EMPT
ctl-opt dftactgrp(*no);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
dcl-s c10 char(10);
dcl-s t8 char(8);
dcl-s n int(10);
// The defaults: DATFMT(*JOB), TIMFMT(*HMS), the job's separators.
exec sql select HIRED into :c10 from EMPT where ID = 1;
line = 'date ' + %char(sqlcode) + ' ' + c10;
write QSYSPRT line;
exec sql select count(*) into :n from EMPT where HIRED = :c10;
line = 'host ' + %char(sqlcode) + ' ' + %char(n);
write QSYSPRT line;
exec sql values time('13.45.30') into :t8;
line = 'time ' + %char(sqlcode) + ' ' + t8;
write QSYSPRT line;
// A date the job's two-digit years cannot hold.
exec sql values date('1900-01-01') into :c10;
line = 'range ' + %char(sqlcode) + ' ' + sqlstate;
write QSYSPRT line;
*inlr = *on;
