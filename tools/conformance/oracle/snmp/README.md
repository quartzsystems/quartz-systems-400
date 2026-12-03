# SNMP facts from the oracles

Captured read-only on 2026-12-03 for the SNMP handoff (`docs/SNMP.md`).
Nothing was changed on either system: the probes wrote only to `QTEMP`,
prompts were left with F12 and nothing ran. On the wire the primary got
one SNMPv3 discovery request (no user, no community), which an agent
answers with a Report and never counts as an authentication failure.
Community names were not read from `QATOSCFG`; the only one seen is the
shipped `public` on the primary's community list display.

## What each oracle can show

| Oracle | Agent | What it settles |
|---|---|---|
| primary (V7R1M0) | **not running**: the discovery request got no answer on UDP 161, no `QTMSNMP*`/`QSNMP*`/`QTOS*` job exists | the 7.1 commands, prompts and processing programs, the menus, the community list display, `QATOSCFG`'s record types, the message IDs and formats, `QANMMIB`'s MIB modules |
| pub400 (V7R5M0) | not running (no UDP 161/162 in `QSYS2.NETSTAT_INFO`); `STRTRPMGR`, `ENDTRPMGR` and `QATOSCFG` not authorized | the 7.5 commands (VACM, AES, local trap manager), the 7.5 log outfile layout, the service programs' exports, the exit point |

So the wire (PDUs, USM, VACM, Report PDUs, traps) is built from the RFCs,
not diffed against an IBM agent. `NEEDS-CODY` in `docs/SNMP.md` lists the
command sequences that would settle the rest on the primary.

## Files

| File | Source | What it holds |
|---|---|---|
| `probes/SnmpProbe.java` | | objects, layouts, products, QSYSINC members, services, exit points, messages, jobs, IFS paths, the v3 discovery request (both oracles) |
| `probes/SnmpProbe2.java` | | the user, VACM and trap manager commands' XML, `QATOSCFG`'s record shape, `QMHRTVM RTVM0400` over the `TCP4xxx` IDs, `QANMMIB`'s members, the QSYSINC function names |
| `cmdd71/*.xml`, `cmdd75/*.xml` | `QCDRCMDD` through JTOpen's `Command.getXML` | the command definitions at V7R1M0 and V7R5M0 |
| `messages.txt` | `QMHRTVM RTVM0400` over `QSYS/QTCPMSG` on the primary | 63 IDs: severity and substitution formats |
| `objects-primary.txt`, `objects-pub400.txt` | `DSPOBJD` to `QTEMP`; `QSYS2.OBJECT_STATISTICS` | the SNMP objects in `QSYS`, `QUSRSYS` |
| `layouts.txt` | `QSYS2.SYSCOLUMNS` | `QATOSLOG`, `QATOSLO4` at both releases; `QATOSCFG`, `QATOSCFGBK`; the primary's `QATOSCFG` record types |
| `api-names.txt` | QSYSINC/H members; `QSYS2.PROGRAM_EXPORT_IMPORT_INFO` and `EXIT_POINT_INFO` on pub400 | function and export names only, no header content |
| `mibs.txt` | `QSYS/QANMMIB` members | each MIB module's name, its root arcs and its object names with their parent arcs (no descriptions) |
| `../../golden/snmp/` | `tn5250-driver` with `../../probes/snmp/prompts-snmp71.tn` (primary) and `prompts-snmp75.tn` (pub400, names ending `-75`) | every SNMP command's prompt (F10 and Page Down where they show more), `STRTCPSVR`/`ENDTCPSVR SERVER(*SNMP)`, the `CMDSNMP`, `CMDCOM`, `CMDTRP` menus, `CFGTCPSNMP` and its option 2 |

## Findings

### Commands and their processing programs

