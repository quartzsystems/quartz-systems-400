// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

import com.ibm.as400.access.*;
import java.io.*;
import java.net.*;
import java.nio.file.*;
import java.sql.*;
import java.util.*;

/**
 * Read-only SNMP probe. Args: primary|pub400 OUTDIR. Only QTEMP is written
 * on the primary, nothing on pub400. On the wire it sends one SNMPv3
 * discovery request (no user, no community), which an agent answers with a
 * Report and never counts as an authentication failure. Command XML, message
 * text and file bytes go to OUTDIR (kept out of the tree); stdout holds IDs,
 * names and layouts only. Community names are never read.
 */
public final class SnmpProbe {
    static String host, user, pass;
    static Connection c;
    static Path out;
    static boolean pub;

    static void q(String title, String sql) {
        System.out.println("== " + title);
        try (Statement s = c.createStatement(); ResultSet r = s.executeQuery(sql)) {
            ResultSetMetaData m = r.getMetaData();
            StringBuilder h = new StringBuilder("   |");
            for (int i = 1; i <= m.getColumnCount(); i++) h.append(m.getColumnName(i)).append('|');
            System.out.println(h);
            int n = 0;
            while (r.next() && n < 3000) {
                StringBuilder b = new StringBuilder("   |");
                for (int i = 1; i <= m.getColumnCount(); i++) { String v = r.getString(i); b.append(v == null ? "-" : v.trim()).append('|'); }
                System.out.println(b);
                n++;
            }
            System.out.println("   rows=" + n);
        } catch (Exception e) { System.out.println("   ERR " + e.getMessage()); }
    }

    static void x(String sql) {
        try (Statement s = c.createStatement()) { s.execute(sql); } catch (Exception e) { System.out.println("   ERR(x) " + sql + " : " + e.getMessage()); }
    }

    static void cmd(String cl) {
        String esc = cl.replace("'", "''");
        x(String.format("CALL QSYS.QCMDEXC('%s', %015.5f)", esc, (double) cl.length()));
    }

    static void list(AS400 s, String path, int depth) {
        try {
            IFSFile f = new IFSFile(s, path);
            if (!f.exists()) { System.out.println("   " + path + " absent"); return; }
            System.out.println("   " + path + " len=" + f.length() + " ccsid=" + f.getCCSID() + " owner=" + f.getOwnerName() + " dir=" + f.isDirectory());
            if (!f.isDirectory() || depth == 0) return;
            String[] l = f.list();
            if (l != null) { Arrays.sort(l); for (String n : l) list(s, path + "/" + n, depth - 1); }
        } catch (Exception e) { System.out.println("   " + path + " ERR " + e); }
    }

    static void keep(AS400 s, String path) {
        try {
            IFSFile f = new IFSFile(s, path);
            if (!f.exists() || f.isDirectory()) return;
            byte[] b = new byte[(int) Math.min(f.length(), 1 << 20)];
            try (IFSFileInputStream in = new IFSFileInputStream(s, path)) {
                int n = 0, r;
                while (n < b.length && (r = in.read(b, n, b.length - n)) > 0) n += r;
                b = Arrays.copyOf(b, n);
            }
            Files.write(out.resolve(path.replace('/', '_') + ".bin"), b);
            System.out.println("   kept " + path + " " + b.length + " bytes");
        } catch (Exception e) { System.out.println("   keep " + path + " ERR " + e); }
    }

    /** SNMPv3 discovery: msgID 1, no user, reportable, noAuthNoPriv, an empty GetRequest. */
    static void discover() {
        byte[] pkt = hex(
            "303e020103" + "3011" + "020400003039" + "020300ffe3" + "040104" + "020103"
            + "0410" + "300e" + "0400" + "020100" + "020100" + "0400" + "0400" + "0400"
            + "3014" + "0400" + "0400" + "a00e" + "020400003039" + "020100" + "020100" + "3000");
        pkt[1] = (byte) (pkt.length - 2);
        System.out.println("== snmp v3 discovery to udp 161 (" + pkt.length + " bytes)");
        try (DatagramSocket d = new DatagramSocket()) {
            d.setSoTimeout(5000);
            d.send(new DatagramPacket(pkt, pkt.length, InetAddress.getByName(host), 161));
            byte[] buf = new byte[4096];
            DatagramPacket r = new DatagramPacket(buf, buf.length);
            d.receive(r);
            StringBuilder h = new StringBuilder();
            for (int i = 0; i < r.getLength(); i++) h.append(String.format("%02x", buf[i]));
            System.out.println("   answer " + r.getLength() + " bytes: " + h);
        } catch (Exception e) { System.out.println("   no answer: " + e); }
    }

