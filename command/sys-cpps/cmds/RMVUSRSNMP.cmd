/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* RMVUSRSNMP: remove an SNMPv3 user from the SNMP agent's configuration. */
             CMD        PROMPT('Remove User for SNMP') MAXPOS(1) +
                          ALLOW(*ALL) HLPPNLGRP(QHTOSCMD) HLPID(RMVUSRSNMP)
             PARM       KWD(USRNAME) TYPE(*CHAR) LEN(32) MIN(1) +
                          CASE(*MIXED) CHOICE('Character value') +
                          PROMPT('User name')
