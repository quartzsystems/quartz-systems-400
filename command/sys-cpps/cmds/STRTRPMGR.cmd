/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* STRTRPMGR: start the SNMP trap manager. V7R1M0's command, gone at  */
/* V7R5M0 (CHGSNMPA LCLTRPMGR); defined here and refused with CPD9D60. */
             CMD        PROMPT('Start Trap Manager') MAXPOS(1) +
                          ALLOW(*ALL) HLPPNLGRP(QHTOMCMD) HLPID(STRTRPMGR)
             PARM       KWD(FWDTRP) TYPE(*CHAR) LEN(10) RSTD(*YES) +
                          DFT(*NO) VALUES(*YES *NO) +
                          PROMPT('Forward traps')
