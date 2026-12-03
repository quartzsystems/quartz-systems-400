**FREE
//; run: no
ctl-opt dftactgrp(*no);
dcl-s x int(10);
dcl-pr bad1 overload(x : nosuch);
dcl-pr bad2 overload(bad2);
dcl-pr bad3 overload(p1) extproc('BAD3');
dcl-pr bad4 overload(p1);
  a int(10);
end-pr;
dcl-pr p1;
end-pr;
dcl-pr bad5 overload(bad4);
*inlr = *on;
