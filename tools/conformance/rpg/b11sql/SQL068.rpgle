**FREE
//; cmd: CRTSQLRPGI OBJ({lib}/{name}) SRCFILE({lib}/QRPGLESRC) COMMIT(*NONE) OUTPUT(*PRINT)
//; cmd+: DATFMT(*USA) TIMFMT(*EUR)
//; sqlfile: EMPT
ctl-opt dftactgrp(*no);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
dcl-s c10 char(10);
dcl-s v20 varchar(20);
dcl-s t8 char(8);
dcl-s d date;
dcl-s n int(10);
// DATFMT(*USA), TIMFMT(*EUR): dates and times as character values.
exec sql select HIRED, char(HIRED), HIRED into :c10, :v20, :d from EMPT where ID = 1;
line = 'date ' + %char(sqlcode) + ' ' + c10 + ' ' + v20 + ' ' + %char(d);
write QSYSPRT line;
c10 = '07/01/2020';
exec sql select count(*) into :n from EMPT where HIRED = :c10;
line = 'host ' + %char(sqlcode) + ' ' + %char(n);
write QSYSPRT line;
exec sql select count(*) into :n from EMPT where HIRED < '01/01/2019';
line = 'const ' + %char(sqlcode) + ' ' + %char(n);
write QSYSPRT line;
exec sql values time('13:45:30') into :t8;
line = 'time ' + %char(sqlcode) + ' ' + t8;
write QSYSPRT line;
exec sql values char(time('13:45:30')) into :t8;
line = 'char ' + %char(sqlcode) + ' ' + t8;
write QSYSPRT line;
*inlr = *on;
