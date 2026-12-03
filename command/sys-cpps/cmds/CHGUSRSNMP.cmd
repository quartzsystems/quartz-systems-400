/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* CHGUSRSNMP: change an SNMPv3 user of the SNMP agent's configuration. */
/* The prompt shows the user's values (QSPMTOVR); the passwords show as */
/* *SAME, since they are not kept.                                      */
             CMD        PROMPT('Change User for SNMP') MAXPOS(1) +
                          ALLOW(*ALL) PMTOVRPGM(QSYS/QTOSCAUP) +
                          HLPPNLGRP(QHTOSCMD) HLPID(CHGUSRSNMP)
             PARM       KWD(USRNAME) TYPE(*CHAR) LEN(32) MIN(1) +
                          CASE(*MIXED) KEYPARM(*YES) +
                          CHOICE('Character value') PROMPT('User name')
             PARM       KWD(AUTPCL) TYPE(*CHAR) LEN(11) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *HMACSHA *HMACSHA256 +
                          *HMACSHA512 *HMACMD5 *NONE) +
                          CHOICE('*SAME, *HMACSHA...') +
                          PROMPT('Authentication protocol')
             PARM       KWD(AUTPWD) TYPE(*CHAR) LEN(255) DFT(*SAME) +
                          SPCVAL((*SAME)) CASE(*MIXED) +
                          DSPINPUT(*PROMPT) CHOICE('Character value') +
                          PROMPT('Authentication password')
             PARM       KWD(PVYPCL) TYPE(*CHAR) LEN(10) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *CBCDES *CFBAES *NONE) +
                          CHOICE('*SAME, *CBCDES, *CFBAES...') +
                          PROMPT('Privacy protocol')
             PARM       KWD(PVYPWD) TYPE(*CHAR) LEN(255) DFT(*SAME) +
                          SPCVAL((*SAME)) CASE(*MIXED) +
                          DSPINPUT(*PROMPT) CHOICE('Character value') +
                          PROMPT('Privacy password')
             PARM       KWD(STGTYPE) TYPE(*CHAR) LEN(12) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *NONVOLATILE +
                          *PERMANENT *READONLY) +
                          CHOICE('*SAME, *NONVOLATILE...') +
                          PROMPT('Storage type')
             PARM       KWD(LOGSET) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *SNMPATR *YES *NO) +
                          PROMPT('Log set requests')
             PARM       KWD(LOGGET) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *SNMPATR *YES *NO) +
                          PROMPT('Log get requests')
