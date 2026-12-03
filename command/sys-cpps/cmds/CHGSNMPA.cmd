/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* CHGSNMPA: change the SNMP agent's attributes, kept in               */
/* QUSRSYS/QATOSCFG. The prompt shows the current values (QSPMTOVR).   */
/* Keywords, types and values are V7R5M0's; the message type of a trap */
/* manager is TYPE(*HEX) LEN(1) there and *CHAR LEN(2) here ('00' to   */
/* '02'), since definitions here have no *HEX type.                    */
             CMD        PROMPT('Change SNMP Attributes') MAXPOS(0) +
                          ALLOW(*ALL) PMTOVRPGM(QSYS/QTOSCATP) +
                          HLPPNLGRP(QHTOSCMD) HLPID(CHGSNMPA)
             PARM       KWD(SYSD) TYPE(*CHAR) LEN(255) DFT(*SAME) +
                          SPCVAL((*SAME) (*NONE '') (*SYSGEN)) +
                          CASE(*MIXED) ALWUNPRT(*NO) +
                          CHOICE('Character value') +
                          PROMPT('System description')
             PARM       KWD(SYSCONTACT) TYPE(*CHAR) LEN(255) DFT(*SAME) +
                          SPCVAL((*SAME) (*NONE '') (*CNTINF)) +
                          CASE(*MIXED) ALWUNPRT(*NO) +
                          CHOICE('Character value') +
                          PROMPT('System contact')
             PARM       KWD(SYSLOC) TYPE(*CHAR) LEN(255) DFT(*SAME) +
                          SPCVAL((*SAME) (*NONE '') (*CNTINF)) +
                          CASE(*MIXED) ALWUNPRT(*NO) +
                          CHOICE('Character value') +
                          PROMPT('System location')
             PARM       KWD(SNDAUTTRP) TYPE(*CHAR) LEN(5) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *YES *NO) +
                          PROMPT('Send authentication traps')
             PARM       KWD(AUTOSTART) TYPE(*CHAR) LEN(5) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *YES *NO) +
                          PROMPT('Automatic start')
             PARM       KWD(OBJACC) TYPE(*CHAR) LEN(6) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *READ *WRITE *NONE) +
                          PROMPT('Object access')
             PARM       KWD(LOGSET) TYPE(*CHAR) LEN(5) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *YES *NO) +
                          PROMPT('Log set requests')
             PARM       KWD(LOGGET) TYPE(*CHAR) LEN(5) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *YES *NO) +
                          PROMPT('Log get requests')
             PARM       KWD(LOGTRP) TYPE(*CHAR) LEN(5) RSTD(*YES) +
                          DFT(*SAME) VALUES(*SAME *YES *NO) +
                          PROMPT('Log traps')
             PARM       KWD(TRPMGR) TYPE(E1) MAX(300) DFT(*SAME) +
                          SNGVAL((*SAME) (*NONE)) CHOICE('*SAME, *NONE') +
                          PROMPT('Trap managers')
             PARM       KWD(LCLTRPMGR) TYPE(E2) DFT(*SAME) +
                          SNGVAL((*SAME)) CHOICE('*SAME') +
                          PROMPT('Local trap manager')
             PARM       KWD(ALWSNMPV3) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*SAME) SPCVAL((*SAME) (*V3ONLY *V3) +
                          (*YES) (*NO) (*V3AGENT *V3A)) +
                          CHOICE('*SAME, *V3ONLY, *YES, *NO...') +
                          PROMPT('Allow SNMPv3 support')
             PARM       KWD(DFTTIMEOUT) TYPE(*INT2) DFT(*SAME) +
                          RANGE(1 3600) SPCVAL((*SAME -1) (*DFT 5)) +
                          CHOICE('1-3600') +
                          PROMPT('Default sub-agent timeout')
             PARM       KWD(MAXTIMEOUT) TYPE(*INT2) DFT(*SAME) +
                          RANGE(1 3600) SPCVAL((*SAME -1) (*DFT 60)) +
                          CHOICE('1-3600') +
                          PROMPT('Maximum sub-agent timeout')
             PARM       KWD(SNMPENGID) TYPE(*CHAR) LEN(255) DFT(*SAME) +
                          SPCVAL((*SAME) (*SYSGEN)) +
                          CHOICE('Character value') +
                          PROMPT('SNMP engine identifier')
             PARM       KWD(SNMPENGB) TYPE(*INT4) DFT(*SAME) +
                          RANGE(0 2147483647) SPCVAL((*SAME -1) (*DFT 0)) +
                          CHOICE('0-2147483647') +
                          PROMPT('SNMP engine boots')
             PARM       KWD(BLKSIZE) TYPE(E3) DFT(*SAME) +
                          SNGVAL((*SAME -1)) CHOICE('*SAME') +
                          PROMPT('Block size')
             PARM       KWD(ADLINF) TYPE(*INT4) MAX(2) RSTD(*YES) +
                          DFT(*SAME) SNGVAL((*SAME -1) (*DFT 0)) +
                          SPCVAL((*ASPNBR 1) (*SYSD 2)) +
                          CHOICE('*SAME, *DFT, *ASPNBR, *SYSD') +
                          PROMPT('Additional information')
             PARM       KWD(STCTIMITV) TYPE(*INT2) DFT(*SAME) +
                          RANGE(10 3600) SPCVAL((*SAME -1) (*DFT 30)) +
                          CHOICE('10-3600') +
                          PROMPT('Statistics time interval')
             PARM       KWD(ALWDUPID) TYPE(*CHAR) LEN(5) RSTD(*YES) +
                          DFT(*SAME) SPCVAL((*SAME) (*YES) (*NO)) +
                          PMTCTL(PDUP) CHOICE('*SAME, *YES, *NO') +
                          PROMPT('Allow duplicate identifiers')
 E1:         ELEM       TYPE(*CHAR) LEN(45) MIN(1) CASE(*MIXED) +
                          CHOICE('Character value') +
                          PROMPT('Manager internet address')
             ELEM       TYPE(*CHAR) LEN(45) MIN(1) CASE(*MIXED) +
                          CHOICE('Character value') +
                          PROMPT('Manager internet address mask')
             ELEM       TYPE(*CHAR) LEN(255) MIN(1) CASE(*MIXED) +
                          CHOICE('Character value') +
                          PROMPT('Community or user name')
             ELEM       TYPE(*CHAR) LEN(4) RSTD(*YES) DFT(*YES) +
                          VALUES(*YES *NO) +
                          PROMPT('Translate community name')
             ELEM       TYPE(*CHAR) LEN(2) RSTD(*YES) DFT(*TRAPV1) +
                          SPCVAL((*TRAPV1 '00') (*TRAPV3 '01') +
                          (*INFORMV3 '02')) +
                          CHOICE('*TRAPV1, *TRAPV3, *INFORMV3') +
                          PROMPT('Message type')
 E2:         ELEM       TYPE(*CHAR) LEN(5) RSTD(*YES) DFT(*NO) +
                          SPCVAL((*YES) (*NO)) CHOICE('*YES, *NO') +
                          PROMPT('Start local trap manager')
             ELEM       TYPE(*CHAR) LEN(5) RSTD(*YES) DFT(*NO) +
                          SPCVAL((*YES) (*NO)) CHOICE('*YES, *NO') +
                          PROMPT('Forward traps')
             ELEM       TYPE(*CHAR) LEN(32) DFT(*NONE) +
                          SPCVAL((*NONE)) CASE(*MIXED) +
                          CHOICE('Character value') PROMPT('User name')
             ELEM       TYPE(*CHAR) LEN(45) DFT(*NONE) +
                          SPCVAL((*NONE)) CASE(*MIXED) +
                          CHOICE('Character value') +
                          PROMPT('Inform IP address')
 E3:         ELEM       TYPE(*INT4) MIN(1) RSTD(*YES) +
                          SPCVAL((*DFT 0) (4K 4096) (8K 8192) +
                          (16K 16384) (32K 32768) (64K 65536) +
                          (128K 131072) (256K 262144) (512K 524288) +
                          (1M 1048576)) VALUES(4096 8192 16384 32768 +
                          65536 131072 262144 524288 1048576) +
                          CHOICE('*DFT, 4K, 8K, 16K, 32K...') +
                          PROMPT('Storage pool')
             ELEM       TYPE(*INT4) MIN(1) RSTD(*YES) +
                          SPCVAL((*DFT 0)) VALUES(1024 2048 4096 8192 +
                          16384 32768) +
                          CHOICE('*DFT, 1024, 2048, 4096...') +
                          PROMPT('Disk unit')
 PDUP:       PMTCTL     CTL(MAXTIMEOUT) COND((*EQ 0)) NBRTRUE(*EQ 1)
