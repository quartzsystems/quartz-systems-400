# QS/400 V1R3M0 release notes

V1R3M0 adds the SNMP agent, one of the features V1R2M0 left out
(`RELEASE_NOTES_V1R2M0.md`, "Deliberately not in V1R2M0"), closes most
of the SQL and RPG gaps V1R2M0 listed, and carries the fixes made since
V1R2M0, including those sent as PTFs `QS00005` and `QS00006`. The
marker inventory and the SQL refusals at the end are generated from the
tree (`cargo run -p kcbuild -- notes --update`).

## Upgrading

- A V1R2M0 system upgrades in place with the slip install
  (`INSTALL.md` §4).
- New formats, frozen at V1R3M0: the SNMP configuration's records in
  `QUSRSYS/QATOSCFG` (`snmpcfg`, `SNMP.md` §3.2).
- Formats that grew without a version bump, read by V1R2M0's code
  unchanged: the SQL information of a table (`sql-info`) gained the tags
  for temporal tables and for row and column access control
  (`DB_FORMAT.md` §8.1), which an older system never meets because it
  never opens a V1R3M0 ASP.
- The user profile payload is at version 3 (`usrprf`, `SECURITY.md`
  §1 and §12.1): the RFC 4777 sign-on tokens are kept sealed (forms 5
  to 7) and forms 2 and 3, which held the password, are never written.
  The first IPL after the upgrade converts every profile, sends
  `CPI22B0` with the count to `QHST`, and does nothing at later IPLs;
  `RSTUSRPRF`, `SAVSECDTA` and `SAVSYS` media from V1R2M0 or earlier are
  converted as they are restored. V1R2M0's code does not read a version
  3 profile.
- QAP is at version 15: version 13 a draft giving an `Sql` failure its
  place in the statement, version 14 a draft adding the `Snmp` service,
  version 15 a draft adding the `NetDiag` service (`QAP.md`).
- The audit journal's entry layouts are at version 3: `ST` entries
  (service tools actions, now written by the traces) carry the fields of
  IBM's `QASYSTJ4`. Entries written before the upgrade keep their
  layout and are read as before.
- A program made by V1R2M0 or earlier is translated again from its IR
  when it is activated and at the upgrade: by-reference arguments are
  now 16-byte pointers (code generator version 2, `ABI.md` §3.3).
- The upgrade adds the SNMP objects (`SNMP.md` §3.6): the storage
  service makes `QUSRSYS/QATOSCFG` with the shipped configuration
  (community `public`) and the data queue `QUSRSYS/QSNMPSAQ` when they
  are missing; the operating system's load brings the model files
  `QSYS/QATOSLOG` and `QATOSLO4`, the job description `QSYS/QTMSNMP`,
  `QS400-MIB.txt` under `/QIBM/ProdData/OS400/SNMP/MIBS/` and the
  `QSYSINC` members of `QTOMEAPI`. The agent does not start until
  `STRTCPSVR SERVER(*SNMP)`.

## Security

V1R3M0 fixes the findings of the December 2026 security review
(`SECURITY.md` §12 has each one in full).

- **Passwords are no longer stored in a recoverable form.** Earlier
  releases kept, beside each profile's password hash, values from which
  the password itself could be recovered, for the RFC 4777 password
  substitutes used by TN5250E, the host servers and QAP. V1R3M0 keeps
  only the substitute tokens, sealed under the system's LIC key.
  Profiles are converted at the first IPL after the upgrade (message
  `CPI22B0` in `QHST` gives the count), and profiles restored from
  older saves are converted as they are restored. The host servers'
  change password now works from the sealed tokens alone. Save media,
  `SAVSECDTA` output and backups written before V1R3M0 still hold the
  recoverable values: protect them or destroy them. If such media has
  left your control, have users change their passwords.
- A remote command program call is checked before anything is
  allocated: at most 35 parameters, and declared lengths within the
  limit the primary enforces; a parameter list that cannot be read is
  refused instead of calling the program without parameters. The
  refusals carry IBM's return codes (`HOSTSVR.md`, "Program call
  limits").
- The web consoles (HTTP Administration, Navigator, Access for Web)
  send `X-Frame-Options`, `X-Content-Type-Options`, `Referrer-Policy`,
  a `Content-Security-Policy` that allows no inline script, `Cache-Control:
  no-store` and, over TLS, `Strict-Transport-Security` (`WEB_STYLE.md`).
- Proofs and MACs from a peer are compared in constant time: password
  substitutes, the SNMPv3 USM digest and community, PKCS#12 MACs, the
  certificate store's key, NTLM (`SECURITY.md` §12.4).
- Salts, seeds, tokens and keys come from the kernel's random source;
  where it is unavailable the request fails (`CPF2225`) instead of
  using the clock. This covers password salts, host-server and telnet
  seeds, DDM seeds and keys, directory server salts, SSH and the IFS's
  `/dev/random`.
- NetServer's SMB library is rust-smb-server 0.12.2 (from 0.10.0, with
  QS/400's patches carried over). Delete on close now removes only the
  file the open was on: a file another client or job renamed onto the
  name while the delete was pending is left in place
  (`net/smb-server/QS400-PATCHES.md`, `NETSERVER.md` §6). Releases 0.11.0
  to 0.12.2 changed no protocol code; their new `s3` and `encryption`
  backends are not built.
- Dependencies: `serde_json` 1.0.157, `webpki-root-certs` 1.0.10, the
  Mozilla root extract of 2026-12-03 (five roots removed); JSON from a
  client is bounded in size and depth.
- FTP no longer starts with TCP/IP on a new install: the server ships
  `AUTOSTART(*NO)`, a deliberate departure from IBM i, because FTP sends
  passwords in the clear. A system installed before V1R3M0 keeps the
  autostart setting it had. `STRTCPSVR SERVER(*FTP)` starts the server;
  `CHGFTPA AUTOSTART(*YES)` restores IBM's behaviour.
- The install response file has two new answers. `telnet-alwssl =
  *ONLY` sets the telnet server's `ALWSSL(*ONLY)` at installation (TLS on
  port 992 only; assign a certificate to `QS400_TELNET_SERVER` before
  signing on over the network). `security-audit = Y` turns security
  auditing on as `CHGSECAUD QAUDCTL(*AUDLVL) QAUDLVL(*AUTFAIL *SECURITY)`
  does, creating `QSYS/QAUDJRN` and its first receiver. Without them
  nothing changes (`INSTALL.md`).
- `QSSECCHK` checks network exposure: Telnet and FTP autostarted without
  `ALWSSL(*ONLY)`, NetServer message signing not required, SSH password
  authentication, an update service URL that is not `https://`, a mail
  router with credentials or without TLS, and code signed with the
  development key. A fresh install from release media reports 33
  checks, 20 passed and 13 warnings (`SECURITY.md` §10, §12.8).
- An HTTP Server instance protected with Basic authentication no
  longer accepts a user whose password has expired; the request is
  refused as with a wrong password.
- A procedure pointer is checked before the system calls through it
  (condition handlers, activation group exits, `Qp0lProcessSubtree`
  exits, `DATA-INTO` and `DATA-GEN` parsers): it must name a procedure
  of a program the job loaded. A pointer made from character data is
  refused (`CEE0801` from `CEEHDLR`, `CEERTX` and `CEE4RAGE`) instead
  of being called.
- Release media and PTFs are refused by the build without the release
  signing keys unless `--dev-signed` is given; development-signed media
  says so at IPL, in its firmware boot entries and in DST
  (`releasing.md`, `INSTALL.md`).
- New QEMU step 220 signs on with the shipped QSECOFR password over
  every network path (TN5250, FTP, the host servers, DDM, the HTTP
  administration, Navigator and Access for Web, NetServer, the
  directory server, QAP and SSH) and checks that each one refuses it or
  requires a new password.

## What is new in V1R3M0

**SNMP** (`SNMP.md`, `SNMP_GUIDE.md`). A monitoring system polls QS/400
as it polls IBM i: `STRTCPSVR SERVER(*SNMP)` starts the agent's jobs in
`QSYSWRK`, configured with IBM's commands.

- SNMPv1, v2c and v3 on UDP 161, IPv4 and IPv6. Under v3 the
  user-based security model (MD5, SHA-1 and the SHA-2 family; DES and
  AES-128) and view-based access control (`ADDVACSNMP`). `ADDUSRSNMP`
  takes IBM's values; the agent also answers AES-192 and AES-256.
- Communities (`ADDCOMSNMP`, `CHGCOMSNMP`, `RMVCOMSNMP`) and the agent's
  attributes (`CHGSNMPA`, `CFGTCPSNMP`) in `QUSRSYS/QATOSCFG`, IBM's
  file, saved with `QUSRSYS`.
- MIB-II, IF-MIB, IP-MIB, IP-FORWARD-MIB, TCP-MIB, UDP-MIB,
  HOST-RESOURCES-MIB and ENTITY-MIB; IBM's CLIENT-MIB and
  IBM-AS400-RWS-MIB where QS/400 has the data; QS400-MIB, shipped in
  `/QIBM/ProdData/OS400/SNMP/MIBS/`. `SET` reaches `sysContact`,
  `sysLocation` and `snmpSetSerialNo`.
- Traps and informs (coldStart, warmStart, authenticationFailure,
  linkUp, linkDown), and `QSYSOPR` messages as traps; the trap manager
  (`STRTRPMGR`, `ENDTRPMGR`) with the `QIBM_QZCA_SNMPTRAP` exit point.
