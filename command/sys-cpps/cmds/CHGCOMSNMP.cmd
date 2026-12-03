/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* CHGCOMSNMP: change a community of the SNMP agent's configuration. */
/* The prompt shows the community's values (QSPMTOVR).             */
             CMD        PROMPT('Change Community for SNMP') MAXPOS(1) +
                          ALLOW(*ALL) PMTOVRPGM(QSYS/QTOSCCMP) +
                          HLPPNLGRP(QHTOSCMD) HLPID(CHGCOMSNMP)
             PARM       KWD(COM) TYPE(*CHAR) LEN(255) MIN(1) +
                          CASE(*MIXED) KEYPARM(*YES) +
                          CHOICE('Character value') +
                          PROMPT('Community name')
             PARM       KWD(ASCIICOM) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          DFT(*YES) VALUES(*YES *NO) KEYPARM(*YES) +
                          PROMPT('Translate community name')
             PARM       KWD(INTNETADR) TYPE(E1) MAX(300) DFT(*SAME) +
                          SNGVAL((*SAME) (*ANY)) CHOICE('*SAME, *ANY') +
                          PROMPT('Manager internet address')
             PARM       KWD(OBJACC) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *SNMPATR *READ *WRITE +
                          *NONE) PROMPT('Object access')
             PARM       KWD(LOGSET) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *SNMPATR *YES *NO) +
                          PROMPT('Log set requests')
             PARM       KWD(LOGGET) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *SNMPATR *YES *NO) +
                          PROMPT('Log get requests')
 E1:         ELEM       TYPE(*CHAR) LEN(45) MIN(1) CASE(*MIXED) +
                          CHOICE('Character value') +
                          PROMPT('Manager internet address')
             ELEM       TYPE(*CHAR) LEN(45) MIN(1) CASE(*MIXED) +
                          CHOICE('Character value') +
                          PROMPT('Manager internet address mask')
