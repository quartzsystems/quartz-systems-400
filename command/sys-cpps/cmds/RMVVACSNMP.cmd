/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* RMVVACSNMP: remove a view-based access control rule for SNMPv3 users. */
             CMD        PROMPT('Remove VACM for SNMP') MAXPOS(1) +
                          ALLOW(*ALL) HLPPNLGRP(QHTOSCMD) HLPID(RMVVACSNMP)
             PARM       KWD(RULNAME) TYPE(*NAME) LEN(10) MIN(1) +
                          CHOICE('Name') PROMPT('Rule name')
