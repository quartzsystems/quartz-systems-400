     H DFTACTGRP(*NO)
      * TIME into 12 and 14 digits, MOVE with *JOBRUN, UDATE and *DATE:
      * the job's date format, compared rather than printed.
     FQSYSPRT   O    F  132        PRINTER
     D line            DS           132
     D n12             S             12  0
     D n14             S             14  0
     D c6              S              6
     D c8              S              8
     D d               S               D   INZ(D'2026-03-05')
     D cj              S              8
     D nj              S              6  0
     C                   TIME                    n12
     C                   EVAL      c6 = %SUBST(%EDITC(n12:'X'):7:6)
     C                   EVAL      line = 'time12 ymd ' +
     C                             %CHAR(c6 = %EDITC(%DEC(%DATE():*YMD):'X'))
     C                             + ' mdy ' +
     C                             %CHAR(c6 = %EDITC(%DEC(%DATE():*MDY):'X'))
     C                   WRITE     QSYSPRT       line
     C                   TIME                    n14
     C                   EVAL      c8 = %SUBST(%EDITC(n14:'X'):7:8)
     C                   EVAL      line = 'time14 iso ' +
     C                             %CHAR(c8 = %EDITC(%DEC(%DATE():*ISO):'X'))
     C                             + ' usa ' +
     C                             %CHAR(c8 = %EDITC(%DEC(%DATE():*USA):'X'))
     C                   WRITE     QSYSPRT       line
     C                   EVAL      c6 = %EDITC(UDATE:'X')
     C                   EVAL      line = 'udate ymd ' +
     C                             %CHAR(c6 = %EDITC(%DEC(%DATE():*YMD):'X'))
     C                             + ' mdy ' +
     C                             %CHAR(c6 = %EDITC(%DEC(%DATE():*MDY):'X'))
     C                   WRITE     QSYSPRT       line
     C                   EVAL      c8 = %EDITC(*DATE:'X')
     C                   EVAL      line = 'date iso ' +
     C                             %CHAR(c8 = %EDITC(%DEC(%DATE():*ISO):'X'))
     C                             + ' usa ' +
     C                             %CHAR(c8 = %EDITC(%DEC(%DATE():*USA):'X'))
     C                   WRITE     QSYSPRT       line
     C     *JOBRUN       MOVE      d             cj
     C                   EVAL      line = 'move ' + cj
     C                   WRITE     QSYSPRT       line
     C     *JOBRUN       MOVE      d             nj
     C                   EVAL      line = 'moven ' + %CHAR(nj)
     C                   WRITE     QSYSPRT       line
     C                   EVAL      cj = '27-04-06'
     C     *JOBRUN       MOVE      cj            d
     C                   EVAL      line = 'moved ' + %CHAR(d)
     C                   WRITE     QSYSPRT       line
     C                   EVAL      nj = 280507
     C     *JOBRUN       MOVE      nj            d
     C                   EVAL      line = 'movend ' + %CHAR(d)
     C                   WRITE     QSYSPRT       line
     C                   EVAL      *INLR = *ON
