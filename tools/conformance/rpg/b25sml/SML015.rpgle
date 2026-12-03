     H DFTACTGRP(*NO)
      * An exported procedure named by its prototype's EXTPROC, a field
      * to an OPTIONS(*VARSIZE) array, LIKE of a LIKEDS parameter's
      * subfield, a hexadecimal literal compared, (a) *10 multiplying.
     FQSYSPRT   O    F  132        PRINTER
     D line            DS           132
     D t_t             DS                  qualified based(pDummy)
     D  flags                        10U 0
     D  name                         12A
     D Fill            PR                  extproc('Sml015_Fill')
     D  o                             1A   dim(64) options(*varsize)
     D  n                            10U 0 value
     D Show            PR            20A   extproc('Sml015_+
     D                                     Show_r+
     D                                     ')
     D  i_t                                likeds(t_t)
     D First           PR            10A   extproc('Sml015_First')
     D  names                        10A   const dim(50) options(*varsize)
     D buf             S              8A
     D t               DS                  likeds(t_t)
     D arr             S              3U 0 dim(4)
     D a               S             10I 0
      /free
         Fill(buf: 8);
         line = 'fill ' + buf;
         write QSYSPRT line;
         t.flags = 3;
         t.name = 'twelve chars';
         line = 'show ' + Show(t);
         write QSYSPRT line;
         arr(2) = 255;
         a = 4;
         if arr(2) = x'FF' and arr(1) <> x'FF';             // runs on past column 80 here
           line = 'hexcmp yes ' + %char((a + 1) *10);
         else;
           line = 'hexcmp no';
         endif;
         write QSYSPRT line;
         line = 'first ' + First('NWSDOMAIN');
         write QSYSPRT line;
         *inlr = *on;
      /end-free
     P Fill            B                   export
     D Fill            PI
     D  o                             1A   dim(64) options(*varsize)
     D  n                            10U 0 value
     D i               S             10U 0
      /free
         for i = 1 to n;
           o(i) = %subst('ABCDEFGH': i: 1);
         endfor;
      /end-free
     P                 E
     P Show            B                   export
     D Show            PI            20A
     D  i_t                                likeds(t_t)
     D name            S                   like(i_t.name     ) inz
      /free
         name = i_t.name;
         return %char(i_t.flags) + ' ' + %trim(name);
      /end-free
     P                 E
     P First           B                   export
     D First           PI            10A
     D  names                        10A   const dim(50) options(*varsize)
      /free
         return names(1);
      /end-free
     P                 E
