**FREE
//; run: no
ctl-opt dftactgrp(*no) reqprexp(*require);
dcl-pr withproto int(10);
end-pr;
*inlr = *on;
dcl-proc withproto export;
  dcl-pi *n int(10);
  end-pi;
  return 1;
end-proc;
dcl-proc nopi export;
end-proc;
