**FREE
//; run: no
ctl-opt dftactgrp(*no);
dcl-pr two varchar(30) overload(twoa : twob);
dcl-pr twoa varchar(30);
  c varchar(20) const;
end-pr;
dcl-pr twob varchar(30);
  c char(10) const;
end-pr;
dcl-pr num overload(numa : numb);
dcl-pr numa;
  n packed(5:0) const;
end-pr;
dcl-pr numb;
  n int(10) value;
end-pr;
dcl-s r varchar(30);
dcl-s c char(10);
dcl-s i int(10);
r = two('abc');
r = two(c);
num(i);
num(5);
*inlr = *on;
