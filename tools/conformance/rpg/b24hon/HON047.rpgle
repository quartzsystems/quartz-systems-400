**FREE
ctl-opt dftactgrp(*no);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
dcl-s n packed(5:2);
monitor;
  n = %dec(' ' : 5 : 2);
  line = 'blank ' + %char(n);
on-error;
  line = 'blank err ' + %char(%status);
endmon;
write QSYSPRT line;
*inlr = *on;
