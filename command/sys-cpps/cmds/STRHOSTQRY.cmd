/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* STRHOSTQRY: HOST's long name, the same definition. */
             CMD        PROMPT('Start HOST Query') MAXPOS(2) +
                          PRDLIB(QDNS) MSGF(QTOBMSGF) +
                          HLPPNLGRP(QHTOBCMD) HLPID(STRHOSTQRY)
             PARM       KWD(HOSTNAME) TYPE(*CHAR) LEN(255) MIN(1) +
                          EXPR(*YES) PROMPT('Query name')
             PARM       KWD(TYPE) TYPE(*CHAR) LEN(10) RSTD(*YES) +
                          DFT(*A) SPCVAL((*A 'a') (*AAAA 'aaaa') +
                          (*ANY 'any') (*AXFR 'axfr') (*CNAME 'cname') +
                          (*MX 'mx') (*NS 'ns') (*PTR 'ptr') +
                          (*SOA 'soa') (*SRV 'srv') (*TXT 'txt')) +
                          EXPR(*YES) PROMPT('Query type')
             PARM       KWD(CLASS) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          DFT(*IN) SPCVAL((*IN 'in') (*CH 'ch') +
                          (*HS 'hs') (*ANY 'any')) EXPR(*YES) +
                          PROMPT('Query class')
             PARM       KWD(DMNNAMSVR) TYPE(*CHAR) LEN(255) DFT(*CFG) +
                          PROMPT('Domain name server')
             PARM       KWD(SOA) TYPE(*CHAR) LEN(4) RSTD(*YES) DFT(*NO) +
                          SPCVAL((*NO ' ') (*YES '-C')) EXPR(*YES) +
                          PMTCTL(*PMTRQS) PROMPT('Display SOA records')
             PARM       KWD(AXFR) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          DFT(*NO) SPCVAL((*NO ' ') (*YES '-l')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('List all hosts')
             PARM       KWD(IP6INT) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          DFT(*NO) SPCVAL((*NO ' ') (*YES '-i')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Use IP6.INT domain')
             PARM       KWD(SETRDFLAG) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          DFT(*YES) SPCVAL((*YES ' ') (*NO '-r')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Recursion desired')
             PARM       KWD(PROTOCOL) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          DFT(*UDP) SPCVAL((*UDP ' ') (*TCP '-T')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Network protocol')
             PARM       KWD(DEBUG) TYPE(*CHAR) LEN(4) RSTD(*YES) +
                          DFT(*NO) SPCVAL((*NO ' ') (*YES '-v')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Show debug information')
             PARM       KWD(IPVSN) TYPE(*CHAR) LEN(5) RSTD(*YES) +
                          DFT(*ALL) SPCVAL((*ALL ' ') (*IPV4ONLY '-4') +
                          (*IPV6ONLY '-6')) EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('IP Version')
             PARM       KWD(NBRDOTS) TYPE(*UINT2) DFT(1) RANGE(0 10) +
                          PMTCTL(*PMTRQS) PROMPT('Number of dots')
             PARM       KWD(TIMEOUT) TYPE(*UINT2) DFT(5) RANGE(1 100) +
                          PMTCTL(*PMTRQS) PROMPT('Query timeout')
             PARM       KWD(UDPNBRRTY) TYPE(*UINT2) DFT(2) RANGE(0 100) +
                          PMTCTL(*PMTRQS) PROMPT('UDP retry')
             PARM       KWD(TOSTMF) TYPE(*PNAME) LEN(5000) DFT(*STDOUT) +
                          SPCVAL((*STDOUT ' ')) EXPR(*YES) +
                          PMTCTL(*PMTRQS) PROMPT('Output file')
