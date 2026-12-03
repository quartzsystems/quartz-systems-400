/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* CHGVACSNMP: change a view-based access control rule for SNMPv3 users. */
/* The prompt shows the rule's values (QSPMTOVR).                        */
             CMD        PROMPT('Change VACM for SNMP') MAXPOS(1) +
                          ALLOW(*ALL) PMTOVRPGM(QSYS/QTOSCATP) +
                          HLPPNLGRP(QHTOSCMD) HLPID(CHGVACSNMP)
             PARM       KWD(RULNAME) TYPE(*NAME) LEN(10) MIN(1) +
                          KEYPARM(*YES) CHOICE('Name') +
                          PROMPT('Rule name')
             PARM       KWD(ACCTYPE) TYPE(*CHAR) LEN(10) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *INCLUDE *EXCLUDE) +
                          PROMPT('Access type')
             PARM       KWD(VIEWTYPE) TYPE(*CHAR) LEN(10) RSTD(*YES) +
                          MAX(2) DFT(*SAME) SNGVAL((*SAME) (*ALL)) +
                          VALUES(*READ *WRITE *NOTIFY) +
                          CHOICE('*SAME, *ALL, *READ, *WRITE...') +
                          PROMPT('View type')
             PARM       KWD(OBJID) TYPE(*CHAR) LEN(64) MAX(10) +
                          DFT(*SAME) SNGVAL((*SAME) (*ALL)) +
                          SPCVAL((*HOSTHDW) (*HOSTRSC) (*HOSTSFW) +
                          (*HOSTSYS) (*ICMP) (*IFCTBL) (*IP) (*SYSTEM) +
                          (*TCP) (*UDP)) CHOICE('Character value') +
                          PROMPT('Object identifiers')
             PARM       KWD(USRNAME) TYPE(*CHAR) LEN(32) MAX(32) +
                          DFT(*SAME) SNGVAL((*SAME) (*ALL)) +
                          CASE(*MIXED) CHOICE('Character value') +
                          PROMPT('User names')