| Command | CPP | 7.1 | 7.5 |
|---|---|---|---|
| `CFGTCPSNMP` | `QTOSCFG` | menu: 1 change attributes, 2 work with communities | same |
| `CHGSNMPA` | `QTOSCAT` | `SYSD SYSCONTACT SYSLOC SNDAUTTRP AUTOSTART OBJACC LOGSET LOGGET LOGTRP TRPMGR ALWSNMPV3 DFTTIMEOUT MAXTIMEOUT ALWDUPID SNMPENGID SNMPENGB` | adds `LCLTRPMGR` (start, forward, user, inform address), `BLKSIZE`, `ADLINF`, `STCTIMITV`; `TRPMGR` gains a message type and names a community or a user |
| `ADDCOMSNMP`, `CHGCOMSNMP` | `QTOSACC` | `COM ASCIICOM INTNETADR OBJACC LOGSET LOGGET` | same |
| `RMVCOMSNMP` | `QTOSRCM` | `COM ASCIICOM` | same |
| `ADDUSRSNMP`, `CHGUSRSNMP` | `QTOSCAU` | `USRNAME AUTPCL(*HMACSHA *HMACMD5 *NONE) AUTPWD PVYPCL(*CBCDES *NONE) PVYPWD KEYTYPE(*LOCALIZED) STGTYPE` | `PVYPCL` gains `*CFBAES` (the default), `KEYTYPE *NONLOCALIZED` the default, adds `LOGSET LOGGET` (`*SNMPATR`) |
| `RMVUSRSNMP` | `QTOSCAU` | `USRNAME` | same |
| `ADDVACSNMP`, `CHGVACSNMP` | `QTOSCAT` | absent | `RULNAME ACCTYPE(*INCLUDE ...) VIEWTYPE(*ALL ...) OBJID USRNAME` (lists) |
| `RMVVACSNMP` | `QTOSCAT` | absent | `RULNAME` |
| `STRTRPMGR` | `QTOMCTLJ` | `FWDTRP(*NO *YES)` | not authorized on pub400 |
| `ENDTRPMGR` | `QTOMCTLJ` | no parameters | not authorized on pub400 |

There is no `WRKCOMSNMP`, `DSPSNMPA`, `RTVSNMPA`, `SNDSNMPTRP`, `ADDTRPMGR`,
`STRSNMP`, `ENDSNMP` or `CFGSNMPMGR` on either release: communities are
worked with from `CFGTCPSNMP` option 2, the agent starts with
`STRTCPSVR *SNMP`, trap managers are `CHGSNMPA TRPMGR`. The `CMDSNMP` menu
lists the eight community, user and attribute commands; `CMDCOM` and
`CMDTRP` are the community and trap command menus.

`CHGSNMPA`'s shipped values on the primary: `SYSD`, `SYSCONTACT`, `SYSLOC`
`*NONE`; `SNDAUTTRP *YES`, `AUTOSTART *NO`, `OBJACC *READ`, every log
`*NO`; `TRPMGR *NONE`; `ALWSNMPV3 *NO`; `DFTTIMEOUT 5`, `MAXTIMEOUT 60`.
The community `public` is shipped: option 2 of `CFGTCPSNMP` on the
primary lists it and nothing else.

### Configuration, logging, jobs

- Configuration: `QUSRSYS/QATOSCFG` (`SNMPTYPE` CHAR 1, `SNMPKEY1` CHAR 266,
  `SNMPDATA` CHAR 33), with a backup copy `QATOSCFGBK` at 7.5. The
  primary's six records have types `1`, `2`, `4`, `5`, `6`, `7` (EBCDIC
  `F1`...), every key 266 bytes long; only type `1`'s data is set
  (`RNN`, then binary zeros). The content of the key is not recorded.
- SNMPv3 users are kept in an IFS file (`QTOSUTIL` exports a
  `TosSNMPIFSFile` class with add, get and remove of user entries); its
  path did not show on either oracle (no user exists on the primary).
- Logging: `QSYS/QATOSLOG` and `QATOSLO4` are the `DSPJRN` outfile formats
  of SNMP log entries (`*TYPE1` to `*TYPE3` and `*TYPE4`, as `QADSPJRN`).
  The fields after the standard header: log type, community, internet
  address (12 bytes), error status, error index, trap type, specific trap
  type, object description (75); 7.5 adds the formatted address (45),
  the v3 user (32), security level, message error, the engine ID's
  length and the engine ID (32). `TCP4070` and `TCP4071` are the texts of
  the journal and receiver the agent creates (no such objects exist on
  either oracle: logging was never on).
