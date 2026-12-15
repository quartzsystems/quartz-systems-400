// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

import com.ibm.as400.access.*;
import java.nio.file.*;
import java.sql.*;

/**
 * The second pass on pub400: the QDNS commands the QSYS proxies name
 * (QCDRCMDI on the targets), COMMAND_INFO's proxy columns, and the
 * defaults of the SQL services found. Args: PRIVDIR. Read-only.
 */
public final class NetDiagMore {
    public static void main(String[] a) throws Exception {
        NetDiagProbe.pub = true;
        NetDiagProbe.priv = Paths.get(a[0]);
        String host = System.getenv("QS_PUB400_HOST");
        String user = System.getenv("QS_PUB400_USER");
        String pass = System.getenv("QS_PUB400_PASS");
        Class.forName("com.ibm.as400.access.AS400JDBCDriver");
        NetDiagProbe.c = DriverManager.getConnection("jdbc:as400://" + host + ";naming=sql;prompt=false;errors=full", user, pass);
        NetDiagProbe.s = new AS400(host, user, pass);
        NetDiagProbe.s.setGuiAvailable(false);
        System.out.println("== the proxies' targets");
        for (String n : new String[] {"NSLOOKUP", "STRDNSQRY", "DIG", "STRDIGQRY", "HOST", "STRHOSTQRY", "NSUPDATE", "RUNDNSUPD"}) {
            NetDiagProbe.cmdi("QDNS", n);
            NetDiagProbe.pause();
        }
        NetDiagProbe.q("command info", "SELECT * FROM QSYS2.COMMAND_INFO WHERE COMMAND_LIBRARY IN ('QSYS', 'QDNS') AND COMMAND_NAME IN ('NSLOOKUP', 'STRDNSQRY', 'DIG', 'STRDIGQRY', 'HOST', 'STRHOSTQRY', 'NSUPDATE', 'RUNDNSUPD', 'NETSTAT', 'WRKTCPSTS', 'PING', 'VFYTCPCNN', 'TRACEROUTE', 'TRCTCPRTE', 'TRCCNN', 'TRCTCPAPP', 'DMPCMNTRC') ORDER BY COMMAND_NAME, COMMAND_LIBRARY");
        NetDiagProbe.q("service parameter defaults", "SELECT SPECIFIC_SCHEMA, SPECIFIC_NAME, ORDINAL_POSITION, PARAMETER_NAME, \"DEFAULT\" FROM QSYS2.SYSPARMS WHERE (SPECIFIC_SCHEMA = 'SYSTOOLS' AND SPECIFIC_NAME = 'PING') OR (SPECIFIC_SCHEMA = 'QSYS2' AND SPECIFIC_NAME IN ('QSQDNSLKUP', 'QSQDNSLKIP')) ORDER BY 1, 2, 3");
        NetDiagProbe.q("service routine attributes", "SELECT ROUTINE_SCHEMA, ROUTINE_NAME, SPECIFIC_NAME, ROUTINE_BODY, SQL_DATA_ACCESS, IS_DETERMINISTIC, MAX_RESULT_SETS FROM QSYS2.SYSROUTINES WHERE (ROUTINE_SCHEMA = 'SYSTOOLS' AND ROUTINE_NAME = 'PING') OR (ROUTINE_SCHEMA = 'QSYS2' AND ROUTINE_NAME IN ('DNS_LOOKUP', 'DNS_LOOKUP_IP'))");
        NetDiagProbe.s.disconnectAllServices();
        NetDiagProbe.c.close();
    }
}