- Logging to the journal `QUSRSYS/QSNMP`; `NETSTAT`, Navigator, QAP
  (service 15) and `QSSECCHK` know the agent.
- The manager APIs `QTOMEAPI` with their `QSYSINC` members, and the QSH
  tools `snmpget`, `snmpgetnext`, `snmpwalk`, `snmpbulkwalk`,
  `snmpset` and `snmptrap`. DPI subagents (`QTOSSAPI`) are refused.
- Net-SNMP 5.9.4's tools and agent work against it both ways; a walk of
  the whole tree takes 0.02 s by GetBulk under QEMU (`SNMP.md` §18).

**Network diagnostics** (`TCPIP.md` "Diagnostic commands").

- The DNS tools: `NSLOOKUP` (`STRDNSQRY`), `DIG` (`STRDIGQRY`), `HOST`
  (`STRHOSTQRY`) and `NSUPDATE` (`RUNDNSUPD`) in `QDNS` with `QSYS`
  proxies, the QSH `dig`, `host` and `nslookup`, and the SQL functions
  `QSYS2.DNS_LOOKUP` and `DNS_LOOKUP_IP`. Updates are signed with TSIG.
  `SIGCHASE(*YES)`, `TOPDOWN(*YES)`, a `TRUSTEDKEY` file and
  `LOCALHOST(*YES)` are refused (`DNS0001`).
- The traces: `TRCCNN` (IP frames into a trace table, written to
  `QSYSPRT` or a stream file), `TRCTCPAPP` for `*FTP`, `*TELNET` and
  `*NTP`, and `DMPCMNTRC`, a communications trace to a stream file in
  its own form or as a pcap file. Each writes an `ST` audit entry
  (audit layouts version 3).
- `WRKTCPSTS`, `NETSTAT`'s other name; `TRACEROUTE` with
  `OUTPUT(*VERBOSE)`, `OUTPUT(*DTAQ)` and `FRAGMENT`; the prompter shows
  a parameter whose `PMTCTL` condition depends on another as IBM does.
- `QtocLstPhyIfcARPTbl` (`ARPT0100`) and `QtocLstNeighborTbl`
  (`NNCT0100`); `SYSTOOLS.PING`.
- Navigator's Network > Diagnostics page: ping, trace route, DNS
  lookup, a connection test with TLS, connections and listeners linked
  to their jobs, the neighbour table, and communications traces (start,
  end, delete, download as pcap; `*SERVICE`). Long runs are jobs that
  can be cancelled, with caps and a rate limit per session. QAP 15 adds
  the service `NetDiag` with the same operations.

**SQL** (`SQL.md`).

- `ALTER TABLE` and `CHGPF SRCFILE` rebuild the table's views, indexes
  and logical files in the same transaction; a dependent that uses a
  dropped or retyped column refuses the change (`SQL0478`).
- Temporal tables: `ROW BEGIN`, `ROW END` and `TRANSACTION START ID`
  columns, `PERIOD SYSTEM_TIME`, `ADD VERSIONING` with a history table,
  `FOR SYSTEM_TIME AS OF`, `FROM ... TO` and `BETWEEN`, the `CURRENT
  TEMPORAL SYSTEM_TIME` register and `SYSTIME(*NO)`.
- Row permissions and column masks (`CREATE PERMISSION`, `CREATE MASK`,
  `ACTIVATE ROW/COLUMN ACCESS CONTROL`), `VERIFY_GROUP_FOR_USER`, and
  `SECURED` functions; the security administrator is a user with
  `*SECADM` (`SECURITY.md` §11).
- Statement triggers, transition tables, `INSTEAD OF` triggers on views,
  and triggers on several events with `INSERTING`, `UPDATING` and
  `DELETING`.
- Result set locators in embedded SQL (`ASSOCIATE LOCATORS`, `ALLOCATE
  CURSOR`, `DESCRIBE PROCEDURE`, `DESCRIBE CURSOR`), and LOB locators
  through the host servers (JDBC's `getBlob`, `getClob`).
- `GRANT` and `REVOKE` on routines, sequences, packages and schemas;
  `LOCK TABLE`; `SKIP LOCKED DATA` on `UPDATE` and `DELETE`; a value an
  identity column drew for a failed `INSERT` stays used.
- The `QSYS2` data queue and data area services; the SQL/XML publishing
  functions (`XMLELEMENT`, `XMLAGG` and the rest) and `XMLTABLE`.
- Expression columns of views and `CREATE TABLE AS` take the types IBM
  derives, and an unknown column is `SQL0206` before a row is read.
- `DATFMT`, `TIMFMT` and the other precompile and `SET OPTION` values
  are honoured; a program's work is committed when its activation group
  ends normally.
- The dynamic compound statement (`BEGIN ... END` on its own),
  `schema.table.column` references, and the built-in services in the
  routine catalog.

**RPG** (`RPG.md`).

- Stream files for `XML-INTO`, `XML-SAX`, `DATA-INTO` and `DATA-GEN`
  (`doc=file`), and SQL file reference variables.
- `%STR` with a length known only when the program runs;
  `%TIMESTAMP(*SYS:n)` and `%TIMESTAMP(*UNIQUE)`; `ALIGN(*FULL)`;
  `DATFMT(*JOBRUN)` and `TIMFMT(*JOBRUN)` in expressions.
- The `CCSID` keyword on definitions, `OVERLOAD`, `OPTIONS(*EXACT)`,
  `OPTIONS(*CONVERT)`, `DCL-ENUM`, `REQPREXP` and `EXPROPTS`.
- The program status and file information data structures are filled as
  IBM fills them.
- HTTPAPI's NTLM modules compile (six compiler errors found through them
  are fixed).

**Other.**

- QSI: a standalone system answers base's `Resources` (`0x0009`, bit 28,
  `caps::RESOURCES`), its processors, main storage, ASP, temporary
  storage, jobs and threads as `WRKSYSSTS` counts them.
- QSI's crates carry device release for a QS/VS host (bit 29,
  `caps::DEVICE_RELEASE`, `QSI.md`): a paired console can release a
  physical device to partitions and take it back. Its refusals name
  every reason a host refuses (`QSI1701` to `QSI1714`: interrupt
  remapping off, the console's display, a bridge, a device that cannot
  be reset alone or signals no message interrupts, a device a profile
  names). A standalone QS/400 has no host family and refuses these
  operations.
- The install's response file names the interface's port by resource
  (`ip-port = CMN02`), its line (`ip-line`, made on the port when
  missing) and its VLAN (`ip-vlan`); the line follows the resource, so
  the port is the same whatever order the kernel found the adapters in.
  In a QS/VS partition an install with no `ip` gets an address by DHCP
  (`docs/INSTALL.md`).
- Telnet listens on IPv6 as well as IPv4.
- In a QS/VS partition: an install keeps the host's keylock for its own
  re-IPL; the service console's `dbgkill JOB(*QSID)` and `*QSIDHLD`
  stop the service channel's daemon for a host's tests; `ADPTADR` and
  aggregate lines are documented as reaching nothing there
  (`docs/TCPIP.md`).
- A slow storage service request's log line names the step it is in
  and each step's time (`docs/STORAGE_SERVICE.md`, "Slow requests").
- `CHGTCPSVR` sets NetServer's autostart.
- `CPYF TOFILE(*PRINT)` spools a listing of the records.

**Fixes since V1R2M0**

Sent as PTF `QS00005`:

- The IFS reported only its volume's current free space, not the room
  in ASP 1 it grows into, so a large NetServer copy was refused before
  it started; it also checked its free space once a minute, so a copy
  could fill it before it grew. It now counts the room it can grow into
  and checks every second.

Sent as PTF `QS00006`:

- A command that failed could report success when the failure had only
  text and no message identifier; it now ends with an escape message.
- `QSYS2.QCMDEXC`, `QSYS2.NETSTAT_INFO` and the other services that
  read the system could fail with `SQL0443` after the statement had
  changed data; the scalar `QCMDEXC` always failed.
- `RUNSQL` ended with `SQL9010` alone; the failing statement's message
  now comes first.
- `CPYF`, `CPYTOIMPF`, `CPYTOTAP`, `DSPFD`, `DSPFFD` and `DSPDBR` did
  not find the SQL catalog views.

Not sent as a PTF:

- `DLTDTAQ` and `DLTDTAARA` on an object that does not exist ended with
  `CPF9898` as a function check; they now send `CPF2105` (object not
  found) or `CPF2110` (library not found) as IBM does. An unqualified
  name (`*LIBL`, `*CURLIB`) was refused as an invalid name; it is now
  found through the library list.
- The prompter: `F11` shows the keyword column, `F9` names the required
  parameters and keeps the Additional Parameters title, a `PMTCTL`
  condition is tested only against values entered, and choices and
  leader dots are placed as IBM places them.

## Deliberately not in V1R3M0

Each has its own handoff document for a later release.

- DNS, DHCP, BOOTP and TFTP servers: DHCP and DNS clients exist.
- POP3 and SMTP servers: the SMTP client sends mail (`SNDSMTPEMM`).
- RouteD (RIP): static routes only.
- DBCS display: SBCS and Unicode CCSIDs only.
- AFP and IPDS rendering: `*AFPDS` spooled files are stored, not
  rendered; PDF and the host print transform exist.
