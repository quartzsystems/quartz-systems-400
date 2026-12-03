**FREE
ctl-opt dftactgrp(*no);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
dcl-enum color;
  red 'R';
  green 'G';
end-enum;
dcl-s c char(1) inz('G');
if c in color;
  line = 'in';
endif;
write QSYSPRT line;
c = 'x';
if not (c in color);
  line = 'notin';
endif;
write QSYSPRT line;
*inlr = *on;
