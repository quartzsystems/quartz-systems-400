/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* DMPCMNTRC: copy a communications trace to a stream file. */
             CMD        PROMPT('Dump Communications Trace') MAXPOS(3) +
                          ALLOW(*ALL) HLPPNLGRP(QHSCCMD) +
                          HLPID(DMPCMNTRC)
             PARM       KWD(CFGOBJ) TYPE(*NAME) LEN(10) MIN(1) +
                          EXPR(*YES) PROMPT('Configuration object')
             PARM       KWD(CFGTYPE) TYPE(*CHAR) LEN(1) RSTD(*YES) +
                          SPCVAL((*LIN 1) (*NWI 2) (*NWS 3)) MIN(1) +
                          EXPR(*YES) PROMPT('Type')
             PARM       KWD(TOSTMF) TYPE(*PNAME) LEN(5000) MIN(1) +
                          EXPR(*YES) PROMPT('To stream file')
             PARM       KWD(REPLACE) TYPE(*CHAR) LEN(1) RSTD(*YES) +
                          DFT(*NO) SPCVAL((*NO N) (*YES Y)) EXPR(*YES) +
                          PROMPT('Replace file')
             PARM       KWD(FORMAT) TYPE(*CHAR) LEN(1) RSTD(*YES) +
                          DFT(*CMNTRC) SPCVAL((*CMNTRC C) (*PCAP P)) +
                          EXPR(*YES) PROMPT('Stream file format')
