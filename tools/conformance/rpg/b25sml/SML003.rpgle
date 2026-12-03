**FREE
//; run: no
ctl-opt dftactgrp(*no);
// %STR's maximum: missing on assignment, zero, past the largest length.
dcl-s buf char(16);
dcl-s p pointer;
dcl-s v varchar(20);
dcl-s c char(5);
p = %addr(buf);
%str(p) = 'ab';
v = %str(p : 0);
%str(p : 0) = 'ab';
v = %str(p : 70000);
v = %str(p : c);
v = %str(p : 2.5);
*inlr = *on;
