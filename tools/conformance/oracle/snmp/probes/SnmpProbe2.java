// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

import com.ibm.as400.access.*;
import java.nio.file.*;
import java.sql.*;
import java.util.*;
import java.util.regex.*;

/**
 * Second read-only SNMP probe. Args: primary|pub400 OUTDIR. Writes only QTEMP.
 * The rest of the command definitions, the TCP4xxx message formats, the shape
 * of QATOSCFG's records (types, key lengths, data bytes; the key text, which
 * holds community names, is never printed), QANMMIB's members (to OUTDIR,
 * outside the tree) and the function names in QSYSINC/H's SNMP members.
 */
public final class SnmpProbe2 {
    static Connection c;
    static Path out;

    static void q(String title, String sql) {
        System.out.println("== " + title);
        try (Statement s = c.createStatement(); ResultSet r = s.executeQuery(sql)) {
            ResultSetMetaData m = r.getMetaData();
            int n = 0;
            while (r.next() && n < 5000) {
                StringBuilder b = new StringBuilder("   |");
                for (int i = 1; i <= m.getColumnCount(); i++) { String v = r.getString(i); b.append(v == null ? "-" : v.trim()).append('|'); }
                System.out.println(b);
                n++;
            }
            System.out.println("   rows=" + n);
        } catch (Exception e) { System.out.println("   ERR " + e.getMessage().split("Cause")[0]); }
    }

    static void x(String sql) {
        try (Statement s = c.createStatement()) { s.execute(sql); } catch (Exception e) { System.out.println("   ERR(x) " + e.getMessage().split("Cause")[0]); }
    }

    static void cmd(String cl) {
        x(String.format("CALL QSYS.QCMDEXC('%s', %015.5f)", cl.replace("'", "''"), (double) cl.length()));
    }

    static String hex(byte[] b) {
        StringBuilder h = new StringBuilder();
        for (byte x : b) h.append(String.format("%02x", x));
        return h.toString();
    }

    static List<String> source(String member, String file) {
        List<String> l = new ArrayList<>();
        x("DROP ALIAS QTEMP.SRCA");
        x("CREATE ALIAS QTEMP.SRCA FOR " + file + " (" + member + ")");
        try (Statement s = c.createStatement(); ResultSet r = s.executeQuery("SELECT SRCDTA FROM QTEMP.SRCA ORDER BY SRCSEQ")) {
            while (r.next()) l.add(r.getString(1));
        } catch (Exception e) { System.out.println("   " + member + " ERR " + e.getMessage().split("Cause")[0]); }
        return l;
    }

