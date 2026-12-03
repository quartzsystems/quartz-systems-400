/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* ADDVACSNMP: add a view-based access control rule for SNMPv3 users: */
/* the MIB objects the users named may read, write or be notified of.  */
             CMD        PROMPT('Add VACM for SNMP') MAXPOS(2) +
                          ALLOW(*ALL) HLPPNLGRP(QHTOSCMD) HLPID(ADDVACSNMP)
             PARM       KWD(RULNAME) TYPE(*NAME) LEN(10) MIN(1) +
                          CHOICE('Name') PROMPT('Rule name')
             PARM       KWD(ACCTYPE) TYPE(*CHAR) LEN(10) RSTD(*YES) +
                          DFT(*INCLUDE) VALUES(*INCLUDE *EXCLUDE) +
                          PROMPT('Access type')
             PARM       KWD(VIEWTYPE) TYPE(*CHAR) LEN(10) RSTD(*YES) +
                          MAX(2) DFT(*ALL) SNGVAL((*ALL)) +
                          VALUES(*READ *WRITE *NOTIFY) +
                          CHOICE('*ALL, *READ, *WRITE, *NOTIFY') +
                          PROMPT('View type')
             PARM       KWD(OBJID) TYPE(*CHAR) LEN(64) MAX(10) +
                          DFT(*ALL) SNGVAL((*ALL)) SPCVAL((*HOSTHDW) +
                          (*HOSTRSC) (*HOSTSFW) (*HOSTSYS) (*ICMP) +
                          (*IFCTBL) (*IP) (*SYSTEM) (*TCP) (*UDP)) +
                          CHOICE('Character value') +
                          PROMPT('Object identifiers')
             PARM       KWD(USRNAME) TYPE(*CHAR) LEN(32) MAX(32) +
                          DFT(*ALL) SNGVAL((*ALL)) CASE(*MIXED) +
                          CHOICE('Character value') PROMPT('User names')
