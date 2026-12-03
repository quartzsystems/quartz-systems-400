/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* ADDCOMSNMP: add a community to the SNMP agent's configuration in */
/* QUSRSYS/QATOSCFG. Keywords, types and values are V7R5M0's.       */
             CMD        PROMPT('Add Community for SNMP') MAXPOS(1) +
                          ALLOW(*ALL) HLPPNLGRP(QHTOSCMD) HLPID(ADDCOMSNMP)
             PARM       KWD(COM) TYPE(*CHAR) LEN(255) MIN(1) +
                          CASE(*MIXED) CHOICE('Character value') +
                          PROMPT('Community name')
             PARM       KWD(ASCIICOM) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          DFT(*YES) VALUES(*YES *NO) +
                          PROMPT('Translate community name')
             PARM       KWD(INTNETADR) TYPE(E1) MAX(300) DFT(*ANY) +
                          SNGVAL((*ANY)) CHOICE('*ANY') +
                          PROMPT('Manager internet address')
             PARM       KWD(OBJACC) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*SNMPATR) VALUES(*SNMPATR *READ *WRITE +
                          *NONE) PROMPT('Object access')
             PARM       KWD(LOGSET) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*SNMPATR) VALUES(*SNMPATR *YES *NO) +
                          PROMPT('Log set requests')
             PARM       KWD(LOGGET) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*SNMPATR) VALUES(*SNMPATR *YES *NO) +
                          PROMPT('Log get requests')
 E1:         ELEM       TYPE(*CHAR) LEN(45) MIN(1) CASE(*MIXED) +
                          CHOICE('Character value') +
                          PROMPT('Manager internet address')
             ELEM       TYPE(*CHAR) LEN(45) MIN(1) CASE(*MIXED) +
                          CHOICE('Character value') +
                          PROMPT('Manager internet address mask')
