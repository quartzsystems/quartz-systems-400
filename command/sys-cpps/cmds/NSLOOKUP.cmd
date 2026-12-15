/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is */
/* licensed under the terms of the MIT license which can be found in the  */
/* root directory of this project.                                       */

/* NSLOOKUP: one lookup, or the interactive session, from the job. */
             CMD        PROMPT('Start NSLOOKUP Query') MAXPOS(2) +
                          PRDLIB(QDNS) MSGF(QTOBMSGF) +
                          HLPPNLGRP(QHTOBCMD) HLPID(STRDNSQRY)
             PARM       KWD(HOSTNAME) TYPE(*CHAR) LEN(255) DFT(*NONE) +
                          SPCVAL((*NONE ' ')) EXPR(*YES) +
                          PROMPT('Query name')
             PARM       KWD(DMNNAMSVR) TYPE(*CHAR) LEN(255) DFT(*CFG) +
                          EXPR(*YES) PROMPT('Domain name server')
