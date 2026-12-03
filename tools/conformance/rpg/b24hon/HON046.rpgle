**FREE
ctl-opt dftactgrp(*no) expropts(*usedecedit) decedit(',');
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
dcl-s n packed(5:2);
dcl-s i int(10);
n = %dec('1,25' : 5 : 2);
i = %int('7,6');
line = %char(n) + ' ' + %char(i) + ' ' + %char(%inth('7,6'));
write QSYSPRT line;
monitor;
  n = %dec('1.25' : 5 : 2);
  line = 'dot ' + %char(n);
on-error;
  line = 'dot err ' + %char(%status);
endmon;
write QSYSPRT line;
*inlr = *on;
