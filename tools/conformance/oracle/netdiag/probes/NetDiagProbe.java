// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

import com.ibm.as400.access.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.sql.*;
import java.util.*;

/**
 * Read-only probe of the network diagnostic commands. Args: primary|pub400
 * XMLDIR PRIVDIR. Only QTEMP is written. Nothing runs: no trace starts, no
 * query goes out. Command XML goes to XMLDIR (oracle data, kept in the
 * tree); help text, message text and header source go to PRIVDIR (read
 * only, kept out of the tree); stdout holds names, IDs and layouts.
 */
public final class NetDiagProbe {
    static Connection c;
    static AS400 s;
    static boolean pub;
    static Path priv;

    static final String[] CMDS = {
        "NSLOOKUP", "STRDNSQRY", "DIG", "STRDIGQRY", "HOST", "STRHOSTQRY", "NSUPDATE", "RUNDNSUPD",
        "WRKTCPSTS", "NETSTAT", "TRCCNN", "TRCTCPAPP", "DMPCMNTRC", "VFYTCPCNN", "PING", "TRCTCPRTE",
        "TRACEROUTE", "STRCMNTRC", "ENDCMNTRC", "PRTCMNTRC", "DLTCMNTRC", "CHKCMNTRC", "TRCINT",
        "ARPING", "NDPING", "CHKDNSCFG", "CHKDNSZNE", "STRDNSUPD", "NSUPD", "DNSLOOKUP", "WRKDNSSTS",
    };

    static void pause() {
        if (!pub) return;
        try { Thread.sleep(2500); } catch (InterruptedException e) { Thread.currentThread().interrupt(); }
    }

    static void q(String title, String sql) {
        System.out.println("== " + title);
        System.out.println("-- " + sql);
        try (Statement st = c.createStatement(); ResultSet r = st.executeQuery(sql)) {
            ResultSetMetaData m = r.getMetaData();
            StringBuilder h = new StringBuilder();
            for (int i = 1; i <= m.getColumnCount(); i++) h.append(i > 1 ? "|" : "").append(m.getColumnName(i));
            System.out.println(h);
            int n = 0;
            while (r.next() && n < 6000) {
                StringBuilder b = new StringBuilder();
                for (int i = 1; i <= m.getColumnCount(); i++) {
                    String v = r.getString(i);
                    b.append(i > 1 ? "|" : "").append(v == null ? "-" : v.trim());
                }
                System.out.println(b);
                n++;
            }
            System.out.println("rows=" + n);
        } catch (Exception e) { System.out.println("ERR " + e.getMessage()); }
        pause();
    }

    /** A query whose rows go to PRIVDIR only (they hold IBM text). */
    static void qpriv(String file, String sql) {
        try (Statement st = c.createStatement(); ResultSet r = st.executeQuery(sql)) {
            ResultSetMetaData m = r.getMetaData();
            StringBuilder all = new StringBuilder("-- " + sql + "\n");
            int n = 0;
            while (r.next()) {
                for (int i = 1; i <= m.getColumnCount(); i++) {
                    String v = r.getString(i);
                    all.append(i > 1 ? "|" : "").append(v == null ? "-" : v.replaceAll("\\s+$", ""));
                }
                all.append('\n');
                n++;
            }
            Files.writeString(priv.resolve(file), all.toString());
            System.out.println("== private " + file + " rows=" + n);
        } catch (Exception e) { System.out.println("== private " + file + " ERR " + e.getMessage()); }
        pause();
    }

    static void x(String sql) {
        try (Statement st = c.createStatement()) { st.execute(sql); } catch (Exception e) { System.out.println("ERR(x) " + e.getMessage()); }
    }

    static void cmd(String cl) {
        x(String.format("CALL QSYS.QCMDEXC('%s', %015.5f)", cl.replace("'", "''"), (double) cl.length()));
    }

    static String str(byte[] b, int at, int len) {
        try { return ((String) new AS400Text(len, s).toObject(b, at)).trim(); } catch (Exception e) { return "?"; }
    }

    static int bin(byte[] b, int at) { return new AS400Bin4().toInt(b, at); }

