**FREE
//; run: no
ctl-opt dftactgrp(*no) alwnull(*usrctl);
dcl-pr ex;
  c char(3) const options(*exact);
end-pr;
dcl-pr exn;
  n packed(5:2) value options(*exact);
end-pr;
dcl-pr exv;
  v varchar(3) const options(*exact);
end-pr;
dcl-s c2 char(2);
dcl-s c4 char(4);
dcl-s v5 varchar(5);
dcl-s p72 packed(7:2);
dcl-s i int(10);
ex('ab');
ex(c2);
ex(c4);
ex('abcd');
exn(p72);
exn(i);
exn(1);
exv(v5);
exv('ab');
*inlr = *on;
