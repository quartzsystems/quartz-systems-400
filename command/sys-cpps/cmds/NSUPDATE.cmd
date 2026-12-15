/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* NSUPDATE: dynamic DNS updates (RFC 2136) from a file or the display. */
             CMD        PROMPT('Run DNS Update') MAXPOS(2) PRDLIB(QDNS) +
                          MSGF(QTOBMSGF) HLPPNLGRP(QHTOBCMD) +
                          HLPID(RUNDNSUPD)
             PARM       KWD(BCHFILE) TYPE(*PNAME) LEN(5000) DFT(*NONE) +
                          SPCVAL((*NONE ' ')) EXPR(*YES) +
                          PROMPT('Batch input file')
             PARM       KWD(DEBUG) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          DFT(*NO) SPCVAL((*NO ' ') (*YES '-d')) +
                          EXPR(*YES) PROMPT('Show debug information')
             PARM       KWD(KEYNAME) TYPE(*CHAR) LEN(255) DFT(*NONE) +
                          SPCVAL((*NONE ' ')) EXPR(*YES) +
                          PMTCTL(*PMTRQS) PROMPT('Key name')
             PARM       KWD(KEYFILE) TYPE(*PNAME) LEN(5000) DFT(*NONE) +
                          SPCVAL((*NONE ' ')) EXPR(*YES) +
                          PMTCTL(*PMTRQS) PROMPT('Key file')
             PARM       KWD(TIMEOUT) TYPE(*UINT2) DFT(300) RANGE(1 300) +
                          SPCVAL((*NOMAX 0)) PMTCTL(*PMTRQS) +
                          PROMPT('Update timeout')
             PARM       KWD(UDPRTYITV) TYPE(*UINT2) DFT(3) +
                          RANGE(1 65535) SPCVAL((*CALC 0)) +
                          PMTCTL(*PMTRQS) PROMPT('UDP timeout')
             PARM       KWD(UDPNBRRTY) TYPE(*UINT2) DFT(3) RANGE(0 100) +
                          PMTCTL(*PMTRQS) PROMPT('UDP retry')
             PARM       KWD(PROTOCOL) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          DFT(*UDP) SPCVAL((*UDP ' ') (*TCP '-v')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Network protocol')
             PARM       KWD(LOCALHOST) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          DFT(*NO) SPCVAL((*NO ' ') (*YES '-l')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Local host only mode')
             PARM       KWD(TOSTMF) TYPE(*PNAME) LEN(5000) DFT(*STDOUT) +
                          SPCVAL((*STDOUT ' ')) EXPR(*YES) +
                          PMTCTL(*PMTRQS) PROMPT('Output file')
