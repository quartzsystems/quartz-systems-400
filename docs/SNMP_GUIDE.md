# SNMP: using it

QS/400 has an SNMP agent, a trap manager, manager APIs and QSH tools.
With them a monitoring system can poll QS/400 and receive its traps, and
a program on QS/400 can ask other agents. This guide is for the people
who run them. The design is docs/SNMP.md, and this guide cites its
sections.

## Overview

The agent answers SNMPv1, v2c and v3 requests on UDP port 161. It runs
as two batch jobs in subsystem `QSYSWRK`, both as user `QTCP`:

- `QTMSNMP` is the agent itself. It checks each request's community or
  v3 user and serves the system, interface, IP, routing, TCP and UDP
  groups.
- `QSNMPSA` is the system's subagent. It serves the host resources (the
  storage, the processors, the disk units, the jobs, the installed
  products and PTFs), the physical entities, IBM's enterprise MIBs where
  QS/400 has the data, and Quartz's own `QS400-MIB`.

A third job, `QTMSNMPTRP`, is the trap manager. It receives traps on
UDP port 162.

To start and end the agent, use:

```
STRTCPSVR SERVER(*SNMP)
ENDTCPSVR SERVER(*SNMP)
```

With `CHGSNMPA AUTOSTART(*YES)` the agent starts with TCP/IP
(`STRTCP`). `NETSTAT` option 3 shows ports 161 and 162 with their jobs.
Navigator's Network > SNMP page shows the jobs and has Start and End.

The configuration is kept in the file `QUSRSYS/QATOSCFG`, with a backup
copy in `QATOSCFGBK`. To keep it, save `QUSRSYS`. A change reaches a
running agent within a second, without a restart.

Every command that changes the configuration needs `*IOSYSCFG` special
authority. The `CFGTCPSNMP` menu lists the commands. Its option 2 works
with the communities.

## The agent's attributes

`CHGSNMPA` sets the agent's attributes. These are its main parameters:

| Parameter | What it says |
|---|---|
| `SYSD`, `SYSCONTACT`, `SYSLOC` | the system's description, contact and location, as `sysDescr`, `sysContact` and `sysLocation` give them |
| `SNDAUTTRP` | send an `authenticationFailure` trap when a request has a wrong community or digest |
| `AUTOSTART` | start the agent with TCP/IP |
| `OBJACC` | the default access of a community: `*READ`, `*WRITE` or `*NONE` |
| `LOGSET`, `LOGGET`, `LOGTRP` | journal sets, gets and traps (see Logging) |
| `TRPMGR` | where traps are sent (see Traps) |
| `ALWSNMPV3` | `*NO` for v1 and v2c only; `*YES` for all three; `*V3ONLY` and `*V3AGENT` to answer v3 alone |
| `DFTTIMEOUT`, `MAXTIMEOUT` | how many seconds the agent waits for the subagent |
| `SNMPENGID` | the v3 engine ID. `*SYSGEN` makes one from the system name. |
| `LCLTRPMGR` | start the trap manager with the agent, forward what it receives, and its v3 user |
| `STCTIMITV` | how often, in seconds, the host resources' statistics are taken |

A shipped system has `AUTOSTART(*NO)`, `OBJACC(*READ)`,
`ALWSNMPV3(*NO)` and one community, `public`. `SYSD`, `SYSCONTACT` and
`SYSLOC` are `*NONE`. When `SYSD` is `*NONE`, `sysDescr` gives QS/400's
release.

A manager can set only two objects: `sysContact` and `sysLocation`. It
needs write access to do so, and the value it sets is what `CHGSNMPA`
then shows. Every other object answers that it is not writable. The
commands that own those values (`CHGTCPA`, `VRYCFG`, `ENDJOB`) change
them.

## Communities (v1 and v2c)

A v1 or v2c request names a community. The agent answers it only when
the community exists and the request comes from one of the community's
addresses. These commands manage the communities:

```
ADDCOMSNMP COM(netops) INTNETADR(('10.1.20.0' '255.255.255.0')) OBJACC(*WRITE)
CHGCOMSNMP COM(netops) OBJACC(*READ)
RMVCOMSNMP COM(netops)
```

- `INTNETADR` lists up to 300 addresses with their masks. `*ANY` answers
  every address.