- Jobs: job description `QSYS/QTMSNMP`; no SNMP job runs on either
  oracle. The data queue `QUSRSYS/QSNMPSAQ` is the subagent's queue.
- No SNMP directory exists under `/QIBM/ProdData` or `/QIBM/UserData`;
  IBM ships no MIB files in the IFS. The MIB modules are source members
  of `QSYS/QANMMIB`.

### Messages (`messages.txt`)

`TCP4001`-`TCP4071` in `QTCPMSG`, in QS/400's words:

| IDs | Covers |
|---|---|
| `TCP4001`, `TCP4014` | the SNMP or TCP/IP configuration could not be read or written |
| `TCP4002`, `TCP4007`, `TCP4022`, `TCP400E` | a trap manager's address or mask is not valid, or a manager is listed twice |
| `TCP4003`-`TCP4006`, `TCP4008`, `TCP4009` | a community name is missing or not valid, exists already (with a reason code) or does not exist; contact or location not valid |
| `TCP400B`, `TCP400C` | the agent is already active; not active or ending |
| `TCP400D`, `TCP4020` | the community list and the user list are empty (list display text) |
| `TCP400F` | a user may not reach an OID under the VACM configuration |
| `TCP4010`-`TCP4013`, `TCP4033`, `TCP4034` | agent I/O and internal errors |
| `TCP4015`, `TCP4016` | a MIB variable was set (name, OID, old and new value); a trap was generated |
| `TCP4017` | the agent's address went to its default |
| `TCP4018` | v3 authentication failed (protocols, address) |
| `TCP4019`, `TCP402D` | a subagent timeout or another parameter value is not valid (reason code) |
| `TCP401A`-`TCP401D`, `TCP402A`, `TCP402B` | v3 passwords required, not allowed, or the same for both keys |
| `TCP401E` | the engine boots count is at its maximum |
| `TCP401F` | the attributes were changed |
| `TCP4021`, `TCP4023`-`TCP402C` | v3 users: name required, does not exist, added, changed, removed, not added, not changed, not removed, exists already |
| `TCP4030`-`TCP4032` | the subagent stream could not be opened, used or closed |
| `TCP4040`, `TCP4041` | a subagent could not be started or reached |
| `TCP4051`-`TCP4053` | a community was added, changed, removed |
| `TCP4070`, `TCP4071` | the logging journal's and receiver's text |
| `TCP8478`, `TCP8479`, `TCP847C`, `TCP847D` | the manager APIs' errors |

### APIs, exit point and MIBs (`api-names.txt`, `mibs.txt`)

- `QTOMEAPI`, the manager API: `snmpGet`, `snmpGetnext`, `snmpSet` at 7.1;
  7.5 adds `snmpGet_v3`, `snmpGetnext_v3`, `snmpGetbulk_v3`, `snmpSet_v3`,
  `snmpSetContext_v3`, `snmpDiscover_v3`, `snmpFreeAuthCB_v3` (with an
  inform and a time sync entry the header does not declare).
- `QTOSSAPI`, the DPI subagent API (`connectSNMP`, `mkDPIregister`,
  `mkDPIresponse`, `mkDPItrap`, `receiveDPIpacket`, ...).
- `QZCACLT` and the `QZCA*` programs: Management Central's client APIs.
- Exit point `QIBM_QZCA_SNMPTRAP`, format `ZCAT0100` (7.5): a program
  called with each trap the trap manager receives.
- `QANMMIB` members: `SUBAGENT-MIB` (DPI, `ibmResearch.12`),
  `IBM-AS400-RWS-MIB` (`enterprises.2.6.11.1`, remote workstation
  controllers and devices), `CLIENT-MIB` (`enterprises.2.6.50`, system,
  storage, devices, processors, network, printers, disks, partitions,
  software), `NV6000-MIB` (`enterprises.2.6.4`), `IBM-6611-APPN-MIB`
  (`enterprises.2.6.2.13`).
