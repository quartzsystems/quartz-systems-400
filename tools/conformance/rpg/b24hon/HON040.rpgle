**FREE
//; run: no
ctl-opt dftactgrp(*no) reqprexp(*require);
*inlr = *on;
dcl-proc noproto export;
  dcl-pi *n int(10);
  end-pi;
  return 1;
end-proc;
dcl-proc local;
  dcl-pi *n int(10);
  end-pi;
  return 2;
end-proc;
