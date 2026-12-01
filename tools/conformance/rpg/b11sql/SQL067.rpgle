**FREE
//; cmd: CRTSQLRPGI OBJ({lib}/{name}) SRCFILE({lib}/QRPGLESRC) COMMIT(*NONE) OUTPUT(*PRINT)
ctl-opt dftactgrp(*no);
dcl-s n int(10);
// Compound statements embedded statically, other first words.
exec sql begin atomic
  set n = 1;
end;
exec sql begin not atomic
  values 1 into n;
end;
exec sql begin
  update QSYS2.SYSDUMMY1 set IBMREQD = 'Y';
end;
exec sql begin declare section;
exec sql end declare section;
*inlr = *on;
