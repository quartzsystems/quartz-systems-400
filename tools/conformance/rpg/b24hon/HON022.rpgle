**FREE
//; run: no
ctl-opt dftactgrp(*no) alwnull(*usrctl);
dcl-pr ni;
  n int(10) options(*nullind);
end-pr;
dcl-pr nc;
  n int(10) const options(*nullind);
end-pr;
dcl-pr cvi;
  n int(10) const options(*convert);
end-pr;
dcl-pr cvr;
  c char(5) options(*convert);
end-pr;
dcl-pr exr;
  c char(5) options(*exact);
end-pr;
dcl-s x int(10);
dcl-s y int(10) nullind;
dcl-s c char(5);
ni(x);
ni(5);
nc(y);
cvi(y);
cvr(c);
exr(c);
*inlr = *on;
