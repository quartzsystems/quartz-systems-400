// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

import com.ibm.as400.access.*;
import java.nio.file.*;

/**
 * Walks a message file with QMHRTVM (RTVM0400, *FIRST then *NEXT) and prints
 * each ID whose prefix is asked for: severity and substitution variable
 * formats only, never text. Args: primary|pub400 LIB/MSGF PREFIX...
 * Also, for PNLGRP=LIB/NAME:ID arguments, writes the panel group's help for
 * that ID to $ND_PRIV (read only, kept out of the tree).
 */
public final class NetDiagMsg {
    public static void main(String[] a) throws Exception {
        boolean pub = a[0].equals("pub400");
        AS400 s = new AS400(System.getenv(pub ? "QS_PUB400_HOST" : "QS_ORACLE_HOST"),
            System.getenv(pub ? "QS_PUB400_USER" : "QS_ORACLE_USER"),
            System.getenv(pub ? "QS_PUB400_PASS" : "QS_ORACLE_PASS"));
        s.setGuiAvailable(false);
        if (a[1].startsWith("PNLGRP=")) {
            Path priv = Paths.get(System.getenv("ND_PRIV"));
            for (int i = 1; i < a.length; i++) {
                String[] q = a[i].substring(7).split(":");
                String[] ln = q[0].split("/");
                try {
                    PanelGroup pg = new PanelGroup(s, ln[0].equals("QSYS") ? "/QSYS.LIB/" + ln[1] + ".PNLGRP" : "/QSYS.LIB/" + ln[0] + ".LIB/" + ln[1] + ".PNLGRP");
                    String h = pg.getHelpText(new String[] {q[1]});
                    Files.writeString(priv.resolve("help-" + q[1].replace('/', '_') + ".html"), h);
                    System.out.println("help " + a[i] + " len=" + h.length());
                } catch (Exception e) { System.out.println("help " + a[i] + " ERR " + e.getMessage()); }
            }
            s.disconnectAllServices();
            return;
        }
        String[] lm = a[1].split("/");
        String msgf = String.format("%-10s%-10s", lm[1], lm[0]);
        AS400Bin4 b4 = new AS400Bin4();
        AS400Text t7 = new AS400Text(7, s), t10 = new AS400Text(10, s);
        String id = "       ";
        String opt = "*FIRST";
        int seen = 0;
        while (true) {
            ProgramParameter[] p = {
                new ProgramParameter(16384),
                new ProgramParameter(b4.toBytes(16384)),
                new ProgramParameter(new AS400Text(8, s).toBytes("RTVM0400")),
                new ProgramParameter(t7.toBytes(id)),
                new ProgramParameter(new AS400Text(20, s).toBytes(msgf)),
                new ProgramParameter(new byte[1]),
                new ProgramParameter(b4.toBytes(0)),
                new ProgramParameter(t10.toBytes("*NO")),
                new ProgramParameter(t10.toBytes("*NO")),
                new ProgramParameter(b4.toBytes(0), 8),
                new ProgramParameter(t10.toBytes(opt)),
                new ProgramParameter(b4.toBytes(0)),
                new ProgramParameter(b4.toBytes(0)),
            };
            ProgramCall pc = new ProgramCall(s, "/QSYS.LIB/QMHRTVM.PGM", p);
            if (!pc.run()) {
                StringBuilder e = new StringBuilder();
                for (AS400Message m : pc.getMessageList()) e.append(m.getID()).append(' ');
                System.out.println("# end after " + seen + ": " + e.toString().trim());
                break;
            }
            byte[] r = p[0].getOutputData();
            if (b4.toInt(r, 0) < 40) { System.out.println("# end after " + seen); break; }
            String got = ((String) t7.toObject(r, 26)).trim();
            if (got.isEmpty() || got.equals(id.trim())) { System.out.println("# end after " + seen); break; }
            id = got;
            opt = "*NEXT";
            seen++;
            boolean want = a.length == 2;
            for (int i = 2; i < a.length; i++) want |= got.startsWith(a[i]);
            if (!want) continue;
            int sev = b4.toInt(r, 8);
            int n = b4.toInt(r, 36);
            int off = b4.toInt(r, 88);
            int el = b4.toInt(r, 100);
            StringBuilder o = new StringBuilder(got + "|" + sev + "|" + n + "|");
            for (int i = 0; i < n; i++) {
                int at = off + i * el;
                int len = b4.toInt(r, at);
                String ty = ((String) t10.toObject(r, at + 8)).trim();
                o.append(i > 0 ? " " : "").append('&').append(i + 1).append(' ').append(ty).append(' ').append(len);
                if (ty.equals("*DEC")) o.append(' ').append(b4.toInt(r, at + 4));
                if (ty.equals("*VARY")) o.append(' ').append(b4.toInt(r, at + 4));
            }
            if (n == 0) o.append('-');
            System.out.println(o);
        }
        s.disconnectAllServices();
    }
}