    public static void main(String[] a) throws Exception {
        boolean pub = a[0].equals("pub400");
        out = Paths.get(a[1]);
        Files.createDirectories(out);
        String host = System.getenv(pub ? "QS_PUB400_HOST" : "QS_ORACLE_HOST");
        String user = System.getenv(pub ? "QS_PUB400_USER" : "QS_ORACLE_USER");
        String pass = System.getenv(pub ? "QS_PUB400_PASS" : "QS_ORACLE_PASS");
        Class.forName("com.ibm.as400.access.AS400JDBCDriver");
        c = DriverManager.getConnection("jdbc:as400://" + host + ";naming=sql;prompt=false;errors=full", user, pass);
        AS400 s = new AS400(host, user, pass);

        System.out.println("== commands (XML in OUTDIR)");
        for (String n : new String[] {"ADDUSRSNMP", "CHGUSRSNMP", "RMVUSRSNMP", "ADDVACSNMP", "CHGVACSNMP", "RMVVACSNMP", "STRTRPMGR", "ENDTRPMGR"}) {
            try {
                com.ibm.as400.access.Command cm = new com.ibm.as400.access.Command(s, "/QSYS.LIB/" + n + ".CMD");
                String xml = cm.getXML();
                Files.writeString(out.resolve(n + ".xml"), xml);
                System.out.println("   " + n + " ok len=" + xml.length() + " cpp=" + cm.getCommandProcessingProgram());
            } catch (Exception e) { System.out.println("   " + n + " ERR " + e.getMessage()); }
        }

        System.out.println("== QATOSCFG records (type, key length, data hex)");
        try (Statement st = c.createStatement(); ResultSet r = st.executeQuery("SELECT SNMPTYPE, LENGTH(RTRIM(SNMPKEY1)), CAST(SNMPDATA AS CHAR(33) CCSID 65535) FROM QUSRSYS.QATOSCFG")) {
            while (r.next()) System.out.println("   type=" + r.getString(1) + " keylen=" + r.getInt(2) + " data=" + hex(r.getBytes(3)));
        } catch (Exception e) { System.out.println("   ERR " + e.getMessage().split("Cause")[0]); }

        if (!pub) {
            System.out.println("== TCP4xxx formats (QMHRTVM RTVM0400 over QTCPMSG)");
            AS400Bin4 b4 = new AS400Bin4();
            AS400Text t7 = new AS400Text(7, s), t10 = new AS400Text(10, s), t20 = new AS400Text(20, s);
            List<String> ids = new ArrayList<>();
            for (int i = 0x4000; i <= 0x40ff; i++) ids.add(String.format("TCP%04X", i));
            for (String id : new String[] {"TCP1500", "TCP54A4", "TCP6538", "TCP8478", "TCP8479", "TCP847C", "TCP847D"}) ids.add(id);
            for (String id : ids) {
                ProgramParameter[] p = new ProgramParameter[] {
                    new ProgramParameter(8192), new ProgramParameter(b4.toBytes(8192)),
                    new ProgramParameter(new AS400Text(8, s).toBytes("RTVM0400")), new ProgramParameter(t7.toBytes(id)),
                    new ProgramParameter(t20.toBytes("QTCPMSG   *LIBL     ")), new ProgramParameter(new byte[1]),
                    new ProgramParameter(b4.toBytes(0)), new ProgramParameter(t10.toBytes("*NO")),
                    new ProgramParameter(t10.toBytes("*NO")), new ProgramParameter(new byte[16]),
                };
                ProgramCall pc = new ProgramCall(s, "/QSYS.LIB/QMHRTVM.PGM", p);
                if (!pc.run()) continue;
                byte[] r = p[0].getOutputData();
                if ((Integer) b4.toObject(r, 4) < 100) continue;
                int sev = (Integer) b4.toObject(r, 8);
                int n = (Integer) b4.toObject(r, 36);
                int off = (Integer) b4.toObject(r, 88);
                int el = (Integer) b4.toObject(r, 100);
                StringBuilder o = new StringBuilder("   " + id + " " + sev);
                for (int i = 0; i < n; i++) {
                    int at = off + i * el;
                    o.append(" &").append(i + 1).append("=").append(((String) t10.toObject(r, at + 8)).trim()).append(':')
                        .append((Integer) b4.toObject(r, at)).append(':').append((Integer) b4.toObject(r, at + 4)).append(':').append((Integer) b4.toObject(r, at + 20));
                }
                System.out.println(o);
            }
        } else {
            q("TCP4xxx IDs and severities", "SELECT MESSAGE_ID, SEVERITY FROM QSYS2.MESSAGE_FILE_DATA WHERE MESSAGE_FILE_LIBRARY='QSYS' AND MESSAGE_FILE='QTCPMSG' AND MESSAGE_ID BETWEEN 'TCP4000' AND 'TCP40FF' ORDER BY 1");
        }

        System.out.println("== QANMMIB members (source to OUTDIR)");
        cmd("DSPFD FILE(QSYS/QANMMIB) TYPE(*MBRLIST) OUTPUT(*OUTFILE) OUTFILE(QTEMP/MIBM)");
        List<String> mbrs = new ArrayList<>();
        try (Statement st = c.createStatement(); ResultSet r = st.executeQuery("SELECT MLNAME, MLNRCD FROM QTEMP.MIBM")) {
            while (r.next()) { String m = r.getString(1).trim(); if (!m.isEmpty()) { mbrs.add(m); System.out.println("   " + m + " records=" + r.getLong(2)); } }
        } catch (Exception e) { System.out.println("   ERR " + e.getMessage().split("Cause")[0]); }
        for (String m : mbrs) Files.write(out.resolve("mib-" + m + ".txt"), source(m, "QSYS.QANMMIB"));

        System.out.println("== QSYSINC/H function names");
        Pattern fn = Pattern.compile("\\b([A-Za-z_][A-Za-z0-9_]*)\\s*\\(");
        Set<String> skip = Set.of("if", "while", "for", "sizeof", "return", "defined", "pragma", "extern", "switch");
        for (String m : new String[] {"QTOMEAPI", "QTOSSAPI", "QZCACLT", "QZCAADDC", "QZCAREFC", "QZCARMVC", "QZCAUPDC"}) {
            List<String> src = source(m, "QSYSINC.H");
            Files.write(out.resolve("h-" + m + ".txt"), src);
            TreeSet<String> names = new TreeSet<>();
            for (String l : src) { Matcher mm = fn.matcher(l); while (mm.find()) if (!skip.contains(mm.group(1))) names.add(mm.group(1)); }
            System.out.println("   " + m + " lines=" + src.size() + " names=" + names);
        }
        s.disconnectAllServices();
        c.close();
    }
}
