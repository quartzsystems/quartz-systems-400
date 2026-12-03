**FREE
//; run: no
ctl-opt dftactgrp(*no);
/set ccsid(*char:*bad)
/set datfmt(*xyz)
/restore nosuch
/set ccsid(*ucs2:1200)
dcl-s w ucs2(3);
/set ccsid(*graph:*ignore)
/set ccsid(*exact)
/restore ccsid(*ucs2)
*inlr = *on;
