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

The crate's protocol core is neutral: nothing of QS/400 in it but
`oid::QUARTZ_PEN`. It is pure Rust over RustCrypto (`md-5`, `sha1`,
`sha2`, `hmac`, `des`, `aes`; one generation, digest 0.11 and cipher
0.5); the CBC and CFB modes are written in `usm/privacy.rs`.

### 2.1 Versions, BER, PDUs, messages

- SNMPv1 (RFC 1157), v2c (RFC 1901, 3416) and v3 (RFC 3412, 3414,
  3415) over UDP, IPv4 and IPv6. No TCP transport.
- BER (`ber/`, X.690 as RFC 3417 §8 restricts it): single-byte tags,
  definite lengths in at most four bytes (a length in more bytes than it
  needs is read, as RFC 3417 allows; never written), integers and
  sub-identifiers in their fewest bytes, `INTEGER` 32-bit signed,
  `Counter32`/`Gauge32`/`TimeTicks` 32-bit unsigned, `Counter64` 64-bit,
  `IpAddress` exactly 4 bytes, OIDs of 2 to 128 arcs below 2^32, nesting
  at most 8 deep. Indefinite lengths, lengths past the buffer, multi-byte
  tags and trailing bytes are refused. Writing is canonical, so what is
  read and written again is byte for byte what a digest covered.
- The largest message read or built is 65507 bytes (a UDP payload over
  IPv4); `msgMaxSize` may not be below 484.
- PDUs (`pdu.rs`): Get, GetNext, GetBulk (non-repeaters and
  max-repetitions in the error fields; negative counts read as 0), Set,
  Response, v1 Trap (enterprise, agent address, generic and specific
  trap, time stamp), SNMPv2-Trap, Inform, Report. `error-status` 0 to 18,
  and the v2-to-v1 mapping of RFC 3584 §4.4 (`ErrorStatus::to_v1`). A
  v1 message with a v2 PDU, `Counter64` or an exception, and a v2c or v3
  message with a v1 trap, are parse errors.
- Messages (`msg/`): v1 and v2c with the community; v3 with
  `msgGlobalData`, USM's parameters and the scoped PDU in the clear or
  encrypted. A failure names the counter it moves (`MsgError::counter`):
  bad BER `snmpInASNParseErrs`; a version other than 0, 1 or 3
  `snmpInBadVersions`; a negative `msgID`, `msgMaxSize` below 484,
  `msgFlags` not one byte, privacy without authentication, or the
  privacy flag and the data's form disagreeing `snmpInvalidMsgs`; a
  security model other than USM (3) `snmpUnknownSecurityModels`.
