**FREE
//; with: SMLHX
ctl-opt dftactgrp(*no);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
// %STR assigned with a maximum known only at run time.
dcl-s buf char(16);
dcl-s p pointer;
dcl-s n int(10);
dcl-s v varchar(20) inz('hello world');
p = %addr(buf);
for n = 1 to 14 by 2;
  buf = *all'x';
  %str(p : n) = v;
  line = %char(n) + ' ' + hx(p : 16);
  write QSYSPRT line;
endfor;
buf = *all'x';
n = 12;
%str(p : n) = 'ab';
line = 'short ' + hx(p : 16);
write QSYSPRT line;
buf = *all'x';
%str(p : 6) = 'abcdefgh';
line = 'lit ' + hx(p : 16);
write QSYSPRT line;
buf = *all'x';
n = 0;
monitor;
  %str(p : n) = v;
  line = 'zero ' + hx(p : 16);
on-error;
  line = 'zero status ' + %char(%status);
endmon;
write QSYSPRT line;
*inlr = *on;
/copy QRPGLESRC,SMLHX