    static byte[] hex(String s) {
        byte[] b = new byte[s.length() / 2];
        for (int i = 0; i < b.length; i++) b[i] = (byte) Integer.parseInt(s.substring(2 * i, 2 * i + 2), 16);
        return b;
    }

    public static void main(String[] a) throws Exception {
        pub = a[0].equals("pub400");
        out = Paths.get(a[1]);
        Files.createDirectories(out);
        host = System.getenv(pub ? "QS_PUB400_HOST" : "QS_ORACLE_HOST");
        user = System.getenv(pub ? "QS_PUB400_USER" : "QS_ORACLE_USER");
        pass = System.getenv(pub ? "QS_PUB400_PASS" : "QS_ORACLE_PASS");
        Class.forName("com.ibm.as400.access.AS400JDBCDriver");
        c = DriverManager.getConnection("jdbc:as400://" + host + ";naming=sql;prompt=false;errors=full", user, pass);
        AS400 s = new AS400(host, user, pass);

        q("release", "SELECT OS_VERSION, OS_RELEASE FROM SYSIBMADM.ENV_SYS_INFO");
        String like = "ODOBNM LIKE '%SNMP%' OR ODOBNM LIKE 'QTOS%' OR ODOBNM LIKE 'QTMS%' OR ODOBNM LIKE 'QATOS%' OR ODOBNM LIKE 'QTOM%' OR ODOBNM LIKE '%TRP%' OR ODOBNM LIKE '%MIB%' OR UPPER(ODOBTX) LIKE '%SNMP%' OR UPPER(ODOBTX) LIKE '%MIB%' OR UPPER(ODOBTX) LIKE '%TRAP%' OR UPPER(ODOBTX) LIKE '%COMMUNIT%'";
        if (!pub) {
            for (String lib : new String[] {"QSYS", "QUSRSYS", "QTCP", "QSYS2"}) {
                cmd("DSPOBJD OBJ(" + lib + "/*ALL) OBJTYPE(*ALL) OUTPUT(*OUTFILE) OUTFILE(QTEMP/O" + lib + ")");
                q(lib + " objects about SNMP", "SELECT ODLBNM, ODOBNM, ODOBTP, ODOBAT, ODOBTX FROM QTEMP.O" + lib + " WHERE " + like + " ORDER BY 3,2");
            }
            cmd("DSPOBJD OBJ(QSYS/*ALL) OBJTYPE(*CMD) OUTPUT(*OUTFILE) OUTFILE(QTEMP/SCMD)");
            q("QSYS commands", "SELECT ODOBNM, ODOBTX FROM QTEMP.SCMD WHERE ODOBNM LIKE '%SNMP%' OR ODOBNM LIKE '%TRP%' OR ODOBNM LIKE '%MIB%' OR UPPER(ODOBTX) LIKE '%SNMP%' OR UPPER(ODOBTX) LIKE '%TRAP%' OR UPPER(ODOBTX) LIKE '%COMMUNIT%' ORDER BY 1");
        } else {
            for (String lib : new String[] {"QSYS", "QUSRSYS"})
                q(lib + " objects about SNMP (7.5 service)", "SELECT OBJNAME, OBJTYPE, OBJATTRIBUTE, OBJTEXT FROM TABLE(QSYS2.OBJECT_STATISTICS('" + lib + "', '*ALL', '*ALLSIMPLE')) X WHERE OBJNAME LIKE '%SNMP%' OR OBJNAME LIKE 'QTOS%' OR OBJNAME LIKE 'QTMS%' OR OBJNAME LIKE 'QATOS%' OR OBJNAME LIKE 'QTOM%' OR OBJNAME LIKE '%TRP%' OR UPPER(OBJTEXT) LIKE '%SNMP%' OR UPPER(OBJTEXT) LIKE '%TRAP%' ORDER BY 2,1");
        }
        q("file layouts (QATOS*, QATMS*, *SNMP* in QSYS, QUSRSYS)", "SELECT SYSTEM_TABLE_SCHEMA, SYSTEM_TABLE_NAME, SYSTEM_COLUMN_NAME, ORDINAL_POSITION, DATA_TYPE, LENGTH, NUMERIC_SCALE, COLUMN_TEXT FROM QSYS2.SYSCOLUMNS WHERE SYSTEM_TABLE_SCHEMA IN ('QSYS','QUSRSYS') AND (SYSTEM_TABLE_NAME LIKE 'QATOS%' OR SYSTEM_TABLE_NAME LIKE 'QATMS%' OR SYSTEM_TABLE_NAME LIKE '%SNMP%' OR SYSTEM_TABLE_NAME LIKE 'QATOM%') ORDER BY 1,2,4");
        q("record counts", "SELECT TABLE_SCHEMA, SYSTEM_TABLE_NAME, SYSTEM_TABLE_MEMBER, NUMBER_ROWS FROM QSYS2.SYSPARTITIONSTAT WHERE TABLE_SCHEMA IN ('QSYS','QUSRSYS') AND (SYSTEM_TABLE_NAME LIKE 'QATOS%' OR SYSTEM_TABLE_NAME LIKE 'QATMS%' OR SYSTEM_TABLE_NAME LIKE '%SNMP%')");
        q("software products (SNMP)", "SELECT PRODUCT_ID, PRODUCT_OPTION, RELEASE_LEVEL, TEXT_DESCRIPTION FROM QSYS2.SOFTWARE_PRODUCT_INFO WHERE UPPER(TEXT_DESCRIPTION) LIKE '%SNMP%' OR UPPER(TEXT_DESCRIPTION) LIKE '%TCP/IP%'");
        q("QSYSINC members", "SELECT TABLE_NAME, SYSTEM_TABLE_MEMBER FROM QSYS2.SYSPARTITIONSTAT WHERE TABLE_SCHEMA='QSYSINC' AND (SYSTEM_TABLE_MEMBER LIKE '%SNMP%' OR SYSTEM_TABLE_MEMBER LIKE 'QTOS%' OR SYSTEM_TABLE_MEMBER LIKE 'QTOM%' OR SYSTEM_TABLE_MEMBER LIKE '%MIB%' OR SYSTEM_TABLE_MEMBER LIKE '%DPI%' OR SYSTEM_TABLE_MEMBER LIKE 'QZCA%') ORDER BY 1,2");
        q("routines", "SELECT ROUTINE_SCHEMA, ROUTINE_NAME, ROUTINE_TYPE FROM QSYS2.SYSROUTINES WHERE ROUTINE_NAME LIKE '%SNMP%' OR ROUTINE_NAME LIKE '%TRAP%' ORDER BY 1,2");
        q("views", "SELECT TABLE_SCHEMA, TABLE_NAME, TABLE_TYPE FROM QSYS2.SYSTABLES WHERE TABLE_SCHEMA IN ('QSYS2','SYSTOOLS','SYSIBMADM') AND (TABLE_NAME LIKE '%SNMP%' OR TABLE_NAME LIKE 'NETSTAT%')");
        q("exit points", "SELECT EXIT_POINT_NAME, EXIT_POINT_FORMAT FROM QSYS2.EXIT_POINT_INFO WHERE EXIT_POINT_NAME LIKE '%SNMP%' OR EXIT_POINT_NAME LIKE '%ZCA%' OR EXIT_POINT_NAME LIKE '%QTOS%'");
        q("function usage", "SELECT FUNCTION_ID, FUNCTION_NAME FROM QSYS2.FUNCTION_INFO WHERE FUNCTION_ID LIKE '%SNMP%' OR FUNCTION_ID LIKE '%QTOS%'");
        q("tcpip servers (7.3+)", "SELECT * FROM QSYS2.TCPIP_SERVER_INFO WHERE SERVER_NAME LIKE '%SNMP%'");
        q("netstat udp 161, 162", "SELECT * FROM QSYS2.NETSTAT_INFO WHERE LOCAL_PORT IN (161, 162, 199, 1161)");
        q("service program exports (QTOS*, QTOM*, QZCA*)", "SELECT PROGRAM_LIBRARY, PROGRAM_NAME, SYMBOL_NAME, SYMBOL_USAGE FROM QSYS2.PROGRAM_EXPORT_IMPORT_INFO WHERE PROGRAM_LIBRARY='QSYS' AND (PROGRAM_NAME LIKE 'QTOS%' OR PROGRAM_NAME LIKE 'QTOM%' OR PROGRAM_NAME LIKE 'QZCA%' OR PROGRAM_NAME LIKE '%SNMP%') ORDER BY 2,3");
        q("messages about SNMP (7.3+ service)", "SELECT MESSAGE_FILE, MESSAGE_ID, SEVERITY FROM QSYS2.MESSAGE_FILE_DATA WHERE MESSAGE_FILE_LIBRARY='QSYS' AND (UPPER(MESSAGE_TEXT) LIKE '%SNMP%' OR UPPER(MESSAGE_TEXT) LIKE '%COMMUNITY%' OR UPPER(MESSAGE_TEXT) LIKE '%TRAP%' OR UPPER(MESSAGE_TEXT) LIKE '%MIB%' OR UPPER(MESSAGE_TEXT) LIKE '%SUBAGENT%') ORDER BY 1,2");
        q("system values for SNMP", "SELECT SYSTEM_VALUE_NAME, CURRENT_CHARACTER_VALUE, CURRENT_NUMERIC_VALUE FROM QSYS2.SYSTEM_VALUE_INFO WHERE SYSTEM_VALUE_NAME IN ('QSRLNBR','QMODEL','QPRCFEAT','QSYSNAME')");
        q("network attributes", "SELECT * FROM QSYS2.SYSTEM_STATUS_INFO FETCH FIRST 1 ROW ONLY");
        q("users QTCP, QSNMP*", "SELECT AUTHORIZATION_NAME, STATUS, USER_ID_NUMBER, SPECIAL_AUTHORITIES, JOB_DESCRIPTION_NAME FROM QSYS2.USER_INFO WHERE AUTHORIZATION_NAME IN ('QTCP','QSNMP','QSNMPSA','QSYS')");
        q("autostart jobs QSYSWRK", "SELECT * FROM QSYS2.AUTOSTART_JOB_INFO WHERE SUBSYSTEM_DESCRIPTION='QSYSWRK'");

        System.out.println("== commands (XML in OUTDIR)");
        for (String n : new String[] {"CFGTCPSNMP", "CHGSNMPA", "ADDCOMSNMP", "CHGCOMSNMP", "RMVCOMSNMP", "WRKCOMSNMP", "DSPSNMPA", "RTVSNMPA", "ADDTRPMGR", "SNDSNMPTRP", "STRSNMP", "ENDSNMP", "ADDSNMPMGR", "CFGTCPAPP", "STRTCPSVR", "ENDTCPSVR", "CHGTCPSVR", "WRKTCPSVR", "NETSTAT", "WRKTCPSTS", "ADDMIBOBJ", "CFGSNMPMGR"}) {
            try {
                com.ibm.as400.access.Command cm = new com.ibm.as400.access.Command(s, "/QSYS.LIB/" + n + ".CMD");
                String xml = cm.getXML();
                Files.writeString(out.resolve(n + ".xml"), xml);
                System.out.println("   " + n + " ok len=" + xml.length() + " cpp=" + cm.getCommandProcessingProgram());
            } catch (Exception e) { System.out.println("   " + n + " ERR " + e.getMessage()); }
        }

        System.out.println("== jobs");
        for (String pat : new String[] {"QTMSNMP*", "QSNMP*", "QTOS*", "QTMSN*", "QZCA*"}) {
            try {
                JobList jl = new JobList(s);
                jl.addJobSelectionCriteria(JobList.SELECTION_JOB_NAME, pat);
                Enumeration<?> en = jl.getJobs();
                while (en.hasMoreElements()) { Job j = (Job) en.nextElement(); System.out.println("   " + j.getUser() + "/" + j.getName() + " " + j.getStatus() + " sbs=" + j.getSubsystem() + " type=" + j.getType() + j.getSubtype() + " jobd=" + j.getJobDescription()); }
            } catch (Exception e) { System.out.println("   " + pat + " ERR " + e); }
        }

        System.out.println("== files");
        for (String p : new String[] {"/QIBM/ProdData/OS400/SNMP", "/QIBM/UserData/OS400/SNMP", "/QIBM/ProdData/SNMP", "/QIBM/ProdData/OS400/MIBS", "/QIBM/ProdData/OS400/TCPIP", "/QIBM/UserData/OS400/TCPIP", "/QIBM/ProdData/Mibs", "/QIBM/ProdData/MIBS"}) list(s, p, 3);
        for (String p : new String[] {"/QIBM/UserData/OS400/SNMP/snmpd.conf", "/QIBM/UserData/OS400/SNMP/SNMPD.CONF", "/QIBM/ProdData/OS400/SNMP/snmpd.conf"}) keep(s, p);
        if (!pub) discover();
        s.disconnectAllServices();
        c.close();
    }
}
