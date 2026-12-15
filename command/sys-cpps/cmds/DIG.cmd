/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* DIG: a DNS query and its answer in dig's form, from the job. */
             CMD        PROMPT('Start DIG Query') MAXPOS(2) +
                          PRDLIB(QDNS) MSGF(QTOBMSGF) +
                          HLPPNLGRP(QHTOBCMD) HLPID(STRDIGQRY)
             PARM       KWD(HOSTNAME) TYPE(*CHAR) LEN(255) DFT(*DFT) +
                          SPCVAL((*DFT ' ')) EXPR(*YES) +
                          PROMPT('Query name')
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
             PARM       KWD(REVERSE) TYPE(*CHAR) LEN(7) RSTD(*YES) +
                          DFT(*NO) +
                          SPCVAL((*NO ' ') (*YES '-x') (*IP6INT '-i -x')) +
                          EXPR(*YES) PROMPT('Reverse lookup')
             PARM       KWD(DMNNAMSVR) TYPE(*CHAR) LEN(255) DFT(*CFG) +
                          EXPR(*YES) PROMPT('Domain name server')
             PARM       KWD(PORT) TYPE(*UINT2) DFT(53) RANGE(1 65535) +
                          PROMPT('Domain name server port')
             PARM       KWD(TIMEOUT) TYPE(*UINT2) DFT(5) RANGE(1 100) +
                          PMTCTL(*PMTRQS) PROMPT('Query timeout')
             PARM       KWD(USEDMNSCHL) TYPE(*CHAR) LEN(9) RSTD(*YES) +
                          DFT(*NO) +
                          SPCVAL((*YES '+search') (*NO '+nosearch')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Use domain search list')
             PARM       KWD(DMNSCHLIST) TYPE(*CHAR) LEN(255) DFT(*CFG) +
                          SPCVAL((*CFG) (*NONE ' ')) EXPR(*YES) +
                          PMTCTL(*PMTRQS) PROMPT('Domain search list')
             PARM       KWD(SRCADR) TYPE(*CHAR) LEN(53) DFT(*DFT) +
                          SPCVAL((*DFT ' ') (*ANY4 '0.0.0.0') +
                          (*LOOPBACK4 '127.0.0.1') (*ANY6 '::') +
                          (*LOOPBACK6 '::1')) EXPR(*YES) +
                          PMTCTL(*PMTRQS) PROMPT('Source address')
             PARM       KWD(BCHFILE) TYPE(*PNAME) LEN(5000) DFT(*NONE) +
                          SPCVAL((*NONE ' ')) EXPR(*YES) +
                          PMTCTL(*PMTRQS) PROMPT('Batch input file')
             PARM       KWD(IPVSN) TYPE(*CHAR) LEN(9) RSTD(*YES) +
                          DFT(*ALL) SPCVAL((*ALL ' ') (*IPV4ONLY '-4') +
                          (*IPV6ONLY '-6')) EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('IP Version')
             PARM       KWD(PROTOCOL) TYPE(*CHAR) LEN(6) RSTD(*YES) +
                          DFT(*UDP) +
                          SPCVAL((*UDP '+notcp') (*TCP '+tcp')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Network protocol')
             PARM       KWD(SETRDFLAG) TYPE(*CHAR) LEN(10) RSTD(*YES) +
                          DFT(*YES) +
                          SPCVAL((*YES '+recurse') (*NO '+norecurse')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Recursion desired')
             PARM       KWD(SETAAFLAG) TYPE(*CHAR) LEN(9) DFT(*NO) +
                          SPCVAL((*NO '+noaaonly') (*YES '+aaonly')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Authoritative answers only')
             PARM       KWD(SETADFLAG) TYPE(*CHAR) LEN(9) RSTD(*YES) +
                          DFT(*NO) +
                          SPCVAL((*NO '+noadflag') (*YES '+adflag')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Authentic data')
             PARM       KWD(SETCDFLAG) TYPE(*CHAR) LEN(9) RSTD(*YES) +
                          DFT(*NO) +
                          SPCVAL((*NO '+nocdflag') (*YES '+cdflag')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Disable DNSSEC checking')
             PARM       KWD(MULTILINE) TYPE(*CHAR) LEN(12) RSTD(*YES) +
                          DFT(*NO) +
                          SPCVAL((*NO '+nomultiline') (*YES '+multiline')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Print multiple lines')
             PARM       KWD(SHORT) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*NO) +
                          SPCVAL((*NO '+noshort') (*YES '+short')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Print short answer')
             PARM       KWD(IDENTIFY) TYPE(*CHAR) LEN(11) RSTD(*YES) +
                          DFT(*NO) +
                          SPCVAL((*NO '+noidentify') (*YES '+identify')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Print server in short answer')
             PARM       KWD(PRTQRY) TYPE(*CHAR) LEN(5) RSTD(*YES) +
                          DFT(*NO) SPCVAL((*NO '+noqr') (*YES '+qr')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Print query')
             PARM       KWD(PRTCLASS) TYPE(*CHAR) LEN(5) RSTD(*YES) +
                          DFT(*YES) SPCVAL((*YES '+cl') (*NO '+nocl')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Print RR class')
             PARM       KWD(PRTTTL) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*YES) +
                          SPCVAL((*YES '+ttlid') (*NO '+nottlid')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Print RR TTL')
             PARM       KWD(PRTALL) TYPE(*CHAR) LEN(6) RSTD(*YES) +
                          DFT(*YES) +
                          SPCVAL((*YES '+all') (*NO '+noall')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Print all query detail')
             PARM       KWD(CMD) TYPE(*CHAR) LEN(6) RSTD(*YES) +
                          DFT(*DFT) +
                          SPCVAL((*DFT ' ') (*YES '+cmd') (*NO '+nocmd')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Print query command')
             PARM       KWD(COMMENTS) TYPE(*CHAR) LEN(11) RSTD(*YES) +
                          DFT(*DFT) SPCVAL((*DFT ' ') +
                          (*YES '+comments') (*NO '+nocomments')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Print query comments')
             PARM       KWD(STATS) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*DFT) SPCVAL((*DFT ' ') (*YES '+stats') +
                          (*NO '+nostats')) EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Print query statistics')
             PARM       KWD(QUESTION) TYPE(*CHAR) LEN(11) RSTD(*YES) +
                          DFT(*DFT) SPCVAL((*DFT ' ') +
                          (*YES '+question') (*NO '+noquestion')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Print question section')
             PARM       KWD(ANSWER) TYPE(*CHAR) LEN(9) RSTD(*YES) +
                          DFT(*DFT) SPCVAL((*DFT ' ') (*YES '+answer') +
                          (*NO '+noanswer')) EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Print answer section')
             PARM       KWD(AUTHORITY) TYPE(*CHAR) LEN(12) RSTD(*YES) +
                          DFT(*DFT) SPCVAL((*DFT ' ') +
                          (*YES '+authority') (*NO '+noauthority')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Print authority section')
             PARM       KWD(ADDITIONAL) TYPE(*CHAR) LEN(13) RSTD(*YES) +
                          DFT(*DFT) SPCVAL((*DFT ' ') +
                          (*YES '+additional') (*NO '+noadditional')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Print additional section')
             PARM       KWD(KEYFILE) TYPE(*PNAME) LEN(5000) DFT(*NONE) +
                          SPCVAL((*NONE ' ')) EXPR(*YES) +
                          PMTCTL(*PMTRQS) PROMPT('Key file')
             PARM       KWD(KEYNAME) TYPE(*CHAR) LEN(255) DFT(*NONE) +
                          SPCVAL((*NONE ' ')) EXPR(*YES) +
                          PMTCTL(*PMTRQS) PROMPT('Key name')
             PARM       KWD(STOPFAIL) TYPE(*CHAR) LEN(7) RSTD(*YES) +
                          DFT(*YES) +
                          SPCVAL((*YES '+fail') (*NO '+nofail')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Stop on SERVFAIL')
             PARM       KWD(UDPTRUNC) TYPE(*CHAR) LEN(9) RSTD(*YES) +
                          DFT(*RETRY) +
                          SPCVAL((*RETRY '+noignore') (*IGNORE '+ignore')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Ignore truncated responses')
             PARM       KWD(NSSCH) TYPE(*CHAR) LEN(11) RSTD(*YES) +
                          DFT(*NO) +
                          SPCVAL((*NO '+nonssearch') (*YES '+nssearch')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('List authoritative servers')
             PARM       KWD(TRACE) TYPE(*CHAR) LEN(8) RSTD(*YES) +
                          DFT(*NO) +
                          SPCVAL((*NO '+notrace') (*YES '+trace')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Trace delegation path')
             PARM       KWD(UDPTRIES) TYPE(*UINT2) DFT(3) RANGE(1 100) +
                          PMTCTL(*PMTRQS) +
                          PROMPT('Times to try UDP query')
             PARM       KWD(UDPNBRRTY) TYPE(*UINT2) DFT(2) RANGE(0 100) +
                          PMTCTL(*PMTRQS) PROMPT('UDP retry')
             PARM       KWD(NBRDOTS) TYPE(*UINT2) DFT(1) RANGE(0 10) +
                          PMTCTL(*PMTRQS) PROMPT('Number of dots')
             PARM       KWD(BUFSIZE) TYPE(*UINT2) DFT(0) RANGE(0 65535) +
                          PMTCTL(*PMTRQS) +
                          PROMPT('UDP buffer size for EDNS')
             PARM       KWD(EDNS) TYPE(*UINT2) DFT(0) RANGE(0 255) +
                          PMTCTL(*PMTRQS) PROMPT('Set EDNS version')
             PARM       KWD(NOEDNS) TYPE(*CHAR) LEN(7) RSTD(*YES) +
                          DFT(*NO) SPCVAL((*NO ' ') (*YES '+noedns')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Clear EDNS version')
             PARM       KWD(BESTEFFORT) TYPE(*CHAR) LEN(13) RSTD(*YES) +
                          DFT(*NO) +
                          SPCVAL((*NO '+nobesteffort') (*YES '+besteffort')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Best effort display')
             PARM       KWD(DNSSEC) TYPE(*CHAR) LEN(9) RSTD(*YES) +
                          DFT(*NO) SPCVAL((*NO ' ') (*YES '+dnssec')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Request DNSSEC records')
             PARM       KWD(SIGCHASE) TYPE(*CHAR) LEN(11) RSTD(*YES) +
                          DFT(*NO) SPCVAL((*NO ' ') (*YES '+sigchase')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Chase DNSSEC chains')
             PARM       KWD(TRUSTEDKEY) TYPE(*PNAME) LEN(5000) +
                          DFT(*NONE) SPCVAL((*NONE ' ')) EXPR(*YES) +
                          PMTCTL(*PMTRQS) PROMPT('Trusted keys file')
             PARM       KWD(TOPDOWN) TYPE(*CHAR) LEN(10) RSTD(*YES) +
                          DFT(*NO) SPCVAL((*NO ' ') (*YES '+topdown')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('DNSSEC top down validation')
             PARM       KWD(EDNSIDRQS) TYPE(*CHAR) LEN(9) RSTD(*YES) +
                          DFT(*NO) SPCVAL((*NO ' ') (*YES '+nsid')) +
                          EXPR(*YES) PMTCTL(*PMTRQS) +
                          PROMPT('Include EDNS ID request')
             PARM       KWD(TOSTMF) TYPE(*PNAME) LEN(5000) DFT(*STDOUT) +
                          SPCVAL((*STDOUT ' ')) EXPR(*YES) +
                          PMTCTL(*PMTRQS) PROMPT('Output file')