- A response larger than the agent's maximum message size (RFC 3417's
  484 at least; the request's `msgMaxSize` under v3) answers `tooBig` or
  is cut as RFC 3416 §4.2.3 says for GetBulk (the agent's part).
  (`CHGSNMPA BLKSIZE` is not a message size: its elements are *Storage
  pool* and *Disk unit*, the allocation units the host resources' storage
  table reports, §3.1.)

### 2.2 USM

- Authentication: `usmHMACMD5AuthProtocol`, `usmHMACSHAAuthProtocol`
  (RFC 3414; 12-byte MACs) and `usmHMAC128SHA224AuthProtocol`,
  `usmHMAC192SHA256AuthProtocol`, `usmHMAC256SHA384AuthProtocol`,
  `usmHMAC384SHA512AuthProtocol` (RFC 7860; 16, 24, 32 and 48 bytes).
  The HMAC covers the whole message as received with the
  authentication parameters zeroed in place, and is compared in
  constant time.
- Privacy: `usmDESPrivProtocol` (RFC 3414 §8: the key's first 8 bytes,
  the pre-IV its next 8, the salt the sender's boots and a 32-bit
  counter, the plaintext padded to 8 bytes), `usmAesCfb128Protocol`
  (RFC 3826: the IV the authoritative engine's boots and time and a
  64-bit salt), and AES-192 and AES-256 in the same CFB-128 under
  `1.3.6.1.4.1.14832.1.3` and `.1.4`. Their keys are the localized
  privacy key extended as draft-blumenthal-aes-usm-04 §3.1.2.1 says
  (`K = K | H(K)` until long enough, then cut), the scheme Net-SNMP's
  `AES192`/`AES256` use. The Cisco (Reeder draft, `AES192C`/`AES256C`)
  extension and 3DES-EDE are not implemented; a user cannot be given
  them. The salts' counters start from the clock and the process's
  random hash keys.
- Keys: `Ku` from 1 MiB of the repeated password (RFC 3414 §A.2, with
  each protocol's hash as RFC 7860 says), localized as
  `H(Ku | engineID | Ku)`; the privacy key comes from its password
  through the authentication hash. An empty password is refused;
  `usm::key::MIN_PASSWORD` (8) is RFC 3414 §11.2's minimum for the
  commands to apply with IBM's messages. Users are built from passwords,
  from `Ku` (`*NONLOCALIZED`) or from localized keys (`*LOCALIZED`).
- Processing in (`usm::process_incoming`, RFC 3414 §3.2), in order:
  parameters (bad BER: `snmpInASNParseErrs`, dropped), the engine ID
  (`unknownEngineIDs`; an agent knows only its own), the user
  (`unknownUserNames`), the level against the user's keys
  (`unsupportedSecLevels`), the digest (`wrongDigests`, also for a digest
  of the wrong length), the time (`notInTimeWindows`: other boots, boots
  at 2147483647, or more than 150 seconds from the local time; a manager
  keeps each remote engine's clock as step 7b says, `usm::TimeCache`),
  decryption (`decryptionErrors`: a salt not 8 bytes, DES data not whole
  blocks). The caller gets an `Incoming` (answered with
  `Incoming::respond` at the same level, user and context) or an
  `InError`: a `MsgError` to count and drop, or a `UsmFailure` whose
  `report` builds the Report with the incremented counter
  (`usmStats.n.0`) when the request was reportable: authenticated
  (authNoPriv) for `notInTimeWindow`, without security otherwise, the
  local engine's ID, boots and time in it.
- Processing out (`usm::secure`): any PDU as a user at a level, the
  authoritative engine given (the local one for responses, traps and
  reports; the peer's for requests and informs).
- IBM's 7.5 commands name `AUTPCL(*HMACSHA *HMACSHA256 *HMACSHA512
  *HMACMD5 *NONE)` and `PVYPCL(*CFBAES *CBCDES *NONE)` (7.1:
  `*HMACSHA *HMACMD5`, `*CBCDES`); `*CFBAES` is AES-128, `*HMACSHA256`
  is `usmHMAC192SHA256AuthProtocol`, `*HMACSHA512`
  `usmHMAC384SHA512AuthProtocol`. The agent answers SHA-224, SHA-384,
  AES-192 and AES-256 for a manager's sake, but no command configures
  them.

### 2.3 VACM

- `vacm::Vacm`: the context table (QS/400 has the default context `""`
  only), security-to-group, access entries (group, context prefix exact
  or prefix, security model or `any`, the lowest level served, the read,
  write and notify view names) and the view tree families (subtree, mask,
  included or excluded). `is_access_allowed` answers as RFC 3415 §3.2
  (`noSuchContext`, `noGroupName`, `noAccessEntry`, `noSuchView`,
  `notInView`, `otherError`), choosing among access entries by the
  RFC's preferences (the model exactly, the context exactly, the longest
  prefix, the highest level); in a view the longest matching subtree
  decides. `view_for` gives a request's view once; `in_view` checks each
  binding.
- From IBM's model (`vacm::ibm::IbmModel`, filled by the configuration):
  a community is a security name under v1 and v2c; `OBJACC(*READ)` reads
  and notifies the whole tree, `*WRITE` writes it too, `*NONE` puts it
  in no group. A v3 user reads and notifies the whole tree and writes
  nothing until `ADDVACSNMP` rules name it (`USRNAME`, or `*ALL`): for
  each view type a rule's `VIEWTYPE` covers (`*ALL` is read, write and
  notify), a user named by an `*INCLUDE` rule sees only what the include
  rules give it; with `*EXCLUDE` rules alone it keeps its default less
  what they name. `OBJID` is `*ALL` (`1.3`), a dotted OID, or a special
  value: `*SYSTEM` system (`mib-2.1`), `*IFCTBL` interfaces (`mib-2.2`),
  `*IP`, `*ICMP`, `*TCP`, `*UDP` (`mib-2.4` to `.7`), `*HOSTSYS`
  `hrSystem`, `*HOSTRSC` `hrStorage`, `*HOSTHDW` `hrDevice`, `*HOSTSFW`
  `hrSWRun`, `hrSWRunPerf` and `hrSWInstalled`. IBM documents the
  special values' names only; the subtrees are QS/400's reading.

### 2.4 Engine

- Engine IDs (`engine::EngineId`, RFC 3411 §5): 5 to 32 bytes, not all
  zeros or all `ff`; formats 1 (IPv4), 3 (MAC), 4 (text) and 5 (octets)
  under an enterprise number. QS/400's default is format 4 under
  Quartz's number (§9): `80 00 7e d9 04` and the system's name
  (`SNMPENGID(*SYSGEN)`, the service's `sysgen_engine_id`), cut at 32
  bytes. `CHGSNMPA SNMPENGID` sets another as
  hexadecimal pairs (`EngineId::parse_hex`: an optional `0x`, `:`, `-` or
  blanks between pairs).
- Boots are kept with the configuration and counted at each start of
  the agent (`engine::next_boots`); a count that would reach 2147483647
  is refused, and the agent stops with `TCP401E`, as RFC 3414 §2.2.2
  says. The engine's time is seconds since the start; after 2^31-1
  seconds it starts from 0 and boots counts one more.

### 2.5 Communities and the client

- Communities: up to 255 characters (the commands' `COM` length).
  `ASCIICOM(*YES)` (the default)
  compares the community as ASCII bytes of the name typed; `*NO` as the
  CCSID 37 bytes (IBM's translate choice).
- The manager client (`client/`): blocking, over `std::net` UDP (IPv4
  and IPv6), one peer. Get, GetNext, GetBulk, Set and Inform with a
  timeout and retries (Net-SNMP's defaults, 1 second and 5); v1 and v2c
  by community; v3 as a user at any level with keys from passwords,
  `Ku` or localized keys. The first v3 request discovers the engine
  (an empty Get, the Report's ID, boots and time); a `notInTimeWindow`
  Report resynchronizes the clock and an `unknownEngineID` one
  rediscovers, once per request; other Reports come back as errors.
  Walks with GetNext or GetBulk stop at the subtree's end, at
  `endOfMibView` or at v1's `noSuchName`, and refuse answers that do not
  increase. Traps: v1, v2c and v3 (sent from `Options::local_engine`,
  which is authoritative for a trap). The QSH tools, `QTOMEAPI` and the
  trap sender use it. `tools/snmptest` does not. Its tests run it end to
  end against a small responder built on the crate's codecs on
  127.0.0.1 and `::1`.
- Fuzz targets (`fuzzing.rs`, registered in `tools/fuzz`): `snmpber`,
  `snmpmsg` (every version, re-encoded and compared), `snmpusm` (inbound
  processing as agent and manager with one user, and the Reports) and
  `snmptext` (OIDs, `OBJID` values, engine IDs in hex).

## 3. Configuration

### 3.1 The model

The model is `net/snmp/src/config/` (no store): `Attributes`,
`Community`, `User`, `Rule`, the checks the commands share
(`config::check`), the records (`config::record`) and the VACM input
(`config::plain`).

| Item | Command | Kept in |
|---|---|---|
| system description, contact, location; authentication traps, autostart, the default object access and logs; trap managers; v3 allowed; subagent timeouts; duplicate IDs; engine ID and boots; the local trap manager, block size, additional information, statistics interval | `CHGSNMPA` | `QATOSCFG` type `F1` |
| communities: name and translation (the key), addresses (up to 300, or `*ANY`), object access, logs | `ADDCOMSNMP`, `CHGCOMSNMP`, `RMVCOMSNMP` | type `F2` |
| v3 users: name, authentication and privacy protocols, key type, keys, storage type, logs | `ADDUSRSNMP`, `CHGUSRSNMP`, `RMVUSRSNMP` | type `F3`; the keys sealed |
| VACM rules: name, include or exclude, view type, OIDs, users | `ADDVACSNMP`, `CHGVACSNMP`, `RMVVACSNMP` | type `F4` |

QS/400 takes IBM's V7R5M0 definitions (pub400's, `cmdd75/`), a superset
of V7R1M0's: `CHGSNMPA` has `LCLTRPMGR`, `BLKSIZE`, `ADLINF` and
`STCTIMITV`, `TRPMGR` a message type, the user commands the SHA-2
protocols, AES and `LOGSET`/`LOGGET`, and the VACM rule commands exist.
`ALWDUPID` is kept (7.5's `PMTCTL` hides it). `STRTRPMGR` and
`ENDTRPMGR` are 7.1's (pub400 does not let its user see them).
`STGTYPE` is `*NONVOLATILE`, `*PERMANENT` or `*READONLY` (RFC 2579's
storage types, `usmUserStorageType`; a manager may not change a
read-only user nor remove a permanent one); there is no volatile user.

`BLKSIZE` is the allocation unit the host resources' storage table
(`hrStorageAllocationUnits`) reports for the storage pools and for the
disk units, `*DFT` (0) for the system's own; `ADLINF(*ASPNBR)` adds an
ASP's number to its storage description, `*SYSD` the system description
to the host's; `STCTIMITV` is how often the host resources' statistics
are taken.

The shipped configuration is IBM's: the community `public`, `*ANY`
address, `OBJACC(*READ)`; `CHGSNMPA`'s values as the primary shows them
(`SYSD`, `SYSCONTACT`, `SYSLOC` `*NONE`; `SNDAUTTRP(*YES)`,
`AUTOSTART(*NO)`, `OBJACC(*READ)`, every log `*NO`, `TRPMGR(*NONE)`,
`ALWSNMPV3(*NO)`, `DFTTIMEOUT(5)`, `MAXTIMEOUT(60)`, `ALWDUPID(*NO)`,
engine boots 0); 7.5's own as their `*DFT` (`LCLTRPMGR(*NO *NO *NONE
*NONE)`, `BLKSIZE(*DFT *DFT)`, `ADLINF(*DFT)`, `STCTIMITV(30)`).
`QSSECCHK` reports the `public` community and any community with
`*WRITE` from `*ANY` (§8).

### 3.2 `QATOSCFG`'s records (`snmpcfg` version 1)

`QUSRSYS/QATOSCFG` has IBM's record layout (`SNMPTYPE` CHAR 1,
`SNMPKEY1` CHAR 266, `SNMPDATA` CHAR 33; 300 bytes, fields of CCSID
65535) and IBM's file name, so `SAVLIB QUSRSYS` carries the
configuration and a program that reads the file finds it. The bytes
inside are QS/400's own (IBM's are not documented). Frozen at V1R2M0
(`tools/fmtcheck/formats.toml`, `snmpcfg` version 1,
`net/snmp/src/config/record.rs`).

Each item (the attributes, a community, a user, a rule) is a body of
tagged values, cut into 32-byte chunks, one record per chunk:

| Offset | Length | Field | Bytes |
|---|---|---|---|
| 0 | 1 | `SNMPTYPE` | the item: `F1` attributes, `F2` community, `F3` user, `F4` VACM rule (CCSID 37 digits) |
| 1 | 1 | `SNMPKEY1` | format version, `01` |
| 2 | 2 | | the record's sequence within its item, from 0, big-endian |
| 4 | 2 | | the name's length in bytes, big-endian |
| 6 | 1 | | flags: `01` the community is translated to ASCII (`ASCIICOM(*YES)`) |
| 7 | 256 | | the name in CCSID 37, padded with `40`: the community's, the user's, the rule's; blank for the attributes |
| 263 | 4 | | reserved, `00` |
| 267 | 1 | `SNMPDATA` | the chunk's length, 0 to 32 |
| 268 | 32 | | the chunk, padded with `00` |

An item's key is its type, name and flags; its body is its chunks in
sequence order. A record of another version or type is skipped (an
IBM file restored onto QS/400 reads as empty: the shipped attributes and
no communities); an item whose sequence has a gap is refused
(`TCP4001`). The body is tag (1 byte), length (2 bytes, big-endian),
value, repeated; an unknown tag is skipped, so a later version may add
values. Strings inside a value are a 2-byte length and UTF-8, `FFFF`
for none; enumerations are the byte given in parentheses.

| Item | Tag | Value |
|---|---|---|
| attributes | 1 | `SYSD`: kind (0 `*NONE`, 1 `*SYSGEN`, 2 text), then the text |
| | 2, 3 | `SYSCONTACT`, `SYSLOC`: kind (0 `*NONE`, 1 `*CNTINF`, 2 text), then the text |
| | 4 | flags: `01` `SNDAUTTRP`, `02` `AUTOSTART`, `04` `LOGSET`, `08` `LOGGET`, `10` `LOGTRP`, `20` `ALWDUPID` |
| | 5 | `OBJACC`: `*READ` (0), `*WRITE` (1), `*NONE` (2) |
| | 6 | `ALWSNMPV3`: `*NO` (0), `*YES` (1), `*V3ONLY` (2), `*V3AGENT` (3) |
| | 7, 8, 9 | `DFTTIMEOUT`, `MAXTIMEOUT`, `STCTIMITV`, 2 bytes each |
| | 10 | `SNMPENGID`, the octets; absent for `*SYSGEN` |
| | 11 | `SNMPENGB`, 4 bytes |
| | 12 | `BLKSIZE`: storage pool, disk unit, 4 bytes each (0 `*DFT`) |
| | 13 | `ADLINF`: one byte a value, `*ASPNBR` (0), `*SYSD` (1); empty for `*DFT` |
| | 14 | a `TRPMGR` entry, one each: message type (`*TRAPV1` 0, `*TRAPV3` 1, `*INFORMV3` 2), translate (0, 1), then address, mask, community or user as strings |
| | 15 | `LCLTRPMGR`: start (0, 1), forward (0, 1), user and inform address as strings (none for `*NONE`) |
| | 16 | the change counter, 8 bytes (§3.5) |
| community | 1 | `OBJACC`: as the attributes', `FF` for `*SNMPATR` |
| | 2, 3 | `LOGSET`, `LOGGET`: `*SNMPATR` (0), `*YES` (1), `*NO` (2) |
| | 4 | an `INTNETADR` entry, one each: address and mask as strings; none for `*ANY` |
| user | 1 | `AUTPCL`: `*NONE` (0), `*HMACMD5` (1), `*HMACSHA` (2), `*HMACSHA256` (3), `*HMACSHA512` (4) |
| | 2 | `PVYPCL`: `*NONE` (0), `*CBCDES` (1), `*CFBAES` (2) |
| | 3 | `KEYTYPE`: `*LOCALIZED` (0), `*NONLOCALIZED` (1) |
| | 4 | `STGTYPE`: `*NONVOLATILE` (0), `*PERMANENT` (1), `*READONLY` (2) |
| | 5, 6 | `LOGSET`, `LOGGET`, as a community's |
| | 7 | the stash key's generation the keys are sealed with, 4 bytes |
| | 8 | the engine ID the keys are localized to; empty for password-derived keys |
| | 9, 10 | the authentication key and the privacy key, sealed (§3.3); empty when the protocol is `*NONE` |
| rule | 1 | `ACCTYPE`: `*INCLUDE` (0), `*EXCLUDE` (1) |
| | 2 | `VIEWTYPE`: `01` read, `02` write, `04` notify (`*ALL` is all three) |
| | 3 | an `OBJID` value, one each: 0 and a special value's text, or 1 and the arcs, 4 bytes each |
| | 4 | a `USRNAME` value, one each; none for `*ALL` |

`QATOSCFGBK` (IBM's 7.5 file of that name, the same layout) is the copy
of the file before a change: each command writes it first, then
`QATOSCFG`, in one transaction.

### 3.3 v3 keys

`KEYTYPE` says what `AUTPWD` and `PVYPWD` hold (IBM's command
documentation): `*NONLOCALIZED` (7.5's default) passwords, at least 8
characters (RFC 3414 §11.2); `*LOCALIZED` keys already localized to the
agent's engine ID, in hexadecimal, as long as the authentication
protocol's digest (16 bytes for MD5, 20 for SHA, 32 for SHA-256, 64 for
SHA-512; the privacy key the same, of which DES and AES-128 use the
first 16 bytes). Passwords are never stored: from a password the
service makes the key (RFC 3414 §A.2, 1 MiB of the repeated password,
with the authentication protocol's hash) and keeps that, not
localized; a localized key is kept with the engine ID it is localized
to. Both are sealed under the LIC's stash key as the QSI identity is
(`stgsvc/qsi/keep.rs`, `certs::stash::Sealer`), the additional data
the user's name and which key. `snmp_config` (1580) gives the agent the
keys localized to its engine ID; a user whose keys are localized to
another engine ID (`SNMPENGID` changed since) is left out until its keys
are given again, as RFC 3414 says of localized keys. `CHGUSRSNMP` that
changes `AUTPCL` needs the passwords again (`TCP401A`, `TCP401B`): a key
belongs to its hash. The keys are made with `snmp::usm::key`
(`password_to_key`, `localize`; the privacy key through the
authentication hash, RFC 3414 §A.2) in `stgsvc/snmp/keys.rs`, tested
against RFC 3414 §A.3's vectors. For a user made from passwords 1580
also gives the keys before localization (`master_auth`,
`master_privacy`): a v3 inform is localized to its receiver's engine and
the trap manager localizes a trap's user to its sender's (§6).

### 3.4 What the commands check, and their messages

Authority: every configuration command needs `*IOSYSCFG` special
authority, as IBM's documentation of each command says (its
Restrictions; not settled on an oracle, neither runs the commands).
`CHGSNMPA`, `ADD/CHG/RMVCOMSNMP`, `ADD/CHG/RMVUSRSNMP` and
`ADD/CHG/RMVVACSNMP` run in the storage service
(`lic/slic/src/cpp/snmpcmd.rs`); `STRTRPMGR` and `ENDTRPMGR` run in the
job (`work/qsjob/src/command/trpmgr.rs`, §6.4). `CHGSNMPA` writes
`AUTOSTART`, and `LCLTRPMGR`'s start and forwarding, into `*SNMP`'s
entry of the server table (`TcpOp::SetServer`), where `STRTCP` and
`STRTCPSVR` read them.

| Message | When |
|---|---|
| `TCP4051`, `TCP4052`, `TCP4053` | a community was added, changed, removed (completion) |
| `TCP4024`, `TCP4025`, `TCP4026` | a user was added, changed, removed (completion) |
| `TCP401F` | the attributes, or a VACM rule, were changed (completion; IBM's 7.5 rule messages were not captured) |
| `TCP4027`, `TCP4028`, `TCP4029` | a user was not added, changed, removed (escape, after the diagnostic that says why) |
| `TCP4001` | the configuration file could not be read or written (escape) |
| `TCP4002`, `TCP4007` | an address, a mask is not valid (`INTNETADR`, `TRPMGR`, `LCLTRPMGR`) |
| `TCP400E`, `TCP4022` | an address is listed twice in `INTNETADR`; a trap manager twice in `TRPMGR` |
| `TCP4003`, `TCP4004` | the community name is blank; too long, or not ASCII under `ASCIICOM(*YES)`, or not in CCSID 37 |
| `TCP4005`, `TCP4006` | `SYSCONTACT`, `SYSLOC` is not printable ASCII |
| `TCP4008` | `ADDCOMSNMP`: the community exists already |
| `TCP4009` | `CHGCOMSNMP`, `RMVCOMSNMP`: no such community |
| `TCP4019` | `DFTTIMEOUT` is above `MAXTIMEOUT` |
| `TCP4021`, `TCP4023`, `TCP402C` | the user name is blank; no such user; the user exists already |
| `TCP401A`, `TCP401B` | an authentication, a privacy password is needed |
| `TCP401C` | privacy without authentication |
| `TCP402A`, `TCP402B` | a password given for the protocol `*NONE` |
| `TCP401D` | the two passwords are the same (information; the user is added) |
| `TCP402D` | another value is not valid: the keyword and a reason code (below) |

`TCP402D`'s reason codes (`config::check::reason`): 1 `SNMPENGID` is not
10 to 64 hexadecimal digits; 2 a user name is longer than 32 or not
printable ASCII without blanks; 3 a localized key is not hexadecimal of
its protocol's length; 4 a password is shorter than 8; 5 an object
identifier is not valid; 6 the VACM rule exists already; 7 no such VACM
rule; 8 a value is listed twice or too many are; 9 `LCLTRPMGR`'s or a
`*TRAPV3`/`*INFORMV3` trap manager's user is not a v3 user; 10 and 12
not used; 11 `SYSD` is not printable ASCII.

`RMVUSRSNMP` of a user `TRPMGR` or `LCLTRPMGR` names is refused
(`TCP4029` after `TCP402D` reason 9).

### 3.5 Requests (`work/stg/src/snmp.rs`, 1580-1599) and how a change reaches the agent

| No. | Request | What |
|---|---|---|
| 1580 | `snmp_config` | the whole configuration the agent runs with, the keys unsealed and localized (and before localization when made from passwords), `*CNTINF` made the contact information's text: only to jobs `QTMSNMP` and `QTMSNMPTRP` running as `QTCP` (others `CPF2189`); with the change counter |
| 1581 | `snmp_change` | reserved, unused: Navigator's and QAP's changes are 1585's `Run` |
| 1582 | `snmp_boots` | count the engine boots (`SNMPENGB` plus one, kept) and answer the new value: only to `QTMSNMP` as `QTCP`; at 2147483647 it is refused with `TCP401E` |
| 1583 | `snmp_log` | the log (§7): an entry journaled, `TCP4015`/`TCP4016`/`TCP4018` sent to `QSYSOPR`, the operator messages `msgtrap.conf` names since a mark (§6): only to `QTMSNMP` and `QTMSNMPTRP` as `QTCP` |
| 1584 | `snmp_host` | the subagent's data: storage, devices, processors, jobs, products, ASPs, SRCs, PTF level (`work/stg/src/snmp_host.rs`, the service's `stgsvc/snmp/host.rs`; only to `QSNMPSA` as `QTCP`) |
| 1585 | `snmp_admin` | Navigator's and QAP's reads and changes as the job's user (`work/stg/src/snmpadmin.rs`, the service's `stgsvc/snmp/admin.rs`; §8): `Read` the configuration without keys and the jobs, `Run` a configuration command, `Start` and `End` the agent or the trap manager; `*IOSYSCFG` (`CPF222E`) |
| 1586 | `snmp_keep` | a `SET` of `sysContact` or `sysLocation` kept as `CHGSNMPA` keeps it (printable ASCII, at most 255, else `TCP4005`), `TCP4015` to `QSYSOPR`; the new change counter: only to `QTMSNMP` as `QTCP` |
| 1587 | `snmp_mgr` | what `QTOMEAPI` asks (`work/stg/src/snmp_mgr.rs`, the service's `stgsvc/snmpmgr.rs`): `ALWSNMPV3`'s value, and a user's keys localized to the engine ID given (5 to 32 bytes), or that the user is unknown, has `*LOCALIZED` keys, or cannot be opened; to any job (§14) |

Every command that changes the configuration adds one to the change
counter (tag 16 of the attributes). 1580 answers it with the
configuration; the agent asks 1580 again when a cheaper question, the
same request with the counter it holds (`SnmpConfigAsk::since`), is
answered `Unchanged`. The agent asks at most once a second, so a change
takes effect within a second, without a restart, as IBM's does for a
community; a change of `SNMPENGID` counts the boots again (1582) and
the engine starts over with the new ID. A kept `SET` adds one to the
counter too; 1586 answers the new counter, and the agent takes it as
its own when it is one more than what it holds, so it does not read
its own change back.

### 3.6 As built (wave 1)

- Objects: `QUSRSYS/QATOSCFG` and `QATOSCFGBK` (record format
  `QTOSCFG`), the data queue `QUSRSYS/QSNMPSAQ` (FIFO, 1024-byte
  entries), made by the storage service when missing
  (`osobjects::snmp::install_config` from `stgsvc::install`), so the
  first IPL and a system upgraded from V1R1M0 alike get them with the
  shipped configuration; the model files `QSYS/QATOSLOG` (format
  `QTOSLOG`) and `QATOSLO4` (`QTOSLO4`) with QS00SS1's objects
  (`osobjects::create`); the job description `QSYS/QTMSNMP` (user
  `QTCP`, job queue `QSYS/QSYSNOMAX`). The three format names are
  QS/400's (neither oracle was asked for them). IBM's change data area
  `QTMSCCHG` is not made: the change counter (tag 16) does its work.
- The service: `lic/slic/src/stgsvc/snmp/` (load with the copy as
  fallback, save, the engine ID, 1580 and 1582, `CFGTCPSNMP`'s panel
  data); the commands `lic/slic/src/cpp/snmpcmd.rs`; the prompt
  overrides of `CHGSNMPA`, `CHGCOMSNMP`, `CHGUSRSNMP`, `CHGVACSNMP` in
  `QSPMTOVR` (`cpp/opacmd.rs`). `SNMPENGID(*SYSGEN)` is `80007ED9`, `04`
  and the system name (RFC 3411 text format under `QUARTZ_PEN`).
- `CFGTCPSNMP` option 2 is the panel group `QTOSCOM` (`WRKCOM`, golden
  `cfgtcpsnmp-2-communities`); option 5 (`DSPCOM`) has no capture and
  is laid out as the other TCP/IP displays; F6 answers `CPD9B84` as the
  other TCP/IP lists do.
- Gaps of the general prompter and compiler, not SNMP's own: no
  `TYPE(*HEX)` in definitions (`TRPMGR`'s message type is `*CHAR 2`);
  the F11 keyword view lays a value out after its keyword where IBM puts
  it before; a prompt override value shows `>`; a `MAX(2)` list shows
  "+ for more values" where IBM shows both entries; generated command
  menus have no "related command menus" rows (`CMDSNMP`'s `CMDTCP`).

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
(QS/400's protocol, `net/snmp/src/agent/sub/`); IBM's is the data queue
`QUSRSYS/QSNMPSAQ`, which QS/400 creates but does not use.

### 4.1 The agent (`net/snmp/src/agent/`, `work/qsjob/src/work/snmp/agent.rs`)

`QTMSNMP` binds UDP 161 on `[::]` and on `0.0.0.0` (either may fail
alone; a v4-mapped peer is matched as IPv4) and answers each request
from the socket it came on. The agent (`Agent::handle`) runs on the
job's thread between looks at the job's end; what it hands out (a kept
`SET`, a log entry) is queued and done there, so the job's link stays on
one thread.

- v1 and v2c: the community must exist and admit the peer (`INTNETADR`
  and its mask; `*ANY`), else `snmpInBadCommunityNames` grows, the
  authentication failure is logged and trapped, and nothing is answered.
  Its `OBJACC` gives the view: `*READ` reads, `*WRITE` reads and sets,
  `*NONE` nothing (`authorizationError`, `noSuchName` in v1). VACM rules
  naming the community narrow it (§2.3).
- v3: refused whole (`snmpInBadVersions`) unless `CHGSNMPA ALWSNMPV3(*YES)`.
  The USM failures answer the Report RFC 3414 names and count in
  `usmStats`; a wrong digest is also an authentication failure. A
  `contextEngineID` that is not the agent's answers
  `snmpUnknownPDUHandlers`, a context other than the default one
  `snmpUnknownContexts`. VACM is checked a binding at a time.
- Get, GetNext, GetBulk and Set as RFC 3416; v1 never sees a Counter64
  (a Get is `noSuchName`, a GetNext skips it) and v2 errors map to v1's
  as RFC 3584 §4.4. A GetBulk is cut to the bindings that fit the
  message size (`msgMaxSize` for v3, 65507 or `CHGSNMPA`'s for v1 and
  v2c); any other answer too big is `tooBig` (v2c and v3 without
  bindings, v1 with the request's), and one that still does not fit is
  dropped (`snmpSilentDrops`).
- `SET` reaches `sysContact`, `sysLocation` and `snmpSetSerialNo` only
  (§5); the first two are kept through 1586, as `CHGSNMPA SYSCONTACT`
  and `SYSLOC` keep them, and `TCP4015` goes to `QSYSOPR`. The
  configuration is 1580's (`snmp::agent::model::agent_config`: the
  communities' bytes, `*SNMPATR` resolved, the users with keys, the trap
  managers on port 162, the VACM rules; `ALWSNMPV3(*ONLY)` takes no v1
  or v2c message, counted in `snmpInBadVersions`), asked again at most
  once a second; the boots are 1582's, and `TCP401E` there ends the job.
- The tree is read again at most once a second (`agent::REFRESH`), on
  the next request or idle turn; the configuration's system group lies
  over the host's.
- The engine, MPD, USM and VACM MIB modules are the agent's own
  (`agent/mibs/`): `snmpEngineID`, boots, time and maximum message size;
  `snmpUnknownSecurityModels`, `snmpInvalidMsgs`,
  `snmpUnknownPDUHandlers`, `snmpUnavailableContexts`,
  `snmpUnknownContexts`; `usmStats` and `usmUserTable` (read only; a
  user is changed by `CHGUSRSNMP`, not by `usmUserCloneFrom`);
  `vacmContextTable`, `vacmSecurityToGroupTable`, `vacmAccessTable` and
  `vacmViewTreeFamilyTable` as `IbmModel` builds them, read only; each
  with its `sysORTable` row.
- `coldStart` when `/run/qs400/snmp.ran` is not there (the first start
  since the IPL), `warmStart` after.

### 4.2 The subagent channel (`net/snmp/src/agent/sub/`)

A frame is a 4-byte big-endian length (at most 1 MiB) and a BER body
whose tag says the message:

| Tag | Message | From | Fields |
|---|---|---|---|
| `0xa0` | register | subagent | the timeout asked (0: `DFTTIMEOUT`), the subtrees |
| `0xa1` | registered | agent | the timeout granted |
| `0xa2` | refused | agent | why (no subtree, one shorter than two arcs, not a registration) |
| `0xa3` | get | agent | request ID, instance |
| `0xa4` | next | agent | request ID, subtree, OID: the first instance in the subtree after the OID (an OID before the subtree starts from it; past it, none) |
| `0xa5` | answer | subagent | request ID, the bindings (a get one, a next one or none) |
| `0xa6` | failed | subagent | request ID, why |

The agent grants at most `MAXTIMEOUT` seconds; a request not answered
in time is `genErr`, and its late answer is dropped. One subagent at a
time: a new registration replaces the old, and a disconnection takes
its subtrees out of the tree before the next request. Below a
subagent's subtree nothing is writable. `QSNMPSA` connects with the
default timeout, and again every 2 seconds after the agent goes; its
data is request 1584's, read at most once a second, with the
processors' load (`/proc/stat` between two reads), main storage and the
uptime added in the job (`mib::linux`). `sub::pipe` is the same channel
in memory, for tests.

What 1584 reads (`lic/slic/src/stgsvc/snmp/host.rs`): `hrStorage` main
storage (`/proc/meminfo`), the system ASP as `WRKSYSSTS` counts it and
the IFS volume; `hrDevice` and ENTITY-MIB from the hardware resource
table (processors, LAN ports, disk units with their capacity, optical
and tape devices; an entity under its parent resource); `hrSWRun` the
active jobs as `WRKACTJOB` lists them (`RUN` running, a wait or hold not
runnable, the rest runnable; CPU and temporary storage as `DSPJOB`
gives them); `hrSWInstalled` the installed licensed program options and
the applied PTFs; QS400-MIB the release, the cumulative fix level, the
IPL source and mode, the last reference code, `QSRLNBR`, `QMODEL`, the
system name, ASP 1 with its threshold and the disk units with their
protection and status. Not given yet: printers in `hrDevice` and
`hrPrinterTable` (writers and printer devices are not hardware
resources), `hrSWInstalledDate`, and `hrSWInstalledLastChange` and
`hrSWInstalledLastUpdateTime` (0; the service does not know the agent's
`sysUpTime`).

## 5. MIBs

Every module answers from a `Host` snapshot (`net/snmp/src/mib/host/`),
refreshed at most once a second (`Tree::refresh`); a table is read whole
and served in index order. The tree (`net/snmp/src/mib/tree/`) sorts the
instances once a refresh, so `GetNext` is a binary search; counters the
agent moves (the `snmp` group, `snmpSetSerialNo`, `sysUpTime`) are read
live from `AgentStats`. The `Host` groups split between the two jobs:
`System` and `Network` are the agent's (`QTMSNMP`, the network through
`mib::linux`: netlink, `/proc/net`, `/sys/class/net`); `Resources`,
`Entity` and `Qs400` the subagent's (`QSNMPSA`, from the storage service,
request 1584, with `mib::linux`'s memory, processor and uptime readers).
`modules::agent` and `modules::subagent` are the two module sets;
`modules::SUBAGENT_ROOTS` the subtrees the agent forwards (a `Remote` in
its tree). `ifDescr` is the line description over the kernel link
(`ETHLINE`), `*LOOPBACK` for the loopback, else the kernel's name;
`ifName` is the kernel's name (`eth0`). `ifSpeed` and `ifHighSpeed`
are the driver's speed, and 0 when the driver does not know it (virtio
and the loopback): RFC 2863 makes both mandatory, so they are never left
out. `sysName` is empty when the TCP/IP attributes name no host (the QEMU
guest's).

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
`sysLocation` (from a community with `OBJACC(*WRITE)` or a user a VACM
rule lets write; printable text of at most 255 bytes, as `CHGSNMPA`
takes); it changes `CHGSNMPA`'s `SYSCONTACT` or `SYSLOC` and is logged
as `TCP4015` when `LOGSET` is on. `snmpSetSerialNo` takes a `SET` as RFC
3418's `TestAndIncr` says (the value must be the current one), so
managers can coordinate. `sysDescr` is `SYSD` (or QS/400's release text
under `*NONE`), `sysName` the TCP/IP host and domain name; neither is
settable. Every other object answers `notWritable` (v2c, v3) or
`noSuchName` (v1), including the ones the MIBs make read-write (a command changes
those: `CHGTCPA`, `VRYCFG`, `ENDJOB`).
IBM's agent may set more (`NEEDS-CODY` 4); QS/400 refuses them.

QS/400 writes its MIB (`QS400-MIB`, SMIv2) and ships it in
`/QIBM/ProdData/OS400/SNMP/MIBS/QS400-MIB.txt` and in the Knowledge
Center. It does not ship IETF or IBM MIB files.

## 6. Traps

### 6.1 The agent's notifications

- Generic: `coldStart` at the agent's first start after an IPL,
  `warmStart` at a restart within one IPL, `authenticationFailure` when
  `SNDAUTTRP(*YES)` (a bad community or address, a v3 wrong digest),
  `linkDown`/`linkUp` when an interface's operational state changes
  between two reads of the network (at most a second apart, while the
  agent is asked or idle; the first read only sets where they start).
  The varbinds are RFC 2863's (`ifIndex`, `ifAdminStatus`,
  `ifOperStatus`); a v1 trap's enterprise is `sysObjectID` and its agent
  address the IPv4 address the trap is sent from (`0.0.0.0` to an IPv6
  manager) (`agent/trap/`). `agent::trap::Notifier` is where they go;
  `UdpNotifier` (`agent/trap/send.rs`) sends them.

### 6.2 Where they go

- Sent to every `CHGSNMPA TRPMGR` entry by its message type: `*TRAPV1` a
  v1 trap with the entry's community; `*TRAPV3` a v3 notification as its
  user at the highest level the user's keys allow; `*INFORMV3` a v3
  inform. An inform goes on a thread of its own (`snmp::client`):
  discovery of the receiver's engine, the user's keys localized to it
  (so the user must be made from passwords: keys given localized cannot
  be, and the inform is not sent), three tries five seconds apart; one
  not answered is logged in the job's trace. A notification of QS/400's
  own in v1 form follows RFC 3584 §3.2: the enterprise is the trap's OID
  less its last arc (and the `0` before it), the specific trap that
  arc, `Counter64` bindings left out.
- `TCP4016` goes to `QSYSOPR` for every notification sent to at least
  one manager; with `LOGTRP(*YES)` a journal entry (type `T`) for each
  manager (§7).

### 6.3 Message traps

- QS/400's addition: messages sent to `QSYSOPR` become traps when their
  IDs are listed in `/QIBM/UserData/OS400/SNMP/msgtrap.conf` (one message
  ID or generic `CPF*` a line, `#` a comment; IBM's `CHGSNMPA` has no
  parameter for this, so it is a file; `agent::trap::msgtrap`). The
  service reads the file at most every 10 seconds and keeps the last 256
  messages it names (`stgsvc/snmp/log.rs`, from `msgs::send`); the agent
  asks for them once a second (1583) and sends each as
  `qs400MessageTrap` (`qs400Notifications.0.1`) with `qs400MsgId`,
  `qs400MsgSeverity` and `qs400MsgText` (cut at 255). Messages the SNMP
  jobs send (`TCP4015`, `TCP4016`, `TCP4018`, any from `QTMSNMP*`) are
  never trapped, so a trap cannot breed another; messages sent before
  the agent started are not sent.

### 6.4 The trap manager (`QTMSNMPTRP`)

`STRTRPMGR FWDTRP(*YES|*NO)` starts it and `ENDTRPMGR` ends it (7.1's
commands; their messages are the servers' `TCP1A07` to `TCP1A0A`, as
IBM's are not known); `STRTCPSVR *SNMP` starts it with the agent when
`CHGSNMPA LCLTRPMGR` says `*YES` (`FWDTRP` from the same parameter) and
`ENDTCPSVR *SNMP` ends it. It binds UDP 162 on `LCLTRPMGR`'s inform
address, or on every address, and takes (`snmp::trapmgr::Receiver`):

- v1 traps and v2c traps and informs under any community; a v2c inform
  is answered;
- v3 traps and informs as `LCLTRPMGR`'s user. A trap's sender is
  authoritative: the user's keys before localization are localized to
  its engine and its clock is tracked (RFC 3414 §3.2 step 7b). An
  inform names this system's engine (the agent's engine ID and boots as
  last counted), which answers discovery with a Report and the inform
  with a Response. Anything else refused is logged in the job's trace.

Each trap taken goes to the programs of exit point
`QIBM_QZCA_SNMPTRAP` (format `ZCAT0100`, QS/400's layout,
docs/HOSTSVR.md; `NEEDS-CODY` 8), called in the job; a program that
fails is passed over. With `LOGTRP(*YES)` it is journaled (§7, type
`R`). With `FWDTRP(*YES)` it is forwarded to `TRPMGR`'s managers as the
agent sends its own, never back to the address it came from; a v1 trap
keeps its enterprise, agent address and trap numbers in v1 and gives
`snmpTrapAddress.0` and `snmpTrapEnterprise.0` in v2 (RFC 3584 §3.1).
The configuration is asked for once a second (1580); a new inform
address is bound at the next start.

## 7. Logging

`LOGSET`, `LOGGET`, `LOGTRP` (on the attributes, a community or a v3
user) write entries to the journal `QUSRSYS/QSNMP` (receivers
`QSNMPnnnn`, the first `QSNMP0001`, managed by the system), created at
the first entry with the texts `TCP4070` and `TCP4071`, owned by
`QTCP`; journal code `M`, entry type `SN` (1583, `stgsvc/snmp/log.rs`).
Every authentication failure is journaled too (type `A`), and a v3 one
goes to `QSYSOPR` as `TCP4018`; its two protocol values are `*UNKNOWN`
(the agent does not keep what a refused request named). The
entry-specific data is `QATOSLOG`'s after its 125-byte heading, 237
bytes (`osobjects::snmp::log`). QS/400's reading of the fields
(`NEEDS-CODY` 2): `SNTYPE` `G` get, `S` set, `T` trap sent, `R` trap
received, `A` failed authentication; `SNCOMM` the community; `SNIPAD`
an IPv4 address as 12 digits, `SNFMTA` the address as text (IPv6 too);
`SNERST` the error status as one base-36 digit, `SNERIX` the error
index in 4 digits; `SNTRAP` and `SNSPTR` a v1 trap's generic and
specific numbers; `SNOBDE` the first object named or the trap's OID;
`SNV3US`, `SNSECLV` (`NONE`, `AUTH`, `PRIV`), `SNMSGER` (`COMM` a bad
community, `DGST` a wrong digest), `SNENGLN` and `SNENGID` (its bytes)
for v3. `DSPJRN JRN(QUSRSYS/QSNMP) OUTPUT(*OUTFILE)
OUTFILFMT(*TYPE1..*TYPE3)` writes the `QSYS/QATOSLOG` format, `*TYPE4`
and `*TYPE5` the `QATOSLO4` format, both as 7.5 lays them out
(`layouts.txt`), a new file made in that format; only the `M`/`SN`
entries are written (`lic/slic/src/svc/db/journal.rs`). The journal's
name, code and type are from IBM's documentation (`NEEDS-CODY` 2).

## 8. Integration

- `*SNMP` in `net/servers` (Built, `framework/snmp.rs`), jobs as §4,
  UDP 161, `CHGSNMPA` its attributes command. `STRTCPSVR` starts
  `QTMSNMP` then `QSNMPSA` with job description `QSYS/QTMSNMP`, and
  `QTMSNMPTRP` when the entry's `LCLTRPMGR` is `*YES`; `ENDTCPSVR` ends
  `QTMSNMPTRP`, `QSNMPSA` then `QTMSNMP`. Either job running is the
  server running: a start then is `TCP400B`, an end with neither is
  `TCP400C` (both escape messages of severity 30, as IBM's). `STRTCP`
  and `*AUTOSTART` read the `*SNMP` entry of the server table:
  `CHGSNMPA AUTOSTART` is kept there too (`TcpOp::SetServer`'s
  `autostart`, as `CHGNTPA` keeps its own), so the framework reads it as
  every server's. The Navigator fixture's `*SNMP` row names `CHGSNMPA`.
- `CFGTCPSNMP` (the menu, option 2 *Work with Communities for SNMP* with
  options 1, 2, 4, 5 and F6), the `CMDSNMP`, `CMDCOM`, `CMDTRP` menus, as
  the goldens in `tools/conformance/golden/snmp/`.
- `NETSTAT` option 3 and `QSYS2.NETSTAT_INFO` show the agent's UDP 161
  and the trap manager's 162 with the job: both read the kernel's
  sockets with their owners (`net/nettools`), and the service names
  ports 161 and 162 `snmp` and `snmp-trap` from the services table, so
  nothing of SNMP's own was needed (`net/nettools/src/netstat.rs`'s
  test `the_snmp_agents_ports_show_with_their_jobs`).
- The administration interface (request 1585 `snmp_admin`):
  `snmp::admin::SnmpAdmin` (`read`, `change`, `start`, `end` as a
  user), `MemAdmin` over a configuration in memory for tests and the
  fixtures, and `stg::snmpadmin::Remote` over the link. A change crosses
  as the command (`snmp::admin::Command`: the verb, its keywords, the
  passwords in fields of their own that its `Debug` hides) and the
  service runs it through the analyzer to its processing program
  (`cpp/snmpcmd.rs`), so the checks, messages and `*IOSYSCFG` are the
  command's; where the escape says only that the command failed
  (`TCP4027` to `TCP4029`), the diagnostic before it is the refusal.
  Reads strip every user's keys before the records cross. A start
  submits `STRTCPSVR SERVER(*SNMP)` or `STRTRPMGR` as the user (job
  `QTMSNMPSTR`, `QGPL/QDFTJOBD`, job queue `QSYSNOMAX`), after
  `TCP400B`/`TCP1A08` when it runs already; an end ends `QTMSNMPTRP`,
  `QSNMPSA` and `QTMSNMP` controlled, after `TCP400C`/`TCP1A09` when
  nothing runs.
- Navigator (`net/navigator/src/routes/snmp/`, docs/NAVIGATOR.md):
  Network, SNMP, tabs Status (the jobs with Start and End, the trap
  manager's start with `FWDTRP`, the engine), Attributes, Communities,
  Users, VACM rules and Trap managers (the list and the local trap
  manager, each change `CHGSNMPA` with the whole list). Passwords are
  asked for, never shown; left blank on a change they are `*SAME`. The
  fixture's agent is `MemAdmin` (`fixture/snmp.rs`); the pages' goldens
  are `tests/golden/nav/snmp-*.html`.
- QAP version 14 (draft): service 15 `Snmp`, operations 1
  `GetSnmpStatus` to 17 `EndSnmp` (docs/QAP.md), over the same
  interface on the connection's secondary thread, with the exit point
  `QS400_QAP_MGMT` (server `*QAPSNMP`).
- `QSSECCHK` (area `SNMP`, docs/SECURITY.md §10): a community with
  `OBJACC(*WRITE)` from `*ANY` fails; the `public` community, v1/v2c
  allowed while v3 users exist, each user without privacy and
  `SNDAUTTRP(*NO)` warn; a configuration the service cannot read warns.
  Only what a running agent would act on counts: a community with its
  own `*WRITE`, or `*SNMPATR` while `OBJACC(*WRITE)`.
- Not in Navigator or QAP, so only `CHGSNMPA` changes them: `BLKSIZE`,
  `ADLINF` and `ALWDUPID` (kept as they are by every change from
  either), localized keys (`KEYTYPE(*LOCALIZED)`: both give passwords
  only).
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

Every object of every module QS/400 serves, generated from the code
(`snmp::mib::doc::tables`; `cargo test -p snmp --test mib_doc` fails
when this is stale, `QS400_UPDATE_SNMP_DOC=1` rewrites it). *served*
means instances when the data has them: a value the system does not
have is a hole in its table (`noSuchInstance`), never invented.
*index* columns are not-accessible (`noSuchObject`), as RFC 2578 has it.
The engine, MPD, USM and VACM objects of RFC 3411-3415 are the agent's
own and are not in these tables.

CLIENT-MIB and IBM-AS400-RWS-MIB: the oracle gave the objects' names
and arcs (`QSYS/QANMMIB` members), not their SYNTAX clauses, so the
syntaxes here follow HOST-RESOURCES-MIB's objects of the same name;
objects whose syntax or units their names leave open are not served
(`NEEDS-CODY` 7).

<!-- mib-objects: generated -->
#### SNMPv2-MIB (served by `QTMSNMP`)

| Object | OID | Syntax | State |
|---|---|---|---|
| `sysDescr` | 1.3.6.1.2.1.1.1 | OCTET STRING | served |
| `sysObjectID` | 1.3.6.1.2.1.1.2 | OBJECT IDENTIFIER | served |
| `sysUpTime` | 1.3.6.1.2.1.1.3 | TimeTicks | served |
| `sysContact` | 1.3.6.1.2.1.1.4 | OCTET STRING | settable (text) |
| `sysName` | 1.3.6.1.2.1.1.5 | OCTET STRING | served |
| `sysLocation` | 1.3.6.1.2.1.1.6 | OCTET STRING | settable (text) |
| `sysServices` | 1.3.6.1.2.1.1.7 | INTEGER | served |
| `sysORLastChange` | 1.3.6.1.2.1.1.8 | TimeTicks | served |
| `sysORIndex` | 1.3.6.1.2.1.1.9.1.1 | INTEGER | index |
| `sysORID` | 1.3.6.1.2.1.1.9.1.2 | OBJECT IDENTIFIER | served |
| `sysORDescr` | 1.3.6.1.2.1.1.9.1.3 | OCTET STRING | served |
| `sysORUpTime` | 1.3.6.1.2.1.1.9.1.4 | TimeTicks | served |
| `snmpInPkts` | 1.3.6.1.2.1.11.1 | Counter32 | served |
| `snmpOutPkts` | 1.3.6.1.2.1.11.2 | Counter32 | served |
| `snmpInBadVersions` | 1.3.6.1.2.1.11.3 | Counter32 | served |
| `snmpInBadCommunityNames` | 1.3.6.1.2.1.11.4 | Counter32 | served |
| `snmpInBadCommunityUses` | 1.3.6.1.2.1.11.5 | Counter32 | served |
| `snmpInASNParseErrs` | 1.3.6.1.2.1.11.6 | Counter32 | served |
| `snmpInTooBigs` | 1.3.6.1.2.1.11.8 | Counter32 | served |
| `snmpInNoSuchNames` | 1.3.6.1.2.1.11.9 | Counter32 | served |
| `snmpInBadValues` | 1.3.6.1.2.1.11.10 | Counter32 | served |
| `snmpInReadOnlys` | 1.3.6.1.2.1.11.11 | Counter32 | served |
| `snmpInGenErrs` | 1.3.6.1.2.1.11.12 | Counter32 | served |
| `snmpInTotalReqVars` | 1.3.6.1.2.1.11.13 | Counter32 | served |
| `snmpInTotalSetVars` | 1.3.6.1.2.1.11.14 | Counter32 | served |
| `snmpInGetRequests` | 1.3.6.1.2.1.11.15 | Counter32 | served |
| `snmpInGetNexts` | 1.3.6.1.2.1.11.16 | Counter32 | served |
| `snmpInSetRequests` | 1.3.6.1.2.1.11.17 | Counter32 | served |
| `snmpInGetResponses` | 1.3.6.1.2.1.11.18 | Counter32 | served |
| `snmpInTraps` | 1.3.6.1.2.1.11.19 | Counter32 | served |
| `snmpOutTooBigs` | 1.3.6.1.2.1.11.20 | Counter32 | served |
| `snmpOutNoSuchNames` | 1.3.6.1.2.1.11.21 | Counter32 | served |
| `snmpOutBadValues` | 1.3.6.1.2.1.11.22 | Counter32 | served |
| `snmpOutGenErrs` | 1.3.6.1.2.1.11.24 | Counter32 | served |
| `snmpOutGetRequests` | 1.3.6.1.2.1.11.25 | Counter32 | served |
| `snmpOutGetNexts` | 1.3.6.1.2.1.11.26 | Counter32 | served |
| `snmpOutSetRequests` | 1.3.6.1.2.1.11.27 | Counter32 | served |
| `snmpOutGetResponses` | 1.3.6.1.2.1.11.28 | Counter32 | served |
| `snmpOutTraps` | 1.3.6.1.2.1.11.29 | Counter32 | served |
| `snmpEnableAuthenTraps` | 1.3.6.1.2.1.11.30 | INTEGER | served |
| `snmpSilentDrops` | 1.3.6.1.2.1.11.31 | Counter32 | served |
| `snmpProxyDrops` | 1.3.6.1.2.1.11.32 | Counter32 | served |
| `snmpSetSerialNo` | 1.3.6.1.6.3.1.1.6.1 | INTEGER | settable (TestAndIncr) |

#### IF-MIB (served by `QTMSNMP`)

| Object | OID | Syntax | State |
|---|---|---|---|
| `ifNumber` | 1.3.6.1.2.1.2.1 | INTEGER | served |
| `ifIndex` | 1.3.6.1.2.1.2.2.1.1 | INTEGER | served |
| `ifDescr` | 1.3.6.1.2.1.2.2.1.2 | OCTET STRING | served |
| `ifType` | 1.3.6.1.2.1.2.2.1.3 | INTEGER | served |
| `ifMtu` | 1.3.6.1.2.1.2.2.1.4 | INTEGER | served |
| `ifSpeed` | 1.3.6.1.2.1.2.2.1.5 | Gauge32 | served |
| `ifPhysAddress` | 1.3.6.1.2.1.2.2.1.6 | OCTET STRING | served |
| `ifAdminStatus` | 1.3.6.1.2.1.2.2.1.7 | INTEGER | served |
| `ifOperStatus` | 1.3.6.1.2.1.2.2.1.8 | INTEGER | served |
| `ifLastChange` | 1.3.6.1.2.1.2.2.1.9 | TimeTicks | served |
| `ifInOctets` | 1.3.6.1.2.1.2.2.1.10 | Counter32 | served |
| `ifInUcastPkts` | 1.3.6.1.2.1.2.2.1.11 | Counter32 | served |
| `ifInNUcastPkts` | 1.3.6.1.2.1.2.2.1.12 | Counter32 | noSuchObject |
| `ifInDiscards` | 1.3.6.1.2.1.2.2.1.13 | Counter32 | served |
| `ifInErrors` | 1.3.6.1.2.1.2.2.1.14 | Counter32 | served |
| `ifInUnknownProtos` | 1.3.6.1.2.1.2.2.1.15 | Counter32 | served |
| `ifOutOctets` | 1.3.6.1.2.1.2.2.1.16 | Counter32 | served |
| `ifOutUcastPkts` | 1.3.6.1.2.1.2.2.1.17 | Counter32 | served |
| `ifOutNUcastPkts` | 1.3.6.1.2.1.2.2.1.18 | Counter32 | noSuchObject |
| `ifOutDiscards` | 1.3.6.1.2.1.2.2.1.19 | Counter32 | served |
| `ifOutErrors` | 1.3.6.1.2.1.2.2.1.20 | Counter32 | served |
| `ifOutQLen` | 1.3.6.1.2.1.2.2.1.21 | Gauge32 | noSuchObject |
| `ifSpecific` | 1.3.6.1.2.1.2.2.1.22 | OBJECT IDENTIFIER | noSuchObject |
| `ifName` | 1.3.6.1.2.1.31.1.1.1.1 | OCTET STRING | served |
| `ifInMulticastPkts` | 1.3.6.1.2.1.31.1.1.1.2 | Counter32 | served |
| `ifInBroadcastPkts` | 1.3.6.1.2.1.31.1.1.1.3 | Counter32 | served |
| `ifOutMulticastPkts` | 1.3.6.1.2.1.31.1.1.1.4 | Counter32 | served |
| `ifOutBroadcastPkts` | 1.3.6.1.2.1.31.1.1.1.5 | Counter32 | served |
| `ifHCInOctets` | 1.3.6.1.2.1.31.1.1.1.6 | Counter64 | served |
| `ifHCInUcastPkts` | 1.3.6.1.2.1.31.1.1.1.7 | Counter64 | served |
| `ifHCInMulticastPkts` | 1.3.6.1.2.1.31.1.1.1.8 | Counter64 | served |
| `ifHCInBroadcastPkts` | 1.3.6.1.2.1.31.1.1.1.9 | Counter64 | served |
| `ifHCOutOctets` | 1.3.6.1.2.1.31.1.1.1.10 | Counter64 | served |
| `ifHCOutUcastPkts` | 1.3.6.1.2.1.31.1.1.1.11 | Counter64 | served |
| `ifHCOutMulticastPkts` | 1.3.6.1.2.1.31.1.1.1.12 | Counter64 | served |
| `ifHCOutBroadcastPkts` | 1.3.6.1.2.1.31.1.1.1.13 | Counter64 | served |
| `ifLinkUpDownTrapEnable` | 1.3.6.1.2.1.31.1.1.1.14 | INTEGER | served |
| `ifHighSpeed` | 1.3.6.1.2.1.31.1.1.1.15 | Gauge32 | served |
| `ifPromiscuousMode` | 1.3.6.1.2.1.31.1.1.1.16 | INTEGER | served |
| `ifConnectorPresent` | 1.3.6.1.2.1.31.1.1.1.17 | INTEGER | served |
| `ifAlias` | 1.3.6.1.2.1.31.1.1.1.18 | OCTET STRING | served |
| `ifCounterDiscontinuityTime` | 1.3.6.1.2.1.31.1.1.1.19 | TimeTicks | served |
| `ifStackHigherLayer` | 1.3.6.1.2.1.31.1.2.1.1 | INTEGER | index |
| `ifStackLowerLayer` | 1.3.6.1.2.1.31.1.2.1.2 | INTEGER | index |
| `ifStackStatus` | 1.3.6.1.2.1.31.1.2.1.3 | INTEGER | served |
| `ifRcvAddressStatus` | 1.3.6.1.2.1.31.1.4.1.2 | INTEGER | noSuchObject |
| `ifRcvAddressType` | 1.3.6.1.2.1.31.1.4.1.3 | INTEGER | noSuchObject |
| `ifTableLastChange` | 1.3.6.1.2.1.31.1.5 | TimeTicks | served |
| `ifStackLastChange` | 1.3.6.1.2.1.31.1.6 | TimeTicks | served |

#### IP-MIB (served by `QTMSNMP`)

| Object | OID | Syntax | State |
|---|---|---|---|
| `ipForwarding` | 1.3.6.1.2.1.4.1 | INTEGER | served |
| `ipDefaultTTL` | 1.3.6.1.2.1.4.2 | INTEGER | served |
| `ipInReceives` | 1.3.6.1.2.1.4.3 | Counter32 | served |
| `ipInHdrErrors` | 1.3.6.1.2.1.4.4 | Counter32 | served |
| `ipInAddrErrors` | 1.3.6.1.2.1.4.5 | Counter32 | served |
| `ipForwDatagrams` | 1.3.6.1.2.1.4.6 | Counter32 | served |
| `ipInUnknownProtos` | 1.3.6.1.2.1.4.7 | Counter32 | served |
| `ipInDiscards` | 1.3.6.1.2.1.4.8 | Counter32 | served |
| `ipInDelivers` | 1.3.6.1.2.1.4.9 | Counter32 | served |
| `ipOutRequests` | 1.3.6.1.2.1.4.10 | Counter32 | served |
| `ipOutDiscards` | 1.3.6.1.2.1.4.11 | Counter32 | served |
| `ipOutNoRoutes` | 1.3.6.1.2.1.4.12 | Counter32 | served |
| `ipReasmTimeout` | 1.3.6.1.2.1.4.13 | INTEGER | served |
| `ipReasmReqds` | 1.3.6.1.2.1.4.14 | Counter32 | served |
| `ipReasmOKs` | 1.3.6.1.2.1.4.15 | Counter32 | served |
| `ipReasmFails` | 1.3.6.1.2.1.4.16 | Counter32 | served |
| `ipFragOKs` | 1.3.6.1.2.1.4.17 | Counter32 | served |
| `ipFragFails` | 1.3.6.1.2.1.4.18 | Counter32 | served |
| `ipFragCreates` | 1.3.6.1.2.1.4.19 | Counter32 | served |
| `ipRoutingDiscards` | 1.3.6.1.2.1.4.23 | Counter32 | noSuchObject |
| `ipv6IpForwarding` | 1.3.6.1.2.1.4.25 | INTEGER | served |
| `ipv6IpDefaultHopLimit` | 1.3.6.1.2.1.4.26 | INTEGER | served |
| `ipv4InterfaceTableLastChange` | 1.3.6.1.2.1.4.27 | TimeTicks | noSuchObject |
| `ipv6InterfaceTableLastChange` | 1.3.6.1.2.1.4.29 | TimeTicks | noSuchObject |
| `ipAddressSpinLock` | 1.3.6.1.2.1.4.33 | INTEGER | noSuchObject |
| `ipv6RouterAdvertSpinLock` | 1.3.6.1.2.1.4.38 | INTEGER | noSuchObject |
| `icmpInMsgs` | 1.3.6.1.2.1.5.1 | Counter32 | served |
| `icmpInErrors` | 1.3.6.1.2.1.5.2 | Counter32 | served |
| `icmpInDestUnreachs` | 1.3.6.1.2.1.5.3 | Counter32 | served |
| `icmpInTimeExcds` | 1.3.6.1.2.1.5.4 | Counter32 | served |
| `icmpInParmProbs` | 1.3.6.1.2.1.5.5 | Counter32 | served |
| `icmpInSrcQuenchs` | 1.3.6.1.2.1.5.6 | Counter32 | served |
| `icmpInRedirects` | 1.3.6.1.2.1.5.7 | Counter32 | served |
| `icmpInEchos` | 1.3.6.1.2.1.5.8 | Counter32 | served |
| `icmpInEchoReps` | 1.3.6.1.2.1.5.9 | Counter32 | served |
| `icmpInTimestamps` | 1.3.6.1.2.1.5.10 | Counter32 | served |
| `icmpInTimestampReps` | 1.3.6.1.2.1.5.11 | Counter32 | served |
| `icmpInAddrMasks` | 1.3.6.1.2.1.5.12 | Counter32 | served |
| `icmpInAddrMaskReps` | 1.3.6.1.2.1.5.13 | Counter32 | served |
| `icmpOutMsgs` | 1.3.6.1.2.1.5.14 | Counter32 | served |
| `icmpOutErrors` | 1.3.6.1.2.1.5.15 | Counter32 | served |
| `icmpOutDestUnreachs` | 1.3.6.1.2.1.5.16 | Counter32 | served |
| `icmpOutTimeExcds` | 1.3.6.1.2.1.5.17 | Counter32 | served |
| `icmpOutParmProbs` | 1.3.6.1.2.1.5.18 | Counter32 | served |
| `icmpOutSrcQuenchs` | 1.3.6.1.2.1.5.19 | Counter32 | served |
| `icmpOutRedirects` | 1.3.6.1.2.1.5.20 | Counter32 | served |
| `icmpOutEchos` | 1.3.6.1.2.1.5.21 | Counter32 | served |
| `icmpOutEchoReps` | 1.3.6.1.2.1.5.22 | Counter32 | served |
| `icmpOutTimestamps` | 1.3.6.1.2.1.5.23 | Counter32 | served |
| `icmpOutTimestampReps` | 1.3.6.1.2.1.5.24 | Counter32 | served |
| `icmpOutAddrMasks` | 1.3.6.1.2.1.5.25 | Counter32 | served |
| `icmpOutAddrMaskReps` | 1.3.6.1.2.1.5.26 | Counter32 | served |
| `ipAdEntAddr` | 1.3.6.1.2.1.4.20.1.1 | IpAddress | served |
| `ipAdEntIfIndex` | 1.3.6.1.2.1.4.20.1.2 | INTEGER | served |
| `ipAdEntNetMask` | 1.3.6.1.2.1.4.20.1.3 | IpAddress | served |
| `ipAdEntBcastAddr` | 1.3.6.1.2.1.4.20.1.4 | INTEGER | served |
| `ipAdEntReasmMaxSize` | 1.3.6.1.2.1.4.20.1.5 | INTEGER | served |
| `ipAddressAddrType` | 1.3.6.1.2.1.4.34.1.1 | INTEGER | index |
| `ipAddressAddr` | 1.3.6.1.2.1.4.34.1.2 | OCTET STRING | index |
| `ipAddressIfIndex` | 1.3.6.1.2.1.4.34.1.3 | INTEGER | served |
| `ipAddressType` | 1.3.6.1.2.1.4.34.1.4 | INTEGER | served |
| `ipAddressPrefix` | 1.3.6.1.2.1.4.34.1.5 | OBJECT IDENTIFIER | served |
| `ipAddressOrigin` | 1.3.6.1.2.1.4.34.1.6 | INTEGER | served |
| `ipAddressStatus` | 1.3.6.1.2.1.4.34.1.7 | INTEGER | served |
| `ipAddressCreated` | 1.3.6.1.2.1.4.34.1.8 | TimeTicks | served |
| `ipAddressLastChanged` | 1.3.6.1.2.1.4.34.1.9 | TimeTicks | served |
| `ipAddressRowStatus` | 1.3.6.1.2.1.4.34.1.10 | INTEGER | served |
| `ipAddressStorageType` | 1.3.6.1.2.1.4.34.1.11 | INTEGER | served |
| `ipNetToMediaIfIndex` | 1.3.6.1.2.1.4.22.1.1 | INTEGER | served |
| `ipNetToMediaPhysAddress` | 1.3.6.1.2.1.4.22.1.2 | OCTET STRING | served |
| `ipNetToMediaNetAddress` | 1.3.6.1.2.1.4.22.1.3 | IpAddress | served |
| `ipNetToMediaType` | 1.3.6.1.2.1.4.22.1.4 | INTEGER | served |
| `ipNetToPhysicalIfIndex` | 1.3.6.1.2.1.4.35.1.1 | INTEGER | index |
| `ipNetToPhysicalNetAddressType` | 1.3.6.1.2.1.4.35.1.2 | INTEGER | index |
| `ipNetToPhysicalNetAddress` | 1.3.6.1.2.1.4.35.1.3 | OCTET STRING | index |
| `ipNetToPhysicalPhysAddress` | 1.3.6.1.2.1.4.35.1.4 | OCTET STRING | served |
| `ipNetToPhysicalLastUpdated` | 1.3.6.1.2.1.4.35.1.5 | TimeTicks | noSuchObject |
| `ipNetToPhysicalType` | 1.3.6.1.2.1.4.35.1.6 | INTEGER | served |
| `ipNetToPhysicalState` | 1.3.6.1.2.1.4.35.1.7 | INTEGER | served |
| `ipNetToPhysicalRowStatus` | 1.3.6.1.2.1.4.35.1.8 | INTEGER | served |
| `ipSystemStatsIPVersion` | 1.3.6.1.2.1.4.31.1.1.1 | INTEGER | index |
| `ipSystemStatsInReceives` | 1.3.6.1.2.1.4.31.1.1.3 | Counter32 | served |
| `ipSystemStatsHCInReceives` | 1.3.6.1.2.1.4.31.1.1.4 | Counter64 | served |
| `ipSystemStatsInOctets` | 1.3.6.1.2.1.4.31.1.1.5 | Counter32 | served |
| `ipSystemStatsHCInOctets` | 1.3.6.1.2.1.4.31.1.1.6 | Counter64 | served |
| `ipSystemStatsInHdrErrors` | 1.3.6.1.2.1.4.31.1.1.7 | Counter32 | served |
| `ipSystemStatsInNoRoutes` | 1.3.6.1.2.1.4.31.1.1.8 | Counter32 | served |
| `ipSystemStatsInAddrErrors` | 1.3.6.1.2.1.4.31.1.1.9 | Counter32 | served |
| `ipSystemStatsInUnknownProtos` | 1.3.6.1.2.1.4.31.1.1.10 | Counter32 | served |
| `ipSystemStatsInTruncatedPkts` | 1.3.6.1.2.1.4.31.1.1.11 | Counter32 | served |
| `ipSystemStatsInForwDatagrams` | 1.3.6.1.2.1.4.31.1.1.12 | Counter32 | served |
| `ipSystemStatsHCInForwDatagrams` | 1.3.6.1.2.1.4.31.1.1.13 | Counter64 | served |
| `ipSystemStatsReasmReqds` | 1.3.6.1.2.1.4.31.1.1.14 | Counter32 | served |
| `ipSystemStatsReasmOKs` | 1.3.6.1.2.1.4.31.1.1.15 | Counter32 | served |
| `ipSystemStatsReasmFails` | 1.3.6.1.2.1.4.31.1.1.16 | Counter32 | served |
| `ipSystemStatsInDiscards` | 1.3.6.1.2.1.4.31.1.1.17 | Counter32 | served |
| `ipSystemStatsInDelivers` | 1.3.6.1.2.1.4.31.1.1.18 | Counter32 | served |
| `ipSystemStatsHCInDelivers` | 1.3.6.1.2.1.4.31.1.1.19 | Counter64 | served |
| `ipSystemStatsOutRequests` | 1.3.6.1.2.1.4.31.1.1.20 | Counter32 | served |
| `ipSystemStatsHCOutRequests` | 1.3.6.1.2.1.4.31.1.1.21 | Counter64 | served |
| `ipSystemStatsOutNoRoutes` | 1.3.6.1.2.1.4.31.1.1.22 | Counter32 | served |
| `ipSystemStatsOutForwDatagrams` | 1.3.6.1.2.1.4.31.1.1.23 | Counter32 | served |
| `ipSystemStatsHCOutForwDatagrams` | 1.3.6.1.2.1.4.31.1.1.24 | Counter64 | served |
| `ipSystemStatsOutDiscards` | 1.3.6.1.2.1.4.31.1.1.25 | Counter32 | served |
| `ipSystemStatsOutFragReqds` | 1.3.6.1.2.1.4.31.1.1.26 | Counter32 | noSuchObject |
| `ipSystemStatsOutFragOKs` | 1.3.6.1.2.1.4.31.1.1.27 | Counter32 | served |
| `ipSystemStatsOutFragFails` | 1.3.6.1.2.1.4.31.1.1.28 | Counter32 | served |
| `ipSystemStatsOutFragCreates` | 1.3.6.1.2.1.4.31.1.1.29 | Counter32 | served |
| `ipSystemStatsOutTransmits` | 1.3.6.1.2.1.4.31.1.1.30 | Counter32 | served |
| `ipSystemStatsHCOutTransmits` | 1.3.6.1.2.1.4.31.1.1.31 | Counter64 | served |
| `ipSystemStatsOutOctets` | 1.3.6.1.2.1.4.31.1.1.32 | Counter32 | served |
| `ipSystemStatsHCOutOctets` | 1.3.6.1.2.1.4.31.1.1.33 | Counter64 | served |
| `ipSystemStatsInMcastPkts` | 1.3.6.1.2.1.4.31.1.1.34 | Counter32 | served |
| `ipSystemStatsHCInMcastPkts` | 1.3.6.1.2.1.4.31.1.1.35 | Counter64 | served |
| `ipSystemStatsInMcastOctets` | 1.3.6.1.2.1.4.31.1.1.36 | Counter32 | served |
| `ipSystemStatsHCInMcastOctets` | 1.3.6.1.2.1.4.31.1.1.37 | Counter64 | served |
| `ipSystemStatsOutMcastPkts` | 1.3.6.1.2.1.4.31.1.1.38 | Counter32 | served |
| `ipSystemStatsHCOutMcastPkts` | 1.3.6.1.2.1.4.31.1.1.39 | Counter64 | served |
| `ipSystemStatsOutMcastOctets` | 1.3.6.1.2.1.4.31.1.1.40 | Counter32 | served |
| `ipSystemStatsHCOutMcastOctets` | 1.3.6.1.2.1.4.31.1.1.41 | Counter64 | served |
| `ipSystemStatsInBcastPkts` | 1.3.6.1.2.1.4.31.1.1.42 | Counter32 | served |
| `ipSystemStatsHCInBcastPkts` | 1.3.6.1.2.1.4.31.1.1.43 | Counter64 | served |
| `ipSystemStatsOutBcastPkts` | 1.3.6.1.2.1.4.31.1.1.44 | Counter32 | served |
| `ipSystemStatsHCOutBcastPkts` | 1.3.6.1.2.1.4.31.1.1.45 | Counter64 | served |
| `ipSystemStatsDiscontinuityTime` | 1.3.6.1.2.1.4.31.1.1.46 | TimeTicks | served |
| `ipSystemStatsRefreshRate` | 1.3.6.1.2.1.4.31.1.1.47 | Gauge32 | served |
| `icmpStatsIPVersion` | 1.3.6.1.2.1.5.29.1.1 | INTEGER | index |
| `icmpStatsInMsgs` | 1.3.6.1.2.1.5.29.1.2 | Counter32 | served |
| `icmpStatsInErrors` | 1.3.6.1.2.1.5.29.1.3 | Counter32 | served |
| `icmpStatsOutMsgs` | 1.3.6.1.2.1.5.29.1.4 | Counter32 | served |
| `icmpStatsOutErrors` | 1.3.6.1.2.1.5.29.1.5 | Counter32 | served |
| `icmpMsgStatsIPVersion` | 1.3.6.1.2.1.5.30.1.1 | INTEGER | index |
| `icmpMsgStatsType` | 1.3.6.1.2.1.5.30.1.2 | INTEGER | index |
| `icmpMsgStatsInPkts` | 1.3.6.1.2.1.5.30.1.3 | Counter32 | served |
| `icmpMsgStatsOutPkts` | 1.3.6.1.2.1.5.30.1.4 | Counter32 | served |

Not served, `noSuchObject`: `ipv4InterfaceTable` (1.3.6.1.2.1.4.28), `ipv6InterfaceTable` (1.3.6.1.2.1.4.30), `ipIfStatsTable` (1.3.6.1.2.1.4.31.3), `ipAddressPrefixTable` (1.3.6.1.2.1.4.32), `ipv6ScopeZoneIndexTable` (1.3.6.1.2.1.4.36), `ipDefaultRouterTable` (1.3.6.1.2.1.4.37), `ipv6RouterAdvertTable` (1.3.6.1.2.1.4.39).

#### IP-FORWARD-MIB (served by `QTMSNMP`)

| Object | OID | Syntax | State |
|---|---|---|---|
| `inetCidrRouteNumber` | 1.3.6.1.2.1.4.24.6 | Gauge32 | served |
| `inetCidrRouteDiscards` | 1.3.6.1.2.1.4.24.8 | Counter32 | noSuchObject |
| `inetCidrRouteDestType` | 1.3.6.1.2.1.4.24.7.1.1 | INTEGER | index |
| `inetCidrRouteDest` | 1.3.6.1.2.1.4.24.7.1.2 | OCTET STRING | index |
| `inetCidrRoutePfxLen` | 1.3.6.1.2.1.4.24.7.1.3 | Gauge32 | index |
| `inetCidrRoutePolicy` | 1.3.6.1.2.1.4.24.7.1.4 | OBJECT IDENTIFIER | index |
| `inetCidrRouteNextHopType` | 1.3.6.1.2.1.4.24.7.1.5 | INTEGER | index |
| `inetCidrRouteNextHop` | 1.3.6.1.2.1.4.24.7.1.6 | OCTET STRING | index |
| `inetCidrRouteIfIndex` | 1.3.6.1.2.1.4.24.7.1.7 | INTEGER | served |
| `inetCidrRouteType` | 1.3.6.1.2.1.4.24.7.1.8 | INTEGER | served |
| `inetCidrRouteProto` | 1.3.6.1.2.1.4.24.7.1.9 | INTEGER | served |
| `inetCidrRouteAge` | 1.3.6.1.2.1.4.24.7.1.10 | Gauge32 | noSuchObject |
| `inetCidrRouteNextHopAS` | 1.3.6.1.2.1.4.24.7.1.11 | Gauge32 | served |
| `inetCidrRouteMetric1` | 1.3.6.1.2.1.4.24.7.1.12 | INTEGER | served |
| `inetCidrRouteMetric2` | 1.3.6.1.2.1.4.24.7.1.13 | INTEGER | served |
| `inetCidrRouteMetric3` | 1.3.6.1.2.1.4.24.7.1.14 | INTEGER | served |
| `inetCidrRouteMetric4` | 1.3.6.1.2.1.4.24.7.1.15 | INTEGER | served |
| `inetCidrRouteMetric5` | 1.3.6.1.2.1.4.24.7.1.16 | INTEGER | served |
| `inetCidrRouteStatus` | 1.3.6.1.2.1.4.24.7.1.17 | INTEGER | served |
| `ipRouteDest` | 1.3.6.1.2.1.4.21.1.1 | IpAddress | served |
| `ipRouteIfIndex` | 1.3.6.1.2.1.4.21.1.2 | INTEGER | served |
| `ipRouteMetric1` | 1.3.6.1.2.1.4.21.1.3 | INTEGER | served |
| `ipRouteMetric2` | 1.3.6.1.2.1.4.21.1.4 | INTEGER | served |
| `ipRouteMetric3` | 1.3.6.1.2.1.4.21.1.5 | INTEGER | served |
| `ipRouteMetric4` | 1.3.6.1.2.1.4.21.1.6 | INTEGER | served |
| `ipRouteNextHop` | 1.3.6.1.2.1.4.21.1.7 | IpAddress | served |
| `ipRouteType` | 1.3.6.1.2.1.4.21.1.8 | INTEGER | served |
| `ipRouteProto` | 1.3.6.1.2.1.4.21.1.9 | INTEGER | served |
| `ipRouteAge` | 1.3.6.1.2.1.4.21.1.10 | INTEGER | noSuchObject |
| `ipRouteMask` | 1.3.6.1.2.1.4.21.1.11 | IpAddress | served |
| `ipRouteMetric5` | 1.3.6.1.2.1.4.21.1.12 | INTEGER | served |
| `ipRouteInfo` | 1.3.6.1.2.1.4.21.1.13 | OBJECT IDENTIFIER | served |

Not served, `noSuchObject`: `ipForwardTable (obsolete)` (1.3.6.1.2.1.4.24.2), `ipCidrRouteNumber (deprecated)` (1.3.6.1.2.1.4.24.3), `ipCidrRouteTable (deprecated)` (1.3.6.1.2.1.4.24.4).

#### TCP-MIB (served by `QTMSNMP`)

| Object | OID | Syntax | State |
|---|---|---|---|
| `tcpRtoAlgorithm` | 1.3.6.1.2.1.6.1 | INTEGER | served |
| `tcpRtoMin` | 1.3.6.1.2.1.6.2 | INTEGER | served |
| `tcpRtoMax` | 1.3.6.1.2.1.6.3 | INTEGER | served |
| `tcpMaxConn` | 1.3.6.1.2.1.6.4 | INTEGER | served |
| `tcpActiveOpens` | 1.3.6.1.2.1.6.5 | Counter32 | served |
| `tcpPassiveOpens` | 1.3.6.1.2.1.6.6 | Counter32 | served |
| `tcpAttemptFails` | 1.3.6.1.2.1.6.7 | Counter32 | served |
| `tcpEstabResets` | 1.3.6.1.2.1.6.8 | Counter32 | served |
| `tcpCurrEstab` | 1.3.6.1.2.1.6.9 | Gauge32 | served |
| `tcpInSegs` | 1.3.6.1.2.1.6.10 | Counter32 | served |
| `tcpOutSegs` | 1.3.6.1.2.1.6.11 | Counter32 | served |
| `tcpRetransSegs` | 1.3.6.1.2.1.6.12 | Counter32 | served |
| `tcpInErrs` | 1.3.6.1.2.1.6.14 | Counter32 | served |
| `tcpOutRsts` | 1.3.6.1.2.1.6.15 | Counter32 | served |
| `tcpHCInSegs` | 1.3.6.1.2.1.6.17 | Counter64 | served |
| `tcpHCOutSegs` | 1.3.6.1.2.1.6.18 | Counter64 | served |
| `tcpConnState` | 1.3.6.1.2.1.6.13.1.1 | INTEGER | served |
| `tcpConnLocalAddress` | 1.3.6.1.2.1.6.13.1.2 | IpAddress | served |
| `tcpConnLocalPort` | 1.3.6.1.2.1.6.13.1.3 | INTEGER | served |
| `tcpConnRemAddress` | 1.3.6.1.2.1.6.13.1.4 | IpAddress | served |
| `tcpConnRemPort` | 1.3.6.1.2.1.6.13.1.5 | INTEGER | served |
| `tcpConnectionLocalAddressType` | 1.3.6.1.2.1.6.19.1.1 | INTEGER | index |
| `tcpConnectionLocalAddress` | 1.3.6.1.2.1.6.19.1.2 | OCTET STRING | index |
| `tcpConnectionLocalPort` | 1.3.6.1.2.1.6.19.1.3 | Gauge32 | index |
| `tcpConnectionRemAddressType` | 1.3.6.1.2.1.6.19.1.4 | INTEGER | index |
| `tcpConnectionRemAddress` | 1.3.6.1.2.1.6.19.1.5 | OCTET STRING | index |
| `tcpConnectionRemPort` | 1.3.6.1.2.1.6.19.1.6 | Gauge32 | index |
| `tcpConnectionState` | 1.3.6.1.2.1.6.19.1.7 | INTEGER | served |
| `tcpConnectionProcess` | 1.3.6.1.2.1.6.19.1.8 | Gauge32 | served |
| `tcpListenerLocalAddressType` | 1.3.6.1.2.1.6.20.1.1 | INTEGER | index |
| `tcpListenerLocalAddress` | 1.3.6.1.2.1.6.20.1.2 | OCTET STRING | index |
| `tcpListenerLocalPort` | 1.3.6.1.2.1.6.20.1.3 | Gauge32 | index |
| `tcpListenerProcess` | 1.3.6.1.2.1.6.20.1.4 | Gauge32 | served |

#### UDP-MIB (served by `QTMSNMP`)

| Object | OID | Syntax | State |
|---|---|---|---|
| `udpInDatagrams` | 1.3.6.1.2.1.7.1 | Counter32 | served |
| `udpNoPorts` | 1.3.6.1.2.1.7.2 | Counter32 | served |
| `udpInErrors` | 1.3.6.1.2.1.7.3 | Counter32 | served |
| `udpOutDatagrams` | 1.3.6.1.2.1.7.4 | Counter32 | served |
| `udpHCInDatagrams` | 1.3.6.1.2.1.7.8 | Counter64 | served |
| `udpHCOutDatagrams` | 1.3.6.1.2.1.7.9 | Counter64 | served |
| `udpLocalAddress` | 1.3.6.1.2.1.7.5.1.1 | IpAddress | served |
| `udpLocalPort` | 1.3.6.1.2.1.7.5.1.2 | INTEGER | served |
| `udpEndpointLocalAddressType` | 1.3.6.1.2.1.7.7.1.1 | INTEGER | index |
| `udpEndpointLocalAddress` | 1.3.6.1.2.1.7.7.1.2 | OCTET STRING | index |
| `udpEndpointLocalPort` | 1.3.6.1.2.1.7.7.1.3 | Gauge32 | index |
| `udpEndpointRemoteAddressType` | 1.3.6.1.2.1.7.7.1.4 | INTEGER | index |
| `udpEndpointRemoteAddress` | 1.3.6.1.2.1.7.7.1.5 | OCTET STRING | index |
| `udpEndpointRemotePort` | 1.3.6.1.2.1.7.7.1.6 | Gauge32 | index |
| `udpEndpointInstance` | 1.3.6.1.2.1.7.7.1.7 | Gauge32 | index |
| `udpEndpointProcess` | 1.3.6.1.2.1.7.7.1.8 | Gauge32 | served |

#### HOST-RESOURCES-MIB (served by `QSNMPSA`)

| Object | OID | Syntax | State |
|---|---|---|---|
| `hrSystemUptime` | 1.3.6.1.2.1.25.1.1 | TimeTicks | served |
| `hrSystemDate` | 1.3.6.1.2.1.25.1.2 | OCTET STRING | served |
| `hrSystemInitialLoadDevice` | 1.3.6.1.2.1.25.1.3 | INTEGER | served |
| `hrSystemInitialLoadParameters` | 1.3.6.1.2.1.25.1.4 | OCTET STRING | served |
| `hrSystemNumUsers` | 1.3.6.1.2.1.25.1.5 | Gauge32 | served |
| `hrSystemProcesses` | 1.3.6.1.2.1.25.1.6 | Gauge32 | served |
| `hrSystemMaxProcesses` | 1.3.6.1.2.1.25.1.7 | INTEGER | served |
| `hrMemorySize` | 1.3.6.1.2.1.25.2.2 | INTEGER | served |
| `hrStorageIndex` | 1.3.6.1.2.1.25.2.3.1.1 | INTEGER | served |
| `hrStorageType` | 1.3.6.1.2.1.25.2.3.1.2 | OBJECT IDENTIFIER | served |
| `hrStorageDescr` | 1.3.6.1.2.1.25.2.3.1.3 | OCTET STRING | served |
| `hrStorageAllocationUnits` | 1.3.6.1.2.1.25.2.3.1.4 | INTEGER | served |
| `hrStorageSize` | 1.3.6.1.2.1.25.2.3.1.5 | INTEGER | served |
| `hrStorageUsed` | 1.3.6.1.2.1.25.2.3.1.6 | INTEGER | served |
| `hrStorageAllocationFailures` | 1.3.6.1.2.1.25.2.3.1.7 | Counter32 | served |
| `hrDeviceIndex` | 1.3.6.1.2.1.25.3.2.1.1 | INTEGER | served |
| `hrDeviceType` | 1.3.6.1.2.1.25.3.2.1.2 | OBJECT IDENTIFIER | served |
| `hrDeviceDescr` | 1.3.6.1.2.1.25.3.2.1.3 | OCTET STRING | served |
| `hrDeviceID` | 1.3.6.1.2.1.25.3.2.1.4 | OBJECT IDENTIFIER | served |
| `hrDeviceStatus` | 1.3.6.1.2.1.25.3.2.1.5 | INTEGER | served |
| `hrDeviceErrors` | 1.3.6.1.2.1.25.3.2.1.6 | Counter32 | served |
| `hrProcessorFrwID` | 1.3.6.1.2.1.25.3.3.1.1 | OBJECT IDENTIFIER | served |
| `hrProcessorLoad` | 1.3.6.1.2.1.25.3.3.1.2 | INTEGER | served |
| `hrNetworkIfIndex` | 1.3.6.1.2.1.25.3.4.1.1 | INTEGER | served |
| `hrPrinterStatus` | 1.3.6.1.2.1.25.3.5.1.1 | INTEGER | served |
| `hrPrinterDetectedErrorState` | 1.3.6.1.2.1.25.3.5.1.2 | OCTET STRING | served |
| `hrDiskStorageAccess` | 1.3.6.1.2.1.25.3.6.1.1 | INTEGER | served |
| `hrDiskStorageMedia` | 1.3.6.1.2.1.25.3.6.1.2 | INTEGER | served |
| `hrDiskStorageRemoveble` | 1.3.6.1.2.1.25.3.6.1.3 | INTEGER | served |
| `hrDiskStorageCapacity` | 1.3.6.1.2.1.25.3.6.1.4 | INTEGER | served |
| `hrSWOSIndex` | 1.3.6.1.2.1.25.4.1 | INTEGER | served |
| `hrSWRunIndex` | 1.3.6.1.2.1.25.4.2.1.1 | INTEGER | served |
| `hrSWRunName` | 1.3.6.1.2.1.25.4.2.1.2 | OCTET STRING | served |
| `hrSWRunID` | 1.3.6.1.2.1.25.4.2.1.3 | OBJECT IDENTIFIER | served |
| `hrSWRunPath` | 1.3.6.1.2.1.25.4.2.1.4 | OCTET STRING | served |
| `hrSWRunParameters` | 1.3.6.1.2.1.25.4.2.1.5 | OCTET STRING | served |
| `hrSWRunType` | 1.3.6.1.2.1.25.4.2.1.6 | INTEGER | served |
| `hrSWRunStatus` | 1.3.6.1.2.1.25.4.2.1.7 | INTEGER | served |
| `hrSWRunPerfCPU` | 1.3.6.1.2.1.25.5.1.1.1 | INTEGER | served |
| `hrSWRunPerfMem` | 1.3.6.1.2.1.25.5.1.1.2 | INTEGER | served |
| `hrSWInstalledLastChange` | 1.3.6.1.2.1.25.6.1 | TimeTicks | served |
| `hrSWInstalledLastUpdateTime` | 1.3.6.1.2.1.25.6.2 | TimeTicks | served |
| `hrSWInstalledIndex` | 1.3.6.1.2.1.25.6.3.1.1 | INTEGER | served |
| `hrSWInstalledName` | 1.3.6.1.2.1.25.6.3.1.2 | OCTET STRING | served |
| `hrSWInstalledID` | 1.3.6.1.2.1.25.6.3.1.3 | OBJECT IDENTIFIER | served |
| `hrSWInstalledType` | 1.3.6.1.2.1.25.6.3.1.4 | INTEGER | served |
| `hrSWInstalledDate` | 1.3.6.1.2.1.25.6.3.1.5 | OCTET STRING | served |

Not served, `noSuchObject`: `hrPartitionTable` (1.3.6.1.2.1.25.3.7), `hrFSTable` (1.3.6.1.2.1.25.3.8).

#### ENTITY-MIB (served by `QSNMPSA`)

| Object | OID | Syntax | State |
|---|---|---|---|
| `entPhysicalIndex` | 1.3.6.1.2.1.47.1.1.1.1 | INTEGER | index |
| `entPhysicalDescr` | 1.3.6.1.2.1.47.1.1.1.2 | OCTET STRING | served |
| `entPhysicalVendorType` | 1.3.6.1.2.1.47.1.1.1.3 | OBJECT IDENTIFIER | served |
| `entPhysicalContainedIn` | 1.3.6.1.2.1.47.1.1.1.4 | INTEGER | served |
| `entPhysicalClass` | 1.3.6.1.2.1.47.1.1.1.5 | INTEGER | served |
| `entPhysicalParentRelPos` | 1.3.6.1.2.1.47.1.1.1.6 | INTEGER | served |
| `entPhysicalName` | 1.3.6.1.2.1.47.1.1.1.7 | OCTET STRING | served |
| `entPhysicalHardwareRev` | 1.3.6.1.2.1.47.1.1.1.8 | OCTET STRING | served |
| `entPhysicalFirmwareRev` | 1.3.6.1.2.1.47.1.1.1.9 | OCTET STRING | served |
| `entPhysicalSoftwareRev` | 1.3.6.1.2.1.47.1.1.1.10 | OCTET STRING | served |
| `entPhysicalSerialNum` | 1.3.6.1.2.1.47.1.1.1.11 | OCTET STRING | served |
| `entPhysicalMfgName` | 1.3.6.1.2.1.47.1.1.1.12 | OCTET STRING | served |
| `entPhysicalModelName` | 1.3.6.1.2.1.47.1.1.1.13 | OCTET STRING | served |
| `entPhysicalAlias` | 1.3.6.1.2.1.47.1.1.1.14 | OCTET STRING | served |
| `entPhysicalAssetID` | 1.3.6.1.2.1.47.1.1.1.15 | OCTET STRING | served |
| `entPhysicalIsFRU` | 1.3.6.1.2.1.47.1.1.1.16 | INTEGER | served |
| `entPhysicalMfgDate` | 1.3.6.1.2.1.47.1.1.1.17 | OCTET STRING | served |
| `entPhysicalUris` | 1.3.6.1.2.1.47.1.1.1.18 | OCTET STRING | served |
| `entPhysicalUUID` | 1.3.6.1.2.1.47.1.1.1.19 | OCTET STRING | noSuchObject |
| `entLastChangeTime` | 1.3.6.1.2.1.47.1.4.1 | TimeTicks | served |

Not served, `noSuchObject`: `entLogicalTable` (1.3.6.1.2.1.47.1.2), `entityMapping` (1.3.6.1.2.1.47.1.3).

#### IBM-AS400-RWS-MIB (served by `QSNMPSA`)

| Object | OID | Syntax | State |
|---|---|---|---|
| `rwsNumCtls` | 1.3.6.1.4.1.2.6.11.1.99.1 | INTEGER | served |
| `rwsCtlName` | 1.3.6.1.4.1.2.6.11.1.1.1.1 | OCTET STRING | served |
| `rwsOperState` | 1.3.6.1.4.1.2.6.11.1.1.1.2 | INTEGER | served |
| `rwsAppcDevName` | 1.3.6.1.4.1.2.6.11.1.1.1.3 | OCTET STRING | served |
| `rwsAppcDevState` | 1.3.6.1.4.1.2.6.11.1.1.1.4 | INTEGER | served |
| `rwsAppcCtlName` | 1.3.6.1.4.1.2.6.11.1.1.1.5 | OCTET STRING | served |
| `rwsCpName` | 1.3.6.1.4.1.2.6.11.1.1.1.6 | OCTET STRING | served |
| `rwsType` | 1.3.6.1.4.1.2.6.11.1.1.1.7 | OCTET STRING | served |
| `rwsModel` | 1.3.6.1.4.1.2.6.11.1.1.1.8 | OCTET STRING | served |
| `rwsSerial` | 1.3.6.1.4.1.2.6.11.1.1.1.9 | OCTET STRING | served |
| `rwsRelease` | 1.3.6.1.4.1.2.6.11.1.1.1.10 | OCTET STRING | served |
| `rwsDevCtlName` | 1.3.6.1.4.1.2.6.11.1.2.1.1 | OCTET STRING | served |
| `rwsDevName` | 1.3.6.1.4.1.2.6.11.1.2.1.2 | OCTET STRING | served |
| `rwsDevOperState` | 1.3.6.1.4.1.2.6.11.1.2.1.3 | INTEGER | served |
| `rwsDevSerial` | 1.3.6.1.4.1.2.6.11.1.2.1.4 | OCTET STRING | served |

#### CLIENT-MIB (served by `QSNMPSA`)

| Object | OID | Syntax | State |
|---|---|---|---|
| `clntSystemIndex` | 1.3.6.1.4.1.2.6.50.1.1.1.1 | INTEGER | served |
| `clntSysName` | 1.3.6.1.4.1.2.6.50.1.1.1.2 | OCTET STRING | served |
| `clntSysDescr` | 1.3.6.1.4.1.2.6.50.1.1.1.3 | OCTET STRING | served |
| `clntCommunity` | 1.3.6.1.4.1.2.6.50.1.1.1.4 | OCTET STRING | noSuchObject |
| `clntIpAddress` | 1.3.6.1.4.1.2.6.50.1.1.1.5 | IpAddress | noSuchObject |
| `clntAppnCpNetId` | 1.3.6.1.4.1.2.6.50.1.1.1.6 | OCTET STRING | noSuchObject |
| `clntMemorySize` | 1.3.6.1.4.1.2.6.50.1.1.1.7 | INTEGER | noSuchObject |
| `clntSystemUpTime` | 1.3.6.1.4.1.2.6.50.1.1.1.8 | TimeTicks | served |
| `clntSystemStatus` | 1.3.6.1.4.1.2.6.50.1.1.1.9 | INTEGER | noSuchObject |
| `clntSupportMibII` | 1.3.6.1.4.1.2.6.50.1.1.1.10 | INTEGER | noSuchObject |
| `clntSupportHostMib` | 1.3.6.1.4.1.2.6.50.1.1.1.11 | INTEGER | noSuchObject |
| `clntSupportAppnMib` | 1.3.6.1.4.1.2.6.50.1.1.1.12 | INTEGER | noSuchObject |
| `clntSupportDmiMib` | 1.3.6.1.4.1.2.6.50.1.1.1.13 | INTEGER | noSuchObject |
| `clntLastHwRefresh` | 1.3.6.1.4.1.2.6.50.1.1.1.14 | OCTET STRING | noSuchObject |
| `clntLastSwRefresh` | 1.3.6.1.4.1.2.6.50.1.1.1.15 | OCTET STRING | noSuchObject |
| `clntSysContact` | 1.3.6.1.4.1.2.6.50.1.1.1.16 | OCTET STRING | served |
| `clntSysLocation` | 1.3.6.1.4.1.2.6.50.1.1.1.17 | OCTET STRING | served |
| `clntMachineType` | 1.3.6.1.4.1.2.6.50.1.1.1.18 | OCTET STRING | noSuchObject |
| `clntMachineModel` | 1.3.6.1.4.1.2.6.50.1.1.1.19 | OCTET STRING | served |
| `clntUserProfile` | 1.3.6.1.4.1.2.6.50.1.1.1.20 | OCTET STRING | noSuchObject |
| `clntOwner` | 1.3.6.1.4.1.2.6.50.1.1.1.21 | OCTET STRING | noSuchObject |
| `clntOwnerPhone` | 1.3.6.1.4.1.2.6.50.1.1.1.22 | OCTET STRING | noSuchObject |
| `clntOwnerOffice` | 1.3.6.1.4.1.2.6.50.1.1.1.23 | OCTET STRING | noSuchObject |
| `clntStorageIndex` | 1.3.6.1.4.1.2.6.50.2.1.1.1 | INTEGER | served |
| `clntStorageType` | 1.3.6.1.4.1.2.6.50.2.1.1.2 | OBJECT IDENTIFIER | served |
| `clntStorageDescr` | 1.3.6.1.4.1.2.6.50.2.1.1.3 | OCTET STRING | served |
| `clntStorageAllocationUnits` | 1.3.6.1.4.1.2.6.50.2.1.1.4 | INTEGER | served |
| `clntStorageSize` | 1.3.6.1.4.1.2.6.50.2.1.1.5 | INTEGER | served |
| `clntStorageUsed` | 1.3.6.1.4.1.2.6.50.2.1.1.6 | INTEGER | served |
| `clntStorageAllocationFailures` | 1.3.6.1.4.1.2.6.50.2.1.1.7 | Counter32 | served |
| `clntDeviceIndex` | 1.3.6.1.4.1.2.6.50.2.2.1.1 | INTEGER | served |
| `clntDeviceType` | 1.3.6.1.4.1.2.6.50.2.2.1.2 | OBJECT IDENTIFIER | served |
| `clntDeviceDescr` | 1.3.6.1.4.1.2.6.50.2.2.1.3 | OCTET STRING | served |
| `clntDeviceID` | 1.3.6.1.4.1.2.6.50.2.2.1.4 | OBJECT IDENTIFIER | served |
| `clntDeviceStatus` | 1.3.6.1.4.1.2.6.50.2.2.1.5 | INTEGER | served |
| `clntDeviceErrors` | 1.3.6.1.4.1.2.6.50.2.2.1.6 | Counter32 | served |
| `clntProcessorFrwID` | 1.3.6.1.4.1.2.6.50.2.3.1.1 | OBJECT IDENTIFIER | served |
| `clntProcessorLoad` | 1.3.6.1.4.1.2.6.50.2.3.1.2 | INTEGER | served |
| `clntNetworkIfIndex` | 1.3.6.1.4.1.2.6.50.2.4.1.1 | INTEGER | served |
| `clntPrinterStatus` | 1.3.6.1.4.1.2.6.50.2.5.1.1 | INTEGER | served |
| `clntPrinterDetectedErrorState` | 1.3.6.1.4.1.2.6.50.2.5.1.2 | OCTET STRING | served |
| `clntDiskStorageAccess` | 1.3.6.1.4.1.2.6.50.2.6.1.1 | INTEGER | served |
| `clntDiskStorageMedia` | 1.3.6.1.4.1.2.6.50.2.6.1.2 | INTEGER | served |
| `clntDiskStorageRemoveble` | 1.3.6.1.4.1.2.6.50.2.6.1.3 | INTEGER | served |
| `clntDiskStorageCapacity` | 1.3.6.1.4.1.2.6.50.2.6.1.4 | INTEGER | served |
| `clntPartitionIndex` | 1.3.6.1.4.1.2.6.50.2.7.1.1 | INTEGER | noSuchObject |
| `clntPartitionLabel` | 1.3.6.1.4.1.2.6.50.2.7.1.2 | OCTET STRING | noSuchObject |
| `clntPartitionID` | 1.3.6.1.4.1.2.6.50.2.7.1.3 | OCTET STRING | noSuchObject |
| `clntPartitionSize` | 1.3.6.1.4.1.2.6.50.2.7.1.4 | INTEGER | noSuchObject |
| `clntPartitionFSIndex` | 1.3.6.1.4.1.2.6.50.2.7.1.5 | INTEGER | noSuchObject |
| `clntFSIndex` | 1.3.6.1.4.1.2.6.50.2.8.1.1 | INTEGER | noSuchObject |
| `clntFSMountPoint` | 1.3.6.1.4.1.2.6.50.2.8.1.2 | OCTET STRING | noSuchObject |
| `clntFSRemoteMountPoint` | 1.3.6.1.4.1.2.6.50.2.8.1.3 | OCTET STRING | noSuchObject |
| `clntFSType` | 1.3.6.1.4.1.2.6.50.2.8.1.4 | OBJECT IDENTIFIER | noSuchObject |
| `clntFSAccess` | 1.3.6.1.4.1.2.6.50.2.8.1.5 | INTEGER | noSuchObject |
| `clntFSBootable` | 1.3.6.1.4.1.2.6.50.2.8.1.6 | INTEGER | noSuchObject |
| `clntFSStorageIndex` | 1.3.6.1.4.1.2.6.50.2.8.1.7 | INTEGER | noSuchObject |
| `clntFSLastFullBackupDate` | 1.3.6.1.4.1.2.6.50.2.8.1.8 | OCTET STRING | noSuchObject |
| `clntFSLastPartialBackupDate` | 1.3.6.1.4.1.2.6.50.2.8.1.9 | OCTET STRING | noSuchObject |
| `clntSWInstalledIndex` | 1.3.6.1.4.1.2.6.50.3.1.1.1 | INTEGER | served |
| `clntSWInstalledManf` | 1.3.6.1.4.1.2.6.50.3.1.1.2 | OCTET STRING | noSuchObject |
| `clntSWInstalledID` | 1.3.6.1.4.1.2.6.50.3.1.1.3 | OCTET STRING | noSuchObject |
| `clntSWInstalledVersion` | 1.3.6.1.4.1.2.6.50.3.1.1.4 | OCTET STRING | served |
| `clntSWInstalledDateTime` | 1.3.6.1.4.1.2.6.50.3.1.1.5 | OCTET STRING | noSuchObject |
| `clntSWInstalledType` | 1.3.6.1.4.1.2.6.50.3.1.1.6 | INTEGER | served |
| `clntSWInstalledPath` | 1.3.6.1.4.1.2.6.50.3.1.1.7 | OCTET STRING | noSuchObject |
| `clntSWInstalledOption` | 1.3.6.1.4.1.2.6.50.3.1.1.8 | OCTET STRING | noSuchObject |
| `clntSWInstalledLoad` | 1.3.6.1.4.1.2.6.50.3.1.1.9 | OCTET STRING | noSuchObject |
| `clntSWInstalledStatus` | 1.3.6.1.4.1.2.6.50.3.1.1.10 | INTEGER | noSuchObject |
| `clntSWInstalledSoftwareName` | 1.3.6.1.4.1.2.6.50.3.1.1.11 | OCTET STRING | served |
| `clntSWInstalledSerialNumber` | 1.3.6.1.4.1.2.6.50.3.1.1.12 | OCTET STRING | noSuchObject |
| `clntSWFixIndex` | 1.3.6.1.4.1.2.6.50.3.3.1.1 | INTEGER | served |
| `clntSWFixID` | 1.3.6.1.4.1.2.6.50.3.3.1.2 | OCTET STRING | served |

#### QS400-MIB (served by `QSNMPSA`)

| Object | OID | Syntax | State |
|---|---|---|---|
| `qs400Release` | 1.3.6.1.4.1.32473.400.1.1.1 | OCTET STRING | served |
| `qs400PtfLevel` | 1.3.6.1.4.1.32473.400.1.1.2 | OCTET STRING | served |
| `qs400IplSource` | 1.3.6.1.4.1.32473.400.1.1.3 | INTEGER | served |
| `qs400IplMode` | 1.3.6.1.4.1.32473.400.1.1.4 | INTEGER | served |
| `qs400LastSrc` | 1.3.6.1.4.1.32473.400.1.1.5 | OCTET STRING | served |
| `qs400SerialNumber` | 1.3.6.1.4.1.32473.400.1.1.6 | OCTET STRING | served |
| `qs400Model` | 1.3.6.1.4.1.32473.400.1.1.7 | OCTET STRING | served |
| `qs400SystemName` | 1.3.6.1.4.1.32473.400.1.1.8 | OCTET STRING | served |
| `qs400AspNumber` | 1.3.6.1.4.1.32473.400.1.2.1.1 | INTEGER | index |
| `qs400AspType` | 1.3.6.1.4.1.32473.400.1.2.1.2 | INTEGER | served |
| `qs400AspCapacity` | 1.3.6.1.4.1.32473.400.1.2.1.3 | Gauge32 | served |
| `qs400AspUsed` | 1.3.6.1.4.1.32473.400.1.2.1.4 | Gauge32 | served |
| `qs400AspPercentUsed` | 1.3.6.1.4.1.32473.400.1.2.1.5 | Gauge32 | served |
| `qs400AspThreshold` | 1.3.6.1.4.1.32473.400.1.2.1.6 | INTEGER | served |
| `qs400AspUnits` | 1.3.6.1.4.1.32473.400.1.2.1.7 | Gauge32 | served |
| `qs400AspProtection` | 1.3.6.1.4.1.32473.400.1.2.1.8 | INTEGER | served |
| `qs400DiskIndex` | 1.3.6.1.4.1.32473.400.1.3.1.1 | INTEGER | index |
| `qs400DiskUnit` | 1.3.6.1.4.1.32473.400.1.3.1.2 | INTEGER | served |
| `qs400DiskAsp` | 1.3.6.1.4.1.32473.400.1.3.1.3 | INTEGER | served |
| `qs400DiskResource` | 1.3.6.1.4.1.32473.400.1.3.1.4 | OCTET STRING | served |
| `qs400DiskType` | 1.3.6.1.4.1.32473.400.1.3.1.5 | OCTET STRING | served |
| `qs400DiskSerial` | 1.3.6.1.4.1.32473.400.1.3.1.6 | OCTET STRING | served |
| `qs400DiskCapacity` | 1.3.6.1.4.1.32473.400.1.3.1.7 | Gauge32 | served |
| `qs400DiskUsed` | 1.3.6.1.4.1.32473.400.1.3.1.8 | Gauge32 | served |
| `qs400DiskProtection` | 1.3.6.1.4.1.32473.400.1.3.1.9 | INTEGER | served |
| `qs400DiskStatus` | 1.3.6.1.4.1.32473.400.1.3.1.10 | INTEGER | served |
| `qs400MsgId` | 1.3.6.1.4.1.32473.400.1.4.1 | OCTET STRING | notifications only |
| `qs400MsgSeverity` | 1.3.6.1.4.1.32473.400.1.4.2 | INTEGER | notifications only |
| `qs400MsgText` | 1.3.6.1.4.1.32473.400.1.4.3 | OCTET STRING | notifications only |

#### Not served

| MIB | Root | Why |
|---|---|---|
| SUBAGENT-MIB | 1.3.6.1.4.1.2.2.12 | DPI subagents: QS/400 has none (QTOSSAPI is refused) |
| NV6000-MIB | 1.3.6.1.4.1.2.6.4 | NetView/6000's subagent |
| IBM-6611-APPN-MIB | 1.3.6.1.4.1.2.6.2.13 | APPN: QS/400 has none |
<!-- mib-objects: end -->

#### Refused APIs

`QTOSSAPI`, IBM's DPI subagent API, is refused whole (§15): its 17
exports are bound so a program that calls them links and runs, and each
answers as it would with no SNMP agent to connect to. `connectSNMP`,
`disconnectSNMP`, `receiveDPIpacket`, `sendDPIpacket` and
`waitDPIpacket` return `snmpsa_RC_noagent` (-2); `mkDPIopen`,
`mkDPIclose`, `mkDPIregister`, `mkDPIunregister`, `mkDPIayt`,
`mkDPIresponse`, `mkDPItrap`, `mkDPIset` and `pDPIpacket` return a null
pointer; `debugDPI`, `fDPIparse` and `fDPIset` have nothing to act on
and return.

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
7. The SYNTAX clauses of `QSYS/QANMMIB` members `IBMCLTM` and `IBMRWS`
   (read-only: `DSPPFM` or a copy to `QTEMP`), so CLIENT-MIB's and
   IBM-AS400-RWS-MIB's syntaxes are IBM's, and the objects left out for
   want of them can be served.
8. `QIBM_QZCA_SNMPTRAP`'s format `ZCAT0100`: IBM's layout (a header
   `QSYSINC/H` member, if the primary has one, or IBM's documentation of
   the exit point), to replace QS/400's (docs/HOSTSVR.md); and the
   messages `STRTRPMGR` and `ENDTRPMGR` send on the primary.

## 12. Waves

| Wave | Work |
|---|---|
| 1 | SN-1 `net/snmp` protocol (BER, PDUs, messages, USM, VACM, engine, client, fuzz targets); SN-2 commands, messages, configuration model and file, service side, CPPs, `CFGTCPSNMP` option 2; SN-3 `tools/snmptest`; SN-4 the MIB modules over `Host` with Linux readers |
| 2 | SN-5 the agent, the subagent and the jobs, `*SNMP` in the framework, the `Host` from the service; SN-6 traps, the trap manager, logging; SN-7 `QTOMEAPI`, `QTOSSAPI` refused, QSYSINC, QSH tools |
| 3 | SN-8 Navigator, QAP 14, `QSSECCHK`, `NETSTAT`, KC, help, textaudit; SN-9 QEMU steps 211-218 (§17), `snmptest` under QEMU and against Net-SNMP, the bench (§18), fuzz runs, the acceptance table (§19) |

## 13. The test manager (`tools/snmptest`)

`tools/snmptest` is a manager written apart from the agent: BER and the
messages are `rasn-snmp`'s, the USM is its own from RFC 3414, 3826 and
7860 over RustCrypto, and it depends on no crate of the workspace, so a
misreading of an RFC cannot hide in both. It sits outside the workspace
with its own `Cargo.lock`; `build deny` checks its graph. Its README has
the command line and every scenario.

What it checks, by suite (`snmptest run --target HOST[:PORT] --suite
...`, one `ok`, `fail` or `skip` line a scenario, the exit code the
number failed):

| Suite | Checks |
|---|---|
| `read` | the system group and its types, sysUpTime advancing, ifTable and ifXTable (columns, types, rows consistent across columns, ifNumber), ip, tcp and udp scalars and tables (the agent's own port), hrStorage, hrSWRun, hrSWInstalled, GetNext and GetBulk walks agreeing, endOfMibView (v1 noSuchName), GetBulk's non-repeaters and max-repetitions, tooBig at msgMaxSize 484 |
| `errors` | a wrong community unanswered and counted, a bad version, noSuchObject and noSuchInstance, Counter64 left out of v1, a set of a read-only object, malformed packets dropped and counted in snmpInASNParseErrs |
| `v3` | discovery, Reports for an unknown user, engine, wrong digest, unsupported level, decryption error, notInTimeWindow and resynchronization, every `--users` user at its level |
| `set` | sysContact and sysLocation set, read back, restored; a request refused whole; wrongType |
| `traps` | coldStart, warmStart, linkDown, linkUp, authenticationFailure and an acknowledged inform on `--trap-port` |
| `structure` | a walk's objects and types against a record (`snmptest record`), for the primary's walk (`NEEDS-CODY` 4) |

`snmptest bench` gives GETs a second and the time of a whole walk by
GetNext and by GetBulk.

For the QEMU steps (from 211): `snmptest users` prints the 31
`ADDUSRSNMP` commands of the matrix (`STNOAUTH`, then `ST` + the
protocols, `STMD5` to `STSHA512AES256`, passwords `auth-` and `priv-`
the name in lower case); the step runs them, then `snmptest run --target
127.0.0.1:PORT --users matrix -u USER --write-community C ...`. The
`AUTPCL` and `PVYPCL` values it prints beyond IBM's (`*HMACMD5`,
`*HMACSHA`, `*HMACSHA256`, `*HMACSHA512`, `*CBCDES`, `*CFBAES`; 7.5 has
the two SHA-2 values, oracle `cmdd75/ADDUSRSNMP.xml`) are
`*HMACSHA224`, `*HMACSHA384`, `*CFBAES192` and `*CFBAES256`
(`tools/snmptest/src/usm/`, `cl_value`). QS/400's `ADDUSRSNMP` and
`CHGUSRSNMP` take IBM's values only, so the analyzer refuses those four;
the agent's USM has the protocols, but no command makes
a user of them. Of the 31 lines, 13 make a user: `STNOAUTH` and the four
IBM authentication protocols each with no privacy, `*CBCDES` and
`*CFBAES`. Step 212 runs those 13.

Against the agent in a process of its own (`cargo run -p snmp --example
memagent -- 16100 16200`: the fixture's configuration and users over
`MemHost::sample()`, the subagent through `sub::pipe`, traps as v2c
`public` to port 16200), `snmptest run --target 127.0.0.1:16100 --users
matrix,reader:sha:readerauth:aes:readerpriv,writer:sha:writerauth -u
writer --write-community private --trap-port 16200` gives `ok` for all 27
scenarios of the read, errors, v3 and set suites and
`trap-authenticationFailure`, and `structure` against a record of the
same agent (1934 objects walked). `if-table` takes `ifInUnknownProtos`
for those rows that have it: RFC 2863 leaves it out for an interface
without protocol multiplexing (the sample's loopback). The other trap
scenarios skip (they need `--expect-traps` and an agent started after
the listener).

Against the guest (QEMU step 212, §17): the read, errors, v3 and set
suites all pass as `STSHA` with the 13 users. Against Net-SNMP 5.9.4's
`snmpd` (`--test interop -- --ignored`, WSL, 2026-12-03) both tests pass:
the receiver (`snmptrap` v1 and v2c, `snmpinform`) and every scenario of
the read, errors, v3, set and traps suites with the 31 matrix users, but
`too-big`, which the test leaves out (`--skip`): `snmpd` drops an answer
past the request's `msgMaxSize` (its log says `send response: Too
long`) where RFC 3412 wants `tooBig`. Net-SNMP serves `sysServices` only
when configured, so the test's configuration says `sysservices 72`.

Run it:

```
cargo test --manifest-path tools/snmptest/Cargo.toml                 # USM vectors, loopback against a fake agent
cargo test --manifest-path tools/snmptest/Cargo.toml --test interop -- --ignored   # Net-SNMP (WSL)
cargo run --manifest-path tools/snmptest/Cargo.toml -- run --target HOST --users matrix ...
```

## 14. The manager API `QTOMEAPI` (`runtime/snmpmgr`)

IBM's SNMP manager API, as `*SYSTEM` imports of service program
`QSYS/QTOMEAPI` (the binder knows them from `ile::SNMP_PROCS`), over
`net/snmp`'s client: `snmpGet`, `snmpGetnext`, `snmpSet` (v1, a
community), `snmpDiscover_v3`, `snmpGet_v3`, `snmpGetnext_v3`,
`snmpSet_v3`, `snmpGetbulk_v3`, `snmpSetContext_v3` and
`snmpFreeAuthCB_v3`. The structures (`snmppdu`, `snmppdu_bulk`,
`varBind`), the ASN types, the PDU types and every `API_RC_*` value are
IBM's; QS/400's header `QSYSINC/H(QTOMEAPI)` declares them in its own
words. The jobs install the procedures as they install `QGLDCLNT`'s
(`work/qsjob/src/console/snmpapi.rs`).

As IBM documents them:

- The time-out is 1 to 100 seconds (`API_RC_INVALID_TIMEOUT_PARM`), the
  community 1 to 255 bytes, sent as the program gives it (no
  translation), the host an IPv4 or IPv6 address or a name
  (`API_RC_INVALID_IP_ADDRESS`, `API_RC_UNKNOWN_HOST`). Null pointers
  have their own codes (-113 to -118, -122, -126).
- A value longer than the binding's `val_len` is cut, and the call
  returns `API_RC_VAL_LEN_LESS_THAN_RETURNED_VAL_LEN` (1).
- `CHGSNMPA ALWSNMPV3` decides: the v1 functions return
  `API_RC_SNMPV1_NOT_ALLOWED` under `*V3ONLY`/`*V3AGENT`, the v3 ones
  `API_RC_SNMPV3_NOT_ALLOWED` under `*NO`.
- The v3 user is one of this system's SNMP users (`ADDUSRSNMP`): unknown,
  `API_RC_UNKNOWN_USM_USER`; one whose keys were given localized,
  `API_RC_LOCALIZED_USM_USER`. The keys are localized to the agent's
  engine in the storage service (request 1587) and only the localized
  keys reach the job.
- `snmpDiscover_v3` makes the authentication control block (the agent's
  engine ID, boots and time); the other v3 functions take it, and
  `snmpFreeAuthCB_v3` frees it and sets the program's pointer to null.
  `snmpSetContext_v3` sets the context (up to 32 characters,
  `API_RC_INVALID_CONTEXT`); an agent without it answers a Report,
  `API_RC_UNKNOWN_CONTEXT`.
- `snmpGetbulk_v3` writes into the response PDU the program gives, whose
  bindings and value storage it made for the answer (at most
  ((V - N) x M) + N, 512): too few bindings, `API_RC_OUT_OF_VARBINDS`;
  counts that do not make a request, `API_RC_INVALID_GETBULK_REQUEST`.

What IBM leaves open, and QS/400's choice:

- Values: integers, counters, gauges and time ticks as 4-byte big-endian
  integers, `Counter64` as 8 bytes, strings and `Opaque` as their bytes
  (a NUL after them when there is room), an `OBJECT IDENTIFIER` or
  `IpAddress` as dotted text in the job's CCSID; the exceptions
  `noSuchObject`, `noSuchInstance` and `endOfMibView` as ASN types
  0x80 to 0x82 with length 0. A set takes the same forms (an
  `IpAddress` also as 4 bytes); a value that does not fit its type is
  `API_RC_INVALID_VALUE_REP`, an unknown type `API_RC_INVALID_VALUE`.
- `snmpGetnext`, `snmpGetnext_v3` and `snmpGetbulk_v3` write the OID
  found over the binding's OID text (its storage is assumed to hold
  `API_MAX_OID_SIZE` + 1 bytes); a value cut sets `val_len` to the full
  length.
- The host may carry a port, `host:port` or `[v6]:port` (an extension;
  161 otherwise).
- Every request carries at most 512 bindings (IBM's GetBulk limit).
- The time-out covers up to three attempts. An agent that drops a
  request it cannot authenticate (a wrong community, an unknown user, a
  wrong digest, a time outside the window) gives `API_RC_TIMEOUT`, as
  IBM documents for a community; a socket failure `API_RC_SOCKET_ERROR`;
  anything else the client meets `API_RC_NOT_OK`.
- A control block belongs to the host it was made for
  (`API_RC_INVALID_AUTH_CB` for another); after the agent restarts it
  is rediscovered for the request but the block is not updated.
- Any job may call the API with any SNMP user, as on IBM i.

A user added with `KEYTYPE(*NONLOCALIZED)` (passwords) has its keys
localized by the service's key maker (`stgsvc/snmp/keys.rs`, §3.3) to
the engine ID the API discovered; a user with `*LOCALIZED` keys holds
them for the local engine only, so the API answers `API_RC_NOT_OK` for
it toward another agent.

Tests: `cargo test -p snmpmgr` (the functions against the fixture agent
on the loopback, an IR program and an RPG program with its own
prototypes; IBM ships no RPG member for the API).

## 15. The DPI subagent API `QTOSSAPI`, refused

QS/400's agent takes no DPI subagents, so `QTOSSAPI` is refused whole:
its exports are bound (a program that calls them links) and answer as
IBM's do with no agent to connect to (§10, "Refused APIs"). The header
`QSYSINC/H(QTOSSAPI)` declares IBM's structures and functions and says
so.

## 16. The QSH tools

`snmpget`, `snmpgetnext`, `snmpwalk`, `snmpbulkwalk`, `snmpset` and
`snmptrap` in `/usr/bin`, with Net-SNMP's options and output (IBM i has
none in QSH; scripts written for Net-SNMP run). They use the client of
§2.5 on the job's own UDP sockets.

| Option | Meaning |
|---|---|
| `-v 1\|2c\|3` | the version; 3 when none is given, as Net-SNMP |
| `-c` | the community (v1, v2c) |
| `-u`, `-l` | the user and level (`noAuthNoPriv`, `authNoPriv`, `authPriv`; default `noAuthNoPriv`) |
| `-a`, `-A` | `MD5` (default), `SHA`, `SHA-224`, `SHA-256`, `SHA-384`, `SHA-512`; the pass phrase (8 characters at least) |
| `-x`, `-X` | `DES` (default), `AES`, `AES-192`, `AES-256`; the pass phrase |
| `-3m`, `-3M`, `-3k`, `-3K` | the authentication and privacy keys in hex, `Ku` (`m`) or localized (`k`) |
| `-n`, `-E`, `-e` | the context, the context engine ID, the security engine ID (hex) |
| `-t`, `-r` | the time-out in seconds (1) and retries (5) |
| `-O n q Q v t` | numeric OIDs (always), no type (`q` also no `=`; `Q` keeps it), the value alone, time ticks as a number |
| `-C` | `snmpwalk`: `p` the count, `i` the OID first, `I` no Get of the OID when nothing is below it, `c` no check that answers increase; `snmpbulkwalk` also `n`*N* and `r`*N* (10); `snmptrap`: `i` an inform |
| `-h`, `-V` | the usage; the release |

The agent is `[udp:|udp6:]host[:port]` or `[v6]:port`, 161 (`snmptrap`
162). `snmpset` and `snmptrap` take `OID TYPE VALUE` with `i u c C t a o
s x d n`. A v1 `snmptrap` takes `enterprise agent-addr generic specific
uptime`, v2c and v3 `uptime trap-OID`; an empty uptime is 0, an empty
enterprise QS/400's `sysObjectID`, an empty agent address the address
the trap leaves from. The status is 0, 1 (usage, time-out, a refusal)
or 2 (the agent answered an error status), as Net-SNMP's.

Where they differ from Net-SNMP:

- QS/400 ships no MIB modules: OIDs are given and printed in numbers,
  with the leading dot (Net-SNMP prints names, or `iso.3.6...` without
  MIBs); a name is refused as an unknown object identifier. `-m`, `-M`
  and `-P`, the `=` and `b` types, and `-O` letters about names (`f`,
  `s`, `S`, `u` and the rest) are refused.
- Refused too: `-D` and `-d` (use the communications trace), `-L`
  (messages go to standard error), `-I`, `-Y`, `-Z`, `-T`, transports
  other than UDP, `-Cf`, the opaque types `U I F D`.
- The error lines name the status in QS/400's words after the status's
  name, `Reason: (noSuchName) the agent has no such object`.
- A v3 trap needs `-e`: the sending engine's ID, for which the receiver
  has the user. Its boots are 1 and its time the clock's seconds, so
  each trap is later than the last.

Tests: `cargo test -p qsh-utils --test snmp` (every tool against the
fixture agent on the loopback, traps and informs to a socket).

## 17. The QEMU steps (211-218)

`tools/conformance/src/snmpstep/` (`steps.rs` 211-213, `more.rs` 214,
215, 217, 218, `admin.rs` 216, `prog.rs` the `QTOMEAPI` program,
`tool.rs` snmptest on the host), in the disk suite after the directory
server's steps; 217 runs last of them because it ends the agent. The
host receives traps on its own UDP 162 (the managers `CHGSNMPA TRPMGR`
names are `10.0.2.2`, QEMU's host), so the harness must be able to bind
it: CI's runners lower `net.ipv4.ip_unprivileged_port_start`
(`.github/actions/qs400-host`); by hand, run the harness under `unshare
-rn` (with `ip link set lo up`) or lower the same sysctl. The agent's 161
and the trap manager's 162 are forwarded UDP ports.

| Step | What it checks |
|---|---|
| 211 SNMP agent start | `ADDUSRSNMP STINFORM`, `CHGSNMPA` (contact, location, authentication traps, logging, v3, a `*TRAPV1` and an `*INFORMV3` trap manager), `ADDCOMSNMP` of a write community for the host; `STRTCPSVR *SNMP` sends `TCP1A07`; `QTMSNMP` and `QSNMPSA` run as `QTCP`; `sysDescr`, the contact, `hrSystemUptime` once `QSNMPSA` has registered; `coldStart` on the host as a v1 trap and as a v3 inform the host acknowledged |
| 212 SNMP snmptest | the 13 users `snmptest users` gives that `ADDUSRSNMP` takes (§13); VACM rules: `STSHA` writes everything, `STMD5` is kept out of `hrSWRun`; `snmptest run --suite read,errors,v3,set` as `STSHA` with every user (`--agent-port 161`); an `authenticationFailure` on the host |
| 213 SNMP set kept | a `SET` of `sysContact` read back, in `QSYSOPR` (`TCP4015`) and in `CHGSNMPA`'s prompt; kept over `ENDTCPSVR` and `STRTCPSVR` (then `warmStart`); the guest's link down and up (`linkUp` on the host) |
| 214 SNMP traps and trap manager | `msgtrap.conf` naming `CPF9898`, a CL program sending it to `QSYSOPR`, `qs400MessageTrap` on the host; `STRTRPMGR FWDTRP(*NO)` (`QTMSNMPTRP` as `QTCP`) takes a v2c inform (acknowledged) and a v1 trap from the host; `DSPJRN JRN(QUSRSYS/QSNMP) OUTPUT(*OUTFILE) OUTFILFMT(*TYPE1)` gives `R` rows for the host's trap and `T` rows; `ENDTRPMGR` |
| 215 SNMP QTOMEAPI and QSH tools | an IR program calls `snmpGet` (community), `snmpDiscover_v3`, `snmpGet_v3` (as `STSHA`: `sysDescr.0`'s length) and `snmpFreeAuthCB_v3`, all 0; QSH's `snmpget`, `snmpwalk -v 1`, `snmpbulkwalk -v 3`, `snmpset` of `sysLocation` (read back) and `snmptrap` to the host |
| 216 SNMP Navigator and QAP | Navigator's seven SNMP pages as `QSECOFR`, a community added through the form answering from the host; QAP 14 refuses `QAPTEST` (`CPF222E`), and as `QSECOFR` gives the status, attributes, communities, users, VACM rules, adds and removes a community |
| 218 SNMP bench | `snmptest bench` and a GetBulk walk of 1.3.6.1 from the host (§18) |
| 217 SNMP ports, QSSECCHK and end | `QSYS2.NETSTAT_INFO`: UDP 161 `snmp` and 162 `snmp-trap` bound by `QTCP`; `QSSECCHK`'s `SNMP` lines warn and do not fail, then fail for a `*WRITE` community from `*ANY`; `ENDTCPSVR *SNMP` (`TCP1A0A`), the jobs and ports gone, a second end `TCP400C` |

Runs (2026-12-03, WSL, under `unshare -rn`): 211, 212 and 213 pass in one
run and 214 to 217 in the next (214 16.9 s, 215 2.3 s, 216 3.6 s, 218
0.8 s, 217 3.7 s); 215's program asked `sysName.0` then (empty in the
guest) and asks `sysDescr.0` since, not run again. What they found and was fixed: `ifSpeed` and
`ifHighSpeed` left out for an interface whose driver gives no speed
(virtio; now 0, §5); the SNMP jobs' warnings went nowhere (now to the
serial console, `work/qsjob/src/work/snmp/mod.rs`); `QSNMPSA` said only
its first connection failure; snmptest's `ip-tcp-udp` looked for the
forwarded port in the guest's UDP tables (`--agent-port`).

## 18. Performance

From the host through QEMU's user network to the guest (KVM; step
218, 2026-12-03), `public` at v2c:

| Measure | Result |
|---|---|
| 2000 GETs of `sysDescr.0`, one at a time | 0.20 s: 10 081 a second, 0.099 ms each |
| a GetNext walk of 1.3.6.1 | 1925 objects in 1926 requests, 0.18 s (10 569 objects a second) |
| a GetBulk walk of 1.3.6.1, 25 repetitions | 1925 objects in 78 requests, 0.02 s (77 208 objects a second) |
| a GetBulk walk of 1.3.6.1, 50 repetitions | 1925 objects, 0.2 s (`snmptest bulkwalk`, its process start included) |

The subagent's objects (`hrSWRun`, `hrStorage`, ENTITY-MIB, QS400-MIB)
are in these walks: the storage service's data is read at most once a
second, so a walk pays for it once.

## 19. Acceptance

Handoff 04's items and where each stands.

| Item | State |
|---|---|
| v1, v2c and v3 over UDP 161, IPv4 and IPv6 | built (§2, §4); QEMU 211, 212 |
| USM with MD5, SHA-1, SHA-224/256/384/512, DES, AES-128/192/256 | built in the agent and `QTOMEAPI` (§2.2); snmptest's matrix against the in-process agent; `ADDUSRSNMP` takes IBM's values only (MD5, SHA-1, SHA-256, SHA-512, DES, AES-128), so 13 users under QEMU 212 |
| VACM views | built (§2.3, `ADDVACSNMP`); QEMU 212 (a rule that writes, one that excludes) |
| engine ID from `QSRLNBR`, boots and time persisted, Reports, GetBulk | built (§2.4); snmptest `v3` and `read` suites in 212 |
| `SET` where IBM allows it | `sysContact`, `sysLocation`, `snmpSetSerialNo`; the rest `notWritable` (§5, `NEEDS-CODY` 4); QEMU 212, 213 |
| communities (`ADDCOMSNMP`, `CHGCOMSNMP`, `RMVCOMSNMP`, ASCII and EBCDIC, addresses, access, logging) | built (§3); in `QUSRSYS/QATOSCFG`, IBM's file, saved with `QUSRSYS`; QEMU 211, 216 |
| `CHGSNMPA` with the oracle's parameters | built (§3); QEMU 211, 213 (the prompt) |
| traps and informs: coldStart, warmStart, authenticationFailure, linkUp, linkDown | built (§6); QEMU 211 (coldStart v1 and v3 inform), 212 (authenticationFailure), 213 (warmStart, linkUp; linkDown cannot reach the host over the link that went down) |
| `SNDSNMPTRP`, `QSYS2.SEND_SNMP_TRAP` | neither exists on either oracle (`tools/conformance/oracle/snmp/README.md`); not built; QSH's `snmptrap` sends traps |
| QSYSOPR messages as traps | built (`msgtrap.conf`, §6.3, QS/400's difference); QEMU 214 |
| the trap manager (`STRTRPMGR`, `ENDTRPMGR`, `LCLTRPMGR`, `QIBM_QZCA_SNMPTRAP`) | built (§6.4; the exit point's layout `NEEDS-CODY` 8); QEMU 214 |
| MIB-II, IF-MIB, IP-MIB, IP-FORWARD-MIB, TCP-MIB, UDP-MIB, HOST-RESOURCES-MIB, ENTITY-MIB | built (§5, §10) |
| IBM's enterprise MIBs | CLIENT-MIB and IBM-AS400-RWS-MIB where QS/400 has the data (`NEEDS-CODY` 7); APPN and NV6000 not served (§10) |
| Quartz's MIB under its own enterprise number | QS400-MIB under the placeholder arc 32473 (`NEEDS-CODY` 3) |
| MIB files shipped | `QS400-MIB.txt` in `/QIBM/ProdData/OS400/SNMP/MIBS/` and the Knowledge Center (§5) |
| logging (`LOGSET`, `LOGGET`, `LOGTRP`) to `QUSRSYS/QSNMP`; QSYSOPR on authentication failures | built (§7; the journal's identity `NEEDS-CODY` 2); QEMU 214 (`DSPJRN` to a `QATOSLOG` outfile) |
| QSH tools | built (§16); QEMU 215 |
| manager APIs (`QTOMEAPI`) and QSYSINC | built (§14); QEMU 215 |
| DPI subagents (`QTOSSAPI`) | refused (§15) |
| `STRTCPSVR`/`ENDTCPSVR *SNMP`, autostart, jobs as IBM's | built (§8); QEMU 211, 213, 217 |
| `NETSTAT`, `QSYS2.NETSTAT_INFO` | built (§8); QEMU 217 |
| Navigator, QAP | built (§8); QEMU 216 |
| `QSSECCHK` | built (§8, docs/SECURITY.md §10); QEMU 217 |
| `CFGTCPSNMP` and the menus against the oracle | goldens in `tools/conformance/golden/snmp/` (§8) |
| `tools/snmptest` walking every MIB under QEMU, the v3 matrix, traps | QEMU 212 (read, errors, v3, set), 211-214 (traps); the structure against the primary's walk `NEEDS-CODY` 4 |
| LibreNMS or Zabbix; a trap collector | `NEEDS-CODY` 5 |
| fuzz: BER, USM, communities and text | `snmpber`, `snmpmsg`, `snmpusm`, `snmptext` (§2); SN-9's 180 s runs of each not done (the build host's disk was full) |
| Knowledge Center, help audit, text audit | SN-8 (wave 3) |
