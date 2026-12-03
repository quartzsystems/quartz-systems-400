# SNMP

QS/400's SNMP agent, its trap manager, the manager APIs and the
commands that configure them (handoff 04, V1R2M0). A monitoring system
polls QS/400 the way it polls IBM i: `STRTCPSVR *SNMP`, the agent's jobs
in `QSYSWRK`, IBM's commands, the standard MIBs, IBM's enterprise MIBs
where QS/400 has the data, and traps.

The oracles' facts are in `tools/conformance/oracle/snmp/README.md`.
Neither oracle runs an agent, so the wire is built from the RFCs; the
commands, prompts, menus, messages, files and API names are IBM's,
settled on the oracles.

## 1. What is built where

| Piece | Where |
|---|---|
| BER, OIDs, SMI values, PDUs, v1/v2c/v3 messages, USM, VACM, engine IDs, a manager client | `net/snmp` (no store, no job; neutral) |
| the MIB tree and every MIB module over a `Host` trait | `net/snmp/src/mib/` |
| the agent: message processing, dispatch, traps, logging hooks | `net/snmp/src/agent/` |
| the configuration model and `QATOSCFG`'s records | `net/snmp/src/config/` |
| the service's side: the configuration in `QUSRSYS`, the v3 keys sealed, the requests 1580-1599 | `lic/slic/src/stgsvc/snmp/`, `work/stg/src/snmp.rs` |
| the commands' processing programs | `lic/slic/src/cpp/snmpcmd.rs` |
| the jobs `QTMSNMP`, `QSNMPSA` and the trap manager | `work/qsjob/src/work/snmp/` |
| `*SNMP` in the servers framework | `net/servers` (`framework/snmp.rs`) |
| the manager APIs `QTOMEAPI`, the refused DPI API `QTOSSAPI` | `runtime/snmpmgr` |
| the QSH tools `snmpget`, `snmpgetnext`, `snmpwalk`, `snmpbulkwalk`, `snmpset`, `snmptrap` | `qsh/qsh-utils/src/net/snmp/` |
| the independent test manager | `tools/snmptest` (outside the workspace, its own `Cargo.lock`) |

## 2. Protocol (`net/snmp`)

- SNMPv1 (RFC 1157), v2c (RFC 1901, 3416) and v3 (RFC 3412, 3414,
  3415) over UDP 161, IPv4 and IPv6. No TCP transport.
- PDUs: Get, GetNext, GetBulk, Set, Response, v1 Trap, SNMPv2-Trap,
  Inform, Report. A message larger than `CHGSNMPA BLKSIZE` (7.5; 484 is
  the floor RFC 3417 sets) answers `tooBig` (v1) or is cut as RFC 3416
  §4.2.3 says for GetBulk.
- USM: authentication `usmHMACMD5AuthProtocol`,
  `usmHMACSHAAuthProtocol` (RFC 3414) and `usmHMAC128SHA224`,
  `192SHA256`, `256SHA384`, `384SHA512` (RFC 7860); privacy
  `usmDESPrivProtocol` (RFC 3414) and `usmAesCfb128Protocol` (RFC 3826),
  and AES-192 and AES-256 in CFB with the key extension of
  draft-blumenthal-aes-usm-04 (what Net-SNMP calls `AES192`/`AES256`).
  Keys from passwords by RFC 3414 §A.2 (1 MiB of the repeated password),
  localized to the engine ID. The timeliness window is 150 seconds.
  IBM's commands name only `*HMACMD5`, `*HMACSHA`, `*CBCDES` and
  `*CFBAES`; the other protocols are QS/400's additions (§5).
- VACM (RFC 3415): groups, access entries by security model and level,
  views of included and excluded subtrees with masks;
  `isAccessAllowed`'s answers and the counters it moves.
- Engine ID (RFC 3411 §5): `80 00 xx xx 04` and the text
  `QS400-` followed by `QSRLNBR`, under Quartz's enterprise number (§9);
  `CHGSNMPA SNMPENGID` sets another. Engine boots are kept with the
  configuration and counted at each start of the agent; at 2147483647
  the agent stops with `TCP401E`, as RFC 3414 §2.2.2 says.