- `OBJACC` is the community's access: `*READ`, `*WRITE`, `*NONE`, or
  `*SNMPATR` to take the attributes' value.
- `ASCIICOM(*YES)`, the default, compares the community as ASCII text, as
  managers send it. With `*NO`, the comparison uses its CCSID 37 bytes.
  A community name and its `ASCIICOM` value together name the community,
  so give the same `ASCIICOM` value to change it or remove it.

The shipped community `public` can be read from any address, and every
manager knows its name. Before the agent is started on a network that
others share, remove `public` or give it the managers' addresses.
`QSSECCHK` warns while `public` exists. It fails a community that has
`*WRITE` access from `*ANY` address.

## SNMPv3 users and VACM rules

v3 needs `ALWSNMPV3(*YES)`, `*V3ONLY` or `*V3AGENT`. A v3 request signs
on as a user. The user's keys are made from passwords and kept sealed
by the system: they are never shown, and Navigator and QAP never send
them.

```
ADDUSRSNMP USRNAME(nms01) AUTPCL(*HMACSHA) AUTPWD('first-secret-1')
           PVYPCL(*CFBAES) PVYPWD('second-secret-2')
CHGUSRSNMP USRNAME(nms01) PVYPCL(*NONE)
RMVUSRSNMP USRNAME(nms01)
```

- `AUTPCL` is the authentication protocol: `*HMACMD5`, `*HMACSHA`, the
  SHA-2 protocols, or `*NONE`.
- `PVYPCL` is the privacy protocol: `*CBCDES`, `*CFBAES` (AES-128), or
  `*NONE`. Privacy needs authentication.
- A password has at least 8 characters. The privacy password should not
  be the authentication password; the command says so when it is.
- `STGTYPE(*READONLY)` keeps a manager from changing the user, and
  `*PERMANENT` keeps a manager from removing it.

A user listed in `TRPMGR` or `LCLTRPMGR` cannot be removed.

A v3 user sees only what a **VACM rule** gives it:

```
ADDVACSNMP RULNAME(tcp) VIEWTYPE(*READ) OBJID(*TCP 1.3.6.1.2.1.31) USRNAME(nms01)
CHGVACSNMP RULNAME(tcp) VIEWTYPE(*READ *NOTIFY)
RMVVACSNMP RULNAME(tcp)
```

- `ACCTYPE(*INCLUDE)` gives the objects and `*EXCLUDE` takes them away.
- `VIEWTYPE` says what the objects are given for: read (gets), write
  (sets) and notify (traps).
- `OBJID` takes object identifiers, or group names such as `*SYSTEM`,
  `*IFCTBL`, `*IP`, `*TCP`, `*UDP` and `*HOSTRSC`. `*ALL` is every
  object.
- `USRNAME` names the users. `*ALL` is every v3 user.

A system with v3 users and no rules answers those users with nothing.
`QSSECCHK` warns of each user without privacy, and warns when v1 and
v2c are still allowed while v3 users exist.

## Traps

The agent sends these traps:

- `coldStart` at its first start after an IPL, and `warmStart` at a later
  start;
- `authenticationFailure`, when `SNDAUTTRP(*YES)`;
- `linkDown` and `linkUp`, when an interface goes down or up.

It also sends a trap for each message sent to `QSYSOPR` whose ID is
listed in `/QIBM/UserData/OS400/SNMP/msgtrap.conf`. The file has one
message ID a line; a generic name such as `CPF*` matches every message
that starts with it, and `#` starts a comment. The system reads the
file again within 10 seconds of a change. Such a trap is
`qs400MessageTrap` in `QS400-MIB`, and it carries the message's ID,
severity and text.

`CHGSNMPA TRPMGR` lists the managers that traps go to. Each entry has an
address and mask, a community or v3 user, and a message type:

- `*TRAPV1`: a v1 trap with the community;
- `*TRAPV3`: a v3 trap as the user;
- `*INFORMV3`: a v3 inform, which the manager acknowledges. It is tried
  three times, five seconds apart. The user's keys must be made from
  passwords.

Each trap sent is reported to `QSYSOPR` with message `TCP4016`.

## The trap manager

The trap manager, job `QTMSNMPTRP`, receives traps on UDP port 162. To
start it and end it, use:

```
STRTRPMGR FWDTRP(*YES)
ENDTRPMGR
```