- Remote journaling: local journals only.
- Query/400 and Query Manager (`WRKQRY`, `RUNQRY`, QS00QU1): `STRSQL`,
  `RUNSQL` and `OPNQRYF` exist.
- The RDi/RSE server and the debug server.
- Virtual optical from HTTP or an NFS server named in the device
  description: image catalogs on the IFS only.
- SNA, APPC and pass-through (`STRPASTHR` is refused): TCP/IP only.
- BRMS, save while active, parallel saves, optical media libraries.
- Independent ASPs: the system ASP only.
- Kerberos and EIM: password and RFC 4777 sign-on, SSH keys; NetServer
  signs on with NTLMv2 only; the directory server takes simple binds
  and SASL `EXTERNAL`.
- Directory server replication (suppliers, consumers, gateways).
- PASE for AIX programs and Java: QSH and Linux-native PASE programs.
- SNMP's DPI subagents (`QTOSSAPI` is refused), and SNMP over TCP.

## Known limits

SNMP's are in `SNMP.md` §10. The main ones: `ADDUSRSNMP` takes IBM's
values only, so of the protocols the agent answers, AES-192, AES-256 and
SHA-224 and SHA-384 cannot be given to a user by a command;
`SNDSNMPTRP` does not exist (on neither oracle), and QSH's `snmptrap`
sends traps; IBM's APPN and NV6000 MIBs are not served; QS400-MIB
sits under a placeholder enterprise number until Quartz Systems has
its own.

SQL's are in `SQL.md` §10, imported below. Among QS/400's own
readings: a column mask replaces a column's values as the table is
read, so joins, grouping and later predicates see masked values, where
IBM masks only the final result.

NetServer's, NFS's and the directory server's are as V1R2M0's notes
give them.

## Refused in SQL

The list of `SQL.md` §10, imported as it stands.

<!-- sql-refused:begin: imported from docs/SQL.md section 10 by `cargo run -p kcbuild -- notes --update`; do not edit -->
Every form QS/400 refuses or does not provide, as the rows above state it,
by section. A refusal is an error with the SQLCODE given and a message
that says what is not supported; nothing is accepted and ignored.
Generated from the tables above; the rows are the authority.

### 2. Statements

