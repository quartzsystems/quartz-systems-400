// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

import java.nio.file.Files;
import java.nio.file.Path;
import java.sql.CallableStatement;
import java.sql.Connection;
import java.sql.DriverManager;
import java.sql.ResultSet;
import java.sql.SQLException;
import java.sql.Statement;
import java.util.ArrayList;
import java.util.List;

/**
 * Runs CL commands on pub400 that print, and writes each spooled file they made as its
 * lines with first-character forms control (CPYSPLF CTLCHAR(*FCFC)), one file per spooled
 * file, into OUTDIR. Usage: SplfCapture OUTDIR SCRIPT. A script line is `sql STATEMENT`,
 * `cmd COMMAND` (run through QCMDEXC; its error printed, not fatal), or `capture NAME`
 * (the newest spooled file of the account becomes OUTDIR/NAME.txt and is deleted).
 * {lib} is the account's library, written back as {lib}; the account name as {user}.
 */
public final class SplfCapture {
    private static String user = "";
    private static String lib = "";

    private static String env(String k) {
        String v = System.getenv(k);
        if (v == null || v.isEmpty()) {
            throw new IllegalStateException(k + " is not set");
        }
        return v;
    }

    private static String mask(String s) {
        return s.replace(lib.toUpperCase(), "{lib}").replace(user.toUpperCase(), "{user}")
            .replace(user.toLowerCase(), "{user}");
    }

    private static void cmd(Connection c, String cl) throws SQLException {
        try (CallableStatement s = c.prepareCall("CALL QSYS2.QCMDEXC(?)")) {
            s.setString(1, cl);
            s.execute();
        }
    }

    public static void main(String[] a) throws Exception {
        Path out = Path.of(a[0]);
        user = env("QS_PUB400_USER");
        lib = env("QS_PUB400_LIB");
        Class.forName("com.ibm.as400.access.AS400JDBCDriver");
        String url = "jdbc:as400://" + env("QS_PUB400_HOST") + ";naming=system;prompt=false;errors=full";
        try (Connection c = DriverManager.getConnection(url, user, env("QS_PUB400_PASS"))) {
            c.setAutoCommit(true);
            for (String raw : Files.readAllLines(Path.of(a[1]))) {
                String line = raw.strip().replace("{lib}", lib);
                if (line.isEmpty() || line.startsWith("#")) {
                    continue;
                }
                String word = line.substring(0, line.indexOf(' '));
                String rest = line.substring(line.indexOf(' ') + 1);
                System.out.println("> " + mask(line));
                try {
                    switch (word) {
                        case "sql" -> {
                            try (Statement s = c.createStatement()) {
                                s.execute(rest);
                            }
                        }
                        case "cmd" -> cmd(c, rest);
                        case "capture" -> capture(c, out.resolve(rest + ".txt"));
                        case "drop" -> drop(c, rest);
                        default -> throw new IllegalArgumentException(word);
                    }
                } catch (SQLException e) {
                    System.out.println("  error " + mask(e.getMessage()));
                }
            }
        }
    }

    /** `drop NAME NUMBER`: delete the account's spooled file NAME numbered NUMBER. */
    private static void drop(Connection c, String what) throws SQLException {
        String[] w = what.split(" ");
        try (Statement s = c.createStatement();
             ResultSet r = s.executeQuery(
                 "SELECT JOB_NAME FROM QSYS2.OUTPUT_QUEUE_ENTRIES_BASIC WHERE USER_NAME = CURRENT USER"
                     + " AND SPOOLED_FILE_NAME = '" + w[0] + "' AND FILE_NUMBER = " + Integer.parseInt(w[1]))) {
            while (r.next()) {
                cmd(c, "DLTSPLF FILE(" + w[0] + ") JOB(" + r.getString(1).trim() + ") SPLNBR(" + w[1] + ")");
                System.out.println("  deleted");
            }
        }
    }

    /** The account's newest spooled file, copied with FCFC, written and deleted. */
    private static void capture(Connection c, Path to) throws SQLException, java.io.IOException {
        String job;
        String name;
        int number;
        try (Statement s = c.createStatement();
             ResultSet r = s.executeQuery(
                 "SELECT JOB_NAME, SPOOLED_FILE_NAME, FILE_NUMBER FROM QSYS2.OUTPUT_QUEUE_ENTRIES_BASIC"
                     + " WHERE USER_NAME = CURRENT USER ORDER BY CREATE_TIMESTAMP DESC FETCH FIRST 1 ROW ONLY")) {
            if (!r.next()) {
                System.out.println("  no spooled file");
                return;
            }
            job = r.getString(1).trim();
            name = r.getString(2).trim();
            number = r.getInt(3);
        }
        System.out.println("  " + name + " " + number);
        try {
            cmd(c, "DLTF QTEMP/SPL");
        } catch (SQLException e) {
            // Not there yet.
        }
        String j = job;
        try {
            cmd(c, "CRTPF FILE(QTEMP/SPL) RCDLEN(300) IGCDTA(*YES)");
            cmd(c, "CPYSPLF FILE(" + name + ") TOFILE(QTEMP/SPL) JOB(" + j + ") SPLNBR(" + number
                + ") CTLCHAR(*FCFC)");
            List<String> lines = new ArrayList<>();
            try (Statement s = c.createStatement();
                 ResultSet r = s.executeQuery("SELECT SPL FROM QTEMP/SPL ORDER BY RRN(SPL)")) {
                while (r.next()) {
                    // QS/400 shows record bytes as CCSID 37.
                    lines.add(mask(new String(r.getBytes(1), "Cp037").stripTrailing()));
                }
            }
            Files.write(to, lines);
            System.out.println("  " + lines.size() + " lines");
        } finally {
            cmd(c, "DLTSPLF FILE(" + name + ") JOB(" + j + ") SPLNBR(" + number + ")");
        }
    }
}
