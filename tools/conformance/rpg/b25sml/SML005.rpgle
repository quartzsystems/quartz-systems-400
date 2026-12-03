**FREE
ctl-opt dftactgrp(*no);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
// %TIMESTAMP(*UNIQUE : n) and the precisions IBM refuses.
dcl-s c varchar(40);
dcl-s n int(10) inz(3);
c = %char(%timestamp(*unique : 9));
line = 'uniq9 ' + %char(%len(c));
write QSYSPRT line;
c = %char(%timestamp(*unique : 12));
line = 'uniq12 ' + %char(%len(c));
write QSYSPRT line;
c = %char(%timestamp(*unique : 6));
c = %char(%timestamp(*sys : 13));
c = %char(%timestamp(*sys : n));
c = %char(%timestamp(*job));
*inlr = *on;
