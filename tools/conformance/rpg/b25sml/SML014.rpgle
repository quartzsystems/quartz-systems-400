     H DFTACTGRP(*NO)
      * Positional array subfields, a conditional directive between a
      * definition's keyword lines, a hexadecimal literal in arithmetic.
     FQSYSPRT   O    F  132        PRINTER
     D line            DS           132
     D ctx_t           DS                  qualified
     D  state                  1     16U 0 dim(4)
     D  count                 17     24U 0 dim(2)
     D  buf                   25     88A
     D ctx             DS                  likeds(ctx_t)
     D Twice           PR            10U 0
     D  n                            10U 0
      /IF NOT DEFINED(SML014_NONE)
     D                                     value
      /ENDIF
     D a               S             10U 0
     D b               S             20U 0
      /free
         line = 'size ' + %char(%size(ctx)) + ' ' + %char(%elem(ctx.state))
              + ' ' + %char(%size(ctx.state)) + ' ' + %char(%elem(ctx.count));
         write QSYSPRT line;
         ctx.state(1) = 1;
         ctx.state(4) = 4;
         ctx.count(2) = 9;
         line = 'state ' + %char(ctx.state(1)) + ' ' + %char(ctx.state(4))
              + ' ' + %char(ctx.count(2));
         write QSYSPRT line;
         a = 7;
         b = a + x'5a827999';
         line = 'hex ' + %char(b) + ' ' + %char(x'10' * 2);
         write QSYSPRT line;
         line = 'twice ' + %char(Twice(21));
         write QSYSPRT line;
         *inlr = *on;
      /end-free
     P Twice           B
     D                 PI            10U 0
     D  n                            10U 0 value
      /free
         return n * 2;
      /end-free
     P                 E
