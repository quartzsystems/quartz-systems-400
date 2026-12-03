/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* RMVCOMSNMP: remove a community from the SNMP agent's configuration. */
             CMD        PROMPT('Remove Community for SNMP') MAXPOS(1) +
                          ALLOW(*ALL) HLPPNLGRP(QHTOSCMD) HLPID(RMVCOMSNMP)
             PARM       KWD(COM) TYPE(*CHAR) LEN(255) MIN(1) +
                          CASE(*MIXED) CHOICE('Character value') +
                          PROMPT('Community name')
             PARM       KWD(ASCIICOM) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          DFT(*YES) VALUES(*YES *NO) +
                          PROMPT('Translate community name')
