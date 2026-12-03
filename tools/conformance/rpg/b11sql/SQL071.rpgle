**FREE
//; cmd: CRTSQLRPGI OBJ({lib}/{name}) SRCFILE({lib}/QRPGLESRC) COMMIT(*NONE) OUTPUT(*PRINT)
//; cmd+: DFTRDBCOL(SYSIBM)
//; sqlfile: EMPT
ctl-opt dftactgrp(*no);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
dcl-s n int(10);
dcl-s stmt varchar(100);
// DFTRDBCOL(SYSIBM): the static statements' schema, not the dynamic ones'.
exec sql select count(*) into :n from SYSDUMMY1;
line = 'static ' + %char(sqlcode) + ' ' + %char(n);
write QSYSPRT line;
exec sql select count(*) into :n from EMPT;
line = 'library list ' + %char(sqlcode);
write QSYSPRT line;
stmt = 'select count(*) from EMPT';
exec sql prepare s1 from :stmt;
line = 'dynamic ' + %char(sqlcode);
write QSYSPRT line;
*inlr = *on;
