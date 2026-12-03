**FREE
ctl-opt dftactgrp(*no);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
dcl-enum size qualified;
  small 1;
  mid 5;
  big 10;
end-enum;
dcl-s n packed(5:0);
for-each n in size;
  line = %char(n);
  write QSYSPRT line;
endfor;
*inlr = *on;
