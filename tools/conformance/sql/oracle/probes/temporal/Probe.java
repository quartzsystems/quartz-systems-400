// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.sql.*;
import java.util.*;

// Runs ;-terminated lines of a file on pub400, printing code, state, message and rows.
public final class Probe {
    public static void main(String[] a) throws Exception {
        Map<String, String> e = new HashMap<>(System.getenv());
        for (String line : Files.readAllLines(Path.of(e.get("QS_ORACLE_ENV")), StandardCharsets.UTF_8)) {
            int eq = line.indexOf('=');
            if (eq > 0 && !line.startsWith("#")) e.putIfAbsent(line.substring(0, eq).trim(), line.substring(eq + 1).trim());
        }
        String user = e.get("QS_PUB400_USER");
        String lib = e.getOrDefault("QS_PUB400_LIB", user.toUpperCase() + "1").toUpperCase();
        Class.forName("com.ibm.as400.access.AS400JDBCDriver");
        String url = "jdbc:as400://" + e.get("QS_PUB400_HOST") + ";naming=sql;prompt=false;errors=full;date format=iso;time format=iso;libraries=" + lib;
        String text = Files.readString(Path.of(a[0]), StandardCharsets.UTF_8);
        try (Connection c = DriverManager.getConnection(url, user, e.get("QS_PUB400_PASS"))) {
            if (a.length > 1) c.setTransactionIsolation(Connection.TRANSACTION_READ_UNCOMMITTED);
            if (a.length > 1) c.setAutoCommit(false);
            for (String s : text.split(";\\s*\\n")) {
                s = s.trim();
                if (s.isEmpty() || s.startsWith("--")) continue;
                s = s.replace("{lib}", lib);
                System.out.println("> " + s.replace(lib, "{lib}"));
                try (Statement st = c.createStatement()) {
                    boolean rs = st.execute(s);
                    if (rs) {
                        ResultSet r = st.getResultSet();
                        int n = r.getMetaData().getColumnCount();
                        while (r.next()) {
                            StringBuilder b = new StringBuilder("|");
                            for (int i = 1; i <= n; i++) b.append(' ').append(r.getString(i)).append(" |");
                            System.out.println(b.toString().replace(lib, "{lib}"));
                        }
                    } else {
                        System.out.println("ok " + st.getUpdateCount());
                    }
                    for (SQLWarning w = st.getWarnings(); w != null; w = w.getNextWarning())
                        System.out.println("warn " + w.getErrorCode() + " " + w.getSQLState() + " " + w.getMessage().replace(lib, "{lib}"));
                } catch (SQLException x) {
                    System.out.println("ERR " + x.getErrorCode() + " " + x.getSQLState() + " " + x.getMessage().replace(lib, "{lib}").replace(user.toUpperCase(), "{user}"));
                }
            }
        }
    }
}
