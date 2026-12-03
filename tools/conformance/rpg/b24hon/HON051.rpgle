**FREE
//; with: HONHX
ctl-opt dftactgrp(*no) ccsid(*char:*utf8);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
dcl-s u char(3) inz('Ab');
dcl-s e char(3) ccsid(*jobrun) inz('Ab');
dcl-ds ds qualified;
  f char(3) inz('Ab');
end-ds;
line = hx(%addr(u) : 3) + '/ ' + hx(%addr(e) : 3) + '/ ' + hx(%addr(ds) : 3);
write QSYSPRT line;
line = 'lit';
line = hx(%addr(line) : 3);
write QSYSPRT line;
*inlr = *on;
/copy QRPGLESRC,HONHX
