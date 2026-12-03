**FREE
//; with: SMLHX
ctl-opt dftactgrp(*no);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
// %STR read with a maximum known only at run time.
dcl-s buf char(20) inz('abcdefgh');
dcl-s p pointer;
dcl-s n int(10);
dcl-s v varchar(30);
p = %addr(buf);
%subst(buf : 9 : 1) = x'00';
for n = 1 to 10;
  v = %str(p : n);
  line = %char(n) + ':' + v + ':' + %char(%len(v));
  write QSYSPRT line;
endfor;
n = 3;
line = 'cat ' + %str(p : n) + %str(p : n + 2) + ' ' + %char(%len(%str(p : n * 2)));
write QSYSPRT line;
n = 0;
monitor;
  v = %str(p : n);
  line = 'zero ' + v + ' ' + %char(%len(v));
on-error;
  line = 'zero status ' + %char(%status);
endmon;
write QSYSPRT line;
n = -1;
monitor;
  v = %str(p : n);
  line = 'neg ' + v + ' ' + %char(%len(v));
on-error;
  line = 'neg status ' + %char(%status);
endmon;
write QSYSPRT line;
*inlr = *on;
/copy QRPGLESRC,SMLHX