    /** QCDRCMDI CMDI0100: processing program (or proxy target), help, message files, proxy flag. */
    static void cmdi(String lib, String name) {
        ProgramParameter[] p = {
            new ProgramParameter(4096),
            new ProgramParameter(new AS400Bin4().toBytes(4096)),
            new ProgramParameter(new AS400Text(8, s).toBytes("CMDI0100")),
            new ProgramParameter(new AS400Text(20, s).toBytes(String.format("%-10s%-10s", name, lib))),
            new ProgramParameter(new AS400Bin4().toBytes(0), 8),
        };
        try {
            ProgramCall pc = new ProgramCall(s, "/QSYS.LIB/QCDRCMDI.PGM", p);
            if (!pc.run()) {
                StringBuilder e = new StringBuilder();
                for (AS400Message m : pc.getMessageList()) e.append(m.getID()).append(' ');
                System.out.println("CMDI " + lib + "/" + name + " ERR " + e.toString().trim());
                return;
            }
            byte[] r = p[0].getOutputData();
            int ret = bin(r, 0);
            StringBuilder o = new StringBuilder("CMDI " + lib + "/" + name);
            o.append(" ret=").append(ret);
            o.append(" cpp=").append(str(r, 38, 10)).append('/').append(str(r, 28, 10));
            o.append(" vcp=").append(str(r, 88, 10)).append('/').append(str(r, 78, 10));
            o.append(" mode=").append(str(r, 98, 10));
            o.append(" allow=").append(str(r, 108, 15));
            o.append(" ltdusr=").append(str(r, 123, 1));
            o.append(" maxpos=").append(bin(r, 124));
            o.append(" pmtmsgf=").append(str(r, 138, 10)).append('/').append(str(r, 128, 10));
            o.append(" msgf=").append(str(r, 158, 10)).append('/').append(str(r, 148, 10));
            o.append(" hlppnlgrp=").append(str(r, 178, 10)).append('/').append(str(r, 168, 10));
            o.append(" hlpid=").append(str(r, 188, 10));
            o.append(" curlib=").append(str(r, 218, 10));
            o.append(" prdlib=").append(str(r, 228, 10));
            o.append(" pop=").append(str(r, 248, 10)).append('/').append(str(r, 238, 10));
            o.append(" tgtrls=").append(str(r, 258, 6));
            o.append(" states=").append(str(r, 314, 2)).append(',').append(str(r, 316, 2)).append(',').append(str(r, 318, 2));
            if (ret >= 336) {
                o.append(" gui=").append(str(r, 332, 1));
                o.append(" threadsafe=").append(str(r, 333, 1));
                o.append(" mtjobact=").append(str(r, 334, 1));
                o.append(" proxy=").append(str(r, 335, 1));
            }
            System.out.println(o);
            Files.writeString(priv.resolve("cmdi-" + name + ".txt"), str(r, 264, 50) + "\n");
        } catch (Exception e) { System.out.println("CMDI " + lib + "/" + name + " ERR " + e); }
    }

