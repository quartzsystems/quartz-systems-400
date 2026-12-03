**FREE
//; run: no
ctl-opt dftactgrp(*no) datfmt(*jobrun) timfmt(*jobrun);
// DATFMT(*JOBRUN) and TIMFMT(*JOBRUN) where IBM takes a field's format.
dcl-s d1 date(*jobrun);
dcl-s d2 date datfmt(*jobrun);
dcl-s t1 time(*jobrun);
dcl-s c char(8) inz('26/03/05');
dcl-s d3 date;
d3 = %date(c : *jobrun);
*inlr = *on;
