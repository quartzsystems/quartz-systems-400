**FREE
//; run: no
ctl-opt dftactgrp(*no);
dcl-pr fmt varchar(30) overload(fmtnum : fmtchr);
dcl-pr fmtnum varchar(30);
  n packed(15:5) const;
end-pr;
dcl-pr fmtchr varchar(30);
  c varchar(20) const;
end-pr;
dcl-s p pointer;
dcl-s r varchar(30);
r = fmt(p);
r = fmt(1 : 2);
r = fmt();
*inlr = *on;
