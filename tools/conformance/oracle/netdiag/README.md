# Network diagnostic commands on the oracles

Captured read-only on 2026-12-15 for the network diagnostics handoff
(`docs/TCPIP.md`, "Diagnostic commands"). Nothing was changed on either
system: the probes wrote only to `QTEMP`, every prompt was left with F12
and nothing ran. No trace was started, no query left either system and
no name was looked up from pub400. The primary was used as its security
officer; pub400 as `{user}`. The primary's system name is written
`{host}` (the prompt goldens show `SYSNAME`, the driver's mask).

## What each oracle can show

| Oracle | What it settles |
|---|---|
| primary (V7R1M0) | every command's existence; the definitions (`QCDRCMDD`) of `NETSTAT`, `WRKTCPSTS`, `PING`, `VFYTCPCNN`, `TRACEROUTE`, `TRCTCPRTE`, `TRCCNN`, `TRCTCPAPP`, `DMPCMNTRC`, the communications trace commands, `TRCINT` and `ARPING`; their processing programs and authorities; every `QTCPMSG` ID; `QSYSINC/H(QTOCNETSTS)`. Its DNS commands are proxies into `QDNS`, which is not installed (option 31 is absent), so their definitions are not there |
| pub400 (V7R5M0) | the DNS commands (`QDNS` installed): `NSLOOKUP`/`STRDNSQRY`, `DIG`/`STRDIGQRY`, `HOST`/`STRHOSTQRY`, `NSUPDATE`/`RUNDNSUPD`; the 7.5 forms of `PING`, `TRACEROUTE`, `NETSTAT`, `ARPING`, `NDPING`; the SQL services; the `QTOCNETSTS` exports; `QTOBMSGF`. `WRKTCPSTS`, `TRCCNN`, `TRCTCPAPP`, `DMPCMNTRC` and the communications trace commands are not visible to the profile (`CPF9802`) |

## Files

| File | Source | What it holds |
|---|---|---|
| `probes/NetDiagProbe.java` | | per oracle: where each command lives, `QCDRCMDI` (CMDI0100), the definitions' XML, authorities, SQL services, QSYSINC members, the `QTOCNETSTS` exports, the message files, function usage, the `ST` audit layouts. Header source and message text go to a directory outside the tree |
| `probes/NetDiagMore.java` | | pub400's second pass: `QCDRCMDI` on the `QDNS` targets of the proxies, `QSYS2.COMMAND_INFO`, the SQL services' parameter defaults |
| `probes/NetDiagMsg.java` | | `QMHRTVM` RTVM0400 walking a message file (`*FIRST`, `*NEXT`): ID, severity, substitution formats, never text |
| `cmdd71/*.xml`, `cmdd75/*.xml` | `QCDRCMDD` through JTOpen's `Command.getXML` | the command definitions at V7R1M0 and V7R5M0 (a proxy's XML is its target's) |
| `command-definitions-71.txt`, `command-definitions-75.txt` | the XML | each definition summarized: every `PARM`/`ELEM`/`QUAL` with type, length, MIN/MAX, default, restriction, the `PMTCTL` groups (controlling keyword, relation, compare values; `LglRel` joins a group to the next) and `DEP` groups (with the message each names); `spc:` special values with what they map to, `sng:` single values, `val:` a restricted list |
| `commands.txt` | `DSPOBJD`, `QCDRCMDI`, `DSPOBJAUT`; `OBJECT_STATISTICS`, `OBJECT_PRIVILEGES`, `COMMAND_INFO` | where each command lives (and the near names), its processing program, help panel group and ID, message files, proxy target, public and private authorities |
| `messages-qtcpmsg-71.txt` | `QMHRTVM` on the primary | every `QSYS/QTCPMSG` ID (2035): severity and substitution formats |
| `messages-qcpfmsg-71.txt` | `QMHRTVM` on the primary | `QCPFMSG` `CPF39*`, `CPC39*`, `CPI39*`, `CPD39*` (the communications trace), `CPF36*`, `CPF38*`, `CPD368*`, `CPD388*` and every other ID a definition's `DEP` names |
| `messages-qtcpmsg-75.txt` | `QSYS2.MESSAGE_FILE_DATA` | `QTCPMSG` `TCP2*`, `TCP3*`, `TCP7*`, `TCP8*`, `TCP9*`, `TCPD*` at V7R5M0 |
| `messages-qtobmsgf-75.txt` | `QSYS2.MESSAGE_FILE_DATA` | `QDNS/QTOBMSGF`, the DNS commands' message file: every ID |
| `sql-services.txt` | `QSYS2.SYSROUTINES`, `SYSPARMS`, `SYSTABLES` | the routines and views near the tools on both releases; `DNS_LOOKUP`, `DNS_LOOKUP_IP`, `SYSTOOLS.PING`, `TCPIP_INFO` parameters, result columns and defaults |
| `apis.txt` | `SYSPARTITIONSTAT`, `PROGRAM_EXPORT_IMPORT_INFO`, `DSPOBJD` | the QSYSINC members of the TCP/IP APIs, the `QTOCNETSTS` exports (7.5), the primary's `QTOC*` programs. The layouts read from `QSYSINC/H(QTOCNETSTS)` are written as offsets in `docs/TCPIP.md`; no header text is kept |
| `audit-and-usage.txt` | `QSYS2.SYSCOLUMNS`, `FUNCTION_INFO` | the `ST` (service tools) audit entry's outfile layouts `QASYSTJE`, `QASYSTJ4`, `QASYSTJ5` on both releases; the function usage IDs near traces |
| `../../golden/netdiag/` | `tn5250-driver` with `../../probes/netdiag/prompts-netdiag71.tn`, `prompts-netdiag71b.tn` (primary) and `prompts-netdiag75.tn` (pub400, names ending `-75`) | every prompt: F4, F11 (keywords), F10 and F9 (all parameters) with their pages; the prompts with a controlling value typed first (`prompt-trccnn-on`, `prompt-trctcpapp-ftp`, `prompt-ping-intnetadr`, ...); the refusals; the `NETSTAT` and `WRKTCPSTS` menus of the primary; with `netstat71.tn`, the primary's IPv4 and IPv6 interface lists, IPv6 routes and stack status (`netstat-*`, addresses masked) |

Snapshots equal to the one before them, and the "already at bottom"
pages, were dropped after each run. F1 on the primary answered that no help is available; no help text is
kept.
