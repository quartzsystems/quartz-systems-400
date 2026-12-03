**FREE
//; run: no
ctl-opt dftactgrp(*no);
dcl-pr ni;
  n int(10) options(*nullind);
end-pr;
dcl-s y int(10) nullind;
ni(y);
*inlr = *on;
