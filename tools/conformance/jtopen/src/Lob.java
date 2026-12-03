// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

import java.io.ByteArrayInputStream;
import java.io.StringReader;
import java.sql.Blob;
import java.sql.Clob;
import java.sql.Connection;
import java.sql.PreparedStatement;
import java.sql.ResultSet;
import java.sql.ResultSetMetaData;
import java.util.zip.CRC32;

/**
 * LOBs through the database server: a table made for the run in QSTEST with a
 * CLOB, a BLOB and a DBCLOB larger than the LOB threshold and a small CLOB;
 * rows inserted with LOB parameters (strings, bytes, a reader and a stream),
 * so the client writes them through locators; a select whose LOB columns come
 * back as locators, read whole and in pieces (getSubString, getBytes),
 * their lengths, a position, freed; an update with a LOB parameter; a locator
 * read after its cursor closed and after the commit that ends it; a second
 * connection with a lower threshold, where the small CLOB is a locator too.
 * QS_HS_LOB_BIG=1 makes the first row's CLOB 1 MiB and the second row's BLOB
 * (a stream) 5 MiB. Both tables are dropped at the end.
 */
public final class Lob {
    /** QS_HS_LOB_BIG=1: a 1 MiB CLOB and a 5 MiB BLOB (not for the oracle's trace). */
    private static boolean big() {
        return "1".equals(System.getenv("QS_HS_LOB_BIG"));
    }

    /** Text of n characters: letters, digits, a NEEDLE at 30000 when long enough. */
    static String text(int n, int seed) {
        StringBuilder b = new StringBuilder(n);
        for (int i = 0; i < n; i++) {
            b.append((char) ('A' + (i * 7 + seed) % 26));
        }
        if (n > 30010) {
            b.replace(30000, 30006, "NEEDLE");
        }
        return b.toString();
    }

    /** Bytes of n: every value. */
    static byte[] bytes(int n, int seed) {
        byte[] b = new byte[n];
        for (int i = 0; i < n; i++) {
            b[i] = (byte) (i * 31 + seed);
        }
        return b;
    }

    static String crc(byte[] b) {
        CRC32 c = new CRC32();
        c.update(b);
        return Long.toHexString(c.getValue());
    }

    static String crc(String s) {
        return crc(s.getBytes(java.nio.charset.StandardCharsets.UTF_8));
    }

    static String show(String s) {
        if (s == null) {
            return "null";
        }
        StringBuilder head = new StringBuilder();
        for (char ch : (s.length() > 12 ? s.substring(0, 12) : s).toCharArray()) {
            head.append(ch < 128 ? String.valueOf(ch) : String.format("<%04x>", (int) ch));
        }
        return "len=" + s.length() + " crc=" + crc(s) + " head=" + head;
    }

    static String show(byte[] b) {
        return b == null ? "null" : "len=" + b.length + " crc=" + crc(b);
    }

    static void meta(ResultSet r) throws Exception {
        ResultSetMetaData m = r.getMetaData();
        for (int i = 1; i <= m.getColumnCount(); i++) {
            Hs.out("     col " + m.getColumnName(i) + " type=" + m.getColumnType(i) + " name="
                + m.getColumnTypeName(i) + " precision=" + m.getPrecision(i) + " size="
                + m.getColumnDisplaySize(i));
        }
    }

