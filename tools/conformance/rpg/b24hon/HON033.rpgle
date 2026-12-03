**FREE
//; run: no
ctl-opt dftactgrp(*no);
dcl-enum size qualified;
  small 1;
  big 10;
end-enum;
dcl-enum mix;
  a 1;
  b 'x';
end-enum;
dcl-enum dup;
  q 1;
  q 2;
end-enum;
dcl-s n packed(5:0);
dcl-s arr packed(5:0) dim(2);
n = small;
size.big = 3;
n = %elem(size);
arr = %list(size);
n = size;
*inlr = *on;
