**FREE
//; run: no
ctl-opt dftactgrp(*no);
dcl-s u char(4) ccsid(*utf8);
dcl-s h char(4) ccsid(*hex);
dcl-s i1 int(10) ccsid(*utf8);
dcl-s g1 ucs2(3) ccsid(*utf8);
dcl-s c1 char(3) ccsid(1200);
dcl-s c2 char(3) ccsid(12345);
dcl-s c3 char(3) ccsid(*utf16);
dcl-s d1 date ccsid(*utf8);
dcl-s g2 graph(3) ccsid(*utf8);
h = u;
u = h;
*inlr = *on;
