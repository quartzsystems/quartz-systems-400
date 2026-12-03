/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* ADDUSRSNMP: add an SNMPv3 user to the SNMP agent's configuration.  */
/* The keys made from the passwords are kept sealed; the passwords are */
/* not kept. Keywords, types and values are V7R5M0's.                  */
             CMD        PROMPT('Add User for SNMP') MAXPOS(1) +
                          ALLOW(*ALL) HLPPNLGRP(QHTOSCMD) HLPID(ADDUSRSNMP)
             PARM       KWD(USRNAME) TYPE(*CHAR) LEN(32) MIN(1) +
                          CASE(*MIXED) CHOICE('Character value') +
                          PROMPT('User name')
             PARM       KWD(AUTPCL) TYPE(*CHAR) LEN(11) RSTD(*YES) +
                          DFT(*HMACSHA) VALUES(*HMACSHA *HMACSHA256 +
                          *HMACSHA512 *HMACMD5 *NONE) +
                          CHOICE('*HMACSHA, *HMACSHA256...') +
                          PROMPT('Authentication protocol')
             PARM       KWD(AUTPWD) TYPE(*CHAR) LEN(255) CASE(*MIXED) +
                          DSPINPUT(*PROMPT) CHOICE('Character value') +
                          PROMPT('Authentication password')
             PARM       KWD(PVYPCL) TYPE(*CHAR) LEN(10) RSTD(*YES) +
                          DFT(*CFBAES) VALUES(*CFBAES *CBCDES *NONE) +
                          PROMPT('Privacy protocol')
             PARM       KWD(PVYPWD) TYPE(*CHAR) LEN(255) CASE(*MIXED) +
                          DSPINPUT(*PROMPT) CHOICE('Character value') +
                          PROMPT('Privacy password')
             PARM       KWD(KEYTYPE) TYPE(*CHAR) LEN(13) RSTD(*YES) +
                          DFT(*NONLOCALIZED) VALUES(*LOCALIZED +
                          *NONLOCALIZED) PROMPT('Key type')
             PARM       KWD(STGTYPE) TYPE(*CHAR) LEN(12) RSTD(*YES) +
                          DFT(*NONVOLATILE) VALUES(*NONVOLATILE +
                          *PERMANENT *READONLY) PROMPT('Storage type')
             PARM       KWD(LOGSET) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*SNMPATR) VALUES(*SNMPATR *YES *NO) +
                          PROMPT('Log set requests')
             PARM       KWD(LOGGET) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*SNMPATR) VALUES(*SNMPATR *YES *NO) +
                          PROMPT('Log get requests')
