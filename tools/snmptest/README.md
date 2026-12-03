# snmptest

The SNMP test manager for QS/400's agent (`docs/SNMP.md` section 13):
requests of every version and security level, a notification receiver,
and scenarios a manager runs against an agent, each printing `ok NAME`
(with indented lines of what it saw), `fail NAME: reason`, or `skip NAME:
reason` when the command line gives nothing to run it with.

## Independent of the agent

snmptest must not share a codec with the agent it tests, or a misreading
of an RFC could hide in both. Nothing in it depends on `net/snmp` or any
crate of the workspace, not even in its tests: the loopback tests run
against a small fake agent written in `tests/common/`.

| Part | Where it comes from |
|---|---|
| BER; v1, v2c and v3 messages, the PDUs, SMI values, the USM's security parameters | `rasn` and `rasn-snmp` 0.30.0 (MIT or Apache-2.0, the rasn authors) |
| HMAC-MD5-96, HMAC-SHA-96 (RFC 3414), HMAC-SHA-2 (RFC 7860) | `hmac` 0.13, `md-5` 0.11, `sha1` 0.11, `sha2` 0.11 (RustCrypto) |
| DES and AES block ciphers | `des` 0.9, `aes` 0.9 (RustCrypto) |
| Keys from passwords and localization (RFC 3414 A.2), the key extension for AES-192 and AES-256 (draft-blumenthal-aes-usm-04, as Net-SNMP), DES-CBC (RFC 3414 8.1), AES-CFB (RFC 3826), the digest's placement and check | hand-written, `src/usm/` and `src/wire/secure.rs` |
| Discovery, time synchronization, walks, the receiver (informs acknowledged, the receiver's engine discovered by v3 senders) | hand-written, `src/client/`, `src/notify/` |

All pinned with `=`, pure Rust, no C. `snmp-parser` (rusticata) was the
other candidate; it only parses, and the manager has to encode too.
`rasn` brings `chrono`, which RUSTSEC-2026-0543 marks unmaintained;
snmptest never decodes a time, and `build deny` ignores that advisory for
this graph only (`tools/build/src/product.rs`).

snmptest sits outside the workspace with its own `Cargo.lock` (the root
`Cargo.toml`'s `exclude`), as `tools/ldaptest` and `tools/nfstest` do;
`cargo run -p build -- deny` checks its graph.

## Command line

```
snmptest run --target HOST[:PORT] [options]        the scenarios
snmptest get|getnext|getbulk|walk|bulkwalk --target HOST[:PORT] [options] OID...
snmptest set --target HOST[:PORT] [options] OID TYPE VALUE...
snmptest record --target HOST[:PORT] --out FILE [--root OID]
snmptest bench --target HOST[:PORT] [--requests N]
snmptest listen [--trap-port N] [--secs N] [--count N]
snmptest trap|inform --target HOST[:PORT] --trap-oid OID [OID TYPE VALUE...]
snmptest users                                       the matrix users as ADDUSRSNMP commands
snmptest --list                                      every scenario and its suite
```

- `--agent-port N`: the agent's own UDP port, which `ip-tcp-udp` looks
  for in the UDP tables, when the target's port is forwarded to it (a
  guest under QEMU); the target's port by default.
- `-v 1|2c|3` (2c) and `-c COMMUNITY` (`public`) for single requests;
  `--write-community C` for the set suite and `not-writable`.
- `--users U,U...` (or `SNMPTEST_USERS`): v3 users as
  `NAME[:AUTH:AUTHPW[:PRIV:PRIVPW]]`, AUTH one of `md5 sha sha224 sha256
  sha384 sha512`, PRIV one of `des aes aes192 aes256`. `matrix` adds the
  31 users `snmptest users` prints: `STNOAUTH` and one per
  authentication and privacy pair (`STMD5`, `STMD5DES`, ...,
  `STSHA512AES256`), passwords `auth-<name>` and `priv-<name>` in lower
  case. `-u NAME` picks the user of single requests and of the set suite;
  `-l LEVEL` sends below the user's level.
- `--timeout SECS` (2) per answer, `--retries N` (1).
- `--suite read,errors,v3,set,traps,structure` (default all), `--only
  A,B`, `--skip A,B` (each left out, as `skip`); `--no-v1` when the agent takes no v1.
- `--max-size N` (484): `msgMaxSize` of the tooBig checks. `--max-reps
  N` (25): repetitions of bulk walks; `-N`, `-M`: a getbulk's
  non-repeaters and max-repetitions.
- `--trap-port N` (162), `--trap-wait SECS` (30), `--expect-traps
  coldStart,warmStart,linkDown,linkUp,authenticationFailure,inform`
  (default `authenticationFailure`, which the suite causes itself).
- `--record FILE`, `--ignore OID,...`, `--root OID` (1.3.6.1) for the
  structure suite and `record`.
- Set values take Net-SNMP's letters: `s` string, `x` hex, `i` integer,
  `u` Gauge32, `c` Counter32, `t` TimeTicks, `C` Counter64, `o` OID, `a`
  IPv4 address.
- The exit code of `run` is the number of failed scenarios (at most
  100); 101 is a usage error; single requests exit 1 on an error status.

## Scenarios

- read: `system-group` (the seven scalars and their types, sysServices'
  range, sysORTable), `uptime-advances` (100 to 400 ticks in 1.5 s),
  `if-table` (ifTable's current columns and types, every column with
  ifIndex's rows, ifInUnknownProtos with those of them that have it, as
  RFC 2863 leaves it out for an interface without protocol multiplexing;
  ifIndex equal to its index, ifNumber the row count;
  ifXTable's ifName, 64-bit counters and ifHighSpeed, its rows within
  ifTable's; a GetNext walk of ifDescr equal to the GetBulk walk),
  `ip-tcp-udp` (ip, tcp and udp scalars and types, an address in
  ipAddrTable or ipAddressTable, a TCP connection or listener, the agent's
  own UDP port in udpTable or udpEndpointTable), `host-resources`
  (hrSystemUptime, hrStorage with used at most size, hrSWRun,
  hrSWInstalled), `walk-next-bulk` (system by GetNext and by GetBulk give
  the same objects), `end-of-mib` (endOfMibView past the end by GetNext
  and GetBulk; v1 noSuchName), `getbulk` (non-repeaters and repetitions
  in GetNext's order, max-repetitions 0, more non-repeaters than
  bindings), `too-big` (v3 at msgMaxSize 484: a Get too big for it is
  tooBig with error-index 0 and no bindings in at most 484 bytes; a
  GetBulk of 100 is cut to fit).
- errors: `bad-community` (no answer, snmpInBadCommunityNames grows),
  `bad-version` (version 2: no answer, snmpInBadVersions grows), `no-such`
  (noSuchObject and noSuchInstance; v1 noSuchName at the right index),
  `v1-counter64` (a v1 Get of a Counter64 is noSuchName, a v1 walk of
  ifXEntry is v2c's without the Counter64 columns), `not-writable` (set of
  sysDescr: notWritable, or with the read community noAccess; v1
  noSuchName), `malformed` (six broken packets: no answer,
  snmpInASNParseErrs grows, the agent still answers).
- v3: `v3-discovery` (Report usmStatsUnknownEngineIDs, engine ID, boots
  and time; snmpEngineID.0 the same), `v3-unknown-user`,
  `v3-unknown-engine`, `v3-wrong-digest`, `v3-unsupported-level`,
  `v3-decryption-error` (7-byte privacy parameters: the Report; the wrong
  privacy key: a Report or no answer), `v3-time-window` (1000 s ahead: the
  Report; 1000 s behind: resynchronized from the Report and answered),
  `v3-users` (every `--users` user at its level).
- set: `set-contact`, `set-location` (set by the write community or `-u`,
  read back by both sessions, restored), `set-two-at-once` (one bad
  binding refuses the whole request at its index, wrongType, two set
  together).
- traps: `trap-coldStart`, `trap-warmStart`, `trap-linkDown`,
  `trap-linkUp`, `trap-authenticationFailure`, `trap-inform` (an inform,
  acknowledged): the first listens on `--trap-port` for `--trap-wait` or
  until all of `--expect-traps` came; those not expected skip.
- structure: `structure` (a GetBulk walk of `--root` compared with
  `--record` by objects and types; missing objects and other types fail,
  extra objects are listed).

## Structure records

`snmptest record` writes one line an object, not its values:
`scalar OID TYPES`, `column OID TYPES` or `other OID TYPES`. A column is
an instance under one of the standard table entries snmptest knows
(`src/structure.rs`) or an `entry OID` line of the record; a scalar is a
`.0` instance; anything else is `other`, named by its OID without the
last arc.

## Tests

`cargo test --manifest-path tools/snmptest/Cargo.toml`: the USM (RFC 3414
A.3 keys, RFC 2202 and 4231 HMACs, SP 800-38A AES-CFB, FIPS 81 DES-CBC,
every protocol pair sealed and opened, a flipped bit and a wrong key
refused), the messages through rasn, the command line, structure records,
and `tests/loopback.rs`: every suite, every command and the receiver
against the fake agent of `tests/common/`.

`-- --ignored` runs `tests/interop.rs` against Net-SNMP: the suites
(read, errors, v3 with the whole matrix, set, traps) against `snmpd`
started from a temporary configuration, and the receiver against
`snmptrap` and `snmpinform` (v1, v2c, and v3 with every privacy pair).
Each passes with a note when the program is not on `PATH`; run them in
WSL with `snmpd` installed.
