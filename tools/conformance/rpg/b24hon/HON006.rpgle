     H dftactgrp(*no)
     FQSYSPRT   O    F  132        PRINTER
     D u               S              4A   ccsid(*utf8)
     D e               S              4A   inz('ab')
     D h               S              4A   ccsid(*hex)
     D x               S              3A   inz('xyz')
     D i               S             10I 0
     D b               S              3U 0 based(p)
     D p               S               *
     D line            S            132A
     C                   move      e             u
     C                   eval      line = 'm ' + hex(%addr(u) : 4)
     C                   except    out
     C                   movel     x             u
     C                   eval      line = 'ml ' + hex(%addr(u) : 4)
     C                   except    out
     C                   eval      u = 'Cd'
     C                   move      u             e
     C                   eval      line = 'e ' + hex(%addr(e) : 4)
     C                   except    out
     C                   movel     u             x
     C                   eval      line = 'x ' + hex(%addr(x) : 3)
     C                   except    out
     C                   eval      h = u
     C                   eval      line = 'h ' + hex(%addr(h) : 4)
     C                   except    out
     C                   eval      h = e
     C                   eval      u = h
     C                   eval      line = 'u ' + hex(%addr(u) : 4)
     C                   except    out
     C                   eval      *inlr = *on
     OQSYSPRT   E            out         1
     O                       line
     P hex             B
     D hex             PI            80A   varying
     D  a                              *   value
     D  n                            10I 0 value
     D r               S             80A   varying
     D k               S             10I 0
     C                   for       k = 0 to n - 1
     C                   eval      p = a + k
     C                   eval      r = r + %char(b) + ' '
     C                   endfor
     C                   return    r
     P hex             E
