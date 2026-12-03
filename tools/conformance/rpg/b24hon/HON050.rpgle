**FREE
//; with: HONHX
ctl-opt dftactgrp(*no);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
/set datfmt(*dmy) timfmt(*hms)
dcl-s d1 date inz(d'2026-01-02');
dcl-s t1 time inz(t'13.14.15');
/restore datfmt
dcl-s d2 date inz(d'2026-01-02');
dcl-s t2 time inz(t'13.14.15');
/restore timfmt
dcl-s t3 time inz(t'13.14.15');
/set ccsid(*char:*utf8)
dcl-s u char(3) inz('Ab');
/restore ccsid(*char)
dcl-s e char(3) inz('Ab');
line = %char(d1) + ' ' + %char(t1) + ' ' + %char(d2) + ' ' + %char(t2) + ' ' + %char(t3);
write QSYSPRT line;
line = hx(%addr(u) : 3) + '/ ' + hx(%addr(e) : 3);
write QSYSPRT line;
*inlr = *on;
/copy QRPGLESRC,HONHX