    public static void main(String[] a) throws Exception {
        pub = a[0].equals("pub400");
        Path xml = Paths.get(a[1]);
        priv = Paths.get(a[2]);
        Files.createDirectories(xml);
        Files.createDirectories(priv);
        String host = System.getenv(pub ? "QS_PUB400_HOST" : "QS_ORACLE_HOST");
        String user = System.getenv(pub ? "QS_PUB400_USER" : "QS_ORACLE_USER");
        String pass = System.getenv(pub ? "QS_PUB400_PASS" : "QS_ORACLE_PASS");
        Class.forName("com.ibm.as400.access.AS400JDBCDriver");
        c = DriverManager.getConnection("jdbc:as400://" + host + ";naming=sql;prompt=false;errors=full", user, pass);
        s = new AS400(host, user, pass);
        s.setGuiAvailable(false);

        q("release", "SELECT OS_VERSION, OS_RELEASE FROM SYSIBMADM.ENV_SYS_INFO");

        // Where each command lives (every library the profile can see).
        String in = "'" + String.join("','", CMDS) + "'";
        if (!pub) {
            boolean first = true;
            for (String n : CMDS) {
                cmd("DSPOBJD OBJ(*ALL/" + n + ") OBJTYPE(*CMD) OUTPUT(*OUTFILE) OUTFILE(QTEMP/NDCMD) OUTMBR(*FIRST " + (first ? "*REPLACE" : "*ADD") + ")");
                first = false;
            }
            q("commands by library", "SELECT ODLBNM, ODOBNM, ODOBAT FROM QTEMP.NDCMD ORDER BY 2, 1");
            cmd("DSPOBJD OBJ(QSYS/*ALL) OBJTYPE(*CMD) OUTPUT(*OUTFILE) OUTFILE(QTEMP/NDALL)");
            q("QSYS commands like the diagnostic names", "SELECT ODOBNM FROM QTEMP.NDALL WHERE ODOBNM LIKE '%DNS%' OR ODOBNM LIKE '%DIG%' OR ODOBNM LIKE '%HOST%' OR ODOBNM LIKE '%LOOKUP%' OR ODOBNM LIKE '%TRC%' OR ODOBNM LIKE '%TCPSTS%' OR ODOBNM LIKE '%PING%' OR ODOBNM LIKE '%ARP%' OR ODOBNM LIKE '%NETSTAT%' OR ODOBNM LIKE '%ROUTE%' OR ODOBNM LIKE '%CMNTRC%' OR ODOBNM LIKE '%NSUP%' ORDER BY 1");
            boolean f2 = true;
            for (String n : CMDS) {
                cmd("DSPOBJAUT OBJ(QSYS/" + n + ") OBJTYPE(*CMD) OUTPUT(*OUTFILE) OUTFILE(QTEMP/NDAUT) OUTMBR(*FIRST " + (f2 ? "*REPLACE" : "*ADD") + ")");
                f2 = false;
            }
            q("command authorities", "SELECT * FROM QTEMP.NDAUT");
        } else {
            q("commands by library (QSYS, QDNS, QSYS2, QTCP)", "SELECT OBJLIB, OBJNAME, OBJATTRIBUTE FROM TABLE(QSYS2.OBJECT_STATISTICS('QSYS', '*CMD', '*ALLSIMPLE')) X WHERE OBJNAME IN (" + in + ") ORDER BY 2");
            q("QDNS commands", "SELECT OBJLIB, OBJNAME FROM TABLE(QSYS2.OBJECT_STATISTICS('QDNS', '*CMD', '*ALLSIMPLE')) X ORDER BY 2");
            q("QSYS commands like the diagnostic names", "SELECT OBJNAME FROM TABLE(QSYS2.OBJECT_STATISTICS('QSYS', '*CMD', '*ALLSIMPLE')) X WHERE OBJNAME LIKE '%DNS%' OR OBJNAME LIKE '%DIG%' OR OBJNAME LIKE '%HOST%' OR OBJNAME LIKE '%LOOKUP%' OR OBJNAME LIKE '%TRC%' OR OBJNAME LIKE '%TCPSTS%' OR OBJNAME LIKE '%PING%' OR OBJNAME LIKE '%ARP%' OR OBJNAME LIKE '%NETSTAT%' OR OBJNAME LIKE '%ROUTE%' OR OBJNAME LIKE '%CMNTRC%' OR OBJNAME LIKE '%NSUP%' ORDER BY 1");
            q("command authorities", "SELECT SYSTEM_OBJECT_NAME, AUTHORIZATION_NAME, OBJECT_AUTHORITY, AUTHORIZATION_LIST FROM QSYS2.OBJECT_PRIVILEGES WHERE SYSTEM_OBJECT_SCHEMA = 'QSYS' AND OBJECT_TYPE = '*CMD' AND SYSTEM_OBJECT_NAME IN (" + in + ") ORDER BY 1, 2");
            q("command info (proxy)", "SELECT COMMAND_LIBRARY, COMMAND_NAME, PROXY_COMMAND, PROXY_TARGET_COMMAND_LIBRARY, PROXY_TARGET_COMMAND, COMMAND_PROCESSING_PROGRAM_LIBRARY, COMMAND_PROCESSING_PROGRAM, HELP_PANEL_GROUP_LIBRARY, HELP_PANEL_GROUP, MESSAGE_FILE_LIBRARY, MESSAGE_FILE, PRODUCT_LIBRARY, THREADSAFE, WHERE_ALLOWED_TO_RUN FROM QSYS2.COMMAND_INFO WHERE COMMAND_LIBRARY = 'QSYS' AND COMMAND_NAME IN (" + in + ") ORDER BY 2");
        }

        // Each command's information and definition.
        System.out.println("== command information and definitions");
        for (String n : CMDS) {
            cmdi("QSYS", n);
            pause();
            try {
                com.ibm.as400.access.Command cm = new com.ibm.as400.access.Command(s, "/QSYS.LIB/" + n + ".CMD");
                String x = cm.getXML();
                Files.writeString(xml.resolve(n + ".xml"), x);
                System.out.println("XML " + n + " ok len=" + x.length());
            } catch (Exception e) { System.out.println("XML " + n + " ERR " + e.getMessage()); }
            pause();
        }

        // SQL services near the diagnostic tools.
        String like = "ROUTINE_NAME LIKE '%DNS%' OR ROUTINE_NAME LIKE '%PING%' OR ROUTINE_NAME LIKE '%ARP%' OR ROUTINE_NAME LIKE '%NETSTAT%' OR ROUTINE_NAME LIKE '%TRACE%' OR ROUTINE_NAME LIKE '%LOOKUP%' OR ROUTINE_NAME LIKE '%HOST%' OR ROUTINE_NAME LIKE '%NEIGHBOR%' OR ROUTINE_NAME LIKE '%TCPIP%' OR ROUTINE_NAME LIKE '%CONNECTION%' OR ROUTINE_NAME LIKE '%ROUTE%' OR ROUTINE_NAME LIKE '%CMNTRC%' OR ROUTINE_NAME LIKE '%COMM%TRACE%'";
        q("routines", "SELECT ROUTINE_SCHEMA, ROUTINE_NAME, SPECIFIC_NAME, ROUTINE_TYPE, FUNCTION_TYPE, EXTERNAL_NAME FROM QSYS2.SYSROUTINES WHERE ROUTINE_SCHEMA IN ('QSYS2', 'SYSTOOLS', 'SYSIBMADM', 'SYSIBM') AND (" + like + ") ORDER BY 1, 2");
        q("routine parameters and result columns", "SELECT P.SPECIFIC_SCHEMA, P.SPECIFIC_NAME, P.ORDINAL_POSITION, P.ROW_TYPE, P.PARAMETER_MODE, P.PARAMETER_NAME, P.DATA_TYPE, P.CHARACTER_MAXIMUM_LENGTH, P.NUMERIC_PRECISION, P.NUMERIC_SCALE, P.IS_NULLABLE FROM QSYS2.SYSPARMS P JOIN QSYS2.SYSROUTINES R ON R.SPECIFIC_SCHEMA = P.SPECIFIC_SCHEMA AND R.SPECIFIC_NAME = P.SPECIFIC_NAME WHERE R.ROUTINE_SCHEMA IN ('QSYS2', 'SYSTOOLS', 'SYSIBMADM', 'SYSIBM') AND (" + like.replace("ROUTINE_NAME", "R.ROUTINE_NAME") + ") ORDER BY 1, 2, 4, 3");
        q("views", "SELECT TABLE_SCHEMA, TABLE_NAME, SYSTEM_TABLE_NAME, TABLE_TYPE FROM QSYS2.SYSTABLES WHERE TABLE_SCHEMA IN ('QSYS2', 'SYSTOOLS', 'SYSIBMADM') AND (" + like.replace("ROUTINE_NAME", "TABLE_NAME") + ") ORDER BY 1, 2");

        // QSYSINC: the members around the TCP/IP status APIs, and QtocLstPhyIfcARPTbl.
        q("QSYSINC members (QTOC*, QTOB*)", "SELECT SYSTEM_TABLE_NAME, SYSTEM_TABLE_MEMBER FROM QSYS2.SYSPARTITIONSTAT WHERE TABLE_SCHEMA = 'QSYSINC' AND (SYSTEM_TABLE_MEMBER LIKE 'QTOC%' OR SYSTEM_TABLE_MEMBER LIKE 'QTOB%') ORDER BY 1, 2");
        x("DROP ALIAS QTEMP.NDSRC");
        x("CREATE ALIAS QTEMP.NDSRC FOR QSYSINC.H (QTOCNETSTS)");
        qpriv("qsysinc-h-qtocnetsts.txt", "SELECT SRCDTA FROM QTEMP.NDSRC");
        x("DROP ALIAS QTEMP.NDSRC");
        if (pub) {
            q("QTOCNETSTS exports", "SELECT PROGRAM_LIBRARY, PROGRAM_NAME, SYMBOL_NAME, SYMBOL_USAGE FROM QSYS2.PROGRAM_EXPORT_IMPORT_INFO WHERE PROGRAM_LIBRARY = 'QSYS' AND PROGRAM_NAME = 'QTOCNETSTS' ORDER BY 3");
        }
        if (!pub) {
            cmd("DSPOBJD OBJ(QSYS/QTOC*) OBJTYPE(*SRVPGM *PGM) OUTPUT(*OUTFILE) OUTFILE(QTEMP/NDTOC)");
            q("QSYS QTOC* programs", "SELECT ODOBNM, ODOBTP, ODOBAT FROM QTEMP.NDTOC ORDER BY 1");
        }

        // Messages: IDs, severities and substitution layouts. Text only to PRIVDIR.
        if (pub) {
            q("message files of the diagnostic commands", "SELECT OBJLIB, OBJNAME FROM TABLE(QSYS2.OBJECT_STATISTICS('*ALL', '*MSGF', 'QTOBMSGF')) X UNION ALL SELECT OBJLIB, OBJNAME FROM TABLE(QSYS2.OBJECT_STATISTICS('QSYS', '*MSGF', 'QTCPMSG')) Y");
            q("QSYS/QTCPMSG ids", "SELECT MESSAGE_ID, SEVERITY, MESSAGE_DATA_COUNT, MESSAGE_DATA FROM QSYS2.MESSAGE_FILE_DATA WHERE MESSAGE_FILE_LIBRARY = 'QSYS' AND MESSAGE_FILE = 'QTCPMSG' AND (MESSAGE_ID LIKE 'TCP3%' OR MESSAGE_ID LIKE 'TCP8%' OR MESSAGE_ID LIKE 'TCP7%' OR MESSAGE_ID LIKE 'TCP2%' OR MESSAGE_ID LIKE 'TCPD%' OR MESSAGE_ID LIKE 'TCP9%') ORDER BY 1");
            q("QTOBMSGF ids", "SELECT MESSAGE_FILE_LIBRARY, MESSAGE_ID, SEVERITY, MESSAGE_DATA_COUNT, MESSAGE_DATA FROM QSYS2.MESSAGE_FILE_DATA WHERE MESSAGE_FILE = 'QTOBMSGF' ORDER BY 2");
            q("DNS* ids in QSYS message files", "SELECT MESSAGE_FILE, MESSAGE_ID, SEVERITY, MESSAGE_DATA_COUNT, MESSAGE_DATA FROM QSYS2.MESSAGE_FILE_DATA WHERE MESSAGE_FILE_LIBRARY = 'QSYS' AND MESSAGE_ID LIKE 'DNS%' ORDER BY 1, 2");
            qpriv("msgtext-qtcpmsg.txt", "SELECT MESSAGE_ID, SEVERITY, MESSAGE_TEXT FROM QSYS2.MESSAGE_FILE_DATA WHERE MESSAGE_FILE_LIBRARY = 'QSYS' AND MESSAGE_FILE = 'QTCPMSG' ORDER BY 1");
            qpriv("msgtext-qtobmsgf.txt", "SELECT MESSAGE_ID, SEVERITY, MESSAGE_TEXT FROM QSYS2.MESSAGE_FILE_DATA WHERE MESSAGE_FILE = 'QTOBMSGF' ORDER BY 1");
            q("function usage near traces", "SELECT FUNCTION_ID, FUNCTION_CATEGORY, DEFAULT_USAGE, ALLOBJ_INDICATOR FROM QSYS2.FUNCTION_INFO WHERE FUNCTION_ID LIKE '%TRACE%' OR FUNCTION_ID LIKE '%TRC%' OR FUNCTION_ID LIKE '%SERVICE%' OR FUNCTION_ID LIKE '%QTOC%' OR FUNCTION_ID LIKE '%DNS%' ORDER BY 1");
            qpriv("function-usage-names.txt", "SELECT FUNCTION_ID, FUNCTION_NAME FROM QSYS2.FUNCTION_INFO WHERE FUNCTION_ID LIKE '%TRACE%' OR FUNCTION_ID LIKE '%TRC%' OR FUNCTION_ID LIKE '%SERVICE%' OR FUNCTION_ID LIKE '%QTOC%' ORDER BY 1");
        }
        // The service-tools audit entry (ST): its outfile layout names the action codes.
        q("audit ST layout", "SELECT SYSTEM_TABLE_NAME, SYSTEM_COLUMN_NAME, ORDINAL_POSITION, DATA_TYPE, LENGTH FROM QSYS2.SYSCOLUMNS WHERE SYSTEM_TABLE_SCHEMA = 'QSYS' AND SYSTEM_TABLE_NAME IN ('QASYSTJE', 'QASYSTJ4', 'QASYSTJ5') ORDER BY 1, 3");
        qpriv("audit-st-coltext.txt", "SELECT SYSTEM_TABLE_NAME, SYSTEM_COLUMN_NAME, COLUMN_TEXT FROM QSYS2.SYSCOLUMNS WHERE SYSTEM_TABLE_SCHEMA = 'QSYS' AND SYSTEM_TABLE_NAME IN ('QASYSTJE', 'QASYSTJ4', 'QASYSTJ5') ORDER BY 1, 2");

        s.disconnectAllServices();
        c.close();
    }
}
