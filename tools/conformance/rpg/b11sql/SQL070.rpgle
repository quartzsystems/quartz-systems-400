**FREE
//; cmd: CRTSQLRPGI OBJ({lib}/{name}) SRCFILE({lib}/QRPGLESRC) COMMIT(*NONE) OUTPUT(*PRINT)
//; cmd+: OPTION(*COMMA)
//; sqlfile: EMPT
ctl-opt dftactgrp(*no);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
dcl-s p packed(31:10);
dcl-s n int(10);
// OPTION(*COMMA): a comma is the decimal point; DECRESULT's precision.
exec sql set option decresult = (63, 31, 0);
exec sql values 1,5 * 2 into :p;
line = 'comma ' + %char(sqlcode) + ' ' + %char(p);
write QSYSPRT line;
exec sql select count(*) into :n from EMPT where SAL > 60000,5;
line = 'where ' + %char(sqlcode) + ' ' + %char(n);
write QSYSPRT line;
exec sql values cast(10 as decimal(31, 0)) / 3 into :p;
line = 'divide ' + %char(sqlcode) + ' ' + %char(p);
write QSYSPRT line;
exec sql values cast(1 as decimal(31, 20)) * cast(1 as decimal(31, 20)) into :p;
line = 'times ' + %char(sqlcode) + ' ' + %char(p);
write QSYSPRT line;
*inlr = *on;
