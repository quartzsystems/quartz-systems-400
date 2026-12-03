**FREE
//; cmd: CRTSQLRPGI OBJ({lib}/{name}) SRCFILE({lib}/QRPGLESRC) COMMIT(*NONE) OUTPUT(*PRINT)
//; sqlfile: EMPT
ctl-opt dftactgrp(*no);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
dcl-s n int(10);
dcl-s id int(10);
dcl-s nm varchar(20);
dcl-s dp char(3);
dcl-s sl packed(9:2);
dcl-s ni int(5);
dcl-s di int(5);
dcl-s si int(5);
// EXTIND(*YES): -5 the default, -7 not assigned.
exec sql set option extind = *yes;
id = 9;
nm = 'Ivy';
dp = 'XXX';
di = -5;
sl = 1;
si = -7;
exec sql insert into EMPT (ID, NAME, DEPT, SAL) values (:id, :nm, :dp :di, :sl :si);
line = 'insert ' + %char(sqlcode) + ' ' + sqlstate;
write QSYSPRT line;
nm = 'Ned';
ni = -7;
dp = 'OPS';
di = 0;
exec sql update EMPT set NAME = :nm :ni, DEPT = :dp :di where ID = 9;
line = 'update ' + %char(sqlcode) + ' ' + sqlstate;
write QSYSPRT line;
exec sql select NAME, DEPT, SAL into :nm, :dp :di, :sl :si from EMPT where ID = 9;
line = 'row ' + %char(sqlcode) + ' ' + nm + ' ' + dp + ' ' + %char(di) + ' ' + %char(si);
write QSYSPRT line;
ni = -5;
exec sql update EMPT set SAL = :sl :ni where ID = 9;
line = 'default ' + %char(sqlcode) + ' ' + sqlstate;
write QSYSPRT line;
ni = -7;
exec sql select count(*) into :n from EMPT where ID = :id :ni;
line = 'where ' + %char(sqlcode) + ' ' + sqlstate;
write QSYSPRT line;
*inlr = *on;
