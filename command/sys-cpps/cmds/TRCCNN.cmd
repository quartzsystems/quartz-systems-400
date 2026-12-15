/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* TRCCNN: trace the frames of chosen connections. CRTDATE keeps its  */
/* special values unmapped (the analyzer converts a mapped value as a */
/* date or time); SET(*FORMAT), which reads them, is refused.         */
             CMD        PROMPT('Trace Connection') MAXPOS(1) +
                          ALLOW(*ALL) HLPPNLGRP(QHSCCMD) HLPID(TRCCNN)
             PARM       KWD(SET) TYPE(*CHAR) LEN(2) RSTD(*YES) +
                          SPCVAL((*ON ON) (*OFF OF) (*END CN) +
                          (*FORMAT FT)) MIN(1) EXPR(*YES) +
                          PROMPT('Trace option setting')
             PARM       KWD(TRCTYPE) TYPE(*CHAR) LEN(1) RSTD(*YES) +
                          SPCVAL((*IP I) (*SSL S) (*IPV4 4) (*IPV6 6)) +
                          MAX(2) EXPR(*YES) PMTCTL(P1) +
                          PROMPT('Trace type')
             PARM       KWD(TRCFULL) TYPE(*CHAR) LEN(1) RSTD(*YES) +
                          DFT(*WRAP) SPCVAL((*WRAP W) (*STOPTRC S)) +
                          EXPR(*YES) PMTCTL(P2) PROMPT('Trace full')
             PARM       KWD(TRCTBL) TYPE(*CHAR) LEN(30) DFT(*GEN) +
                          SPCVAL((*GEN)) EXPR(*YES) PMTCTL(P3) +
                          PROMPT('Trace table name')
             PARM       KWD(SIZE) TYPE(E1) SNGVAL((*MAX -1) (*MIN -2)) +
                          EXPR(*YES) PMTCTL(P4) PROMPT('Size')
             PARM       KWD(OUTPUT) TYPE(*CHAR) LEN(1) RSTD(*YES) +
                          DFT(*PRINT) SPCVAL((*PRINT P) (*STMF F)) +
                          PMTCTL(P5) PROMPT('Output')
             PARM       KWD(FMTDTA) TYPE(*DEC) LEN(5 0) DFT(*CALC) +
                          RANGE(72 99999) SPCVAL((*CALC 0)) EXPR(*YES) +
                          PMTCTL(P6) +
                          PROMPT('Trace data to be formatted')
             PARM       KWD(CCSID) TYPE(*DEC) LEN(5 0) DFT(*EBCDIC) +
                          RANGE(1 65533) +
                          SPCVAL((*EBCDIC 37) (*ASCII 819)) PMTCTL(P7) +
                          PROMPT('Coded character set identifier')
             PARM       KWD(JOB) TYPE(Q1) DFT(*) SNGVAL((*)) +
                          EXPR(*YES) PMTCTL(P8) PROMPT('Job name')
             PARM       KWD(SPLNBR) TYPE(*INT4) DFT(*LAST) +
                          RANGE(1 999999) SPCVAL((*ONLY 0) (*LAST -1)) +
                          EXPR(*YES) PMTCTL(P9) +
                          PROMPT('Spooled file number')
             PARM       KWD(JOBSYSNAME) TYPE(*NAME) LEN(8) DFT(*ONLY) +
                          SPCVAL((*ONLY) (*CURRENT) (*ANY)) EXPR(*YES) +
                          PMTCTL(P10) PROMPT('Job system name')
             PARM       KWD(CRTDATE) TYPE(E2) DFT(*ONLY) +
                          SNGVAL((*ONLY) (*LAST)) +
                          EXPR(*YES) PMTCTL(P11) +
                          PROMPT('Spooled file created')
             PARM       KWD(TCPDTA) TYPE(E3) EXPR(*YES) PMTCTL(P12) +
                          PROMPT('TCP/IP data')
             PARM       KWD(WCHMSG) TYPE(E4) DFT(*NONE) +
                          SNGVAL((*NONE)) MAX(5) EXPR(*YES) +
                          PMTCTL(P13) PROMPT('Watch for message')
             PARM       KWD(WCHMSGQ) TYPE(E5) MAX(3) EXPR(*YES) +
                          PMTCTL(P14) PROMPT('Watched message queue')
             PARM       KWD(WCHJOB) TYPE(E6) DFT(*) SNGVAL((*)) MAX(5) +
                          EXPR(*YES) PMTCTL(P15) PROMPT('Watched job')
             PARM       KWD(WCHLICLOG) TYPE(E7) DFT(*NONE) +
                          SNGVAL((*NONE NONE)) MAX(5) EXPR(*YES) +
                          PMTCTL(P16) +
                          PROMPT('Watch for LIC log entry')
             PARM       KWD(WCHPAL) TYPE(E8) DFT(*NONE) +
                          SNGVAL((*NONE)) MAX(5) EXPR(*YES) +
                          PMTCTL(P17) PROMPT('Watch for PAL entry')
             PARM       KWD(WCHTIMO) TYPE(*INT4) DFT(*NOMAX) +
                          RANGE(1 43200) SPCVAL((*NOMAX 0)) EXPR(*YES) +
                          PMTCTL(P18) +
                          PROMPT('Length of time to watch')
             PARM       KWD(TRCPGM) TYPE(Q4) DFT(*NONE) +
                          SNGVAL((*NONE)) EXPR(*YES) PMTCTL(P19) +
                          PROMPT('Trace program')
             PARM       KWD(TRCPGMITV) TYPE(*INT2) DFT(*NONE) +
                          RANGE(1 9999) SPCVAL((*NONE 0)) EXPR(*YES) +
                          PMTCTL(P20) PROMPT('Time interval')
             PARM       KWD(RUNPTY) TYPE(*INT2) DFT(25) RANGE(1 99) +
                          PMTCTL(P21) PROMPT('Run priority')
             PARM       KWD(TOSTMF) TYPE(E9) EXPR(*YES) PMTCTL(P22) +
                          PROMPT('Stream file options')
             DEP        CTL((&SET *EQ ON)) PARM(&TRCTYPE) +
                          MSGID(CPD368D)
             DEP        CTL((&SET *EQ FT)) PARM(&TRCTYPE) +
                          MSGID(CPD368D)
             DEP        CTL(&TRCTYPE) +
                          PARM((&SET *EQ ON) (&SET *EQ FT)) +
                          NBRTRUE(*EQ 1) MSGID(CPD3883)
             DEP        CTL(&FMTDTA) PARM((&SET *EQ OF) (&SET *EQ FT)) +
                          NBRTRUE(*EQ 1) MSGID(CPD368F)
             DEP        CTL(&CCSID) PARM((&SET *EQ OF) (&SET *EQ FT)) +
                          NBRTRUE(*EQ 1) MSGID(CPD39D2)
             DEP        CTL((&OUTPUT *EQ F)) PARM(&FMTDTA) +
                          NBRTRUE(*EQ 0) MSGID(CPD368F)
             DEP        CTL((&OUTPUT *EQ F)) PARM(&CCSID) +
                          NBRTRUE(*EQ 0) MSGID(CPD39D2)
             DEP        CTL((&SET *NE ON)) PARM(&SIZE &TRCFULL &TCPDTA +
                          &WCHMSG &WCHMSGQ &WCHJOB &WCHLICLOG &WCHPAL +
                          &WCHTIMO &TRCPGM &TRCPGMITV &RUNPTY) +
                          NBRTRUE(*EQ 0) MSGID(CPD368E)
             DEP        CTL((&SET *NE FT)) +
                          PARM(&JOB &SPLNBR &JOBSYSNAME &CRTDATE) +
                          NBRTRUE(*EQ 0) MSGID(CPD3881)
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
             DEP        CTL(&TRCPGM) PARM((&WCHMSG *NE *NONE) +
                          (&WCHLICLOG *NE NONE) (&WCHPAL *NE *NONE)) +
                          NBRTRUE(*GT 0) MSGID(CPD39C2)
             DEP        CTL(&TRCPGMITV) PARM((&WCHMSG *NE *NONE) +
                          (&WCHLICLOG *NE NONE) (&WCHPAL *NE *NONE)) +
                          NBRTRUE(*GT 0) MSGID(CPD39C2)
             DEP        CTL(&RUNPTY) PARM((&WCHMSG *NE *NONE) +
                          (&WCHLICLOG *NE NONE) (&WCHPAL *NE *NONE)) +
                          NBRTRUE(*GT 0) MSGID(CPD39C2)
             DEP        CTL((&SET *NE OF)) PARM(&OUTPUT) +
                          NBRTRUE(*EQ 0) MSGID(CPD39D3)
             DEP        CTL((&OUTPUT *EQ F)) PARM(&TOSTMF) +
                          MSGID(CPD39D0)
             DEP        CTL((&OUTPUT *NE F)) PARM(&TOSTMF) +
                          NBRTRUE(*EQ 0) MSGID(CPD39D1)
 P1:         PMTCTL     CTL(SET) COND((*EQ ON))
             PMTCTL     CTL(SET) COND((*EQ FT)) LGLREL(*OR)
 P2:         PMTCTL     CTL(SET) COND((*EQ ON))
 P3:         PMTCTL     CTL(SET) COND((*NE FT))
 E1:         ELEM       TYPE(*INT4) DFT(16000) RANGE(1 998000) +
                          SPCVAL((16000)) EXPR(*YES) +
                          PROMPT('Number of units')
             ELEM       TYPE(*INT2) RSTD(*YES) DFT(*KB) +
                          SPCVAL((*KB 1) (*MB 2)) EXPR(*YES) +
                          PROMPT('Unit of measure')
 P4:         PMTCTL     CTL(SET) COND((*EQ ON))
 P5:         PMTCTL     CTL(SET) COND((*EQ OF))
 P6:         PMTCTL     CTL(SET) COND((*EQ OF))
             PMTCTL     CTL(OUTPUT) COND((*EQ P)) LGLREL(*AND)
             PMTCTL     CTL(SET) COND((*EQ FT)) LGLREL(*OR)
 P7:         PMTCTL     CTL(SET) COND((*EQ OF))
             PMTCTL     CTL(OUTPUT) COND((*EQ P)) LGLREL(*AND)
             PMTCTL     CTL(SET) COND((*EQ FT)) LGLREL(*OR)
 Q1:         QUAL       TYPE(*NAME) LEN(10) MIN(1) EXPR(*YES)
             QUAL       TYPE(*NAME) LEN(10) EXPR(*YES) PROMPT('User')
             QUAL       TYPE(*CHAR) LEN(6) RANGE(000000 999999) +
                          EXPR(*YES) FULL(*YES) PROMPT('Number')
 P8:         PMTCTL     CTL(SET) COND((*EQ FT))
 P9:         PMTCTL     CTL(SET) COND((*EQ FT))
 P10:        PMTCTL     CTL(SET) COND((*EQ FT))
 E2:         ELEM       TYPE(*DATE) MIN(1) EXPR(*YES) +
                          PROMPT('Creation date')
             ELEM       TYPE(*TIME) DFT(*ONLY) +
                          SPCVAL((*ONLY) (*LAST)) +
                          EXPR(*YES) PROMPT('Creation time')
 P11:        PMTCTL     CTL(SET) COND((*EQ FT))
 E3:         ELEM       TYPE(*INT2) RSTD(*YES) SPCVAL((*TCP 1) +
                          (*UDP 2) (*ICMP 3) (*IGMP 4) (*ARP 5) +
                          (*ICMP6 6)) EXPR(*YES) PROMPT('Protocol')
             ELEM       TYPE(*INT4) RANGE(1 65535) MAX(2) EXPR(*YES) +
                          PROMPT('Local port')
             ELEM       TYPE(*INT4) RANGE(1 65535) MAX(2) EXPR(*YES) +
                          PROMPT('Remote port')
             ELEM       TYPE(*CHAR) LEN(46) EXPR(*YES) +
                          PROMPT('Local IP address')
             ELEM       TYPE(*CHAR) LEN(46) EXPR(*YES) +
                          PROMPT('Remote IP address')
             ELEM       TYPE(*NAME) LEN(10) EXPR(*YES) +
                          PROMPT('Line description')
 P12:        PMTCTL     CTL(SET) COND((*EQ ON))
 E4:         ELEM       TYPE(*GENERIC) LEN(7) SPCVAL((*ALL) (*IMMED)) +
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
 P13:        PMTCTL     CTL(SET) COND((*EQ ON))
 Q2:         QUAL       TYPE(*NAME) LEN(10) MIN(1) EXPR(*YES)
             QUAL       TYPE(*NAME) LEN(10) DFT(*LIBL) SPCVAL((*LIBL)) +
                          EXPR(*YES) PROMPT('Library')
 E5:         ELEM       TYPE(Q2) DFT(*SYSOPR) +
                          SNGVAL((*SYSOPR) (*JOBLOG) (*HSTLOG)) +
                          EXPR(*YES) PROMPT('Message queue')
 P14:        PMTCTL     CTL(WCHMSG) COND((*NE *NONE))
 Q3:         QUAL       TYPE(*GENERIC) LEN(10) MIN(1) EXPR(*YES)
             QUAL       TYPE(*GENERIC) LEN(10) MIN(1) EXPR(*YES) +
                          PROMPT('User')
             QUAL       TYPE(*CHAR) LEN(6) DFT(*ALL) +
                          RANGE(000001 999999) SPCVAL((*ALL)) +
                          EXPR(*YES) FULL(*YES) PROMPT('Number')
 E6:         ELEM       TYPE(Q3) EXPR(*YES) PROMPT('Job name')
 P15:        PMTCTL     CTL(WCHMSG) COND((*NE *NONE))
 E7:         ELEM       TYPE(*CHAR) LEN(4) SPCVAL((*ALL)) MIN(1) +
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
 P16:        PMTCTL     CTL(SET) COND((*EQ ON))
 E8:         ELEM       TYPE(*CHAR) LEN(8) SPCVAL((*ALL)) MIN(1) +
                          EXPR(*YES) PROMPT('System reference code')
             ELEM       TYPE(*CHAR) LEN(10) DFT(*NONE) SPCVAL((*NONE)) +
                          EXPR(*YES) PROMPT('Comparison data')
             ELEM       TYPE(*CHAR) LEN(1) RSTD(*YES) DFT(*RSCNAME) +
                          SPCVAL((*RSCNAME N) (*RSCTYPE T) +
                          (*RSCMODEL M)) PROMPT('Compare against')
 P17:        PMTCTL     CTL(SET) COND((*EQ ON))
 P18:        PMTCTL     CTL(WCHMSG) COND((*NE *NONE))
             PMTCTL     CTL(WCHLICLOG) COND((*NE NONE)) LGLREL(*OR)
             PMTCTL     CTL(WCHPAL) COND((*NE *NONE)) LGLREL(*OR)
 Q4:         QUAL       TYPE(*NAME) LEN(10) MIN(1) EXPR(*YES)
             QUAL       TYPE(*NAME) LEN(10) DFT(*LIBL) SPCVAL((*LIBL)) +
                          EXPR(*YES) PROMPT('Library')
 P19:        PMTCTL     CTL(WCHMSG) COND((*NE *NONE))
             PMTCTL     CTL(WCHLICLOG) COND((*NE NONE)) LGLREL(*OR)
             PMTCTL     CTL(WCHPAL) COND((*NE *NONE)) LGLREL(*OR)
 P20:        PMTCTL     CTL(TRCPGM) COND((*NE *NONE))
 P21:        PMTCTL     CTL(WCHMSG) COND((*NE *NONE))
             PMTCTL     CTL(WCHLICLOG) COND((*NE NONE)) LGLREL(*OR)
             PMTCTL     CTL(WCHPAL) COND((*NE *NONE)) LGLREL(*OR)
 E9:         ELEM       TYPE(*PNAME) LEN(5000) MIN(1) EXPR(*YES) +
                          PROMPT('Stream file')
             ELEM       TYPE(*CHAR) LEN(1) RSTD(*YES) DFT(*NO) +
                          SPCVAL((*NO N) (*YES Y)) +
                          PROMPT('Replace file')
 P22:        PMTCTL     CTL(OUTPUT) COND((*EQ F))
