**FREE
ctl-opt dftactgrp(*no) expropts(*alwblanknum);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
dcl-s n packed(5:2);
dcl-s i int(10);
dcl-s f float(8);
dcl-s b char(5) inz(' ');
n = %dec(b : 5 : 2);
i = %int(b);
line = %char(n) + ' ' + %char(i) + ' ' + %char(%uns('') + %inth(' ') + %dech(b : 5 : 2));
write QSYSPRT line;
f = %float(b);
line = %char(f);
write QSYSPRT line;
*inlr = *on;
