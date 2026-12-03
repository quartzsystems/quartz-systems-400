**FREE
//; run: no
ctl-opt dftactgrp(*no);
dcl-pr p;
  c char(4);
end-pr;
dcl-pr q;
  c char(4) const;
end-pr;
dcl-s u char(4) ccsid(*utf8);
p(u);
q(u);
*inlr = *on;
dcl-proc p;
  dcl-pi *n;
    c char(4);
  end-pi;
end-proc;
dcl-proc q;
  dcl-pi *n;
    c char(4) const;
  end-pi;
end-proc;