- `CREATE OR REPLACE VIEW`, `CREATE OR REPLACE ALIAS`: supported; refused SQL0084 when other views depend on the view
- `CREATE OR REPLACE TABLE` (`ON REPLACE PRESERVE/DELETE ROWS`): partial: refused SQL0084 when views or indexes depend on the table
- `CREATE OR REPLACE INDEX`: refused SQL0104, as IBM
- `ALTER TABLE` ADD/DROP/ALTER COLUMN (SET DATA TYPE, SET/DROP DEFAULT, SET/DROP NOT NULL, SET GENERATED, RESTART, DROP IDENTITY), ADD/DROP CONSTRAINT: partial: SET DATA TYPE of a constraint key column refused SQL0084
- `ALTER TABLE ... ADD/DROP PARTITION`, materialized query tables: refused SQL0084
- `RENAME TABLE/INDEX` (`TO SYSTEM NAME`, `FOR SYSTEM NAME`): supported; refused SQL0084 for an object other views read
- `EXPLAIN` (a Quartz statement; pub400 answers SQL0104): partial: a query's plan text with `QQRID`, `QQRCOD`, `QVC13` per line; ACS Visual Explain (`QSYS.QQQDBVE`, undocumented) not provided
- `CREATE SEQUENCE` (long and delimited names with generated system names; `START WITH` below `MINVALUE` accepted, as the primary), `ALTER SEQUENCE`, `DROP SEQUENCE`, `NEXT VALUE FOR`, `PREVIOUS VALUE FOR`: supported, IBM's cache blocks matched; `ALTER SEQUENCE AS` refused SQL0084; a value a failed statement drew stays used, as IBM
- `CREATE PROCEDURE ... EXTERNAL` (RPGLE, CL; `PARAMETER STYLE SQL`, `GENERAL`, `GENERAL WITH NULLS`): supported, also before the program exists (SQL7909); service program procedures up to 64 parameters in the call; `LANGUAGE C/COBOL/PLI/JAVA`, `DB2GENERAL`, `JAVA`, `DB2SQL` refused SQL0084
- `DESCRIBE` in routines, `EXECUTE ... INTO`, cursors and handlers in functions, `AS LOCATOR`, `AUTONOMOUS`: refused SQL0084
- `CALL` from QAP: partial: the first result set only; OUT/INOUT refused SQL0084
- `CALL` and trigger-firing changes from `RUNSQL`, `RUNSQLSTM`: supported from a job's command line and programs; from the service console and QAP still refused SQL0084
- Dynamic compound statement (`BEGIN [NOT] ATOMIC ... END` on its own; `NOT ATOMIC` by default, as pub400: a change made before the error stays, under autocommit and commitment control alike, `tools/conformance/sql/oracle/probes/sqlpl/at1.out`) from STRSQL, `RUNSQL`, `RUNSQLSTM`, `EXECUTE IMMEDIATE`, `PREPARE`/`EXECUTE`, QAP, `QSQCLI` and the host servers: compiled to `QTEMP/QCMPDnnnnn` and called as an SQL procedure with no parameters, under the caller's commitment control; a program that returned is deleted at the next one: partial: from the service console refused SQL0084 (as `CALL`); a label before `BEGIN` refused SQL0104, as pub400; static embedded `EXEC SQL BEGIN` refused by the precompiler as IBM's (SQL0199, SQL0104); SQL0775, SQL0780 as in routines
- External table functions; `GENERAL` style external functions; `DBINFO`; external functions during an in-place scan or from the service console: refused SQL0084: BLOCKED(rel)
- Array parameters, array arguments in `CALL`: refused SQL0084: BLOCKED(rel)
- Distinct types as SQL PL variables or parameters, sequence types: refused SQL0084: BLOCKED(rel)
- Several events (`INSERT OR UPDATE OR DELETE`), the predicates `INSERTING`, `UPDATING`, `DELETING`; `SECURED`, `NOT SECURED`: partial: one program; a trigger entry and a `SYSTRIGGERS` row per event in the V7R1M0 catalog shape (V7R5M0's `EVENTINSERT`, `EVENTUPDATE`, `EVENTDELETE`, `SECURE` columns not given); an event given twice SQL0104; the predicates outside a trigger SQL0109 as pub400; `SECURED` kept in the trigger's entry, needs `*SECADM` where IBM asks `QIBM_DB_SECADM` (not in V7R1M0's function registry), SQL0552, and has no effect without row and column access control
- `FOR EACH STATEMENT`, `REFERENCING OLD TABLE/NEW TABLE`, `INSTEAD OF` on views: partial: a statement trigger is called once its statement has changed every row, with no record, and also when it changed none (`CPYF` calls it once); `MODE DB2SQL` after triggers go trigger by trigger in `ACTION_ORDER`, each over all its rows before the next; transition tables are files in the job's `QTEMP` named from the trigger's program (`QT`, seven characters, `O` or `N`), filled before each call, the body compiled against them; a view's `INSTEAD OF` trigger takes its `INSERT`, `UPDATE` or `DELETE`: the rows are found first, then the trigger is called for each row, or once for a statement trigger, the view's base untouched and the count the rows named; `SYSTABLES` and `SYSVIEWS` call a view insertable, updatable or deletable when a trigger makes that change; SQL0155, SQL0212, SQL0607, SQL0628, SQL0696, SQL0697, SQ20178, SQ20179 and SQL0160 as the primary; transition tables of a table with LOB columns, `INSTEAD OF` triggers on a view with LOB columns, and `MERGE` into, `WHERE CURRENT OF` on and a data change table reference to a view with `INSTEAD OF` triggers refused SQL0084: BLOCKED(rel)
- `GRANT`, `REVOKE` on procedures and functions (by name, signature or `SPECIFIC`), packages, sequences and schemas (`WITH GRANT OPTION`, +569): `XSROBJECT` refused SQL0084 (no such objects)
- Column privileges (`GRANT UPDATE (col)`, `REFERENCES (col)`): refused SQL0084 (BLOCKED(rel): the store keeps no column authorities)
- `LOCK TABLE ... IN SHARE MODE`, `IN EXCLUSIVE MODE [ALLOW READ]`: partial: IBM's release at the end of a `COMMIT(*NONE)` program's activation group is not done (held to the job's end)
- `PREPARE`, `EXECUTE`, `EXECUTE IMMEDIATE`, `DESCRIBE`, cursor statements, `WHENEVER`, `INCLUDE`, locator statements given to a dynamic interface (JDBC, STRSQL, RUNSQLSTM, `PREPARE` text): refused as IBM refuses them: SQL0104, SQL0084, SQL0312 for host variables, SQL0199
- `SET OPTION` (every program option, SQL5066 order): supported; values QS/400 cannot honour refused SQL0084
- `CONNECT TO [USER ... USING ...]`, `CONNECT RESET`, `SET CONNECTION`, `RELEASE`, `DISCONNECT` (DRDA client, DUW): partial: programs' embedded SQL and the job-side requesters; queries, cursors, immediate statements and `PREPARE`/`EXECUTE` run remotely; remote input values, scrolling `FETCH`, `DESCRIBE`, `GET DIAGNOSTICS` refused SQL0084; SQL0842, 0843, 0752, 0950, 30080, 30082
- `RDBCNNMTH(*RUW)`: refused SQL0084 (accepted and ignored before)
- Three-part object names (`rdb.schema.table`), column names of four parts, `CREATE ALIAS` over a remote table: refused SQL0104 naming the whole reference; `schema.table.column` and `schema.table.*` are supported where `FROM` exposes the table under that name (no correlation name)
- `REFRESH TABLE`: refused SQL0084
- `ALTER TABLE ... ADD VERSIONING`: a history table in another schema refused SQL0084: BLOCKED(rel), a table and its history table are kept in one library
- Row permissions and column masks: a permission or mask in another schema than its table refused SQL0084: BLOCKED(rel), kept with the table; a user-defined function in a rule refused SQL0084: BLOCKED(rel), routines keep no `SECURED` attribute; `SECURED` on a function or trigger needs `*SECADM` and changes nothing else (masks are applied as rows are read, before any function or trigger sees them); `ACTIVATE NOT LOGGED INITIALLY` refused SQL0084
- QS/400's readings for temporal tables: rows there when system-time columns are added take `0001-01-01-00.00.00` and `9999-12-30-00.00.00`; a change made outside commitment control takes its own time row by row; a conflict between a row's begin and the time now is SQ20528 (57062); `SET OPTION SYSTIME = *NO` in an SQL routine refused SQL0084
- QS/400's reading for masks: a mask replaces a column's values as the table is read, after the predicates applied there (which see the stored values); joins, grouping and predicates applied later see the masked values, where IBM masks only the final result
- `CREATE TABLE/VIEW/INDEX/ALIAS` in QTEMP: supported; sequences and variables in QTEMP SQL0707; types, routines and triggers there refused SQL0084; a permanent view over a QTEMP table SQL7008

### 3. Queries

- `LATERAL`, `TABLE(fullselect)`, `TABLE(f(args)) AS x`: supported; a RIGHT or FULL lateral join, and a lateral or USING join as a MERGE source, refused SQL0084
- `FETCH FIRST n PERCENT`: refused SQL0104, as pub400
- `NULLS FIRST`, `NULLS LAST`: refused SQL0199, as pub400
- Common table expressions, chained and recursive, `CYCLE`: supported; `CYCLE ... USING` refused SQL0084
- OLAP: `ROW_NUMBER`, `RANK`, `DENSE_RANK`, `NTILE`, `PERCENT_RANK`, `CUME_DIST`, `LAG`/`LEAD` with `RESPECT/IGNORE NULLS`, `FIRST_VALUE`/`LAST_VALUE`/`NTH_VALUE`, `RATIO_TO_REPORT`, aggregates `OVER` with `ROWS` and `RANGE` frames: supported; `NTH_VALUE ... FROM LAST` refused SQL0084
- `LIKE_REGEX`: refused SQL0104, as pub400
- `ARRAY_EXISTS`, `XMLEXISTS`: refused SQL0084
- `USE AND KEEP ... LOCKS`, `WAIT FOR OUTCOME`, `USE CURRENTLY COMMITTED`: refused SQL0084
- `UPDATE ... FROM`: refused SQL0199, as pub400
- `FOR SYSTEM_TIME` after a view name: refused SQL0084: BLOCKED(rel), a period applies to a table read directly (a view may hold one, and is read-only)

### 4. DDL details

- `CHECK`: supported: comparisons, `AND/OR/NOT`, `IS NULL`, `BETWEEN`, `IN`, `LIKE`, arithmetic, concatenation, `UPPER LOWER LENGTH SUBSTR TRIM LTRIM RTRIM ABS MOD COALESCE`; other functions refused SQL0084
- `NOT ENFORCED`, `DEFERRABLE`, `ENABLE/DISABLE QUERY OPTIMIZATION`: refused SQL0084
- Identity columns: `START`, `INCREMENT`, `MINVALUE/MAXVALUE`, `CYCLE`, `CACHE`, `ORDER`, `BIGINT`/`DECIMAL`, `OVERRIDING SYSTEM/USER VALUE`, `IDENTITY_VAL_LOCAL()`: partial: a range past 19 digits refused SQL0084 (BLOCKED(rel)); `ORDER` kept, without effect on one system
- `IMPLICITLY HIDDEN`: refused SQL0084: BLOCKED(rel), queries have no hidden-column flag yet (IBM accepts it)
- `CREATE TABLE ... AS (query) WITH [NO] DATA`, `DEFINITION ONLY`: partial: expression columns take the types IBM derives (see "Result types before a row is read"); a column whose type is not worked out before a row is read (an untyped `NULL`, a function without a result-type rule) is refused SQL0084
- Views over joins, unions, grouping, expressions, views: partial: expression columns take the types IBM derives and derive them again when a table under the view is altered; a column whose type is not worked out is refused SQL0084, as in `CREATE TABLE AS`
- `CREATE TABLE ... LIKE`, `(LIKE t)`: supported; `INCLUDING IDENTITY`, `EXCLUDING COLUMN DEFAULTS`, `USING TYPE DEFAULTS` refused SQL0084
- `WITH [LOCAL \| CASCADED] CHECK OPTION` (SQL0161): partial: on views that stay logical files; refused SQL0084 on others
- `CREATE INDEX ... WHERE` (sparse): partial: conditions select/omit can express; others refused SQL0084
- Expression (derived) index keys: refused SQL0084: BLOCKED(rel), access paths hold no key expressions
- `INCLUDE` on an ordinary index: refused SQL0104, as IBM
- `VOLATILE`/`NOT VOLATILE` [`CARDINALITY`] on CREATE and ALTER TABLE: kept with the table (`*SQLINF` tag 19 `TABLE`); the planner uses a key that serves regardless of statistics and asks none for the table; `QSYS2.SYSTABLESTAT.VOLATILE` and `SYSPARTITIONSTAT.VOLATILE` show `1`/`0` as 7.5 does (7.1 has no such column); a second VOLATILE clause is SQL0104. `IN schema` is ignored with warning SQ20367 (01680) and `IN ASP n` is SQL0104, as on 7.1 and 7.5. `UNIT ANY|SSD` (tables and indexes) and `PAGESIZE 8|16|32|64|128|256|512` (indexes) are no-ops, as IBM documents them for a store with fixed pages and one media tier; any other unit is SQL0104 and any other page size SQL1583 (428DE), as IBM. Kit: `ddl/VOLATIL1` (pub400), `ddl/TBLOPTS` (primary)

### 5. Functions

- `ENCRYPT_AES`, `ENCRYPT_RC2`, `ENCRYPT_TDES`, `DECRYPT_*`, `GETHINT`: refused SQL0084: IBM's encrypted layout is unpublished, so nothing made here could be read there

### 7. Data types

- `CURRENT DECFLOAT ROUNDING MODE` and `SET` (7 modes): supported; a mode from a host variable refused SQL0084
- `FOR MIXED DATA`: refused SQL0604
- A LOB as an index or constraint key: refused SQL0350
- Changes through a read-only view: refused SQL0150
- `CLOB ... FOR BIT DATA`: refused SQL0683
- LOB locators, `FREE LOCATOR`: refused: BLOCKED(rel), the engine's locator table exists; the statements come with dynamic and embedded SQL
- `XMLTABLE`: partial: XQuery's `if`, `for`, `let`, `some` and `every` refused SQ16031, as pub400; an error found as rows are fetched comes at OPEN
- `XML` as a column type, `XMLPARSE(CONTENT)`, `XMLQUERY`, `XMLEXISTS`, `XMLVALIDATE`, `XSLTRANSFORM`: refused SQL0084
- `ROWID`, `DATALINK`: refused SQL0084
- SQL/JSON path filters, item methods, `**`, `@`, variables, `PASSING`: refused SQL0084 (pub400 runs them)
- `JSON_UPDATE`: refused SQL0204, as pub400 (7.5 has none)

### 8. Catalogs

- `QSYS2.SYSCOLAUTH`: present, always empty: BLOCKED(rel), the store keeps no column authorities
- Other `QSYS2` catalogs, `SYSIBM` metadata views: not present: SQL0204

### 9. Services, tools and interfaces

- `HISTORY_LOG_INFO`: partial: `GENERATE_SYSLOG` and `EOF_DELAY` refused SQL0443
- `SPOOLED_FILE_INFO`, `SYSTEM_STATUS` (table function): partial: timestamp filters refused SQL0443; `RESET_STATISTICS` not applied
- `DISPLAY_JOURNAL`: partial: `GENERATE_SYSLOG`, `EOF_DELAY` refused SQL0443; thread, remote and syslog columns null
- `OBJECT_LOCK_INFO`, `MEMORY_POOL_INFO`, `MEMORY_POOL`, `SYSTEM_ACTIVITY_INFO`, `ASP_INFO`, `SYSDISKSTAT`, `HARDWARE_RESOURCE_INFO`, `MEDIA_LIBRARY_INFO`, `COLLECTION_SERVICES_INFO`, `EXIT_POINT_INFO`, `EXIT_PROGRAM_INFO`, `ENVIRONMENT_VARIABLE_INFO`, `GROUP_PTF_INFO`, `SYSTOOLS.GROUP_PTF_DETAILS`, `TCPIP_INFO`, `IFS_OBJECT_PRIVILEGES`, `IFS_OBJECT_LOCK_INFO`: partial: columns QS/400 keeps no value for are null (listed per service in `services/`); `RESET_STATISTICS => 'YES'` refused SQL0443; job-level environment variables not shown
- `DATA_QUEUE_INFO`, `DATA_QUEUE_ENTRIES`, `SEND_DATA_QUEUE`, `RECEIVE_DATA_QUEUE`, `CLEAR_DATA_QUEUE`, `DATA_AREA_INFO`: partial: size, allocation, force and reclaim columns, the time an entry arrived and the sender's current user null; `ASYNCHRONOUS => 'YES'` SQL0443; `*LDA`, `*GDA`, `*PDA` SQL0443
- `SYSTOOLS.CHANGE_USER_PROFILE`: partial: preview or run; special-authority actions other than `*SAME` refused SQL0084
- `GENERATE_SQL`, `GENERATE_SQL_OBJECTS`: partial: tables, views, indexes, sequences, aliases with constraints, labels, grants and the drop, replace, unformatted, unqualified and system-name forms, laid out as pub400; other object types and options, and a table with system-time columns (BLOCKED(rel)), refused SQL0084; no member written in QTEMP
- `OVERRIDE_QAQQINI`: partial: tuning options kept as no-ops; options that change results or messages refused SQL0084 unless `*DEFAULT`
- `SET_SERVER_SBS_ROUTING`, `SET_PASE_SHELL_INFO` (SSH always starts QSH; no per-user shell is kept), `SYSTOOLS.LPRINTF`, `SYSTOOLS.GENERATE_SPREADSHEET`: refused SQL0084
- `STRSQL`: saved sessions (SQL6102, SQL6335, SQL7971), F13 options 1 to 4 (session attributes reshaping as pub400's, printer file, remove entries, save to a source file), SELECT output to display, printer (`QPQUPRFIL` report) and file, display formats (edited numbers, every date and time format, `*COMMA`), F19/F20 at pub400's column widths, F4 then F12: partial: output to a file supports options 1, 2, 4, 5; OUTMBR other than `*FILE`/`*FIRST` and OUTOPT(3) refused SQL0084; run at a real TN5250 session in QEMU steps 130 and 138
- `CONNECT`, `SET CONNECTION`, `RELEASE`, `DISCONNECT` in STRSQL: supported through the DRDA client; other statements go to the current remote server; a query there refused SQL0084 (BLOCKED(rel): no column descriptions come back)
- `RUNSQLSTM`, `RUNSQL`: partial: options checked (non-default `USRPRF`, `DYNUSRPRF`, `SAAFLAG`, `FLAGSTD` and values QS/400 cannot honour refused SQL0084; `ALWCPYDTA`, `ALWBLK`, `DLYPRP`, `TGTRLS` without effect); a SELECT in RUNSQLSTM or RUNSQL refused SQL0084 (severity 30), as pub400; not yet run end to end
- `CRTSQLRPGI` options: settings it does not apply refused SQL0084 (`RPGPPOPT`, `CONACC`, `DECFLTRND`, `SQLCURRULE`, `DECRESULT`, `SRTSEQ`, `DFTRDBCOL`, `DYNDFTCOL`, `SQLPATH`, `COMPILEOPT`, `DYNUSRPRF`, `SAAFLAG`, `FLAGSTD`), accepted and ignored before
- DRDA server (JDBC, ACS): partial: `EXCSQLSET`, `CALL` with result sets and output values (`SQLDTARD`), bind into packages; LOB locators refused SQL0084
- Other `SYSIBM` views (`_S` forms, `ROUTINES`, `PARAMETERS`, ...): not present: SQL0204
- The other 81 `QSQCLI` exports (`SQLGetInfo`, `SQLMoreResults`, the wide forms, descriptors, locators): not present: a program that imports one fails to bind (CPD5D02)
- `DSPSQLPKG`: not present: no such command on V7R1M0 either (CPD0030)
- `CRTSQLCI`, `CRTSQLCBLI`: not present
- `STRDBMON`, `ENDDBMON` (output file of the primary's 276-column `QQQDBMN` format): partial: record types 3018, 1000, 3000, 3001, 3003, 3010, 3014; programs, host servers, DDM and QAP monitored, STRSQL, RUNSQL and RUNSQLSTM not; `TYPE(*DETAIL)` writes the same records as `*SUMMARY` (no 3019); `FTR*` filters, `FTRSQLCODE`, `JOB` operator `*NE`, `HOSTVAR` other than `*BASIC`, thresholds, `INCSYSSQL(*YES)` refused CPF9898
- `PRTSQLINF` of `*PGM`/`*SRVPGM`: supported for programs `CRTSQLRPGI` makes from now on, laid out as pub400's; of `*SQLPKG` and `*JOB` refused SQL9011 (BLOCKED(rel))
- `ADDPFTRG` (`RPLTRG`, generated names, `ALWREPCHG`, `TRGUPDCND`, `THDSAFE`, `MLTTHDACN`), `RMVPFTRG`, `CHGPFTRG`, `DSPFD TYPE(*TRG)` with `OUTPUT(*OUTFILE)` (`QAFDTRG`): supported; other `DSPFD` outfile types refused CPD0084
- `*READ` triggers on record I/O, logical files (one based-on member) and SQL queries (once per row the scan keeps): supported; in a join the inner table fires for every row its scan keeps where the primary fires on matches only; refused SQL0084 where no program can be called (the service console)
- SQL changes firing external and SQL triggers: supported for statements of programs, the host server, DRDA, QAP, STRSQL, RUNSQL and RUNSQLSTM; refused SQL0084 from the service console
- Triggers from `CPYF` (insert triggers; a failure stops the copy with CPF2972), DFU and the DDM server: supported; `CPYF MBROPT(*UPDADD)` into a file with update triggers refused CPF502B; FTP and the service console still refused
- `ALWREPCHG(*NO)` on after triggers: supported: the program's own change of the row is not refused, as on the primary

### 9b. Performance

- Plan cache (statement text and naming, 512 MiB or 10,000 entries); `QSYS2.DUMP_PLAN_CACHE`, `CLEAR_PLAN_CACHE`, `CHANGE_PLAN_CACHE_SIZE` (`*JOBCTL`): partial: the parsed statement is cached, the access plan chosen again each run; the entry-selection parameters refused SQL0084; `QIBM_DB_SQLADM` not accepted (no function usage registry)
<!-- sql-refused:end -->

## Marker inventory

Every marker left in the tree, generated from it.

<!-- inventory:begin: generated by `cargo run -p kcbuild -- notes --update`; do not edit -->
215 markers in the tree.

| Marker | Where | Reason |
|---|---|---|
| `BLOCKED(rel)` | `database/db/src/odp/mod.rs` | a logical path over more than one member |
| `BLOCKED(rel)` | `database/db/src/util/cpyf/mod.rs` | an update by *UPDADD does not fire update |
| `BLOCKED(rel)` | `database/sql/src/dbmon/write.rs` | records are written with INSERT, which |
| `BLOCKED(rel)` | `database/sql/src/exec/catalog/objects2.rs` | variables record no |
| `BLOCKED(rel)` | `database/sql/src/exec/catalog/objects2.rs` | ( |
| `BLOCKED(rel)` | `database/sql/src/exec/catalog/periods.rs` | computed views have no LOB columns. |
| `BLOCKED(rel)` | `database/sql/src/exec/catalog/services/admin.rs` | adding or removing one special authority needs |
| `BLOCKED(rel)` | `database/sql/src/exec/catalog/services/admin.rs` | a statement runs in the storage service, which |
| `BLOCKED(rel)` | `database/sql/src/exec/catalog/services/gensql/format.rs` | the standards, obfuscation, temporal, additional |
| `BLOCKED(rel)` | `database/sql/src/exec/catalog/services/gensql/mod.rs` | routines, triggers, types, variables, schemas, |
| `BLOCKED(rel)` | `database/sql/src/exec/catalog/services/gensql/objects.rs` | system-time columns and periods are not generated. |
| `BLOCKED(rel)` | `database/sql/src/exec/catalog/services/jobs.rs` | no table of ended jobs). |
| `BLOCKED(rel)` | `database/sql/src/exec/catalog/services/procs.rs` | PRINT => 'PRINT' writes a spooled file of the |
| `BLOCKED(rel)` | `database/sql/src/exec/catalog/services/qaqqini.rs` | these options change results or messages |
| `BLOCKED(rel)` | `database/sql/src/exec/column.rs` | an 8-byte counter" |
| `BLOCKED(rel)` | `database/sql/src/exec/column.rs` | queries have no implicitly hidden column yet".into(), |
| `BLOCKED(rel)` | `database/sql/src/exec/dml.rs` | MERGE into a view through its INSTEAD OF triggers. |
| `BLOCKED(rel)` | `database/sql/src/exec/func/services.rs` | the encoding modes pub400 accepts are not |
| `BLOCKED(rel)` | `database/sql/src/exec/grant.rs` | the store keeps no column authorities. |
| `BLOCKED(rel)` | `database/sql/src/exec/locator.rs` | locator host variables (`SQL TYPE IS CLOB_LOCATOR`), |
| `BLOCKED(rel)` | `database/sql/src/exec/mod.rs` | statements run where no trigger program can |
| `BLOCKED(rel)` | `database/sql/src/exec/qtemp.rs` | routines, types and triggers in QTEMP need their |
| `BLOCKED(rel)` | `database/sql/src/exec/rcac/mod.rs` | routines keep no SECURED attribute" |
| `BLOCKED(rel)` | `database/sql/src/exec/rcac/mod.rs` | kept with the table".into(), |
| `BLOCKED(rel)` | `database/sql/src/exec/reads.rs` | the primary reads a join's inner table by the join's |
| `BLOCKED(rel)` | `database/sql/src/exec/reads.rs` | a context with no job (the service console, the |
| `BLOCKED(rel)` | `database/sql/src/exec/reads.rs` | a join or multi-format logical file's rows are |
| `BLOCKED(rel)` | `database/sql/src/exec/rename.rs` | the views over it keep its name in their query. |
| `BLOCKED(rel)` | `database/sql/src/exec/routine/call.rs` | this interface runs statements in the database |
| `BLOCKED(rel)` | `database/sql/src/exec/routine/compound.rs` | this interface runs statements in the database |
| `BLOCKED(rel)` | `database/sql/src/exec/routine/create.rs` | distinct types need strong typing in the engine. |
| `BLOCKED(rel)` | `database/sql/src/exec/routine/create.rs` | an external table function is called for each row |
| `BLOCKED(rel)` | `database/sql/src/exec/routine/extfunc.rs` | PARAMETER STYLE GENERAL gives the result as the |
| `BLOCKED(rel)` | `database/sql/src/exec/routine/extfunc.rs` | an external table function is called once per row |
| `BLOCKED(rel)` | `database/sql/src/exec/routine/extfunc.rs` | a statement run where no program can be called |
| `BLOCKED(rel)` | `database/sql/src/exec/routine/extfunc.rs` | a scan holding the store open cannot give it back. |
| `BLOCKED(rel)` | `database/sql/src/exec/schema.rs` | IBM's SYSCHKCST, SYSCSTDEP, |
| `BLOCKED(rel)` | `database/sql/src/exec/table.rs` | IBM keeps the views and indexes over a replaced |
| `BLOCKED(rel)` | `database/sql/src/exec/temporal/alter.rs` | history tables beside their table only".into(), |
| `BLOCKED(rel)` | `database/sql/src/exec/trigger/instead.rs` | a data change table reference over a view whose |
| `BLOCKED(rel)` | `database/sql/src/exec/trigger/instead.rs` | a positioned change of a view through its |
| `BLOCKED(rel)` | `database/sql/src/exec/trigger/mod.rs` | a view's LOB values in an INSTEAD OF |
| `BLOCKED(rel)` | `database/sql/src/exec/trigger/mod.rs` | a column whose storage is not a routine variable's. |
| `BLOCKED(rel)` | `database/sql/src/exec/trigger/mod.rs` | a transition table's rows would share the |
| `BLOCKED(rel)` | `database/sql/src/exec/udt/mod.rs` | a variable, routine parameter or result, or sequence of |
| `BLOCKED(rel)` | `database/sql/src/exec/udt/typing.rs` | a quantified or `IN` subquery's column is not typed |
| `BLOCKED(rel)` | `database/sql/src/exec/view.rs` | IBM keeps views over a replaced view when |
| `BLOCKED(rel)` | `database/sql/src/exec/view.rs` | a view that is not a logical file is read only, so |
| `BLOCKED(rel)` | `database/sql/src/exec/view.rs` | a period over a view's tables" |
| `BLOCKED(rel)` | `database/sql/src/options.rs` | the job's connections follow the distributed unit |
| `BLOCKED(rel)` | `database/sql/src/parse/ddl.rs` | derived keys need key expressions in the |
| `BLOCKED(rel)` | `database/sql/src/parse/json.rs` | XQuery beyond XMLTABLE's paths (XMLQUERY, |
| `BLOCKED(rel)` | `database/sql/src/parse/mod.rs` | an XML column needs a stored field type (DB_FORMAT |
| `BLOCKED(rel)` | `database/sql/src/parse/mod.rs` | a distinct type is a column's or a CAST's |
| `BLOCKED(rel)` | `database/sql/src/pl/compile.rs` | a CALL passes values, and an array |
| `BLOCKED(rel)` | `database/sql/tests/trigger.rs` | in exec::reads); every row its scan keeps here. |
| `BLOCKED(rel)` | `docs/DB_OPEN_QUESTIONS.md` | the database |
| `NEEDS-CODY` | `docs/DIRSRV.md` | §17 item 5). A failed bind as an OS profile also |
| `NEEDS-CODY` | `docs/DIRSRV.md` | 17. |
| `NEEDS-CODY` | `docs/DIRSRV.md` | item 5 |
| `NEEDS-CODY` | `docs/DIRSRV.md` | Apache Directory Studio, the primary's administrator view, publishing to and from the primary |
| `NEEDS-CODY` | `docs/HOSTSVR.md` | in docs/SNMP.md |
| `NEEDS-CODY` | `docs/NFS.md` | IBM's user, section 12), as the service's own |
| `NEEDS-CODY` | `docs/NFS.md` | IBM's own `HOSTOPT` form in `/etc/exports` and what its |
| `NEEDS-CODY` | `docs/NFS.md` | the primary's `EXPE0100` |
| `NEEDS-CODY` | `docs/NFS.md` | settled by mounting the primary's export as a UID whose profile is disabled); none: the anonymous user |
| `NEEDS-CODY` | `docs/NFS.md` | 12. |
| `BLOCKED(rel)` | `docs/PHASE12.md` | SAVLICPGM writes no IFS records, RSTLICPGM restores none |
| `BLOCKED(rel)` | `docs/PHASE12.md` | at jobcmd.rs:153 |
| `BLOCKED(rel)` | `docs/PHASE12.md` | (b855a775) |
| `NEEDS-CODY` | `docs/PHASE12.md` | the primary has no QAUDJRN |
| `BLOCKED(rel)` | `docs/PHASE12.md` | `DB_OPEN_QUESTIONS.md` (Utilities) \| what an RPG program sees in a `*USA` time field's buffer \| §1: an RPG program on pub400 \| settled on pub400; the buffer form |
| `NEEDS-CODY` | `docs/PHASE12.md` | (a JTOpen probe) |
| `NEEDS-CODY` | `docs/PHASE12.md` | needs a test user profile on the primary |
| `NEEDS-CODY` | `docs/PHASE12.md` | physical tape acceptance |
| `NEEDS-CODY` | `docs/PHASE12.md` | `UI_OPEN_QUESTIONS.md` 4, 6, 8, 12 \| start-up response record; keys that carry data; the printer data stream; SST's audit code \| §1: the primary's telnet \| 4 closed; 6 open (a display-file probe); 8 a |
| `NEEDS-CODY` | `docs/PHASE12.md` |  |
| `NEEDS-CODY` | `docs/PHASE12.md` | ": Proxmox, ESXi, Workstation, VirtualBox, Hyper-V Gen2 and the Dell checklists; also try booting the ISO as a CD on real firmware \| open |
| `NEEDS-CODY` | `docs/PHASE12.md` (2) |  |
| `NEEDS-CODY` | `docs/PHASE12.md` | 11 above) |
| `BLOCKED(rel)` | `docs/PHASE3.md` | `RCVJRNE`'s |
| `BLOCKED(rel)` | `docs/PHASE9.md` | no ILE binding of `QSOSSLSR` (`gsk_*`) exists; `net/tls` has the semantics only (`docs/CERTS.md`), so `CONFIG_H` is built without `HAVE_SSLAPI` |
| `BLOCKED(rel)` | `docs/PHASE9.md` | `SIIOF` and `SIIMF` copy `QSYSINC/QRPGLESRC,FCNTL` and `SYSSTAT`, IBM's headers, which QS/400 does not ship; `JSONPARSE` is a `DATA-INTO` parser (see "Blocked" above) |
| `NEEDS-CODY` | `docs/QUALIFIED_HARDWARE.md` | its own disk and powered down cleanly. Everything listed as |
| `NEEDS-CODY` | `docs/QUALIFIED_HARDWARE.md` | Proxmox VE 8 \| OVMF \| virtio-scsi (default), virtio-blk, SATA \| virtio-net \| `Default` VGA, serial \| QEMU guest agent option |
| `NEEDS-CODY` | `docs/QUALIFIED_HARDWARE.md` | VMware ESXi 8 \| EFI \| PVSCSI, LSI Logic SAS, SATA, NVMe \| vmxnet3, e1000e \| SVGA through the GOP \| none (VMware Tools is not offered); vsock |
| `NEEDS-CODY` | `docs/QUALIFIED_HARDWARE.md` | VMware Workstation 17 \| EFI \| as ESXi \| vmxnet3, e1000e \| as ESXi \| none; vsock |
| `NEEDS-CODY` | `docs/QUALIFIED_HARDWARE.md` | Oracle VirtualBox 7 \| EFI \| AHCI (SATA), virtio-scsi, NVMe \| Intel PRO/1000 (e1000), virtio-net \| VBoxVGA/VMSVGA through the GOP \| none |
| `NEEDS-CODY` | `docs/QUALIFIED_HARDWARE.md` | Microsoft Hyper-V, Generation 2 \| UEFI \| SCSI (storvsc) \| synthetic (netvsc) \| Gen2 EFI framebuffer \| none; vsock (hv_sock) |
| `NEEDS-CODY` | `docs/QUALIFIED_HARDWARE.md` | Dell PowerEdge with PERC H330 in HBA mode, 4 x 1 TB SSD (reference physical target, `HARDWARE_NOTES.md`) \| UEFI \| MegaRAID (`megaraid_sas`) \| the board's Broadcom or Intel ports \| iDRAC/Matrox VGA thr |
| `NEEDS-CODY` | `docs/QUALIFIED_HARDWARE.md` | hypervisor checklists |
| `NEEDS-CODY` | `docs/QUALIFIED_HARDWARE.md` | the Dell with the PERC H330 |
| `NEEDS-CODY` | `docs/SECURITY.md` | with directory auditing on for a test instance on the |
| `NEEDS-CODY` | `docs/SECURITY.md` | an `ST` entry of the primary |
| `NEEDS-CODY` | `docs/SNMP.md` | 11. |
| `NEEDS-CODY` | `docs/SQL.md` | `sql::objects` |
| `BLOCKED(rel)` | `docs/SQL.md` | a pair crosses libraries in save and restore) \| pub400 \| `sql --test temporal` |
| `BLOCKED(rel)` | `docs/SQL.md` | pub400 \| `sql --test rcac` |
| `BLOCKED(rel)` | `docs/SQL.md` | none \| |
| `BLOCKED(rel)` | `docs/SQL.md` | primary \| `sqlpl/ARRAYS` |
| `BLOCKED(rel)` | `docs/SQL.md` | primary \| |
| `BLOCKED(rel)` | `docs/SQL.md` | primary \| `trigger/TRGSTMT`, `trigger/TRGINST`, `trigger/TRGINSTS`, `sql::trigger` |
| `BLOCKED(rel)` | `docs/SQL.md` | the store keeps no column authorities) \| primary \| `ddl/SHOPGRT1` |
| `BLOCKED(rel)` | `docs/SQL.md` | pub400 \| `sql --test temporal` |
| `BLOCKED(rel)` | `docs/SQL.md` | `ORDER` kept, without effect on one system \| primary \| `integrity/IDENTITY` |
| `BLOCKED(rel)` | `docs/SQL.md` | queries have no hidden-column flag yet (IBM accepts it) \| pub400 \| `integrity/AUDITCOL` |
| `BLOCKED(rel)` | `docs/SQL.md` | access paths hold no key expressions \| primary \| `ddl/INDEXEXT` |
| `BLOCKED(rel)` | `docs/SQL.md` | the engine's locator table exists; the statements come with dynamic and embedded SQL \| none \| |
| `BLOCKED(rel)` | `docs/SQL.md` | the store keeps no column authorities \| pub400 \| `sql::objects` |
| `BLOCKED(rel)` | `docs/SQL.md` | pub400 (shape; `DNS_LOOKUP_IP` from `oracle/netdiag/sql-services.txt`) \| `sql::services` |
| `BLOCKED(rel)` | `docs/SQL.md` | refused SQL0084; no member written in QTEMP \| pub400 \| `services/GENSQL` |
| `BLOCKED(rel)` | `docs/SQL.md` | no column descriptions come back) \| none \| |
| `BLOCKED(rel)` | `docs/SQL.md` | pub400 \| `rpgc::prtsqlinf` |
| `BLOCKED(rel)` | `docs/SQL.md` | External table functions; `GENERAL` style external functions; `DBINFO`; external functions during an in-place scan or from the service console: refused SQL0084: |
| `BLOCKED(rel)` | `docs/SQL.md` | Array parameters, array arguments in `CALL`: refused SQL0084: |
| `BLOCKED(rel)` | `docs/SQL.md` | Distinct types as SQL PL variables or parameters, sequence types: refused SQL0084: |
| `BLOCKED(rel)` | `docs/SQL.md` | `FOR EACH STATEMENT`, `REFERENCING OLD TABLE/NEW TABLE`, `INSTEAD OF` on views: partial: a statement trigger is called once its statement has changed every row, with no record, and also when it change |
| `BLOCKED(rel)` | `docs/SQL.md` | the store keeps no column authorities) |
| `BLOCKED(rel)` | `docs/SQL.md` | a table and its history table are kept in one library |
| `BLOCKED(rel)` | `docs/SQL.md` | kept with the table; a user-defined function in a rule refused SQL0084: |
| `BLOCKED(rel)` | `docs/SQL.md` | routines keep no `SECURED` attribute; `SECURED` on a function or trigger needs `*SECADM` and changes nothing else (masks are applied as rows are read, before any function or trigger sees them); `ACTIV |
| `BLOCKED(rel)` | `docs/SQL.md` | a period applies to a table read directly (a view may hold one, and is read-only) |
| `BLOCKED(rel)` | `docs/SQL.md` | `ORDER` kept, without effect on one system |
| `BLOCKED(rel)` | `docs/SQL.md` | queries have no hidden-column flag yet (IBM accepts it) |
| `BLOCKED(rel)` | `docs/SQL.md` | access paths hold no key expressions |
| `BLOCKED(rel)` | `docs/SQL.md` | the engine's locator table exists; the statements come with dynamic and embedded SQL |
| `BLOCKED(rel)` | `docs/SQL.md` | the store keeps no column authorities |
| `BLOCKED(rel)` | `docs/SQL.md` | refused SQL0084; no member written in QTEMP |
| `BLOCKED(rel)` | `docs/SQL.md` | no column descriptions come back) |
| `BLOCKED(rel)` | `docs/SQL.md` | `PRTSQLINF` of `*PGM`/`*SRVPGM`: supported for programs `CRTSQLRPGI` makes from now on, laid out as pub400's; of `*SQLPKG` and `*JOB` refused SQL9011 ( |
| `NEEDS-CODY` | `docs/SQL.md` | JTOpen `DatabaseMetaData` diff clean; ACS Run SQL Scripts checklist signed off \| `DatabaseMetaData`: met, QEMU step 132 agrees with the primary's `metadata.out` line for line; ACS checklist: |
| `BLOCKED(rel)` | `docs/SQL.md` | in `net/hostserver/src/database/catalog.rs`). |
| `BLOCKED(rel)` | `docs/SQL.md` | in `work/qsjob/src/console/drda.rs`). |
| `NEEDS-CODY` | `docs/SQL.md` | ACS Run SQL Scripts checklist ( |
| `NEEDS-CODY` | `docs/SQL.md` | ( |
| `BLOCKED(rel)` | `docs/STORAGE_SERVICE.md` | until each can reach its job). DFU |
| `BLOCKED(rel)` | `docs/STORAGE_SERVICE.md` | the service console has no job runtime). `MODE DB2SQL` after |
| `BLOCKED(rel)` | `docs/STORAGE_SERVICE.md` | `ALWREPCHG(*NO)` on an after trigger does not yet |
| `BLOCKED(rel)` | `docs/STORAGE_SERVICE.md` | refuse the program's own change of the same record ( |
| `BLOCKED(rel)` | `docs/SYSAPI.md` | the DRDA requester), and a CLI call made by a procedure |
| `NEEDS-CODY` | `docs/TCPIP.md` | a `TRCCNN` listing of the primary |
| `BLOCKED(rel)` | `docs/TCPIP.md` | the TLS stack has no tap for plain data yet), |
| `BLOCKED(rel)` | `docs/TCPIP.md` | no trace is kept as a spooled file to |
| `NEEDS-CODY` | `docs/TCPIP.md` | the primary's codes, from an `ST` entry of each |
| `BLOCKED(rel)` | `docs/TCPIP.md` | IBM's display was not captured; the QSH terminal display is used); TSIG, the update timeout, UDP interval and retries, TCP, debug, `TOSTMF` \| `LOCALHOST(*YES)` (`nsupdate -l`: QS/400 runs no local nam |
| `BLOCKED(rel)` | `docs/TCPIP.md` | the service until the servers answer ( |
| `BLOCKED(rel)` | `docs/TCPIP.md` | VT and 3270 sessions and |
| `BLOCKED(rel)` | `docs/WORKMGMT.md` | a program running |
| `NEEDS-CODY` | `ifs/ifscmd/src/mfsinf.rs` | IBM's wording for an NFS mount (section 12). |
| `BLOCKED(rel)` | `lic/slic/src/cpp/compdiags.rs` | `OPTION(*EVENTF)` is accepted by every compiler command |
| `BLOCKED(rel)` | `lic/slic/src/cpp/dbmoncmd.rs` | a monitor watches one job or every job. |
| `BLOCKED(rel)` | `lic/slic/src/cpp/dbmoncmd.rs` | the planner makes no time or storage estimate a |
| `BLOCKED(rel)` | `lic/slic/src/cpp/dbmoncmd.rs` | query options come from OVERRIDE_QAQQINI, not a |
| `BLOCKED(rel)` | `lic/slic/src/cpp/jrncmd.rs` | CMPJRNIMG's entry selection (sequence numbers, |
| `BLOCKED(rel)` | `lic/slic/src/cpp/jrncmd.rs` | a receiver range other than *CURRENT is not taken. |
| `BLOCKED(rel)` | `lic/slic/src/cpp/rpg/mod.rs` | CRTPGM does not carry a module's statements. |
| `BLOCKED(rel)` | `lic/slic/src/cpp/savcmd.rs` | SAVSAVFDTA's OUTPUT(*PRINT\|*OUTFILE) listing and |
| `BLOCKED(rel)` | `lic/slic/src/cpp/sqlinfcmd.rs` | the plan cache (`sql::exec::plan::cache`) keeps |
| `BLOCKED(rel)` | `lic/slic/src/cpp/sqlinfcmd.rs` | a package's statements are kept (`db::sqlpkg`) |
| `BLOCKED(rel)` | `lic/slic/src/cpp/trccmd.rs` | SET(*FORMAT) needs a trace kept as a spooled file. |
| `BLOCKED(rel)` | `lic/slic/src/cpp/trccmd.rs` | the TLS stack has no tap for plain data yet. |
| `NEEDS-CODY` | `lic/slic/src/stgsvc/nfs/mod.rs` | IBM's, |
| `BLOCKED(rel)` | `lic/slic/src/stgsvc/sqlhost.rs` | the request holds the service until it answers |
| `BLOCKED(rel)` | `lic/slic/src/stgsvc/sqlhost.rs` | commands whose processing program runs in the |
| `BLOCKED(rel)` | `lic/slic/src/stgsvc/sqlhost.rs` | the job's own variables live in the job; the |
| `BLOCKED(rel)` | `lic/slic/src/stgsvc/sqlhost.rs` | the lookup holds the service until the name |
| `BLOCKED(rel)` | `lic/slic/src/svc/db/trgout.rs` | the other DSPFD outfile formats (QAFDBASI, QAFDMBR, |
| `NEEDS-CODY` | `lic/svctools/src/dst/partitions.rs` | the primary's own panel |
| `BLOCKED(rel)` | `licpgm/lpstore/src/savfile.rs` | the system's own directories exist already. |
| `BLOCKED(rel)` | `net/accessweb/src/routes/db/copy.rs` | a file on the system is read through the Files area's trait, not built at this level; refused with XWA0099. |
| `BLOCKED(rel)` | `net/accessweb/src/routes/db/mod.rs` | without QS00NAV installed the link has no page; the handoff's Columns page embedded in this product is not built. |
| `BLOCKED(rel)` | `net/drdar/src/session.rs` | the client sends no input values (SQLDTA) yet. |
| `BLOCKED(rel)` | `net/hostserver/src/database/catalog.rs` | distinct types (SQLUDTS) and routine parameters |
| `BLOCKED(rel)` | `net/httpd/src/serve/handle.rs` | CGI programs do not run; a ScriptAlias |
| `NEEDS-CODY` | `net/nettools/src/trace/listing.rs` | a `TRCCNN SET(*OFF)` listing from |
| `BLOCKED(rel)` | `rpg/compiler/src/ctl.rs` | the key checks of *STRICTKEYS are not made. |
| `BLOCKED(rel)` | `rpg/compiler/src/ctl.rs` | the listing has no CCSID conversion section. |
| `BLOCKED(rel)` | `rpg/compiler/src/decl.rs` | the null indicator travels right after its |
| `BLOCKED(rel)` | `runtime/sqlcli/src/exec/conn.rs` | a connection to another relational database |
| `BLOCKED(rel)` | `runtime/sysapi/src/job.rs` | a job knows the shipped descriptions only; one made or |
| `BLOCKED(rel)` | `runtime/sysapi/src/netsts.rs` | the entry type values of QtocRmvARPTblE were not captured. |
| `BLOCKED(rel)` | `tools/conformance/rpg/known.txt` | in the database's buffer conversion |
| `BLOCKED(rel)` | `tools/conformance/rpg/known.txt` | SQL058 a SENSITIVE cursor is refused with SQL0243: QS/400 reads a cursor's rows when it opens ( |
| `BLOCKED(rel)` | `tools/conformance/sql/known.txt` | integrity/AUDITCOL   # engine: IMPLICITLY HIDDEN refused (SQL0084, |
| `BLOCKED(rel)` | `tools/conformance/sql/known.txt` | ARRAY_EXISTS is 7.2+ (SQL0199 on 7.1); an array parameter of a function is SQ20441 there, SQL0084 here; UNNEST of a constructor is SQL0104 there, SQ20441 here |
| `BLOCKED(rel)` | `tools/conformance/sql/known.txt` | in udt::typing::check) |
| `NEEDS-CODY` | `tools/pesign/src/keys/mod.rs` | the real one is made with `pesign |
| `BLOCKED(rel)` | `ui/uim/pnlgrp/QGWCDSKS.pnlgrp` | headings and decimal columns sit on a hand grid this renderer does not make (work2_panels::wrkdsksts); it needs a display file with a command line |
| `BLOCKED(rel)` | `ui/uim/pnlgrp/QGWCPOOL.pnlgrp` | the primary's display is a display file on a hand grid this renderer does not make; it needs a display file with a command line |
| `BLOCKED(rel)` | `ui/uim/pnlgrp/QGWCSSTS.pnlgrp` | the primary's display is a display file on a hand grid this renderer does not make (as WRKACTJOB's); it needs a display file with a command line |
| `BLOCKED(rel)` | `ui/uim/tests/object_panels.rs` | the golden runs the message text through column 80 into column 1 of the next row; output fields do not wrap rows yet"] |
| `BLOCKED(rel)` | `ui/uim/tests/system2_panels.rs` | the golden runs the 32-character signature past column 80 into column 1 of row 18; output fields do not wrap rows yet"] |
| `NEEDS-CODY` | `ui/uim/tests/system2_panels.rs` | no golden; the primary has no QAUDJRN (DSPSECAUD: journal exists NO), see docs/SEC_OPEN_QUESTIONS.md"] |
| `BLOCKED(rel)` | `work/qsjob/src/command/dns.rs` | IBM's interactive NSLOOKUP display was not |
| `BLOCKED(rel)` | `work/qsjob/src/command/dns.rs` | IBM's interactive NSUPDATE display was not |
| `BLOCKED(rel)` | `work/qsjob/src/command/exits.rs` | a program running past the wait time it asked for |
| `BLOCKED(rel)` | `work/qsjob/src/command/ftp.rs` | no trigger programs called here; a file with |
| `BLOCKED(rel)` | `work/qsjob/src/command/rcvjrne.rs` | RCVJRNE passes *TYPE1 entries one at a time from |
| `BLOCKED(rel)` | `work/qsjob/src/command/telnet.rs` | the TELNET client does not make TLS sessions. |
| `BLOCKED(rel)` | `work/qsjob/src/command/telnet.rs` | a server that will not run 5250 (VT or 3270 |
| `BLOCKED(rel)` | `work/qsjob/src/console/drda.rs` | the requester's query brings no column descriptions |
| `BLOCKED(rel)` | `work/qsjob/src/console/jobcmd.rs` | another job's call stack needs a request the |
| `BLOCKED(rel)` | `work/qsjob/src/devtools/isql/prompts.rs` | F6, F10, F11, F14, F15, F19, F20 and F24 of |
| `BLOCKED(rel)` | `work/qsjob/src/devtools/isql/prompts.rs` | the WHERE display after this one is not |
| `BLOCKED(rel)` | `work/qsjob/src/qapsql/mod.rs` | QAP's Executed has no output values (a later |
| `BLOCKED(rel)` | `work/qsjob/src/qapsql/mod.rs` | `Executed` names one cursor, so a second set is not |
| `BLOCKED(rel)` | `work/qsjob/src/work/httpafw/cmd.rs` | the bridge waits 120 seconds for the job's thread; a longer command |
| `BLOCKED(rel)` | `work/qsjob/src/work/httpafw/msgs.rs` | the sender is the qualified job; a message a user typed here names |
| `BLOCKED(rel)` | `work/qsjob/src/work/httpafw/print.rs` | no command or service request a web job may use puts a spooled file at the top of a queue (QAP's move does, on its own connection job only); refused with XWA0099. |
| `BLOCKED(rel)` | `work/qsjob/src/work/httpafw/s5250.rs` | a session to another system goes through that system's own Access for Web; refused with QAD1002. |
| `BLOCKED(rel)` | `work/qsjob/src/work/httpafw/s5250.rs` | the display shows and types CCSID 37; the session's CCSID goes to the server as CODEPAGE only. |
| `BLOCKED(rel)` | `work/qsjob/src/work/httpafw/system.rs` | the password approval program (QPWDVLDPGM) is not called from a web job; refused with CPF22D3 while one is set. |
| `BLOCKED(rel)` | `work/qsjob/src/work/httpsvr.rs` | validation lists (*VLDL) do not exist; a PasswdFile |
| `BLOCKED(rel)` | `work/qsjob/src/work/qap/debug/own.rs` | stops are breakpoints, steps and entry points only; the |
| `NEEDS-CODY` | `work/wm/src/obj/shipped.rs` | DSPCLS of the primary's). |
<!-- inventory:end -->

## Before shipping (Cody)

The SNMP `NEEDS-CODY` items (`SNMP.md` §11): the agent's jobs and its
journal on the primary; an IANA Private Enterprise Number for Quartz
Systems; a walk of the primary's agent for `tools/snmptest` to compare;
LibreNMS or Zabbix polling QS/400 and a trap collector receiving its
traps; where IBM keeps SNMP users; the syntaxes of `QSYS/QANMMIB`'s
`IBMCLTM` and `IBMRWS`; `ZCAT0100`'s layout and the trap manager's
messages.

The SQL items not settled by an oracle: pub400 refuses this account
the security administrator's authority, so the create path of row
permissions and column masks, `SQ20528` and the code IBM gives for a
function not `SECURED` in a rule are QS/400's reading (`SQL.md` §9a).

Whether `sql-info` may stay re-locked
without a version bump (its additions are new tags an older system never
reads).

Then the `v1.3.0` tag.
