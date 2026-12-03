      *; run: no
     H dftactgrp(*no)
     D u               S              4A   ccsid(*utf8)
     D e               S              4A   inz('ab')
     C                   move      e             u
     C                   movel     u             e
     C                   cat       e             u
     C                   eval      *inlr = *on
