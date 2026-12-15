/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* TRCTCPAPP: trace a TCP/IP application's sessions. */
             CMD        PROMPT('Trace TCP/IP Application') ALLOW(*ALL) +
                          MSGF(QTCPMSG) HLPPNLGRP(QHTOCCMD) +
                          HLPID(TRCTCPAPP)
             PARM       KWD(APP) TYPE(*INT4) RSTD(*YES) +
                          SPCVAL((*FTP 1) (*SMTPSVR 2) (*SMTPCLT 3) +
                          (*TELNET 4) (*VTAPI 5) (*CENTRAL 6) +
                          (*DTAQ 7) (*RMTCMD 8) (*SIGNON 9) +
                          (*NETPRT 10) (*SVRMAP 11) (*DDM 12) +
                          (*VPN 13) (*CERTSRV 14) (*L2TP 15) (*PPP 16) +
                          (*QOS 17) (*NTP 18) (*HTTP 19) (*DIRSRV 20) +
                          (*DATABASE 21) (*PKTRULES 22) (*POP 23) +
                          (*MSF 24) (*SMTPAPI 25) (*REXEC 26)) MIN(1) +
                          PROMPT('TCP/IP application')
             PARM       KWD(SET) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          DFT(*ON) VALUES(*ON *OFF *END *CHK) +
                          PROMPT('Trace option setting')
             PARM       KWD(MAXSTG) TYPE(*INT4) DFT(*APP) +
                          RANGE(1 16000) SPCVAL((*APP 0)) PMTCTL(P1) +
                          PROMPT('Maximum storage for trace')
             PARM       KWD(TRCFULL) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*WRAP) VALUES(*WRAP *STOPTRC) PMTCTL(P2) +
                          PROMPT('Trace full action')
             PARM       KWD(ADLTRC) TYPE(*CHAR) LEN(10) RSTD(*YES) +
                          DFT(*NONE) SNGVAL((*NONE)) SPCVAL((*CMNARB) +
                          (*CMNTRC) (*DEVD) (*DEVMGR) (*JOB) +
                          (*SOCKETS) (*SRCSINK) (*SYSARB) (*TCPIP) +
                          (*USER) (*USERDEVD)) MAX(11) PMTCTL(P3) +
                          PROMPT('Additional traces')
             PARM       KWD(TRCPGM) TYPE(Q1) DFT(*NONE) +
                          SNGVAL((*NONE)) EXPR(*YES) PMTCTL(P4) +
                          PROMPT('Trace program')
             PARM       KWD(TITLE) TYPE(*CHAR) LEN(50) DFT(*DFT) +
                          PMTCTL(P5) PROMPT('Trace title')
             PARM       KWD(USER) TYPE(*SNAME) LEN(10) PMTCTL(P6) +
                          PROMPT('User profile')
             PARM       KWD(MAILADR) TYPE(*CHAR) LEN(255) PMTCTL(P7) +
                          PROMPT('Recipient mail address')
             PARM       KWD(HOST) TYPE(*CHAR) LEN(255) PMTCTL(P8) +
                          PROMPT('Recipient host name')
             PARM       KWD(RMTNETADR) TYPE(E1) PMTCTL(P9) +
                          PROMPT('Remote network address')
             PARM       KWD(LCLNETADR) TYPE(E2) PMTCTL(P10) +
                          PROMPT('Local network address')
             PARM       KWD(DEVD) TYPE(*GENERIC) LEN(10) PMTCTL(P11) +
                          PROMPT('Device description')
             PARM       KWD(DEVTYPE) TYPE(*CHAR) LEN(10) RSTD(*YES) +
                          SNGVAL((*DSP) (*PRT)) SPCVAL((5251) (5291) +
                          (5292) (3196) (3488) (3487) (3179) (3180) +
                          (5555) (3477) (3277) (3278) (3279) (V100) +
                          (3812) (5553)) MAX(6) PMTCTL(P12) +
                          PROMPT('Device type')
             PARM       KWD(TRCPNT) TYPE(*CHAR) LEN(8) MAX(12) +
                          PMTCTL(P13) PROMPT('Trace point')
             PARM       KWD(ARGLIST) TYPE(*CHAR) LEN(255) PMTCTL(P14) +
                          PROMPT('Argument list')
             PARM       KWD(VPNSVR) TYPE(*CHAR) LEN(7) RSTD(*YES) +
                          SPCVAL((*KEYMGR) (*CNNMGR)) MAX(2) +
                          PMTCTL(P15) +
                          PROMPT('Virtual private network server')
             PARM       KWD(CERTTYPE) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*ALL) VALUES(*ALL *DCM *KEYMGR *SSL +
                          *OBJSIGN *OTHER) PMTCTL(P16) +
                          PROMPT('Certificate services type')
             PARM       KWD(DNS) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          DFT(*NO) VALUES(*NO *YES) PMTCTL(P17) +
                          PROMPT('Domain name service')
             PARM       KWD(PPPCNNPRF) TYPE(*CHAR) LEN(10) PMTCTL(P18) +
                          PROMPT('PPP connection profile')
             PARM       KWD(TCPTRCDTA) TYPE(*CHAR) LEN(7) RSTD(*YES) +
                          DFT(*PPPALL) SPCVAL((*PPPALL) (*LCPNCP)) +
                          PMTCTL(P19) PROMPT('TCP/IP data to trace')
             PARM       KWD(QOSTRCTYPE) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*ALL) SPCVAL((*ALL) (*POLICYD) (*RSVPD)) +
                          PMTCTL(P20) PROMPT('QOS trace type')
             PARM       KWD(HTTPSVR) TYPE(*CHAR) LEN(10) PMTCTL(P21) +
                          PROMPT('HTTP server instance')
             PARM       KWD(INSTANCE) TYPE(*CHAR) LEN(32) DFT(*DFT) +
                          SPCVAL((*DFT) (*ALL)) PMTCTL(P22) +
                          PROMPT('Instance')
             PARM       KWD(TRCLVL) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*ERROR) VALUES(*ERROR *INFO *VERBOSE) +
                          PMTCTL(P23) PROMPT('Trace level')
             PARM       KWD(PKTTRCPNT) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*TRAFFIC) VALUES(*TRAFFIC *LOAD) +
                          PMTCTL(P24) +
                          PROMPT('Packet rules trace points')
             PARM       KWD(CFGOBJ) TYPE(*NAME) LEN(10) PMTCTL(P25) +
                          PROMPT('Configuration object')
             PARM       KWD(CFGTYPE) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          VALUES(*LIN *NWI *NWS) PMTCTL(P26) +
                          PROMPT('Type')
             PARM       KWD(WCHMSG) TYPE(E3) DFT(*NONE) +
                          SNGVAL((*NONE)) MAX(5) EXPR(*YES) +
                          PMTCTL(P27) PROMPT('Watch for message')
             PARM       KWD(WCHMSGQ) TYPE(E4) MAX(3) EXPR(*YES) +
                          PMTCTL(P28) PROMPT('Watched message queue')
             PARM       KWD(WCHJOB) TYPE(E5) DFT(*) SNGVAL((*)) MAX(5) +
                          EXPR(*YES) PMTCTL(P29) PROMPT('Watched job')
             PARM       KWD(WCHLICLOG) TYPE(E6) DFT(*NONE) +
                          SNGVAL((*NONE NONE)) MAX(5) EXPR(*YES) +
                          PMTCTL(P30) +
                          PROMPT('Watch for LIC log entry')
             PARM       KWD(WCHPAL) TYPE(E7) DFT(*NONE) +
                          SNGVAL((*NONE)) MAX(5) EXPR(*YES) +
                          PMTCTL(P31) PROMPT('Watch for PAL entry')
             PARM       KWD(WCHTIMO) TYPE(*INT4) DFT(*NOMAX) +
                          RANGE(1 43200) SPCVAL((*NOMAX 0)) EXPR(*YES) +
                          PMTCTL(P32) +
                          PROMPT('Length of time to watch')
             PARM       KWD(TRCPGMITV) TYPE(*INT2) DFT(*NONE) +
                          RANGE(1 9999) SPCVAL((*NONE 0)) EXPR(*YES) +
                          PMTCTL(P33) PROMPT('Time interval')
             PARM       KWD(RUNPTY) TYPE(*INT2) DFT(25) RANGE(1 99) +
                          PMTCTL(P34) PROMPT('Run priority')
             PARM       KWD(JOB) TYPE(E8) DFT(*) SNGVAL((*)) MAX(16) +
                          EXPR(*YES) PMTCTL(P35) PROMPT('Jobs')
             DEP        CTL((&APP *EQ 1)) PARM(&USER &RMTNETADR) +
                          NBRTRUE(*LE 1) MSGID(TCP458C)
             DEP        CTL((&APP *EQ 2)) PARM(&MAILADR &RMTNETADR) +
                          NBRTRUE(*LE 1) MSGID(TCP458D)
             DEP        CTL((&APP *EQ 3)) PARM(&MAILADR &HOST &DNS) +
                          NBRTRUE(*LE 1) MSGID(TCP458E)
             DEP        CTL(&MAXSTG) +
                          PARM((&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 1) MSGID(TCP4520)
             DEP        CTL(&TRCFULL) +
                          PARM((&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 1) MSGID(TCP4521)
             DEP        CTL(&TITLE) +
                          PARM((&SET *EQ *OFF) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 1) MSGID(TCP452E)
             DEP        CTL(&USER) PARM((&APP *EQ 1) (&APP *EQ 4) +
                          (&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 2) MSGID(TCP4522)
             DEP        CTL(&MAILADR) PARM((&APP *EQ 2) (&APP *EQ 3) +
                          (&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 2) MSGID(TCP4523)
             DEP        CTL(&HOST) PARM((&APP *EQ 3) (&SET *EQ *ON) +
                          (&SET *EQ *CHK)) NBRTRUE(*EQ 2) +
                          MSGID(TCP4524)
             DEP        CTL(&RMTNETADR) PARM((&APP *EQ 1) (&APP *EQ 2) +
                          (&APP *EQ 4) (&APP *EQ 5) (&APP *EQ 6) +
                          (&APP *EQ 7) (&APP *EQ 8) (&APP *EQ 9) +
                          (&APP *EQ 10) (&APP *EQ 11) (&APP *EQ 12) +
                          (&APP *EQ 15) (&APP *EQ 21) (&SET *EQ *ON) +
                          (&SET *EQ *CHK)) NBRTRUE(*EQ 2) +
                          MSGID(TCP4525)
             DEP        CTL(&LCLNETADR) PARM((&APP *EQ 4) (&APP *EQ 5) +
                          (&APP *EQ 6) (&APP *EQ 7) (&APP *EQ 8) +
                          (&APP *EQ 9) (&APP *EQ 10) (&APP *EQ 11) +
                          (&APP *EQ 12) (&APP *EQ 21) (&SET *EQ *ON) +
                          (&SET *EQ *CHK)) NBRTRUE(*EQ 2) +
                          MSGID(TCP4526)
             DEP        CTL(&DEVD) PARM((&APP *EQ 4) (&APP *EQ 5) +
                          (&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 2) MSGID(TCP4527)
             DEP        CTL(&DEVTYPE) PARM((&APP *EQ 4) (&APP *EQ 5) +
                          (&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 2) MSGID(TCP4528)
             DEP        CTL(&TRCPNT) PARM((&APP *EQ 4) (&APP *EQ 5) +
                          (&APP *EQ 6) (&APP *EQ 7) (&APP *EQ 8) +
                          (&APP *EQ 9) (&APP *EQ 10) (&APP *EQ 11) +
                          (&APP *EQ 12) (&APP *EQ 21) (&SET *EQ *ON) +
                          (&SET *EQ *CHK)) NBRTRUE(*EQ 2) +
                          MSGID(TCP4529)
             DEP        CTL(&ARGLIST) PARM((&APP *EQ 13) (&APP *EQ 17) +
                          (&APP *EQ 20) (&APP *EQ 22) (&APP *EQ 16) +
                          (&APP *EQ 12) (&SET *EQ *ON) (&SET *EQ *CHK) +
                          (&SET *EQ *OFF)) NBRTRUE(*EQ 2) +
                          MSGID(TCP452A)
             DEP        CTL(&VPNSVR) PARM((&APP *EQ 13) (&SET *EQ *ON) +
                          (&SET *EQ *CHK)) NBRTRUE(*EQ 2) +
                          MSGID(TCP452B)
             DEP        CTL(&CERTTYPE) PARM((&APP *EQ 14) +
                          (&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 2) MSGID(TCP452C)
             DEP        CTL(&DNS) PARM((&APP *EQ 3) (&SET *EQ *ON) +
                          (&SET *EQ *CHK)) NBRTRUE(*EQ 2) +
                          MSGID(TCP452D)
             DEP        CTL(&PPPCNNPRF) PARM((&APP *EQ 16) +
                          (&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 2) MSGID(TCP4533)
             DEP        CTL((&PPPCNNPRF *EQ X'40404040404040404040')) +
                          PARM((&APP *EQ 16) (&SET *EQ *ON)) +
                          NBRTRUE(*NE 2) MSGID(TCP4592)
             DEP        CTL(&TCPTRCDTA) PARM((&APP *EQ 16) +
                          (&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 2) MSGID(TCP4531)
             DEP        CTL(&ADLTRC) +
                          PARM((&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 1) MSGID(TCP452F)
             DEP        CTL(&TRCPGM) +
                          PARM((&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 1) MSGID(TCP4535)
             DEP        CTL(&CFGOBJ) PARM((&APP *NE 16) (&SET *EQ *ON) +
                          (&SET *EQ *CHK)) NBRTRUE(*EQ 2) +
                          MSGID(TCP453B)
             DEP        CTL(&CFGTYPE) PARM((&APP *NE 16) +
                          (&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 2) MSGID(TCP453C)
             DEP        CTL(&QOSTRCTYPE) PARM((&APP *EQ 17) +
                          (&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 2) MSGID(TCP4532)
             DEP        CTL(&HTTPSVR) PARM((&APP *EQ 19) +
                          (&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 2) MSGID(TCP4534)
             DEP        CTL((&HTTPSVR *EQ X'40404040404040404040')) +
                          PARM((&APP *EQ 19) (&SET *EQ *ON)) +
                          NBRTRUE(*NE 2) MSGID(TCP4593)
             DEP        CTL(&INSTANCE) PARM((&APP *EQ 20) +
                          (&SET *EQ *ON) (&SET *EQ *CHK) +
                          (&SET *EQ *OFF) (&SET *EQ *END)) +
                          NBRTRUE(*EQ 2) MSGID(TCP1618)
             DEP        CTL(&TRCLVL) PARM((&APP *EQ 19) (&APP *EQ 25) +
                          (&APP *EQ 26) (&SET *EQ *ON) +
                          (&SET *EQ *CHK)) NBRTRUE(*EQ 2) +
                          MSGID(TCP4591)
             DEP        CTL(&PKTTRCPNT) PARM((&APP *EQ 22) +
                          (&SET *EQ *ON) (&SET *EQ *CHK)) +
                          NBRTRUE(*EQ 2) MSGID(TCP453A)
             DEP        CTL(&WCHMSG) PARM((&SET *EQ *ON)) +
                          MSGID(TCP4596)
             DEP        CTL(&WCHLICLOG) PARM((&SET *EQ *ON)) +
                          MSGID(TCP4597)
             DEP        CTL(&WCHPAL) PARM((&SET *EQ *ON)) +
                          MSGID(TCP3230)
             DEP        CTL(&TRCPGMITV) PARM((&TRCPGM *NE *NONE)) +
                          MSGID(CPD39C1)
             DEP        CTL((&WCHMSG *EQ *NONE)) +
                          PARM(&WCHMSGQ &WCHJOB) NBRTRUE(*EQ 0) +
                          MSGID(CPD39C3)
             DEP        CTL(&WCHMSGQ) PARM((&WCHMSG *NE *NONE) +
                          (&WCHLICLOG *NE NONE) (&WCHPAL *NE *NONE)) +
                          NBRTRUE(*GT 0) MSGID(CPD39C2)
             DEP        CTL(&WCHJOB) PARM((&WCHMSG *NE *NONE) +
                          (&WCHLICLOG *NE NONE) (&WCHPAL *NE *NONE)) +
                          NBRTRUE(*GT 0) MSGID(CPD39C2)
             DEP        CTL(&WCHTIMO) PARM((&WCHMSG *NE *NONE) +
                          (&WCHLICLOG *NE NONE) (&WCHPAL *NE *NONE)) +
                          NBRTRUE(*GT 0) MSGID(CPD39C2)
             DEP        CTL(&TRCPGMITV) PARM((&WCHMSG *NE *NONE) +
                          (&WCHLICLOG *NE NONE) (&WCHPAL *NE *NONE)) +
                          NBRTRUE(*GT 0) MSGID(CPD39C2)
             DEP        CTL(&RUNPTY) PARM((&WCHMSG *NE *NONE) +
                          (&WCHLICLOG *NE NONE) (&WCHPAL *NE *NONE)) +
                          NBRTRUE(*GT 0) MSGID(CPD39C2)
             DEP        CTL(&JOB) PARM((&APP *EQ 4) (&APP *EQ 25) +
                          (&APP *EQ 26)) NBRTRUE(*GT 0) MSGID(TCP4542)
 P1:         PMTCTL     CTL(SET) COND((*EQ *ON))
 P2:         PMTCTL     CTL(SET) COND((*EQ *ON))
 P3:         PMTCTL     CTL(SET) COND((*EQ *ON))
 Q1:         QUAL       TYPE(*NAME) LEN(10) MIN(1) EXPR(*YES)
             QUAL       TYPE(*NAME) LEN(10) DFT(*LIBL) +
                          SPCVAL((*LIBL) (*CURLIB '*CURLIB   ')) +
                          EXPR(*YES) PROMPT('Library')
 P4:         PMTCTL     CTL(SET) COND((*EQ *ON))
 P5:         PMTCTL     CTL(SET) COND((*EQ *OFF))
 P6:         PMTCTL     CTL(APP) COND((*EQ 1) (*EQ 4)) NBRTRUE(*EQ 1)
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P7:         PMTCTL     CTL(APP) COND((*EQ 2) (*EQ 3)) NBRTRUE(*EQ 1)
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P8:         PMTCTL     CTL(APP) COND((*EQ 3))
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 E1:         ELEM       TYPE(*CHAR) LEN(8) RSTD(*YES) DFT(*CALC) +
                          VALUES(*CALC) PROMPT('Address family')
             ELEM       TYPE(*CHAR) LEN(45) PROMPT('IP address')
             ELEM       TYPE(*CHAR) LEN(45) DFT(*HOST) SPCVAL((*HOST)) +
                          PROMPT('Subnet mask or Prefix length')
             ELEM       TYPE(*INT4) DFT(*ANY) RANGE(1 65535) +
                          SPCVAL((*ANY 0)) PROMPT('Port number')
 P9:         PMTCTL     CTL(APP) COND((*EQ 1) (*EQ 2) (*EQ 4) (*EQ 5) +
                          (*EQ 6) (*EQ 7) (*EQ 8) (*EQ 9) (*EQ 10) +
                          (*EQ 11) (*EQ 12) (*EQ 15) (*EQ 21)) +
                          NBRTRUE(*EQ 1)
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 E2:         ELEM       TYPE(*CHAR) LEN(8) RSTD(*YES) DFT(*CALC) +
                          VALUES(*CALC *UNIX) PROMPT('Address family')
             ELEM       TYPE(*CHAR) LEN(126) +
                          PROMPT('IP address or UNIX path')
             ELEM       TYPE(*CHAR) LEN(45) RSTD(*YES) DFT(*HOST) +
                          VALUES(*HOST) +
                          PROMPT('Subnet mask or Prefix length')
             ELEM       TYPE(*INT4) DFT(*ANY) RANGE(1 65535) +
                          SPCVAL((*ANY 0)) PROMPT('Port number')
 P10:        PMTCTL     CTL(APP) COND((*EQ 4) (*EQ 5) (*EQ 6) (*EQ 7) +
                          (*EQ 8) (*EQ 9) (*EQ 10) (*EQ 11) (*EQ 12) +
                          (*EQ 21)) NBRTRUE(*EQ 1)
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P11:        PMTCTL     CTL(APP) COND((*EQ 4) (*EQ 5)) NBRTRUE(*EQ 1)
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P12:        PMTCTL     CTL(APP) COND((*EQ 4) (*EQ 5)) NBRTRUE(*EQ 1)
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P13:        PMTCTL     CTL(APP) COND((*EQ 4) (*EQ 5) (*EQ 6) (*EQ 7) +
                          (*EQ 8) (*EQ 9) (*EQ 10) (*EQ 11) (*EQ 12) +
                          (*EQ 21)) NBRTRUE(*EQ 1)
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P14:        PMTCTL     CTL(APP) COND((*EQ 13) (*EQ 16) (*EQ 17) +
                          (*EQ 20) (*EQ 22)) NBRTRUE(*EQ 1)
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P15:        PMTCTL     CTL(APP) COND((*EQ 13))
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P16:        PMTCTL     CTL(APP) COND((*EQ 14))
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P17:        PMTCTL     CTL(APP) COND((*EQ 3))
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P18:        PMTCTL     CTL(APP) COND((*EQ 16))
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P19:        PMTCTL     CTL(APP) COND((*EQ 16))
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P20:        PMTCTL     CTL(APP) COND((*EQ 17))
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P21:        PMTCTL     CTL(APP) COND((*EQ 19) (*EQ 25) (*EQ 26)) +
                          NBRTRUE(*EQ 3)
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P22:        PMTCTL     CTL(APP) COND((*EQ 20))
             PMTCTL     CTL(SET) COND((*NE *CHK)) LGLREL(*AND)
 P23:        PMTCTL     CTL(APP) COND((*EQ 19) (*EQ 25) (*EQ 26)) +
                          NBRTRUE(*EQ 3)
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P24:        PMTCTL     CTL(APP) COND((*EQ 22))
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P25:        PMTCTL     CTL(APP) COND((*NE 16))
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 P26:        PMTCTL     CTL(APP) COND((*NE 16))
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
 E3:         ELEM       TYPE(*GENERIC) LEN(7) SPCVAL((*ALL) (*IMMED)) +
                          MIN(1) EXPR(*YES) PROMPT('Message to watch')
             ELEM       TYPE(*CHAR) LEN(72) DFT(*NONE) SPCVAL((*NONE)) +
                          EXPR(*YES) PROMPT('Comparison data')
             ELEM       TYPE(*CHAR) LEN(1) RSTD(*YES) DFT(*MSGDTA) +
                          SPCVAL((*MSGDTA D) (*FROMPGM F) (*TOPGM T)) +
                          PROMPT('Compare against')
             ELEM       TYPE(*INT2) RSTD(*YES) DFT(*ALL) +
                          SPCVAL((*ALL 0) (*COMP 1) (*DIAG 2) +
                          (*ESCAPE 15) (*INFO 4) (*INQ 5) (*NOTIFY 14) +
                          (*SCOPE 3) (*STATUS 11)) +
                          PROMPT('Message type')
             ELEM       TYPE(*INT2) RSTD(*YES) DFT(*GE) SPCVAL((*GE 4) +
                          (*EQ 0) (*GT 1) (*LT 2) (*LE 3)) +
                          PROMPT('Relational operator')
             ELEM       TYPE(*INT2) DFT(00) RANGE(0 99) EXPR(*YES) +
                          PROMPT('Severity code')
 P27:        PMTCTL     CTL(SET) COND((*EQ *ON))
 Q2:         QUAL       TYPE(*NAME) LEN(10) MIN(1) EXPR(*YES)
             QUAL       TYPE(*NAME) LEN(10) DFT(*LIBL) SPCVAL((*LIBL)) +
                          EXPR(*YES) PROMPT('Library')
 E4:         ELEM       TYPE(Q2) DFT(*SYSOPR) +
                          SNGVAL((*SYSOPR) (*JOBLOG) (*HSTLOG)) +
                          EXPR(*YES) PROMPT('Message queue')
 P28:        PMTCTL     CTL(WCHMSG) COND((*NE *NONE))
 Q3:         QUAL       TYPE(*GENERIC) LEN(10) MIN(1) EXPR(*YES)
             QUAL       TYPE(*GENERIC) LEN(10) MIN(1) EXPR(*YES) +
                          PROMPT('User')
             QUAL       TYPE(*CHAR) LEN(6) DFT(*ALL) +
                          RANGE(000001 999999) SPCVAL((*ALL)) +
                          EXPR(*YES) FULL(*YES) PROMPT('Number')
 E5:         ELEM       TYPE(Q3) EXPR(*YES) PROMPT('Job name')
 P29:        PMTCTL     CTL(WCHMSG) COND((*NE *NONE))
 E6:         ELEM       TYPE(*CHAR) LEN(4) SPCVAL((*ALL)) MIN(1) +
                          EXPR(*YES) FULL(*YES) +
                          CHOICE('0000-FFFF, *ALL, *NONE') +
                          PROMPT('Major code')
             ELEM       TYPE(*CHAR) LEN(4) SPCVAL((*ALL)) MIN(1) +
                          EXPR(*YES) FULL(*YES) +
                          CHOICE('0000-FFFF, *ALL') PROMPT('Minor code')
             ELEM       TYPE(*CHAR) LEN(72) DFT(*NONE) SPCVAL((*NONE)) +
                          EXPR(*YES) PROMPT('Comparison data')
             ELEM       TYPE(*CHAR) LEN(10) RSTD(*YES) DFT(*ALL) +
                          SPCVAL((*ALL) (*TDENBR) (*TASKNAME) +
                          (*SVRTYPE) (*JOBNAME) (*JOBUSR) (*JOBNBR) +
                          (*THDID) (*EXCPID) (*MODNAME) (*MODRUNAME) +
                          (*MODEPNAME) (*MODOFFSET) (*MODTSP)) +
                          PROMPT('Compare against')
 P30:        PMTCTL     CTL(SET) COND((*EQ *ON))
 E7:         ELEM       TYPE(*CHAR) LEN(8) SPCVAL((*ALL)) MIN(1) +
                          EXPR(*YES) PROMPT('System reference code')
             ELEM       TYPE(*CHAR) LEN(10) DFT(*NONE) SPCVAL((*NONE)) +
                          EXPR(*YES) PROMPT('Comparison data')
             ELEM       TYPE(*CHAR) LEN(1) RSTD(*YES) DFT(*RSCNAME) +
                          SPCVAL((*RSCNAME N) (*RSCTYPE T) +
                          (*RSCMODEL M)) PROMPT('Compare against')
 P31:        PMTCTL     CTL(SET) COND((*EQ *ON))
 P32:        PMTCTL     CTL(WCHMSG) COND((*NE *NONE))
             PMTCTL     CTL(WCHLICLOG) COND((*NE NONE)) LGLREL(*OR)
             PMTCTL     CTL(WCHPAL) COND((*NE *NONE)) LGLREL(*OR)
 P33:        PMTCTL     CTL(WCHMSG) COND((*NE *NONE))
             PMTCTL     CTL(WCHLICLOG) COND((*NE NONE)) LGLREL(*OR)
             PMTCTL     CTL(WCHPAL) COND((*NE *NONE)) LGLREL(*OR)
 P34:        PMTCTL     CTL(WCHMSG) COND((*NE *NONE))
             PMTCTL     CTL(WCHLICLOG) COND((*NE NONE)) LGLREL(*OR)
             PMTCTL     CTL(WCHPAL) COND((*NE *NONE)) LGLREL(*OR)
 Q4:         QUAL       TYPE(*GENERIC) LEN(10) SPCVAL((*ALL)) MIN(1) +
                          EXPR(*YES)
             QUAL       TYPE(*GENERIC) LEN(10) SPCVAL((*ALL)) MIN(1) +
                          EXPR(*YES) PROMPT('User')
             QUAL       TYPE(*CHAR) LEN(6) DFT(*ALL) +
                          RANGE(000001 999999) SPCVAL((*ALL)) +
                          EXPR(*YES) FULL(*YES) PROMPT('Number')
 E8:         ELEM       TYPE(Q4) EXPR(*YES) PROMPT('Job name')
 P35:        PMTCTL     CTL(APP) COND((*EQ 4) (*EQ 25) (*EQ 26)) +
                          NBRTRUE(*EQ 3)
             PMTCTL     CTL(SET) COND((*EQ *ON)) LGLREL(*AND)
