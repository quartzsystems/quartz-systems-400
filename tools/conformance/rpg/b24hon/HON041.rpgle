**FREE
//; run: no
ctl-opt dftactgrp(*no) reqprexp(*warn);
*inlr = *on;
dcl-proc noproto export;
  dcl-pi *n int(10);
  end-pi;
  return 1;
end-proc;