`CHGSNMPA LCLTRPMGR` can also start it with the agent and say whether it
forwards. The trap manager takes these:

- v1 and v2c traps under any community; it answers v2c informs;
- v3 traps and informs as `LCLTRPMGR`'s user.

The trap manager gives each trap to the programs registered for exit
point `QIBM_QZCA_SNMPTRAP` (format `ZCAT0100`, docs/HOSTSVR.md). With
`LOGTRP(*YES)` it journals the trap. With `FWDTRP(*YES)` it forwards the
trap to `TRPMGR`'s managers, but never back to the system that sent it.

## Logging

`LOGSET`, `LOGGET` and `LOGTRP` write journal entries to `QUSRSYS/QSNMP`,
with journal code `M` and entry type `SN`. They can be set on the
attributes, on a community or on a v3 user, where `*SNMPATR` takes the
attributes' value. Every failed authentication is journaled as well.
A failed v3 authentication also goes to `QSYSOPR` as `TCP4018`.

To read the entries, use:

```
DSPJRN JRN(QUSRSYS/QSNMP) OUTPUT(*OUTFILE) OUTFILFMT(*TYPE1) OUTFILE(MYLIB/SNMPLOG)
```

`*TYPE1` to `*TYPE3` write the `QATOSLOG` layout, and `*TYPE4` and
`*TYPE5` write `QATOSLO4`. docs/SNMP.md §7 lists the fields.

## Asking other agents

Programs call the manager APIs in service program `QTOMEAPI`:
`snmpGet`, `snmpGetnext` and `snmpSet` for v1 and v2c, and the `_v3`
procedures (`snmpDiscover_v3`, `snmpGet_v3`, `snmpGetnext_v3`,
`snmpGetbulk_v3`, `snmpSet_v3`) for v3. Their prototypes are in
`QSYSINC`. The DPI subagent API `QTOSSAPI` is refused, because QS/400
runs no DPI subagents.

In QSH, the tools `snmpget`, `snmpgetnext`, `snmpwalk`, `snmpbulkwalk`,
`snmpset` and `snmptrap` take the options that managers commonly use:
`-v 1|2c|3`, `-c` the community, and for v3 `-u` the user, `-l` the
level, `-a`/`-A` the authentication protocol and password, and
`-x`/`-X` the privacy protocol and password. For example:

```
snmpwalk -v2c -c public localhost 1.3.6.1.2.1.1
```

## QS400-MIB

Quartz's MIB gives the release and PTF level, the IPL source and mode,
the last reference code, the ASPs and their use, the disk units and
their protection state, the system values `QSRLNBR`, `QMODEL` and
`QSYSNAME`, and the message trap. It is shipped as
`/QIBM/ProdData/OS400/SNMP/MIBS/QS400-MIB.txt`, for a manager to load.
It sits under `1.3.6.1.4.1.32473.400`. The number 32473 is reserved
for documentation, and the MIB moves when Quartz Systems has an
enterprise number of its own. docs/SNMP.md §10 lists every object the
agent serves and those it answers `noSuchObject`.

## Navigator and QAP

Navigator's Network > SNMP page has these tabs:

- Status: the jobs, Start and End, and the engine ID;
- Attributes;
- Communities;
- Users;
- VACM rules;
- Trap managers, including the local trap manager.

Each change runs the command it stands for, as the signed-on user, with
that command's checks and messages. Passwords are asked for but never
shown, and a password left blank on a change keeps its key.

QAP version 14 has the same operations as service `Snmp` (docs/QAP.md).

`BLKSIZE`, `ADLINF`, `ALWDUPID` and localized keys
(`KEYTYPE(*LOCALIZED)`) are changed only with the commands.

## Messages

| Message | When |
|---|---|
| `TCP4051`, `TCP4052`, `TCP4053` | a community was added, changed or removed |
| `TCP4024`, `TCP4025`, `TCP4026` | a v3 user was added, changed or removed |
| `TCP401F` | the attributes or a VACM rule were changed |
| `TCP4008`, `TCP4009` | the community exists already; no such community |
| `TCP402D` | a value is not valid. Its reason code says which (docs/SNMP.md §3.4). |
| `TCP400B`, `TCP400C` | the agent is running already; the agent is not running |
| `TCP4016` | a trap was sent |
| `TCP4018` | a v3 request failed authentication |