    public static void main(String[] a) throws Exception {
        Class.forName("com.ibm.as400.access.AS400JDBCDriver");
        boolean big = big();
        String base = "jdbc:as400://" + Hs.host() + (Hs.skipSignon() ? ":8471" : "") + ";naming=sql;prompt=false;errors=full";
        String c1 = text(big ? 1 << 20 : 40000, 1);
        byte[] b1 = bytes(70000, 1);
        String d1 = "DéΩ" + text(3000, 2);
        String s1 = text(600, 3);
        String c2 = text(36000, 4);
        byte[] b2 = bytes(big ? 5 << 20 : 40000, 2);
        String c3 = text(35000, 5);
        try (Connection c = Hs.jdbc(base)) {
            Hs.out("ok   connect");
            Hs.step("create", () -> Jdbc.exec(c, "CREATE TABLE QSTEST.HSLOB1 (ID INTEGER NOT NULL, "
                + "C CLOB(2M) CCSID 37, B BLOB(8M), D DBCLOB(100K) CCSID 1200, S CLOB(1000) CCSID 37)"));
            Hs.step("insert strings", () -> {
                try (PreparedStatement p = c.prepareStatement("INSERT INTO QSTEST.HSLOB1 VALUES (?, ?, ?, ?, ?)")) {
                    java.sql.ParameterMetaData pm = p.getParameterMetaData();
                    for (int i = 1; i <= pm.getParameterCount(); i++) {
                        Hs.out("     marker " + i + " type=" + pm.getParameterType(i) + " name="
                            + pm.getParameterTypeName(i) + " precision=" + pm.getPrecision(i));
                    }
                    p.setInt(1, 1);
                    p.setString(2, c1);
                    p.setBytes(3, b1);
                    p.setString(4, d1);
                    p.setString(5, s1);
                    Hs.out("     rows=" + p.executeUpdate());
                }
            });
            Hs.step("insert streams", () -> {
                try (PreparedStatement p = c.prepareStatement("INSERT INTO QSTEST.HSLOB1 VALUES (?, ?, ?, ?, ?)")) {
                    p.setInt(1, 2);
                    p.setCharacterStream(2, new StringReader(c2), c2.length());
                    p.setBinaryStream(3, new ByteArrayInputStream(b2), b2.length);
                    p.setNull(4, java.sql.Types.CLOB);
                    p.setNull(5, java.sql.Types.CLOB);
                    Hs.out("     rows=" + p.executeUpdate());
                }
            });
            Hs.step("insert small", () -> {
                try (PreparedStatement p = c.prepareStatement("INSERT INTO QSTEST.HSLOB1 VALUES (?, ?, ?, ?, ?)")) {
                    p.setInt(1, 3);
                    p.setString(2, "short");
                    p.setBytes(3, new byte[] {1, 2, 3});
                    p.setString(4, "x");
                    p.setString(5, "small");
                    Hs.out("     rows=" + p.executeUpdate());
                }
            });
            Hs.step("select", () -> {
                try (PreparedStatement p = c.prepareStatement("SELECT ID, C, B, D, S FROM QSTEST.HSLOB1 ORDER BY ID");
                     ResultSet r = p.executeQuery()) {
                    meta(r);
                    while (r.next()) {
                        Hs.out("     row " + r.getInt(1) + " c " + show(r.getString(2)) + " b " + show(r.getBytes(3))
                            + " d " + show(r.getString(4)) + " s " + show(r.getString(5)));
                    }
                }
            });
            Hs.step("pieces", () -> {
                try (PreparedStatement p = c.prepareStatement("SELECT C, B FROM QSTEST.HSLOB1 WHERE ID = 1");
                     ResultSet r = p.executeQuery()) {
                    r.next();
                    Clob x = r.getClob(1);
                    Hs.out("     clob length=" + x.length());
                    Hs.out("     clob 1 " + show(x.getSubString(1, 1000)));
                    Hs.out("     clob 30001 " + x.getSubString(30001, 10));
                    Hs.out("     clob end " + show(x.getSubString(x.length() - 4, 100)));
                    Hs.out("     clob position=" + x.position("NEEDLE", 1));
                    StringBuilder paged = new StringBuilder();
                    for (long at = 1; at <= x.length(); at += 32768) {
                        paged.append(x.getSubString(at, 32768));
                    }
                    Hs.out("     clob paged " + show(paged.toString()));
                    x.free();
                    Blob y = r.getBlob(2);
                    Hs.out("     blob length=" + y.length());
                    Hs.out("     blob 65001 " + show(y.getBytes(65001, 100)));
                    y.free();
                }
            });
            Hs.step("update", () -> {
                try (PreparedStatement p = c.prepareStatement("UPDATE QSTEST.HSLOB1 SET C = ? WHERE ID = 3")) {
                    p.setString(1, c3);
                    Hs.out("     rows=" + p.executeUpdate());
                }
                try (PreparedStatement p = c.prepareStatement("SELECT C FROM QSTEST.HSLOB1 WHERE ID = 3");
                     ResultSet r = p.executeQuery()) {
                    r.next();
                    Hs.out("     c " + show(r.getString(1)));
                }
            });
            Hs.step("unit of work", () -> {
                c.setAutoCommit(false);
                try {
                    Clob x;
                    try (PreparedStatement p = c.prepareStatement("SELECT C FROM QSTEST.HSLOB1 WHERE ID = 2");
                         ResultSet r = p.executeQuery()) {
                        r.next();
                        x = r.getClob(1);
                        Hs.out("     open " + x.getSubString(1, 12));
                    }
                    try {
                        Hs.out("     after close " + x.getSubString(13, 12));
                    } catch (Exception e) {
                        Hs.out("     after close " + Hs.describe(e).replaceAll(":.*", ""));
                    }
                    c.commit();
                } finally {
                    c.setAutoCommit(true);
                }
            });
            Hs.step("drop", () -> Jdbc.exec(c, "DROP TABLE QSTEST.HSLOB1"));
        }
        try (Connection low = Hs.jdbc(base + ";lob threshold=500")) {
            Hs.step("low threshold", () -> {
                Jdbc.exec(low, "CREATE TABLE QSTEST.HSLOB2 (ID INTEGER NOT NULL, S CLOB(1000) CCSID 37)");
                try (PreparedStatement p = low.prepareStatement("INSERT INTO QSTEST.HSLOB2 VALUES (?, ?)")) {
                    p.setInt(1, 1);
                    p.setString(2, s1);
                    Hs.out("     rows=" + p.executeUpdate());
                }
                try (PreparedStatement p = low.prepareStatement("SELECT ID, S FROM QSTEST.HSLOB2 WHERE ID = 1");
                     ResultSet r = p.executeQuery()) {
                    meta(r);
                    r.next();
                    Hs.out("     s " + show(r.getString(2)));
                }
            });
            Hs.step("drop low", () -> Jdbc.exec(low, "DROP TABLE QSTEST.HSLOB2"));
        }
    }
}