- Communities: up to 256 bytes. `ASCIICOM(*YES)` (the default)
  compares the community as ASCII bytes of the name typed; `*NO` as the
  CCSID 37 bytes (IBM's translate choice).
- The manager client (`client.rs`): one request with retries and a
  timeout, v3 discovery (engine ID, boots and time from the Report),
  walks with GetNext or GetBulk. The QSH tools, `QTOMEAPI` and the trap
  sender use it. `tools/snmptest` does not.

## 3. Configuration

### 3.1 The model

| Item | Command | Kept in |
|---|---|---|
| system description, contact, location; authentication traps, autostart, the default object access and logs; trap managers; v3 allowed; subagent timeouts; duplicate IDs; engine ID and boots; the local trap manager, block size, additional information, statistics interval | `CHGSNMPA` | `QATOSCFG` type `1` |
| communities: name, ASCII, addresses (up to 300, or `*ANY`), object access, logs | `ADDCOMSNMP`, `CHGCOMSNMP`, `RMVCOMSNMP` | type `2` |
| v3 users: name, authentication and privacy protocols, keys, storage type, logs | `ADDUSRSNMP`, `CHGUSRSNMP`, `RMVUSRSNMP` | type `3`; the keys sealed |
| VACM rules: name, include or exclude, view type, OIDs, users | `ADDVACSNMP`, `CHGVACSNMP`, `RMVVACSNMP` | type `4` |

`QUSRSYS/QATOSCFG` has IBM's record layout (`SNMPTYPE` CHAR 1,
`SNMPKEY1` CHAR 266, `SNMPDATA` CHAR 33) and IBM's file name, so
`SAVLIB QUSRSYS` carries the configuration and a program that reads the
file finds it. The bytes inside a record are QS/400's own (IBM's are not
documented): the key names the item (a community's name, a user's name,
a rule's name, padded), the data holds the item's fixed values, and a
record whose values do not fit continues in records with the same type
and key and a sequence byte. The format is frozen in `fmtcheck` as
`snmpcfg` version 1 when the handoff ends. `QATOSCFGBK` is the copy
`CHGSNMPA` and the community, user and rule commands write first, as
IBM's 7.5 file of that name.

The shipped configuration is IBM's: the community `public`, `*ANY`
address, `OBJACC(*READ)`; `CHGSNMPA`'s values as the primary shows them
(the oracle README). `QSSECCHK` reports the `public` community and any
community with `*WRITE` from `*ANY` (§8).

### 3.2 v3 keys

A user's authentication and privacy keys are stored localized to the
agent's engine ID, sealed under the LIC's stash key as the QSI identity
is (`stgsvc/qsi/keep.rs`, `certs::stash::Sealer`). `KEYTYPE(*NONLOCALIZED)`
(7.5's default) stores the password-derived key and localizes it when
the engine ID changes; `*LOCALIZED` stores the localized key only, and a
change of engine ID ends those users' access until their keys are
given again (as RFC 3414 says of localized keys). Passwords are never
stored. `STGTYPE(*VOLATILE)` users live only until the agent ends.

### 3.3 Requests (`work/stg/src/snmp.rs`, 1580-1599)

| No. | Request | What |
|---|---|---|
| 1580 | `snmp_config` | the whole configuration the agent runs with (keys unsealed for the agent's job only: the caller must be `QTMSNMP` running as `QTCP`) |
| 1581 | `snmp_change` | one change from a command (the CPPs call it inside the service, not over the link) |
| 1582 | `snmp_boots` | count the engine boots and answer the new value |
| 1583 | `snmp_log` | write a log entry to the journal |
| 1584 | `snmp_host` | the subagent's data: storage, devices, processors, jobs, products, ASPs, SRCs, PTF level |
| 1585 | `snmp_admin` | Navigator's and QAP's reads and changes |

## 4. Jobs

| Job | User | Subsystem | Program | Does |
|---|---|---|---|---|
| `QTMSNMP` | `QTCP` | `QSYSWRK` | `QTOSMAIN` | the agent: UDP 161, message processing, USM and VACM, the MIB tree; asks `QSNMPSA` for the subtrees it registered |
| `QSNMPSA` | `QTCP` | `QSYSWRK` | `QTOSSAMN` | the system's subagent: host resources, IBM's and Quartz's enterprise MIBs, from the storage service (1584); answers within `DFTTIMEOUT`, at most `MAXTIMEOUT` |
| `QTMSNMPTRP` | `QTCP` | `QSYSWRK` | `QTOMMAIN` | the trap manager (`STRTRPMGR`, `CHGSNMPA LCLTRPMGR`): UDP 162, logs (`LOGTRP`), the exit point `QIBM_QZCA_SNMPTRAP`, forwarding (`FWDTRP`) |

Job description `QSYS/QTMSNMP`. `STRTCPSVR *SNMP` starts `QTMSNMP` and
`QSNMPSA`; `ENDTCPSVR *SNMP` ends both; `CHGSNMPA AUTOSTART(*YES)`
starts them with TCP/IP. IBM's documentation names a third agent job,
`QTMSNMPRCV`; what it does is not observable on either oracle, so
QS/400 does not run it (`NEEDS-CODY` 1). The local channel between
`QTMSNMP` and `QSNMPSA` is a Unix socket in `/run/qs400/snmpsa.sock`
(QS/400's protocol, `net/snmp/src/agent/sub.rs`: register a subtree,
get, getnext, answer); IBM's is the data queue `QUSRSYS/QSNMPSAQ`, which
QS/400 creates but does not use.

## 5. MIBs

Every module answers from a `Host` snapshot (`net/snmp/src/mib/host.rs`),
refreshed at most once a second; a table is read whole and served in
index order.

| MIB | Objects | Where the data comes from |
|---|---|---|
| SNMPv2-MIB (RFC 3418) | `system` (sysDescr `QS/400 VxRyMz ...`, sysObjectID under Quartz's arc, sysUpTime, contact, name, location, services, sysORTable), `snmp` counters, `snmpSet` | `CHGSNMPA`, the agent |
| SNMP-FRAMEWORK, -MPD, -USER-BASED-SM, -VIEW-BASED-ACM (RFC 3411-3415) | engine, MPD statistics, `usmStats`, `usmUserTable`, the VACM tables (read-only) | the agent |
| IF-MIB (RFC 2863) | `interfaces`, `ifTable`, `ifXTable` (64-bit counters) | netlink, `/sys/class/net` |
| IP-MIB (RFC 4293) | `ip` and `icmp` scalars, `ipAddrTable`, `ipAddressTable`, `ipNetToMediaTable`, `ipNetToPhysicalTable`, `ipSystemStatsTable`, `icmpStatsTable` | `/proc/net/snmp`, `snmp6`, netlink |
| IP-FORWARD-MIB (RFC 4292), RFC 1213 `ipRouteTable` | `inetCidrRouteTable`, `ipRouteTable` | netlink |
| TCP-MIB (RFC 4022), UDP-MIB (RFC 4113) | scalars, `tcpConnTable`, `tcpConnectionTable`, `tcpListenerTable`, `udpTable`, `udpEndpointTable` | `/proc/net` (`netlink::procnet`) |
| HOST-RESOURCES-MIB (RFC 2790) | `hrSystem`, `hrStorage` (main storage, each ASP, the IFS), `hrDevice` and `hrProcessorTable`, `hrDiskStorage`, `hrNetwork`, `hrPrinter`, `hrSWRun` and `hrSWRunPerf` (one row a job, as `WRKACTJOB`), `hrSWInstalled` (licensed programs, PTFs) | the subagent (1584) |
| ENTITY-MIB (RFC 6933), the physical table | the system unit, processors, disk units, adapters | the hardware resource service |
| CLIENT-MIB (`enterprises.2.6.50`, IBM's) | the objects QS/400 has data for (`docs/SNMP.md` §10 lists them); the rest `noSuchObject` | the subagent |
| IBM-AS400-RWS-MIB (`enterprises.2.6.11.1`) | `rwsNumCtls` 0 and empty tables: QS/400 has no remote workstation controllers | |
| QS400-MIB (Quartz's arc) | release, PTF level, IPL source and mode, the last SRC, ASPs and their use, disk units and their protection (mirrored, parity) state, the system values `QSRLNBR`, `QMODEL`, `QSYSNAME` | the subagent |

The APPN, NV6000 and DPI subagent MIBs answer `noSuchObject`: QS/400 has
no APPN and no DPI subagents. `SET` is allowed on `sysContact` and
`sysLocation` only (from a community with `OBJACC(*WRITE)` or a user a
VACM rule lets write); it changes `CHGSNMPA`'s `SYSCONTACT` or `SYSLOC`
and is logged as `TCP4015` when `LOGSET` is on. `sysDescr` is `SYSD`
(or QS/400's release text under `*NONE`), `sysName` the TCP/IP host and
domain name; neither is settable. Every other object answers
`notWritable` (v2c, v3) or `noSuchName` (v1). IBM's agent may set more
(`NEEDS-CODY` 4); QS/400 refuses them.

QS/400 writes its MIB (`QS400-MIB`, SMIv2) and ships it in
`/QIBM/ProdData/OS400/SNMP/MIBS/QS400-MIB.txt` and in the Knowledge
Center. It does not ship IETF or IBM MIB files.

## 6. Traps

- Generic: `coldStart` at the agent's first start after an IPL,
  `warmStart` at a restart within one IPL, `authenticationFailure` when
  `SNDAUTTRP(*YES)`, `linkDown`/`linkUp` when an interface's operational
  state changes.
- Sent to every `CHGSNMPA TRPMGR` entry: v1 traps or v2c notifications
  with the entry's community, v3 notifications with its user (7.5's
  `*TRAP` or `*INFORM`; an inform retried 3 times, 5 seconds apart).
- QS/400's addition: messages sent to `QSYSOPR` become traps when their
  IDs are listed in `/QIBM/UserData/OS400/SNMP/msgtrap.conf` (one message
  ID or generic `CPF*` a line; IBM's `CHGSNMPA` has no parameter for
  this, so it is a file). Each becomes a `qs400MessageTrap` with the ID,
  severity and first-level text.
- `TCP4016` goes to `QSYSOPR` for every trap generated.

## 7. Logging

`LOGSET`, `LOGGET`, `LOGTRP` (on the attributes, a community or a v3
user) write entries to the journal `QUSRSYS/QSNMP` (receivers
`QSNMPnnnn`), created at the first entry with the texts `TCP4070` and
`TCP4071`; journal code `M`, entry type `SN`. `DSPJRN
OUTFILEFMT(*TYPE1..*TYPE3)` writes the `QSYS/QATOSLOG` format, `*TYPE4`
and `*TYPE5` the `QATOSLO4` format, both as 7.5 lays them out
(`layouts.txt`). The journal's name, code and type are from IBM's
documentation (`NEEDS-CODY` 2). Authentication failures go to `QSYSOPR`
as `TCP4018` (v3) as well.

## 8. Integration

- `*SNMP` in `net/servers` (Built), jobs as §4, UDP 161; `STRTCPSVR`,
  `ENDTCPSVR`, `*AUTOSTART`; `TCP400B`, `TCP400C`.
- `CFGTCPSNMP` (the menu, option 2 *Work with Communities for SNMP* with
  options 1, 2, 4, 5 and F6), the `CMDSNMP`, `CMDCOM`, `CMDTRP` menus, as
  the goldens in `tools/conformance/golden/snmp/`.
- `NETSTAT` option 3 and `QSYS2.NETSTAT_INFO` show the agent's UDP 161
  and the trap manager's 162 with the job.
- Navigator: TCP/IP Servers, SNMP: attributes, communities, users, VACM
  rules, trap managers, start and end. QAP version 14 (draft): service
  15 `Snmp` with the same reads and changes.
- `QSSECCHK`: the `public` community, a community with `OBJACC(*WRITE)`
  from `*ANY`, v1/v2c allowed while v3 users exist, a user without
  privacy, `SNDAUTTRP(*NO)`.
- Audit: IBM's SNMP commands write no audit entry of their own, and
  neither do QS/400's; a change shows in `*CMD` auditing and in
  `QATOSCFG`'s object auditing.

## 9. Quartz's enterprise number

`NEEDS-CODY` 3: register an IANA Private Enterprise Number for Quartz
Systems. Until then QS/400 uses `1.3.6.1.4.1.32473.400`: 32473 is the
number RFC 5612 reserves for documentation, so it collides with no one.
It is changed in one place (`net/snmp/src/oid.rs`, `QUARTZ_PEN`) and is
used for `sysObjectID`, the engine ID and `QS400-MIB`.

## 10. Implemented, `noSuchObject`, refused

Filled in as the modules land: every MIB object with its state.

## 11. NEEDS-CODY

1. `STRTCPSVR *SNMP` on the primary, then `WRKACTJOB SBS(QSYSWRK)`: the
   agent's job names and users; `ENDTCPSVR *SNMP` after.
2. `CHGSNMPA LOGGET(*YES)`, one `snmpget` from this PC, `DSPJRN`
   of the journal the agent created (name, code, type, a `QATOSLOG`
   record); then `LOGGET(*NO)`.
3. An IANA Private Enterprise Number for Quartz Systems (§9).
4. An `snmpwalk -v2c -c public` of the primary while the agent runs (the
   structure `tools/snmptest` compares) and which objects a `SET`
   accepts.
5. Poll QS/400 from LibreNMS or Zabbix; receive its traps in a
   collector.
6. `ADDUSRSNMP` on the primary, to find the IFS file IBM keeps users in.

## 12. Waves

| Wave | Work |
|---|---|
| 1 | SN-1 `net/snmp` protocol (BER, PDUs, messages, USM, VACM, engine, client, fuzz targets); SN-2 commands, messages, configuration model and file, service side, CPPs, `CFGTCPSNMP` option 2; SN-3 `tools/snmptest`; SN-4 the MIB modules over `Host` with Linux readers |
| 2 | SN-5 the agent, the subagent and the jobs, `*SNMP` in the framework, the `Host` from the service; SN-6 traps, the trap manager, logging; SN-7 `QTOMEAPI`, `QTOSSAPI` refused, QSYSINC, QSH tools |
| 3 | SN-8 Navigator, QAP 14, `QSSECCHK`, `NETSTAT`, KC, help, textaudit; SN-9 QEMU steps from 211, `snmptest` under QEMU, perf, fuzz runs, the acceptance table |
