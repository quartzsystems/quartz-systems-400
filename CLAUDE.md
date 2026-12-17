# QS/400 (Quartz Systems/400)

A from-scratch operating system on the Linux kernel, written entirely in Rust,
source-compatible with IBM i and screen-identical at a 5250 terminal. The
kernel is the only inherited component; every process above it is ours.

## The phases as built

| Phase | What it built | Record |
|---|---|---|
| 0 | the build system (`tools/build`), the pinned kernel, a booting UKI with a Rust PID 1 (`slic`) | `PHASE0.md` |
| 1 | `slic` as an IPL with SRC codes, the LIC partition, system values, the framebuffer and serial consoles | `PHASE1.md` |
| 2, 2.5 | the object store (`store`), the GPT layout with ASP 1, `QSYSVAL`, RCLSTG, mirrored protection, DST (`svctools`) | `PHASE2.md`, `DST.md` |
| 3 | the database: DDS, decimal arithmetic, files, members, access paths, record-level access, journaling, commitment control, SQL, the QSTEST kit | `PHASE3.md` |
| 4 | ILE: the IR (`qir`), Cranelift code generation, `*MODULE`/`*PGM`/`*SRVPGM` and the binder, the runtime (`mi`), message files, the system APIs | `PHASE4.md` |
| 5 | work management: the storage service and one `qsjob` process per job, subsystems and pools as cgroups, job queues, message queues, spooling, writers, `QSTRUP`, `PWRDWNSYS` | `PHASE5.md`, `WORKMGMT.md` |
| 6 | security: profiles and passwords, the authority search enforced by a guard inside the store, adopted authority, `QSECURITY` 40/50, `QAUDJRN` | `PHASE6.md`, `SECURITY.md` |
| 7 | commands: `*CMD` objects, the one analyzer behind every command line, the prompter, the shipped definitions and where each runs, the CL compiler | `PHASE7.md`, `CMD.md`, `CL.md` |
| 8 | the display interface: TN5250E (`QTVTELNET`) with the console as its client, display files, UIM panel groups, menus, the developer tools (SEU, PDM, SDA, DFU, STRDBG, STRSQL, STRSST) | `PHASE8.md` |
| 9 | ILE RPG: front end, compiler, runtime (`qrpgrt`), the SQL precompiler, listings and debug views, the corpus against pub400, HLINV | `PHASE9.md`, `RPG.md` |
| 10 | the IFS on xfs with `/QSYS.LIB`, TCP/IP and communications objects, sockets, TLS and certificates, telnet, FTP, SSH, NTP, LPD, DDM/DRDA, the host servers, network printers, QSH and PASE | `PHASE10.md` |
| 11 | save and restore, tape and optical (virtual, physical code ready), image catalogs, licensed programs and `GO LICPGM`, PTFs and the update service, the problem log and service tools, install media and recovery, cleanup and backup | `PHASE11.md` |
| after 11 | QAP, the Quartz Access Protocol (`work/qap-proto`, `net/qapd`), versions 1 to 6 (7 to 9, `Manage`, `Develop`/`Jobs` and `Debug`, drafts in V1R1M0; 10 `NetServer`, 11 `Nfs` and 12 `Dirsrv`, drafts for V1R2M0; 13 `SqlFailure`'s position, a draft after V1R2M0); the web licensed programs (`net/qsweb`, `net/httpd`, `net/httpadmin`, `net/navigator`) | `QAP.md`, `HTTPADMIN.md`, `NAVIGATOR.md` |
| 12 | release engineering for V1R1M0: the carried gaps, the format freeze, Collection Services, help everywhere, the text audit and NLS, hardware qualification, the guest agent, RPG III, hardening, the Knowledge Center (complete) | `PHASE12.md` |
| SQL | the SQL engine to the Db2 for i SQL dialect, 7.5 level: DDL, queries, SQL PL and triggers, types, dynamic and embedded SQL, `QSQCLI`, DRDA, the `QSYS2` services, the plan cache, `STRSQL` | `SQL.md` |
| pre-release | V1R1M0 made releasable: QS00 product IDs, every accepted-and-ignored clause implemented or refused, hot spares and the DST options, storage thresholds, power and system values, time zones, CCSIDs, function usage, the `QIBM_QSY_*` exit points, CI and releases from a tag, Secure Boot signing, `NOTICES.txt`, the kernel source offer, reproducible media; QS/400 Access for Web (`net/accessweb`, QS00AFW) | `PHASE12.md` Release gate, `RELEASE_NOTES_V1R1M0.md`, `releasing.md`, `ACCESSWEB.md` |
| V1R2M0 | NetServer: SMB 2.0.2 to 3.1.1 file and print serving over the IFS (the vendored `net/smb-server` with QS/400's patches, `net/netserver`, `net/netsvrcfg`, `security/ntlm`), `QZLSSERVER`/`QZLSFILE`, the `QZLS*` APIs, Navigator and QAP, system-wide leases and change notify, point and print; `tools/smbtest` | `NETSERVER.md`, `RELEASE_NOTES_V1R2M0.md` |
| V1R2M0 | NFS: the server (versions 3, 4.0, 4.1, MOUNT, NLM, NSM, the binder) and the client (`MOUNT TYPE(*NFS)`) over ONC RPC with XDR generated from descriptions (`net/xdrgen`, `net/nfs`), the daemon jobs in `QSYSWRK`, `EXPORTFS` and `/etc/exports`, remote mounts in the IFS (`ifs::remote`), file IDs by xfs handle (`ifs/fhandle`), `QZNFRTVE`/`QZNFNFSO`, `QSYS2.NFS_EXPORT_INFO` and `MOUNTED_FS_INFO`, Navigator and QAP; `tools/nfstest` | `NFS.md`, `RELEASE_NOTES_V1R2M0.md` |
| V1R2M0 | Directory Server: an LDAPv3 server in the base OS (`net/ldap` the protocol and client, `net/dirsrv` the server's logic), entries in a `*DIRDB` store in `QUSRDIRDB`, the instance job `QUSRDIR` in `QSYSWRK` (`STRTCPSVR SERVER(*DIRSRV)`), `CHGDIRSVRA`, IBM's ACLs, password policy, the projected user profiles (`os400-sys=`), TLS and SASL EXTERNAL, publishing (`QGLDPUBE`/`QGLDPUBA`), `QGLDCLNT` with QS/400's `QSYSINC` members, the QSH `ldap*` tools, `QSSECCHK` and `DI` audit entries, Navigator and QAP; `tools/ldaptest` | `DIRSRV.md`, `DIRSRV_GUIDE.md`, `RELEASE_NOTES_V1R2M0.md` |
| V1R2M0 | The partition service channel (handoff 17): under QS/VS, `qsid` serves the service port (reference codes as posted, the state, power down, panel function 21, ping, the clock) and the console goes to the console port as cells with its keys back; the protocol `lic/qsipart`, neutral, pinned by QS/VS; `licpart::ConsoleMode::Partition`; QEMU steps 195 to 198 | `QSID.md`, `BUILDKIT.md` §13 |
| V1R2M0 | QSI (handoff 18): the protocol a management console speaks to what it manages, three neutral crates QS/VS and QS/MC pin: `lic/qsi` the hello, the families (base, pair, and a QS/VS host's nine) with versions and capability bits, `lic/qsisess` the session over any byte stream (requests, events with a replay log, streams with credit, keep-alive, limits), `lic/qsitrust` mutual TLS 1.3 with pinned Ed25519 certificates and pairing by SPAKE2; the LIC record's TLV `0x010C` (the service channel a system has); no QSI listener in QS/400 yet | `QSI.md`, `BUILDKIT.md` §14 |
| V1R2M0 | QSI's servicing (handoff 19): the `service` family (a managed system's problems: list, get, close; opened, seen, cleared, closed), `update` (code update of A/B slots: status, stage on a stream, discard, install, activate, cancel; staged, verified, progress, installed, activating, confirmed or rolled back) and base's own dumps behind bit 4 (`caps::SERVICING`, bits 2 to 4); capabilities checked by operation and events sent only where agreed; `EventLog::resume`, a log that numbers on after a restart | `QSI.md` §4, §7, §10, `BUILDKIT.md` §15 |
| V1R2M0 | QSI's physical I/O and entitlement (handoff 20): a host's devices for physical I/O (released, assignable or why, the isolation group, the holder; released, taken back, assigned, returned, reset failed) and its physical tape drives in `vres` (a profile's tape device names a volume or `@` and a drive's location code) behind bit 17 (`caps::PHYSICAL_IO`); the partition family's version 2, a running shared partition's units, capping and weight, behind bit 18 (`caps::PARTITION_V2`); refusals `QSI13nn` and `QSI14nn` | `QSI.md` §5, §7, §9, §10, `BUILDKIT.md` §16 |
| V1R2M0 | Tape in a QS/VS partition (handoff 21): a slow request is waited for (`stgsvc/stall.rs` the fault point `dbgstall`, step 200; `slic` logs how the service ended; `Close` from `slic` only); a blank volume is `*NL` (a read's unexplained EIO asked of the drive through `SG_IO`); the save, restore and media commands send their catalogue entries with IBM's identifiers and data layouts (`cpp/msgout.rs`, `stgsvc/media/fail.rs`, `medio::msg`, `saverst::msg`), captured from the primary (`tools/conformance/oracle/msgdata`) | `STORAGE_SERVICE.md` "Slow requests", `MEDIA.md`, `SAVE_FORMAT.md` §8 |
| V1R2M0 | The web layer and certificates for QS/MC (handoff 22): `qsweb` takes its family from the caller (`brand::Brand`: name, release, `Server`, the stylesheet's and script's paths, the cookie; each product's `BRAND`), streams a large upload (`Handler::streams`, `BodyStream`, `multipart::Parts`), `golden::crawl`; `net/x509kit` keys, certificates, requests, PEM bundles and PKCS#12 without the store (`certs` over it); both neutral (`neutral.rs`); the fixture serves a web product of its own over TLS with a certificate it made and checks its page against its golden file | `WEB_STYLE.md` "A product outside QS/400", `BUILDKIT.md` §17 |
| V1R2M0 | The terminal's look and the reference codes for QS/MC (handoff 23): `net/termlook` the console's font, palette and cell rules, a neutral screen drawn to PNG and PDF from a 5250 screen (Access for Web's, re-exported) or a `qsipart` grid cell for cell, the page script as bytes and its exchange (`screen`, `delta`, `status`, `closed`; keys by name to `qsipart::console::Key`); `lic/srcdata` every reference code with meaning, cause and recovery where written, `slic` posting from it; both neutral; the sign-on drawn both ways byte-identical; the fixture's terminal page from console frames against its golden PNG | `ACCESSWEB.md` "The look for a product outside QS/400", `WEB_STYLE.md`, `BUILDKIT.md` §18, `PHASE1.md` |
| V1R2M0 | What QS/MC's remaining phases need (handoff 24): QSI bits 19 to 27 (switches and storage pools managed, partition version 3's settings, activation times, a host's power-on settings, the panel functions a system has, problem notes and severity, dump space, the fix level; ID 0 the managed system itself; `caps::STANDALONE`); `httpc` neutral with the caller's trust and streamed downloads, `net/updcat` the update catalog's reader, every reference code explained, `qsweb`'s help close and grouped actions, PKCS#12 iterations bounded, a clean-absent mirror member's map, `termlook`'s Copy and keypad; a standalone QS/400 answers QSI: `QSIDSRV` (`*QSI`, port 2300, `CHGQSIA`) over `net/qsisvr`, the identity sealed under the LIC's stash key, two pinned consoles, `STRQSIPAIR`, `WRKQSICSL`, `RMVQSICSL` and the DST option, `QI` audit entries, the console tee (`/run/qs400/qsicons.sock`); QEMU steps 201 to 210 | `QSI.md` §5, §7, §11, `QSID.md` §12, `BUILDKIT.md` §5, §19 |
| V1R2M0 | QS/VS's console (handoff 25): `svcusers`' longest user ID from the caller (`UserDb::with_name_len`, 10 by default); a pointer in `console`, opt-in (`Console::set_pointer`): `Key::Pointer` puts the cursor in a field or presses a key's label, the wheel pages, mice and tablets from the event devices (`keyboard::decode`, `keyboard::abs_ranges`), SGR mouse reports on a serial terminal | `CONSOLE.md` "The pointer", `BUILDKIT.md` §20 |
| V1R3M0 | SNMP (handoff 04): v1, v2c and v3 with USM and VACM over `net/snmp` (BER, PDUs, messages, the engine, the MIB tree, the agent and the subagent channel, the trap manager), IBM's commands over `QUSRSYS/QATOSCFG` (`cpp/snmpcmd.rs`, `stgsvc/snmp/`), the jobs `QTMSNMP`, `QSNMPSA`, `QTMSNMPTRP` in `QSYSWRK`, `*SNMP` in the servers framework, MIB-II and the standard MIBs with IBM's where QS/400 has the data and `QS400-MIB`, traps and `QSYSOPR` messages as traps, logging to `QUSRSYS/QSNMP`, `QTOMEAPI` (`runtime/snmpmgr`), the QSH `snmp*` tools, Navigator, QAP 14 `Snmp`, `QSSECCHK`; `tools/snmptest`; QEMU steps 211 to 218 | `SNMP.md`, `SNMP_GUIDE.md`, `RELEASE_NOTES_V1R3M0.md` |
| V1R3M0 | The SQL and RPG gaps of V1R2M0: `ALTER TABLE` with dependents, temporal tables, RCAC, statement and `INSTEAD OF` triggers, result set and host-server LOB locators, `GRANT` on routines, sequences and schemas, `LOCK TABLE`, `SKIP LOCKED`, the data queue and data area services, SQL/XML and `XMLTABLE`, derived result types, the precompile options; RPG stream files (`doc=file`), SQL file references, `%STR`, `%TIMESTAMP`, `ALIGN(*FULL)`, `*JOBRUN`, `CCSID`, `OVERLOAD`, `DCL-ENUM`, PSDS and INFDS as IBM fills them, by-reference arguments as 16-byte pointers (code generator version 2); QEMU step 219 | `SQL.md`, `RPG.md`, `ABI.md`, `RELEASE_NOTES_V1R3M0.md` |
| V1R3M0 | Security hardening (the December 2026 review): the RFC 4777 sign-on tokens kept sealed (`usrprf` version 3, forms 5 to 7; forms 2 and 3 converted at IPL and on restore, `CPI22B0`), the host servers' change password from the tokens; remote command parameters bounded as the primary bounds them; `qsweb`'s security headers and CSP with no inline script; constant-time compares over `subtle`; random bytes from the kernel or `CPF2225`; every lockfile under `build deny`, Dependabot, actions pinned by SHA, `--dev-signed` for release media and PTFs; the `smb-server` upstream watch and the `smbconn`/`smbmsg` fuzz targets; `QSSECCHK`'s exposure findings, FTP `AUTOSTART(*NO)`, the `telnet-alwssl` and `security-audit` install answers; QEMU step 220 and step 10 from V1R2M0 | `SECURITY.md` §12, `RELEASE_NOTES_V1R3M0.md` |
| V1R3M0 | Network diagnostics (handoff 13): the DNS tools `NSLOOKUP`, `DIG`, `HOST`, `NSUPDATE` in `QDNS` with `QSYS` proxies over `nettools::dns` (TSIG, the QSH tools, `QSYS2.DNS_LOOKUP` and `DNS_LOOKUP_IP`), `TRCCNN`, `TRCTCPAPP` (`*FTP`, `*TELNET`, `*NTP`) and `DMPCMNTRC` over `nettools::trace` with `ST` audit entries, `WRKTCPSTS`, `TRACEROUTE`'s output options, the prompter's `PMTCTL` rules, `QtocLstPhyIfcARPTbl` and `QtocLstNeighborTbl`, `SYSTOOLS.PING`; Navigator's Network > Diagnostics (`net/netdiag`: ping, trace route, DNS lookup, a TLS connection test, connections, neighbours, communications traces with a pcap download) over QAP 15 `NetDiag`; fuzz targets `dns-response`, `trccnn-filter`, `netdiag-form`; QEMU steps 221 to 230 | `TCPIP.md` "Diagnostic commands", `NAVIGATOR.md`, `QAP.md`, `RELEASE_NOTES_V1R3M0.md` |
| V1R3M0 | What QS/VS V1R0M1 needs (handoff 26): `ReleaseBar` 8 to 13 with `QSI1709` to `QSI1714` (interrupt remapping, the console's display, a bridge, no reset alone, no MSI, a profile names it); `stall::step` names the step of a slow storage request (`begin_job`, commands); `dbgkill JOB(*QSID|*QSIDHLD)`; an install keeps `KEYLCKPOS`; the response file's `ip-port`, `ip-line`, `ip-vlan` (the line made on its `CMNnn`) and `*IP4DHCP` in a QS/VS partition with no `ip`; telnet on IPv6 (`servers::listen::bind_v6`); `ADPTADR` in a partition documented; install steps 17 and 18 | `QSI.md` §7, `STORAGE_SERVICE.md` "Slow requests", `QSID.md` §6, `INSTALL.md` §3, `TCPIP.md`, `RELEASE_NOTES_V1R3M0.md` |

Code waiting for later work is marked `BLOCKED(rel): reason`;
`NEEDS-CODY` marks what needs Cody's hardware or sign-off. No other
marker form is allowed (the earlier `BLOCKED(phaseN)`, `BLOCKED(rel)`,
`MIGRATE(...)` and `TODO(...)` forms were all retired before V1R1M0).
The release notes' marker inventory is generated from the tree (`cargo
run -p kcbuild -- notes --update`), and the Knowledge Center build fails
when it is stale; the SQL refusals are `SQL.md` §10, imported the same
way.

## How it fits together

**Processes.** The UKI boots `slic` as PID 1. It runs the IPL (SRCs from
`lic/slic/src/src.rs`, the LIC partition through `licpart`, the A/B
slots), opens ASP 1, replays the WAL, runs database recovery, then
checkpoints and re-executes itself as the storage service (`/init
qsstg`) and the hardware resource service (`/init qshwr`). The storage
service is the only process that touches pages: the store, the database,
locks, the job table, queues, subsystems, spooling and the IFS (served
to the kernel as an xfs volume through `lic/ublk`). Every job is one
`/qsjob` process (`work/qsjob`) in a role (system job, subsystem monitor,
batch, interactive, writer, server); it links the runtime (`mi`,
`codegen`, `sysapi`, `qrpgrt`) but reaches every object through
`stg::remote`, requests over `/run/qs400/stg` (`work/stg`, `work/ipc`).
`STORAGE_SERVICE.md` has the tree of processes.

**A job starts** when a monitor takes it from a job queue, a workstation
entry or a prestart entry (`WORKMGMT.md` §1): the monitor spawns
`/qsjob` into the subsystem's pool cgroup, the job says hello on the
control channel (`wm::ctl`), gets its attributes, library list and role,
and runs its routing program (`QCMD` for Command Entry,
`QWCSTRUP` for the startup program). Interactive jobs come through
`QTVTELNET` (the console display is a TN5250 client too), sign on
through the shipped display file and land on `MAIN` or the profile's
initial menu.

**A command** typed anywhere (Command Entry, a CL program, `QCMDEXC`,
the service console, a host-server remote command, QAP) goes through
the one analyzer in `command/cmd` against its `*CMD` object: tokenize,
bind to the definition, convert, check dependencies, build the parameter
block (`CMD.md`). `command/sys-cpps/inventory.toml` says where the
processing program runs: in the storage service (`lic/slic/src/cpp/`,
each area's file there) or in the job (`work/qsjob/src/command/`); a
user's `*CMD` names a `*PGM` the job calls with the block. Screens are
UIM panel groups (`ui/uim/pnlgrp/`) or display files driven from
`work/qsjob/src/panels/`, filled from the service's data.

**Data paths.** Every change is a store transaction (`storage/store`:
pages, B+trees, WAL; `STORE_FORMAT.md`). Database members, access paths
and journals sit on it (`database/db`, `database/jrn`); a journaled
change writes its entry in the same transaction, commitment control
groups them, and IPL recovery replays or undoes them (`DB_FORMAT.md`).
Saves walk libraries in IBM's order into the save stream
(`save/savfmt`, `save/saverst`; `SAVE_FORMAT.md`), which goes to a save
file, virtual or physical tape, or optical through `media/medio`.
Licensed programs are signed save streams (`licpgm/`), PTFs signed
packages (`ptf/`); both restore through the same engine and are checked
against the trusted keys.

**Oracles.** Two IBM i systems settle behaviour (credentials only in
`tools/conformance/oracle/.env`): Cody's V7R1M0 box (the primary;
`QSECOFR`, only `QSTEST` and `/home/QSTEST` writable, telnet and the host
servers; no RPG compiler) and pub400.com (V7R5M0, read-only, throttled,
the account's own libraries; the only RPG oracle). Screens are captured
with `tools/tn5250-driver` into `tools/conformance/golden/`, RPG runs
with `tools/rpg-oracle`, data and host-server traces with the Java
helpers under `tools/conformance/`. Every capture lives under
`tools/conformance/`; tests compare against it.

## Ground rules

- Every source file starts with the license header (see `LICENSE`):
  ```
  // Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
  // licensed under the terms of the MIT license which can be found in the
  // root directory of this project.
  ```
- Comments are short and to the point.
- Claude commits at each natural checkpoint, as Cody (the repo's git user),
  with a one-line message under 60 chars and no Claude attribution or
  `Co-Authored-By` lines, then carries on.
- Pure Rust only. No crate may compile or link C (`cc`, `cmake`, `bindgen`,
  `links =`). `deny.toml` enforces this; `cargo run -p build -- deny` checks it.
- Source files are grouped into folders by concern (`host/`, `kernel/`,
  `image/`, ...), not left as one flat list under `src/`. Crates likewise
  live in a category folder by OS layer (`tools/`, `lic/`, `storage/`,
  `database/`, `runtime/`, `work/`), never at the repository root.

## Locked decisions

See `docs/ARCHITECTURE.md`. Short form:

- x86_64 is the only supported architecture. There is no second target and
  no arch abstraction in the code. The portable IR of a later phase exists
  for codegen upgrades, not for architecture migration.
- Linux kernel is the only inherited component. Userland is 100% Rust, static
  musl (`x86_64-unknown-linux-musl`).
- Kernel 6.18.y, LTS, built with `LLVM=1`, monolithic (`MODULES=n`), EFI stub,
  initramfs embedded. The bzImage is the UKI. Two ESP slots, A and B.
- Pin lives in `kernel/VERSION` and `kernel/SHA256`. Bumps are their own commit.
- Release identity is `V1R1M0` from the `release` crate, which reads `VERSION`
  (`1.1.0`); see ARCHITECTURE.md and `docs/releasing.md`.
- Command line is baked: `console=ttyS0,115200 console=tty0 panic=-1 quiet`.
- Reproducible: fixed `SOURCE_DATE_EPOCH`/`KBUILD_BUILD_*`, deterministic cpio,
  deterministic GPT/FAT, signed content-hash manifest.

## Layout

```
kernel/       VERSION, SHA256, config/qs400.config
tools/        host-side tools
  build/        QS/400's orchestrator, a thin binary over buildkit: cargo run -p build -- <cmd>
    src/product.rs QS/400 as buildkit's Product: names, kernel symbols, packages, the
                  initramfs of each UKI, command lines, the disk, doctor, deny, notices
    src/host/     testrun, soak, bench, fuzz, fixture (build fixture)
    src/image/    media (what QS/400 puts on its media), lp (product loads), ptf, release
                  (signed media and release directory), srcoffer (the kernel source offer)
  buildkit/     the pipeline as a library for any product (docs/BUILDKIT.md): product.rs the
                description, ctx.rs, src/host/ (cmd, paths, hash, doctor, deny), src/kernel/
                (fetch, config with the baseline, build of each UKI kind), src/userland/
                (build + ELF check), src/image/ (cpio, initramfs, disk over diskimg's layout,
                iso, manifest), src/notices/ and licenses/; tests/neutral.rs (no OS crate in
                its graph, no product named; the same for console, scrkit, svcusers, protect,
                ublk and netlink); fixture/ the product qsdemo in a workspace of its own, built
                from git dependencies and booted by `build fixture` (init/src/ panel.rs, raid.rs,
                net.rs: its panel, its mirrored set through ublk, its route)
  conformance/  QEMU harness: src/qemu/ (session, qmp, serial, firmware), src/steps.rs;
                src/db/ the database kit (kit, local run, compare, oracle RPG, QEMU steps);
                db/ the QSTEST kit: dds/, data/, rla/, sql/, oracle/, expected/
                src/qir/ the IR kit runner (cases, the in-memory job with CUST, *LDA,
                COUNTER, Q1 and the APIs); qir/ the kit: programs/*.qir, expected/*.out;
                golden/ every oracle screen capture; oracle/ the captures and their README;
                cl/, cmd/, rpg/, hlinv/, ddm/, ftp/, hostsvr/, ifs/, qsh/, qap/, jtopen/ kits
  tn5250-driver/ the scripted 5250 display: the harness drives QEMU with it, the binary
                drives the oracles (`run --target pub400|oracle`), `ftp`, host-server and DDM
                recorders
  rpg-oracle/   the RPG differential oracle: cases, operator keys, listing masks, outcomes,
                the grammar fuzzer's programs; the binary fills outcomes from pub400
  pase-probe/   what a PASE program sees (built for musl and run by step 65)
  fmtcheck/     the format freeze: formats.toml every frozen format's sources and version
                constants, formats.lock their hashes; build test runs it
  fuzz/         qsfuzz, the Rust fuzzer: cov.rs SanitizerCoverage counters, mutate.rs,
                engine.rs the loop, targets.rs every parser of outside bytes; corpus/, crashes/
  helpaudit/    help coverage of every panel, command, parameter and message; `gen` writes
                the command help groups
  textaudit/    literals on display paths not in a message file or panel; baseline.txt
  smbtest/      the NetServer test client over the `smb` client crate (other authors than the
                server), outside the workspace with its own Cargo.lock; scenarios, loopback and
                interop tests; `build deny` checks its graph with its own advisory ignores
  nfstest/      the NFS test client, outside the workspace with its own Cargo.lock and no
                dependency on net/nfs: the NFSWolf crates for portmap, MOUNT and NFSv3, NLM,
                NSM and NFSv4 by hand (src/wire/); scenarios, `probe`, `bench`; loopback tests
                against the server; `build deny` checks its graph
  ldaptest/     the LDAP test client, outside the workspace with its own Cargo.lock and no
                dependency on net/ldap or net/dirsrv: ldap3 with rustls-graviola, the controls,
                LDIF and schema by hand; read, controls, ext, write, acl, projected and ldif
                suites, `oracle` (anonymous, read-only, against the primary) and `bench`; QEMU
                steps 187-189 and 194 run it; `build deny` checks its graph
  snmptest/     the SNMP test manager, outside the workspace with its own Cargo.lock and no
                dependency on net/snmp: BER, USM and the PDUs by hand (src/wire/, src/usm/);
                read, errors, v3, set and trap suites, the v3 matrix, `bench`, `--skip`; QEMU
                steps 211-218 run it; interop tests against Net-SNMP; `build deny` checks its graph
  smbprobe/     a second NetServer client from the server library's own test helpers, for what
                smbtest's crate cannot ask: leases, locks, durable reconnect, print shares,
                spoolss, share enumeration; QEMU step 170 runs it (it shares authors with the
                library, so smbtest stays the independent client)
  kcbuild/      the Knowledge Center (on the media) and the release notes' generated blocks
  pesign/       Authenticode signing of the UKIs with the Secure Boot db key, keygen, ESL and
                OVMF variable stores; keys/ holds the development pair only
lic/          Licensed Internal Code: IPL, platform, console, DST, disks
  slic/         PID 1, as `/init qsstg` the storage service and as `/init qshwr` the hardware
                resource service (src/hwsvc/: the one sysfs walk, uevents, its socket): src/ipl/,
                src/net/, src/procs/ (spawn, hwr.rs, the storage service handover and
                close, QSVCJOB line routing), src/stgsvc/ (the service: open, serve loop,
                per-job contexts answering stg requests, exec of console commands,
                ifs.rs the one Ifs over the xfs and its requests),
                src/svc/ (db/ holds the database, journal, SQL, rla and dbbench console
                commands; ile/ the ILE build and display commands and the job sources over
                the lent store with the sysapi provider),
                src/platform/ (console, mounts, power, rtc, serial, sys), src/src.rs
  abrec/        a two-copy A/B record for any product: src/format/ the copy's header, sequence
                and CRC, slot.rs the choice of copy; part.rs AbPart over a Device; the magic,
                the partition type GUID and the payload are the caller's (Spec)
  licpart/      LIC partition: QS/400's record over abrec (src/format/), the resume area,
                locate by GPT type GUID; tests/bytes.rs the bytes as written before abrec
  sysval/       catalog.toml, validation, src/tz/ time zones, LIC storage
  release/      QS/400's VxRyMz identity, build ID, product IDs, PTF names (one source of truth)
  vrm/          release identity for any product: Release, build.rs's capture (VERSION, the
                build ID from git, under the product's environment prefix), release_from_env!
  console/      font/qs400-9x16.txt, src/fb/ framebuffer, src/keyboard/, pointer.rs, screens; display.rs the
                Display trait (the framebuffer's renderer, ansi.rs the serial terminal and its
                keys); service.rs takes its Identity (banner, ready code) from the caller; the
                feature `session` (default) is the sign-on display and the 5250 terminal
  scrkit/       the screen kit for any product: ui.rs the 24x80 screen builders, panel.rs the
                panel stack (Stack, Flow) and a Panel/Runner over the caller's environment
  svcusers/     service tools user IDs for any product: salted hashes, privileges, lockout,
                store.rs where they are kept (UserStore, FileStore), wire.rs (feature `wire`)
  svctools/     DST screens and the installer's over scrkit: src/ui/ its builders and SST's
                menu, panel.rs Panel over DstEnv and the Runner, src/dst/ (disk/, environment,
                tools, security), src/install/, src/users/ the shipped users and their LIC TLV
  diskimg/      GPT layout (ESP, LIC, ASP1), FAT volumes, partition lookup (an older
                system's IFS partition too); build + installer; layout.rs a disk as an
                ordered list of partitions and the one writer (Plan is one description)
  ublk/         a ublk server (the storage service serves the IFS volume with it): abi.rs the
                kernel's layouts, target.rs requests to block calls and BlockTarget (any
                BlockDev), device.rs add, start, resize, stop, recover (a device kept across
                its server's restart); sys.rs the io_uring rings, the descriptor map, xfs growfs
  hwrsrc/       hardware resources: src/scan/ (pci, nic, storage), src/table/ names, rescans,
                packaging and logical trees, uevent.rs, proto.rs and client.rs the service's
                socket (/run/qs400/hwrsrc.sock), view.rs what WRKHDWRSC/DSPHDWRSC and QGYRHR* show
  instload/     the installation media locator (locate.rs, slic's too) and the media UKI's /init
                (load.rs): the loader that checks slic and the job program on the signed media
                and runs them, so the ISO's boot image holds the kernel only (docs/INSTALL.md,
                "The media UKI")
  hwqual/       QSHWQUAL (docs/QUALIFIED_HARDWARE.md): checks.rs the checks over the resource table
                and a few sysfs/procfs files, report.rs the graded report, usb.rs the FAT stick;
                the machine side lic/slic/src/ipl/hwqual.rs, the media menu
                lic/svctools/src/install/hwqual.rs, the command lic/slic/src/cpp/hwcmd.rs
  guestagent/   the guest agent (/init qsga): the QEMU guest agent protocol (framer.rs, agent.rs)
                over virtio-serial and vsock, facts.rs, status.rs (/run/qs400/status, which slic
                writes at each SRC), port.rs, linux.rs; slic's side lic/slic/src/procs/guest.rs.
                src/qsid/ the partition service channel's daemon under QS/VS (/init qsid,
                docs/QSID.md): serve.rs the protocol over a Host, linux.rs the port and the
                channel from slic; slic's side lic/slic/src/procs/qsid.rs
  qsi/          QSI's messages, neutral (ipc and qsipart; QS/VS and QS/MC pin it, docs/QSI.md):
                hello.rs, message.rs the Family/Message traits and messages!, base.rs (with the
                system's own dumps), pair.rs, service.rs problems, update.rs code update,
                src/host/ a QS/VS host's nine families (host.rs and vres.rs with physical I/O, bit
                17; partition.rs version 2, bit 18), any.rs by number, samples.rs every message
  qsisess/      QSI's session as a state machine over any byte stream, neutral: wire/ the frames
                and parts, session/ (hello, requests, events, streams, close), log.rs the event
                log (resume: taken up after a restart), loopback.rs two sessions in memory,
                fuzzing/; tests/tls.rs pairing over TLS, tests/caps.rs peers of different ages
  qsitrust/     QSI's trust rules, neutral (nothing of this repository): cert/ identities
                (QS/VS's bytes), tls/ the pinned verifiers and configurations, pair/ SPAKE2
                pairing and the one-time password
  qsipart/      the partition service channel's protocol, neutral (ipc only; QS/VS pins it):
                frame.rs the checked frames and the reader, service.rs the service port's
                messages, console.rs the console port's cells, frames, updates and keys and a
                peer's Grid, fuzzing.rs; console's side is lic/console/src/qsi.rs
  srcdata/      every reference code the system posts, neutral (nothing under it; QS/MC takes
                it): src/model/ Src, Phase, Family, src/table/ one file a family (TABLE, lookup),
                gaps.rs the codes without cause or recovery; lic/slic/src/src.rs re-exports it
  blockdev/     BlockDev trait, AlignedBuf, Linux O_DIRECT backend, MemBlockDev with faults
  osobjects/    the OS objects of QS00SS1 *BASE (message files, work management objects,
                display files, panel groups and menus, regfac, commands, QSTRUP from
                shipped/QSTRUP.clle): one create() the first IPL and build lp both call
licpgm/       licensed programs (docs/LICPGM.md)
  licpgm/       the model: src/id.rs, src/model/ (definition, load, state), catalog.toml and
                agreements/ (src/catalog.rs), src/payload/ *PRDDFN and *PRDLOD codecs and
                spec layouts, src/directory/ installed status and CHKPRDOPT, src/api/ the
                QSZ*/QLZA* APIs over bytes (dispatch.rs by name), src/plan/ RSTLICPGM,
                DLTLICPGM, SAVLICPGM planning over the Media/Restorer/Remover traits,
                src/pkg/ QSPKGPRD manifests, src/license/ keys, key files, the license
                repository and use, agree.rs software agreements, store.rs ProductStore,
                ObjectCheck, MemStore
  lpstore/      ProductStore and ObjectCheck over the object store (QUSRSYS/QLZALIC,
                QUSRSYS/QSZAGREE), product save streams (SavfMedia, SaveRestorer, save_product)
  lpbuild/      build lp's work: a store in memory, the objects, signed, saved as a product load
  products/     the QSPKGPRD manifests build lp packages (QS00SS1, QS00WDS, QS00TC1, QS00ST1,
                QS00DG1, QS00NAV; its objects are lic/osobjects/src/products.rs).
                The service side is lic/slic/src/stgsvc/licpgm.rs (seed, the product store,
                the key at /qs400/keys/system.pub), cpp/lpcmd.rs (the commands) and
                cpp/lpapi.rs (panel data, API calls); the job's runtime/sysapi/src/lp.rs and
                work/qsjob/src/panels/licpgm.rs (GO LICPGM, QSZLICPGM)
save/         save and restore (docs/SAVE_FORMAT.md)
  savfmt/       the save stream: media header, records (src/record.rs), object descriptors,
                parts, refs, index and trailer (src/object.rs), chunk compression (codec.rs),
                the content digest (digest.rs), Writer and Reader with read_index and
                descriptor_at; tests/ spec tables and torn, truncated and damaged streams
  saverst/      the engine: image.rs objects as parts (refs zeroed in the stream, typed
                exports), ids.rs references found on save and patched on restore, save.rs
                save_library in IBM's save order (order.rs) under save locks with history,
                restore.rs OPTION/MBROPT/ALWOBJDIF and the rules the oracle settled
                (tools/conformance/oracle/save/primary/README.md), secdta.rs SAVSECDTA,
                RSTUSRPRF and RSTAUT, sign.rs signatures and CHKOBJITG's check, hooks.rs
                the security layer's questions, msg.rs the message IDs. The commands are
                lic/slic/src/cpp/savcmd.rs (save files, SAV*/RST*, DSPSAVF) and savout.rs
                (OUTPUT(*OUTFILE) in QSRSAV and QSRRST)
media/        save media (docs/MEDIA.md)
  tape/         TapeTransport and Changer, VirtualTape and VirtualLibrary, Linux st/sg
                (src/st/, raw.rs the one unsafe file, sim.rs a model of st.c for tests), IBM standard labels (src/label/),
                src/volume/ INZTAP, CHKTAP, DUPTAP, DSPTAP, FileWriter/FileReader across
                volumes, src/device/ TAPnn naming and the *TAPMLB cartridge model
  optical/      ISO 9660 with Joliet and Rock Ridge (src/iso/), the hybrid install image,
                the media manifest, writable virtual volumes (src/volume/), device naming,
                VolumeSet (what /QOPT shows)
  imgclg/       *IMGCLG catalogs over a CatalogFs: model.rs, ops.rs the Registry (every
                command), fs.rs, tape.rs TapeImages
  medio/        a save stream to and from media: tapefile.rs (labeled file, 64 KiB blocks),
                optfile.rs (OPTFILE, saves across optical volumes with .QSPART labels),
                catalog.rs CatalogTapes and NextVolume (the next virtual volume),
                library.rs CatalogLibrary (a virtual *TAPMLB over a *TAP catalog,
                QS400MLB.INF), tapf.rs (*FILE TAPF, the CPYTOTAP/CPYFRMTAP records).
                The service side is lic/slic/src/stgsvc/media/ (devices, catalogs over the
                IFS root, drive, library, stream, operator: QSYSOPR with the replies, PAL,
                problems), cpp/medcmd.rs (the device, catalog, tape, optical and cartridge
                commands, the panels' data) and cpp/tapcpy.rs (CRTTAPF, CHGTAPF, CPYTOTAP,
                CPYFRMTAP); the panels are ui/uim/pnlgrp/QSMEDIA and
                work/qsjob/src/panels/work2/media.rs (WRKIMGCLG, WRKIMGCLGE, WRKTAPCTG,
                WRKMLBSTS)
  instmedia/    install media (docs/INSTALL.md, RECOVERY.md): layout.rs payloads, sign.rs the
                manifest signature, licfile.rs the media's slic and job program checked against it, rsp.rs the response file, savsys.rs the layout on tape and
                optical (written, recognised), osload.rs the OS install over a store, fetch/ the response file over HTTP(S), TFTP and PXE. The
                installer is lic/slic/src/ipl/install.rs and instdev.rs, SAVSYS cpp/savsys.rs
ptf/          PTFs (docs/PTF.md)
  ptf/          header.rs the PTF header, status.rs the states, package.rs build and open a
                signed PTF stream, db.rs the PTF database, apply.rs LODPTF/APYPTF/RMVPTF
                with QRPLOBJ, group.rs signed PTF groups. The service's commands are
                lic/slic/src/cpp/ptfcmd.rs (the database in QSYS/QSPTFDB, delayed PTFs at IPL)
  update/       the update service (docs/UPDATE_PROTOCOL.md): the signed catalog, orders,
                the HTTP client SNDPTFORD and QSCHKUPD use, a reference server over a directory
  updated/      qs400-updated, the update service on ptfs.quartzsystems.net: sync.rs mirrors the
                ptf-catalog release, serve.rs answers systems; Dockerfile (a static image)
  ptfbuild/     PTFs made at build time (`build ptf`): the manifest, the shipped objects in a
                store in memory (lpbuild's), the UKIs; the build tool's side tools/build/src/image/ptf.rs
  fixes/        the PTFs' manifests, QSnnnnn.toml (`lic = "*BUILD"` for a LIC PTF); a tag
                ptf-QSnnnnn publishes one (.github/workflows/ptf.yml, docs/releasing.md)
service/      service: the problem log (docs/SERVICE.md)
  prb/          problem entries and statuses, the log (create, list, delete, report) and
                analyze.rs (QSYSOPR messages, hardware, dumps, ANZPRB), contact information.
                The service side is lic/slic/src/stgsvc/ prblog.rs, dumps.rs, trace.rs,
                liclog.rs, svcop.rs and lic/slic/src/cpp/ prbcmd.rs, svccmd.rs
storage/      the object store and the names and code pages it holds
  store/        object store: src/page/, src/btree/, src/asp/ (units, superblock, io.rs with
                SharedIo, src/asp/ifs/ the IFS volume: map, extents, growth, IfsIo),
                src/alloc/ (bitmaps, free tree), src/wal/, txn.rs, store.rs, cache.rs, src/obj/;
                mirrored and parity protection over protect (asp/mirror.rs, asp/parity/: the
                table, the operations, format.rs the store's constants); tests/sets_bytes.rs
                the digests of the units' bytes
  protect/      disk protection over BlockDev units, no store: state.rs UnitState, src/mirror/
                (I/O over the halves, the resume copy and its map), src/parity/ (engine,
                geometry, gf, ppl: RAID 5/6 with partial parity), spare.rs, src/intent/ a mirrored
                set's write-intent map (IntentMap and its bytes, IntentStore, copy_next the copy
                with a cursor), src/set/ a set as one block device (MirrorSet with an Intent,
                ParitySet with maps of members away, Window); labels and records are the caller's (docs/BUILDKIT.md
                sections 10 to 12); tests/intent_cut.rs and parity_intent_cut.rs the power cut at every step
  qsname/       object, library and member name rules; 10-byte CP037 Name
  ccsid/        CP037 <-> UTF-8 from cp037.csv (build.rs), EBCDIC collation; src/conv/ the
                CCSID conversions (tables from cp/*.csv, double-byte cp/*.dbcs and the
                mixed cp/mixed/, shift states; UTF-8, UTF-16, 65535)
database/     DDS, decimal, files, journals, SQL
  db/           database: src/file/ *FILE attributes, member and dependents tables, LF
                creation; src/format/ sections and level IDs; src/record/ field values;
                src/path/ key encoding and path trees; src/lf/ derivation and select/omit;
                src/member/ *MBR objects, record slots, path maintenance and rebuild;
                src/odp/ open data paths, RLA operations, record locks, INFDS feedback,
                OVRDBF overrides and the per-job session with shared paths;
                src/util/ CLRPFM, RGZPFM, CPYF (select, map), CPYTOIMPF/CPYFRMIMPF (impf);
                src/dsp/ DSPFD, DSPFFD, DSPPFM, DSPDBR; src/chg/ CHGPF, CHGLF, CHGPF SRCFILE;
                src/source/ source members (srcput, srcget, DDS source of a member);
                src/journal/ STRJRNPF/ENDJRNPF, the entries members and paths write,
                APYJRNCHG/RMVJRNCHG (undo.rs) and IPL recovery (recover.rs); src/cmt/
                commitment control (STRCMTCTL, COMMIT, ROLLBCK, lock levels)
  dds/          DDS: src/source/ records, src/lex/ columns and keywords, src/compile/
                field, key, select/omit and file-keyword builders, src/pf/ and src/lf/
                compilers, src/listing/
  jrn/          journaling: *JRN (src/journal/) and *JRNRCV (src/rcv/) objects, the entry
                layout (src/entry/), DSPJRN filters and the receiver chain cursor (src/dsp/)
  sql/          SQL, the Db2 for i dialect at the 7.5 level (docs/SQL.md): src/lex/, src/ast/,
                src/parse/ (one module per statement family); src/value/; src/exec/ the
                engine: mod.rs context and names, eval.rs, func/ scalar function families,
                agg/, olap.rs, cte.rs, join/, query/ and plan/ (access path choice, statistics,
                the plan cache), dml.rs through the ODP, ddl.rs, table.rs, view.rs, index.rs,
                alter.rs, cst.rs, seq.rs, alias.rs, schema.rs, grant.rs, routine/ (SQL and
                external procedures and functions), trigger/, udt/, cast/, json/, xml.rs,
                restype/, cursor.rs, dynamic.rs, locator.rs, qtemp.rs, registers.rs,
                catalog/ the QSYS2 and SYSIBM views and services/ the QSYS2 services;
                src/pl/ the SQL PL compiler; src/embed/ embedded SQL and packages;
                src/dbmon/ the database monitor; src/options.rs SET OPTION and the
                precompile options; src/prtsqlinf.rs; src/sqlca.rs; src/run.rs RUNSQLSTM
  qdecimal/     Decimal (63 digits), IBM intermediate precision rules (src/arith/),
                packed, zoned, binary, integer and float encodings (src/encode/),
                edit codes and words (src/edit/), the IBM i oracle kit (src/fuzz/,
                src/bin/qdfuzz.rs; files under conformance/oracle/qdecimal/)
runtime/      ILE: IR, code generator, runtime, objects, APIs, messages
  qir/          the IR: src/types/ layouts, src/module/ units, vars, procs, src/inst/ the
                instruction set and literal encoding, src/text/ lexer, parser, printer,
                src/verify/ places, typing, flow, monitors, per-instruction checks,
                src/binary/ the versioned module format, src/bin/qirc.rs; tests/programs/
  codegen/      IR to x86_64 through Cranelift: src/abi.rs env record, signatures, static
                frames; src/rt.rs the runtime call table; src/lower/ driver, places, scalar
                and control-flow instructions, calls; src/output.rs code, relocations, maps;
                src/load.rs placing code and resolving relocations; tests/common/ a stand-in
                runtime
  mi/           the runtime: src/job.rs the job stand-in, src/act.rs loaded programs,
                activation groups and the call stack, src/space.rs fat pointers and spaces,
                src/heap.rs heaps, src/usrspc.rs mapped user spaces, src/msg.rs message
                queues, src/cond.rs conditions and RPG status codes, src/except.rs the
                handler search, function check, inquiry and cancel, src/io/ the IoSource
                and DataSource traits, MemData and the store-backed StoreIo, src/debug.rs STRDBG/
                breakpoints/steps/EVAL over the debug-translated variant, src/cee.rs CEEHDLR/
                CEERTX/CEESGL/CEENCOD/CEEDCOD/CEEMRCR as bound procedures, src/dump.rs job
                dumps, src/rtlib/ the call table's functions (core, decimal, string,
                convert, date, heap, msg, io, debug; mem.rs holds the unsafe views),
                src/exec.rs running one module; tests/ programs, activation, heap, messages,
                except, io, debug
  ile/          ILE objects: src/object/ *MODULE, *PGM/*SRVPGM and *BNDDIR payloads and the
                native-output codec; src/binder/ the binder, binder language, signatures;
                src/dsp/ DSPPGM, DSPSRVPGM, DSPMOD, DSPPGMREF, DSPBNDDIR text; src/store/
                CRTMOD/CRTPGM/CRTSRVPGM/UPDPGM/CRTBNDDIR against the store; src/spec.rs
  sqlcli/       the SQL call level interface: QSQCLI's exports over a Host, the C-linkage face,
                server mode in QSQSRVR prestart jobs (docs/SYSAPI.md §13)
  ldapclnt/     QGLDCLNT: IBM's LDAP C API as bound procedures over net/ldap's client (215 names,
                the refused ones LDAP_NOT_SUPPORTED); src/header/protos.txt drives QS/400's own
                QSYSINC/H(LDAP, LBER, LDAPSSL) and QRPGLESRC(LDAP) (lic/osobjects/shipped/qsysinc/)
  snmpmgr/      QTOMEAPI, the SNMP manager APIs, as bound procedures over net/snmp's client
                (api/, the keys from the service's key maker), QTOSSAPI refused; header.rs
                QS/400's own QSYSINC members (docs/SNMP.md §14, §15)
  sysapi/       system APIs as natives of QSYS and QLEAWI procedures: src/param.rs parameter
                and receiver conventions, ERRC0100/ERRC0200; src/provider.rs the Provider trait
                (objects, data queues and areas, user indexes, files, system values, commands,
                the clock) and MemProvider; src/msg.rs QMH*, src/usrspc.rs QUS user spaces and
                indexes, src/obj.rs QUSLOBJ/QUSROBJD/QLICOBJD/QLIRNMO and the QUSGEN list
                header, src/data.rs data queues and areas, src/job.rs QUSRJOBI/QUSLJOB/
                QWCRSVAL/QWCCVTDT/QWCRTVCA/QWCRTVTZ/QSZRTVPR/QLGCNVCS/QWCRNETA, src/db.rs
                QUSLMBR/QUSRMBRD/QUSLFLD/QUSLRCD/QDBRTVFD/QDBLDBR, src/misc.rs commands,
                security, commitment and spool stubs, src/cee.rs the rest of QLEAWI,
                src/picture.rs date pictures and the Lilian calendar; tests/apis.rs
  msgf/         message files: src/desc.rs descriptions and substitution, src/source.rs the
                TOML sources (msgs/*.toml embedded), src/payload.rs the *MSGF payload,
                src/store.rs CRTMSGF/ADDMSGD/CHGMSGD/RMVMSGD/MRGMSGF/RTVMSG/DSPMSGD and the
                first-IPL install; msgs/ qcpfmsg.toml, qceemsg.toml, qsqlmsg.toml
work/         work management: jobs, spooling, process messages
  wm/           work management: cmd.rs console command parameters, ctl.rs the job control
                channel (Start, ToJob, FromJob); src/job/ ids, types, statuses, attributes and
                the library list; joblog.rs; table.rs the active job table; pools.rs activity
                levels; stats.rs the /proc, cgroup and block parsers; wtr.rs; src/obj/ the
                objects' payloads (*JOBD, *CLS, *MSGQ, the reply list, *SBSD and its
                commands, *JOBQ, *JOBSCD, *OUTQ, *SPLF, *PRTF, *DEVD) and shipped.rs; spec.rs;
                src/opa/ the cleanup and backup options, the backup history, GO SAVE 20 to 23
                (docs/BACKUP.md; the service side lic/slic/src/cpp/opacmd.rs, the job's
                work/qsjob/src/panels/backup.rs)
  qsjob/        the job process: start.rs (control channel, hello, the role); src/console/
                QSVCJOB and every job's runtime (line dispatch, call, debug session, the job
                commands, job log, breaks); src/work/ the roles: monitor, batch (QCMD,
                QWCSTRUP), inter (Command Entry), sysjob, scheduler (QEJSCHED), writer
                (QSPWTR), spawn and cgroup
  spool/        spooling without the store: src/scs/ SCS encode and decode, printer.rs the line
                printer (spacing, skipping, overflow, FCFC), ddsprt.rs DDS printer formats,
                view.rs text, FCFC, *PRTCTL and hex views, pdf.rs the PDF writer
  perf/         Collection Services (docs/PERF.md): profile.rs categories and profiles,
                config.rs CFGPFRCOL, sample.rs an interval, mgtcol.rs the *MGTCOL payload,
                qapm.rs the QAPM* model files (dds/, IBM's V7R1M0 layout) and their records,
                adjust.rs QPFRADJ; the collector is lic/slic/src/stgsvc/perfcol.rs, the
                commands lic/slic/src/cpp/pfrcmd.rs
  acg/          job accounting (docs/WORKMGMT.md "Job accounting"): QACGLVL, the QACGJRN JB, DP
                and SP entries in IBM's QAJBACG/QAPTACG layouts (dds/), DSPJRN's *TYPE1
                outfile records; the service side is lic/slic/src/stgsvc/acg.rs
  print/        network printing: src/transform/ the host print transform (ascii, pcl and
                page for the LaserJet models, custom for *WSCST), wscst.rs the customizing
                object, pjl.rs, src/sink/ (raw 9100, ipp, lpr with control.rs, the IBM-to-IBM
                control lines), deliver.rs; tests/ fake servers and PCL goldens
  ipc/          process messages: src/wire/ the Wire codec and wire_struct!/wire_enum!,
                frame.rs length-prefixed frames, rpc.rs the rpc! macro, chan.rs Unix sockets
  stg/          storage service protocol: proto.rs the requests (rpc!), link.rs a job's link,
                src/remote/ the runtime's source traits answered by the service
  qap-proto/    QAP, the Quartz Access Protocol (docs/QAP.md), versions 1 to 6 frozen, 7 (Manage),
                8 (Develop, Jobs, Sql lists), 9 (Debug) to 13 (SqlFailure's place, ops/sqlfail.rs),
                14 (Snmp) and 15 (NetDiag) drafts: the envelope, services and operations, types,
                the sign-on secret
security/     users, authorities, auditing
  sec/          security: src/profile/ the *USRPRF payload, special authorities, the profile
                objects and indexes, the shipped profiles, groups and limits; src/password/
                Argon2id hashes, the QPWD* rules and the policy; src/auth/ bits, grants,
                authorization lists, the principal, the search, the cache and required.rs
                (required.toml); guard.rs the store's guard; src/audit/ kinds, layouts, the
                writer and QAUDENDACN; sysval.rs; level.rs; signon.rs; api.rs the APIs'
                questions; src/cmd/ the commands as library functions (usrprf, object,
                dltusrprf, audit); required.toml, exempt.toml; tests/
  pwdsub/       RFC 4777 password substitutes (DES and SHA), shared by TN5250E and the
                password store
  ntlm/         MD4, MD5, HMAC-MD5, RC4, the NT hash and NTLMv2 verification (the storage
                service signs NetServer users on with it; sec's password/nthash.rs seals the
                hash, its netsvr/ the sign-on, QMAXSIGN and the users disabled for NetServer)
command/      commands and CL
  cmd/          command definitions: src/token/ the tokenizer, src/def/ the model,
                src/source/ the definition compiler (rules.toml), src/payload/ the *CMD
                object, src/analyze/ the analyzer (bind, conv, dep, expr), src/block/ the
                parameter block, src/store/ CRTCMD/CHGCMD/CHGCMDDFT/CRTPRXCMD, src/prompt/
                the prompter (layout, session); tests/golden/ the prompt displays
  sys-cpps/     the shipped definitions (cmds/*.cmd), inventory.toml and src/inventory.rs
                (sites, stubs, bridge words, DIRECT/JOB_SITE/CL_STATEMENTS/UNSUPPORTED),
                src/install.rs, src/bridge.rs, denylist.txt; tests/ (defs, the harness
                tripwire, inventory, prompt goldens). The service's processing programs
                are lic/slic/src/cpp/ (direct.rs, clpgm.rs, dbcmd.rs, msgfcmd.rs,
                objcmd.rs, sysinfo.rs), the job's
                work/qsjob/src/command/ (jobsite.rs, natives.rs, prompt.rs)
  cl/           the CL compiler: lex.rs, parse/, sem.rs, lower/ (statements, expr, cmds),
                compile.rs the driver and listing, diag.rs the CPD07xx identifiers
ui/           the display interface
  tn5250/       TN5250E: src/telnet/ negotiation, src/ds/ the 5250 data stream (orders,
                attributes, fields), src/screen/ ScreenModel and its diffing, src/term/ the
                client terminal, record.rs; tests/fuzz.rs
  dspf/         display files: src/compile/ the DDS compiler, src/model/, src/payload/ the
                *FILE descriptors, src/rt/ the runtime (open, write, read, subfiles,
                windows), listing.rs, sys.rs and sys/ the shipped display files
  uim/          UIM: src/lex/, src/tags/, src/compile/ CRTPNLGRP, src/payload/, src/render/
                the renderer rules, src/engine/ the dialog engine behind a Terminal trait,
                shipped.rs; pnlgrp/ the system's panel groups; tests/ the panel goldens
  menus/        menus: src/payload/ *MENU, src/stack/ GO, src/generate/ and bin/genmenus
                (command menus from the inventories), sys/ task menus, pnlgrp/ generated
devtools/     developer tools, pure logic (drivers in work/qsjob/src/devtools/): seu/, pdm/,
              sda/, dfu/ (DFU and RLU), dbg/ (STRDBG screens), isql/ (STRSQL), sst/, edtf/ (EDTF,
              DSPF), qshterm/ (the QSH terminal session)
rpg/          ILE RPG (docs/RPG.md, PHASE9.md)
  specs/        the specification column layouts as data (specs/rpgle.toml), shared with SEU
  compdiag/     the diagnostics every compiler reports (Diagnostic, Where, Sink), kept on the
                job for QAP Develop.Compile; front.rs and msgtext.rs for the front-ends' analyze()
  extdesc/      externally described files for the RPG compiler, from db::file::describe
                (keys, null capability, aliases, level IDs), shared by slic and the kit
  front/        the front end: reader (/COPY, conditional compilation), lexer, parser, tree,
                RNF diagnostics
  compiler/     CRTRPGMOD, CRTBNDRPG, CRTSQLRPGI: declarations with IBM's layouts, files,
                control options, codegen/ to the IR, the listing
  rpg3/         RPG III: CVTRPGSRC (cvt, report) and CRTRPGPGM (crt) over the ILE compiler
                (docs/RPG3.md)
  qrpgrt/       the RPG runtime: `_QRNX_*` bound procedures (moves, strings, dates, arrays,
                exceptions, XML, SQL)
  sqlpre/       the SQL precompiler: EXEC SQL statements, host variables, its listing.
                The service side is lic/slic/src/cpp/rpg/
qsh/          Qshell and PASE (docs/QSH.md)
  qsh/          the language: syntax, expansion, the interpreter, builtins, sessions
  qsh-utils/    the utilities over qsh::sys::Sys (file, text, archive, net, proc, ibmi)
  qsh-job/      QSH in a job: the broker between the shell's threads and the job's runtime
  pase/         PASE: an IFS program in user, mount and PID namespaces under seccomp
ifs/          the integrated file system
  ifs/          src/errno/ IBM errno values and messages, src/path/ paths and folding,
                src/backend/ (MemBackend, LinuxBackend), src/meta/ the one metadata record
                (codec, RCLLNK), src/auth/ IFS authority and requirements, src/vfs/ mounts,
                devices, /QSYS.LIB, /QOPT; src/resolve/ the resolver and casefold index,
                src/lock/ share modes and byte ranges, src/text/, src/ops/ Ifs and every
                operation, src/save/, src/client/ the IfsClient trait (LocalIfs, Unavailable)
                and its wire codecs (caller.rs: calls as another user for the NFS jobs);
                src/remote/ a mount whose file system is elsewhere (RemoteFs, the cache, the
                queue and its worker threads, request tokens, mem.rs a remote in memory);
                tests/linux-xfs.sh runs the LinuxBackend tests as root
  xfsfmt/       a pure-Rust mkfs for the XFS v5 root, reflink by option (docs/IFS.md "Disk format")
  fhandle/      the kernel's file handles behind a safe API (handle_at, open_by): src/raw.rs
                the two system calls, the only unsafe; LinuxBackend opens file IDs by them
  qsyslib/      the IFS over the store, for the service: view.rs /QSYS.LIB (StoreQsys),
                env.rs profiles, UID/GID and authorization lists, audit.rs QAUDJRN entries,
                savf.rs, access.rs one transaction per call (MemAccess for tests)
  ifscmd/       the IFS commands over an IfsClient: src/cmds/ (dirs, links, auth, attr, udfs,
                admin), display.rs what the displays show, text.rs their text forms,
                src/stmf/ CPYTOSTMF/CPYFRMSTMF and the IMPF stream files, msg.rs IBM's messages
net/          TCP/IP: configuration, sockets, TLS, servers
  netlink/      the kernel's network layer: a netlink client, nftables, /proc/net and sysctl
                (the routing protocol number and the nft table's name are the caller's;
                QS/400's are tcpcfg's RTPROT_QS400 and NFT_TABLE)
  dhcp/         the DHCPv4 client of *IP4DHCP interfaces: messages, the lease state machine
                (renew, rebind, release); the service runs one per link (stgsvc/tcp/leases.rs)
  cmncfg/       communications objects: *LIND, controller and device names, line status
  tcpcfg/       TCP/IP configuration without the store or kernel: interfaces, routes, host
                table, CHGTCPA, the QUSRSYS files, apply.rs to the kernel, the CFGTCP panels
  sockets/      IBM's socket API over Linux: constants, layouts, errno, port rules, resolver
  tls/          rustls over graviola, QSSLPCL/QSSLCSL policy, the GSKit and SSL_ APIs
  certs/        the certificate store (DCM's equivalent): stores, CA, application IDs, over x509kit
  x509kit/      certificates without a store, neutral: crypto/ keys and KDFs, x509/ (CertInfo,
                build), pem.rs, pkcs12/, server.rs a key and a self-signed server certificate,
                bundle.rs a PEM chain and key (or PKCS#12) read and matched
  termlook/     the terminal's look, neutral (qsipart only; docs/ACCESSWEB.md "The look for a
                product outside QS/400"): src/look/ the console font and render.rs the cell rules
                and status row, src/file/ PNG, deflate, Print Screen's PDF, src/screen/ the
                neutral Screen, s5250.rs a 5250 screen, grid.rs a qsipart grid, src/exchange/ the
                script's messages and keys, script.rs and assets/term.js the page's script
  regfac/       the registration facility: exit points and programs (QUSRSYS/QUSEXRGOBJ)
  hostsvr/      the host server datastream codec (docs/HOSTSVR.md), traces
  hostserver/   the host servers' request loops over backend traits the job implements
                (work/qsjob/src/work/hostsvr/)
  drdar/        the DRDA application requester's SQL connections: CONNECT, SET CONNECTION,
                RELEASE, DISCONNECT, statements sent to the current server over ddm's client
  httpc/        an HTTP/1.1 client (http and https), neutral: the caller's Trust (roots, a pinned
                certificate), streamed and resumed downloads; the QSYS2.HTTP_* functions and the PTF client
  updcat/       the update catalog's reader, neutral: the signed catalog, products, PTFs, groups, a
                release's cumulative level (ptf/update and qs400-updated read through it)
  qsisvr/       a standalone system's QSI server (docs/QSID.md §12): QS/VS's limits before
                authentication, pairing, the families over a Host trait, the event log, pins and
                identity files; the job is work/qsjob/src/work/qsi/ (QSIDSRV), the service side
                lic/slic/src/stgsvc/qsi/ (the identity sealed, pins, the pairing password)
  ddm/          DDM and DRDA (docs/DDM.md): DSS, code points, FD:OCA, security, the
                application server and requester, *RDB directory, *DDMF
  qapd/         the QAP server's connections (docs/QAP.md) over a Host the job implements
  servers/      the TCP servers framework (docs/SERVERS.md): src/registry/ every server, its
                jobs, ports and readiness; src/framework/ the TcpServer hooks, the Env, the
                Framework and Starter (small.rs *NTP, *LPD); src/attrs/ CHGTELNA, CHGNTPA,
                CHGLPDA, CHGSMTPA and the HTTP admin ports over the server table's bag;
                listen.rs the accept loop; src/http/ the admin page. The job side is
                work/qsjob/src/command/tcpsvr.rs (netcmd.rs the CHG*A, SNDTCPSPLF/LPR and
                SNDSMTPEMM commands) and the roles work/qsjob/src/work/telnet.rs
                (QTVTELNET), httpadm.rs (ADMIN), ftp.rs (QTFTP00nnn), ntp.rs (QTOTNTP),
                lpd.rs (QTLPD00001)
  qsweb/        the web layer of a family of products, neutral (docs/WEB_STYLE.md): brand.rs the
                family the caller gives; src/http/ HTTP/1.1 over any stream, forms, multipart (whole
                or streamed), responses; session.rs sessions and CSRF; frame.rs the frame, sign-on
                and help (templates/); partials.rs; pages.rs; golden.rs; assets/qs400.css,
                assets/qsnav.js (in-place navigation, every product)
  httpd/        the HTTP server's instances: src/conf/ httpd.conf (parse, rules, edit, print),
                files.rs Files by IFS path, registry.rs /www/instances.json, instance.rs
  httpadmin/    HTTP Server Administration on 2001 (docs/HTTPADMIN.md): env.rs the traits it
                runs over, src/routes/ the pages, msgs.rs QZHBMSG, settings.rs, src/fixture/;
                tests/golden/ the approved pages, tests/golden.rs, tests/behavior.rs
  navigator/    Navigator for QS/400 on 2002/2005 (docs/NAVIGATOR.md): src/env/ System and one
                trait per area, src/routes/ by area, src/fixture/ the sample QSHQ400;
                tests/golden/ the approved pages, golden.rs, behavior.rs (crawler, PENDING)
  accessweb/    QS/400 Access for Web (QS00AFW) on 2003/2006 (docs/ACCESSWEB.md): src/env/ System,
                policies, preferences and one trait per area, src/routes/ by area (s5250, db,
                files, print, msgs, jobs, cmd, download, customize), src/s5250/ the look and
                screen (termlook's, re-exported), the desktop's .qsd/.qkm/.qsm formats, src/fixture/;
                tests/golden/ the approved pages; the live job is work/qsjob/src/work/httpafw/
  ntp/          SNTP: src/packet/ the header and timestamps, client.rs one exchange,
                adjust.rs MINADJ/ADJTHLD/MAXADJ, poll.rs a poll over RMTSYS, server.rs the
                answer and the UDP loop, clock.rs the Clock trait (MemClock for tests)
  lpd/          the line printer daemon: proto.rs RFC 1179 lines, session.rs a connection
                against a Spooler, convert.rs received jobs as spooled files (SCS, FCFC,
                *USERASCII, the QS/400 extension), status.rs the queue state; tests/ LPR
                from work/print over loopback
  mail/         mail out: addr.rs, encode.rs (base64, quoted-printable, RFC 2047, dates),
                mime.rs the SNDSMTPEMM message, smtp.rs the client (STARTTLS, AUTH);
                tests/ a fake smart host
  sshd/         the SSH server (docs/SSHD.md): src/wire/ SSH types, base64, PEM, DER;
                src/transport/ ident, KEXINIT, key exchange (ML-KEM hybrid, X25519,
                P-256), AES-GCM packets; src/keys/ public and private keys,
                authorized_keys, host keys; src/config/ sshd_config and the IBM i paths;
                src/auth/ Accounts, access rules, ssh-userauth; src/conn/ channels,
                windows, forwarding; src/session/ SessionHost, QshHost, the line
                discipline, FileTransfer; src/sftp/ v3 over IfsClient; src/scp/ legacy
                scp; server.rs Server (start, serve), daemon.rs Daemon; src/client/ a
                client for tests; tests/openssh.rs the real clients (ignored)
  nettools/     the network tools: icmp.rs echo packets, cmsg.rs recvmsg control data,
                ping.rs, route.rs (TRACEROUTE), netstat.rs the NETSTAT views, src/cmntrc/ the
                communications trace (trace and byte form, registry, frame.rs, report.rs the
                PRTCMNTRC listing), src/sys/ the Linux sockets (raw.rs the libc calls); the
                service's side lic/slic/src/stgsvc/tcp/netstat.rs, stgsvc/cmntrc.rs,
                cpp/cmntrc.rs; the job's work/qsjob/src/command/nettools.rs and
                panels/tcp/netstat.rs (QTOCNETS); src/dns/ the DNS engine (wire, client,
                resolve, tsig, update; dig, host and nslookup's text; run/ the commands' runs),
                src/trace/ TRCCNN's table, filter and listing, TRCTCPAPP's records, pcap; the
                commands are cpp/trccmd.rs and work/qsjob/src/command/dns.rs, the traces'
                service side stgsvc/nettrace.rs, the applications' records work/apptrc.rs
  netdiag/      Navigator's and QAP's network diagnostics (docs/NAVIGATOR.md): model.rs the
                runs, jobs.rs each run on a thread with caps and cancel, check.rs the forms,
                engines.rs ping, trace route and DNS over nettools, connect.rs the connection test
                (TLS through net/tls), api.rs Diag the page's calls, mem.rs a sample system, msg.rs
                TCP1D2x; the live side is work/qsjob/src/work/netdiag/ and work/httpnav/diag.rs
  ftp/          FTP (docs/FTP.md): src/session/ the server's session (login, dirs, xfer,
                listing, site, info), host.rs the Host trait, names.rs NAMEFMT 0/1,
                objects.rs and store.rs objects in a transfer's form, xlate.rs TYPE A/E/I/C,
                list.rs LISTFMT layouts, src/net/ (tcp, mem) the connections, server.rs,
                block.rs, src/client/ the FTP command's client, memhost.rs a Host in memory;
                tests/ sessions in memory and the client against the server over loopback
  smb-server/   rust-smb-server 0.10.0 (MIT), vendored and outside the workspace: the SMB2/3
                protocol, signing, encryption, leases, durable handles, srvsvc and spoolss;
                every QS/400 change is marked `QS/400:` and listed in QS400-PATCHES.md
                (logon verifier, any-user grant, one connection, guest, share modes, locks,
                minimum dialect, print shares, tree admission, leases and watches from outside)
  netserver/    NetServer (docs/NETSERVER.md) around the library: src/ifs/ the share backend
                over IfsClient (text.rs conversion, the lease and watch link), signon.rs the
                SignOn trait and verifier, src/print/ print shares, spoolss over the Printer,
                the print$ driver store, src/nbss/ port 139, route.rs the ClientGuid peek,
                server.rs NetServer (build, serve_one, release); the jobs are
                work/qsjob/src/work/netsvr/ (QZLSSERVER, QZLSFILE)
  xdrgen/       the XDR description compiler (RFC 4506 with RPC programs): lexer, parser,
                model, the Rust writer; a build dependency of net/nfs
  nfs/          NFS (docs/NFS.md): x/*.x the descriptions, src/types/ what build.rs makes of
                them, src/xdr/, src/rpc/ (messages, record marking, the dispatcher, the
                duplicate request cache, the client, back.rs the back channel), src/rpcb/ the
                binder and /etc/RPCBTAB, src/exports/ (/etc/exports, netgroups, EXPORTFS flags,
                MOUNT options), src/server/ (Vfs, IfsVfs over IfsClient, file handles, the
                gate, cred, text, run.rs the daemons' loops), src/mount/, src/v3/, src/nlm/,
                src/nsm/, src/v4/ (compound, attr/, state/ with stable.rs, cb, the pseudo-file
                system), src/registry/ the NFSv4 identity mapping, src/client/ a mounted
                export as an ifs::remote::RemoteFs (v3, v4/, nlm, restart), src/fuzzing/. The
                service side is lic/slic/src/stgsvc/nfs/ (export table, daemon registry,
                options, client.rs the factory, sql.rs) and cpp/nfscmd.rs; the jobs
                work/qsjob/src/work/nfs/ (QNFSRPCD, QNFSNFSD, QNFSMNTD, QNFSNLMD, QNFSNSMD,
                QNFSBIOD, QNFSRGYD) and command/nfs.rs; the APIs runtime/sysapi/src/nfs.rs
  netsvrcfg/    NetServer's configuration: attributes current and pending, shares, the
                QAZLSCFG/QAZLSSHR files (frozen at V1R2M0), the ZLSL/ZLSS and QS/400 QSL*
                formats, the 13 QZLS* APIs over bytes, the session table, an API client for
                Navigator and QAP; the service side is lic/slic/src/stgsvc/netsvr.rs and
                nslogon.rs (sign-on), the APIs runtime/sysapi/src/netsvr.rs
  ldap/         LDAPv3 (docs/DIRSRV.md §3): ber, msg (every operation), dn, filter, control,
                ext, ldif, url, schema descriptions, code (result codes), client/ (blocking; LDAPS,
                StartTLS, paging, sorting, referrals), fuzzing
  dirsrv/       the directory server (docs/DIRSRV.md): store/ the *DIRDB entry store (format
                frozen at V1R2M0), schema/ and schema/ files (qs.*), config/ (ibmslapd.conf,
                idsinstances.ldif, settings), ops/ the operations engine, acl/, pwd/ (schemes,
                policy), backend/ (btree, projected, config, schema, monitor, changelog),
                server/ the connection loop, publish/ (publish.conf, the publisher), admin/
                (DirAdmin for Navigator and QAP); the service side is lic/slic/src/stgsvc/dirsrv/
                (serve, instance, profiles, hooks, admin, publish) and cpp/dircmd.rs (CHGDIRSVRA),
                the jobs work/qsjob/src/work/dirsrv/ (instance, publish), the QSH tools
                qsh/qsh-utils/src/net/ldap/
  snmp/         SNMP (docs/SNMP.md), neutral but for QUARTZ_PEN: ber/, oid.rs, value.rs, pdu.rs,
                msg/ (v1, v2c, v3), usm/ (keys, authentication, privacy), vacm/, engine/, client/
                (a manager), mib/ the MIB tree over a Host, agent/ (dispatch, mibs/, trap/, sub/
                the subagent channel, udp.rs), config/ the model and QATOSCFG's records (frozen
                at V1R3M0), trapmgr/, admin/ (Navigator and QAP), fuzzing.rs; the service side
                is lic/slic/src/stgsvc/snmp/ (the configuration, keys sealed, log, admin, host)
                and cpp/snmpcmd.rs, the jobs work/qsjob/src/work/snmp/ (QTMSNMP, QSNMPSA,
                QTMSNMPTRP), *SNMP in net/servers, the QSH tools qsh/qsh-utils/src/net/snmp/
docs/         ABI.md, ACCESSWEB.md, ACCESSWEB_HANDOFF.md, ARCHITECTURE.md, BACKUP.md,
              BUILDKIT.md, CERTS.md, CL.md, CMD.md, CMD_OPEN_QUESTIONS.md, CONSOLE.md,
              CPP_AUDIT.md, DB_FORMAT.md, DB_OPEN_QUESTIONS.md, DDM.md, DECIMAL.md, DIRSRV.md,
              DIRSRV_GUIDE.md,
              DSPF.md, DST.md, FTP.md, HARDWARE_NOTES.md, HOSTSVR.md, HTTPADMIN.md,
              HTTPADMIN_HANDOFF.md, IFS.md, ILE.md, ILE_OPEN_QUESTIONS.md, INSTALL.md,
              LICPGM.md, MEDIA.md, MENUS.md, MSGF.md, NAVIGATOR.md,
              NAVIGATOR_HANDOFF.md, NETSERVER.md, NET_OPEN_QUESTIONS.md, NFS.md, PERF.md, PHASE0.md,
              PHASE1.md, PHASE10.md, PHASE11.md, PHASE12.md, PHASE2.md, PHASE3.md,
              PHASE4.md, PHASE5.md, PHASE6.md, PHASE7.md, PHASE8.md, PHASE9.md,
              PRINT.md, PTF.md, QAP.md, QIR.md, QSH.md, QSI.md, QSID.md, QUALIFIED_HARDWARE.md,
              RECOVERY.md, RELEASE_NOTES_V1R1M0.md, RELEASE_NOTES_V1R2M0.md,
              RELEASE_NOTES_V1R3M0.md, RPG.md, RPG3.md,
              RPG_OPEN_QUESTIONS.md, SAVE_FORMAT.md, SECURITY.md,
              SEC_OPEN_QUESTIONS.md, SERVERS.md, SERVICE.md, SNMP.md, SNMP_GUIDE.md, SQL.md, SSHD.md,
              STORAGE_SERVICE.md, STORE_FORMAT.md, SVC_OPEN_QUESTIONS.md, SYSAPI.md,
              TCPIP.md, TN5250.md, TOOLS.md, UIM.md, UI_OPEN_QUESTIONS.md,
              UPDATE_PROTOCOL.md, WEB_STYLE.md, WM_OPEN_QUESTIONS.md, WORKMGMT.md,
              releasing.md, images/
```

## Commands

Run from Linux (WSL Ubuntu on this machine). See `docs/PHASE0.md` for host setup.

```
cargo run -p build -- doctor      # host prerequisites table
cargo run -p build -- fetch       # kernel tarball, sha256, extract
cargo run -p build -- kernel
cargo run -p build -- userland
cargo run -p build -- initramfs
cargo run -p build -- uki
cargo run -p build -- disk
cargo run -p build -- manifest
cargo run -p build -- lp          # signed product loads from licpgm/products/ into target/images/lp/
cargo run -p build -- ptf ptf/fixes/QS00001.toml [--dev-signed]   # a signed PTF into target/images/ptf/ (docs/PTF.md section 8); without the keys only with --dev-signed
cargo run -p build -- ptf-catalog DIR [--hiper QSnnnnn] [--dev-signed]   # the update service's directory over DIR/ptf/*.savf
cargo run -p conformance -- --only 164   # a LIC PTF end to end: update service, slot B, back to A (own guest)
cargo test -p savfmt -p saverst   # the save stream and the save/restore engine
cargo test -p tape -p optical -p imgclg   # tape, optical, image catalogs
cargo test -p ptf -p prb          # PTFs, the problem log
cargo test -p hwrsrc              # the hardware resource table, trees, hotplug merge, protocol
cargo test -p hwqual -p guestagent   # QSHWQUAL's checks and report; the guest agent's protocol
cargo test -p qsipart -p guestagent -p console   # the partition service channel: protocol, qsid, the console port
cargo run -p conformance -- --only 195,196,197,198   # a partition of QS/VS: the service channel, the console port, panel 21, power down and halt
cargo run -p conformance -- --only 200   # a slow storage request: a command held 30 s and the IFS device 45 s by the fault point (dbgstall); no job loses the service
cargo test -p qsi -p qsisess -p qsitrust   # QSI: every family's message, the session in memory, TLS and pairing on loopback (wrong password, replay, relay)
cargo run -p build -- fuzz --target qsisess-frames --secs 60   # also qsisess-handshake, qsisess-streams
cargo run -p build -- all         # the whole pipeline (dev: service console on)
cargo run -p build -- all --release       # no qs400.svc=1 on the cmdline
cargo run -p build -- iso         # UEFI-bootable installation media (carries images/kc and images/ptf-baseline when built)
cargo run -p build -- kc          # the Knowledge Center (tools/kcbuild) into images/kc
cargo run -p build -- release [--dev-signed]   # release build, KC and PTF baseline on the media, target/release/VRM/ with SHA256SUMS(.sig); refuses without QS400_SIGNING_KEY and QS400_SB_KEY/CERT unless --dev-signed (docs/releasing.md)
cargo run -p build -- test        # the QEMU disk suite: 157 steps, about an hour on GitHub (83 hardware resources in a guest of its own)
cargo run -p conformance -- --only 71,75   # some steps only (the boot step always runs)
cargo run -p build -- test --media iso    # the media steps
cargo run -p build -- test --media iso --install   # automatic install, boot, interactive reinstall
cargo run -p build -- fixture     # the fixture product qsdemo built through buildkit from git dependencies at HEAD and booted, its own ESP label and A/B record (abrec) asserted, and its panel (framebuffer and serial), mirrored set through ublk (member removed, server restarted, rebuilt) and route (docs/BUILDKIT.md); the disk suite's last step
cargo test -p buildkit -p vrm     # the pipeline's library (no OS crate in its graph, no product named; the same for the crates an appliance takes beside it), release identity
cargo test -p protect -p store    # disk protection alone (sets as block devices) and under the store; store's tests/sets_bytes.rs compares the units' bytes with the digests of before the split
cargo test -p scrkit -p svcusers -p console   # the screen kit, the service tools user IDs, the console (ANSI display and keys; --no-default-features: without the 5250 session)
cargo test -p abrec -p licpart    # the A/B record for any product; QS/400's LIC record over it, byte for byte as before (tests/bytes.rs)
cargo run -p build -- deny        # cargo-deny + links/cc lockfile check
cargo run -p build -- notices [--check]   # NOTICES.txt from Cargo.lock (fails on a license outside deny.toml)
cargo run -p kcbuild -- notes [--update]  # the release notes' SQL refusals and marker inventory, generated from the tree
ci/version.sh [release|check [TAG]|notes|prepare X.Y.Z]   # VERSION, the release and CHANGELOG.md (docs/releasing.md)
gh workflow run qemu.yml --ref BRANCH -f suite=disk -f only=153,154   # chosen QEMU steps on GitHub's runners
gh workflow run release-check.yml --ref main   # a release built from scratch on GitHub; its SHA256SUMS
cargo run -p fmtcheck [-- update] # the format freeze; update only after a version bump
cargo run -p build -- fuzz [--target NAME] [--secs N] [--jobs N]   # every fuzz target, instrumented (3 min each, 6 at once); smbconn and smbmsg the SMB pre-authentication surface, hostsvr-rmtcmd the program call parameters
cargo run -p build -- soak [--secs N]   # an hour of load under QEMU; leaks, new SRCs, orphaned jobs fail it
cargo clippy --workspace --all-targets    # must be warning-free
cargo clippy -p slic -p console --all-targets --target x86_64-unknown-linux-musl
QS400_QEMU=1 cargo test -p conformance    # the suite as a cargo test
cargo run -p qdecimal --bin qdfuzz -- kit tools/conformance/oracle/qdecimal   # regenerate the oracle kit
cargo test -p conformance --test db_kit   # QSTEST in memory; outputs under target/conformance-db/ours/
QS400_UPDATE_ORACLE=1 cargo test -p conformance --test db_kit   # regenerate RLATEST.RPGLE and QRESULTS.SQL
cargo test --release -p conformance --test db_bench -- --ignored --nocapture   # dbbench in memory
cargo run -p qir --bin qirc -- asm|dis|check|fmt FILE   # IR assembler, disassembler, verifier
cargo test -p conformance --test qir_kit   # the IR kit in memory; outputs under target/conformance-qir/ours/
QS400_UPDATE_QIR=1 cargo test -p conformance --test qir_kit   # rewrite conformance/qir/expected/
cargo test --release -p conformance --test callbench -- --ignored --nocapture   # a million calls, timed
cargo test -p conformance --test cl_kit    # the CL corpus in memory; QS400_UPDATE_CL=1 rewrites expected/
cargo test -p conformance --test oss_net   # HTTPAPI built and its examples run against a loopback HTTP server (Linux); QS400_UPDATE_OSS=1
cargo test -p conformance --test cmd_kit   # the analyzer kit; QS400_UPDATE_CMD=1 rewrites expected.txt
cargo test -p sys-cpps                     # definitions, harness tripwire, inventory, prompt goldens
cargo test --release -p conformance --test cmd_bench -- --ignored --nocapture   # analyzer, prompter, CL benches
cargo run -p conformance -- --load 200    # 200 TN5250 sessions under QEMU, timings to PHASE8.md
cargo run -p tn5250-driver -- run --target pub400 [--golden DIR --update] SCRIPT.tn   # oracle captures
cargo run -p menus --bin genmenus         # regenerate the command menus in ui/menus/pnlgrp/
cargo test -p uim -p dspf -p menus        # panel, display-file and menu goldens
cargo test -p seu -p pdm -p sda -p dfu -p dbg -p isql -p sst -p edtf   # the developer tools' screens
cargo test -p ifs                         # the IFS over MemBackend
cargo test -p nettools                    # PING, TRACEROUTE, NETSTAT rows, the communications trace
cargo test -p ifscmd                      # the IFS commands and CPYTOSTMF/CPYFRMSTMF over MemBackend
cargo test -p qsyslib -p stg              # /QSYS.LIB over a store; the IFS over the link
cargo test -p perf                        # Collection Services; tests/ffd.rs diffs the QAPM* files with the primary's DSPFFD
cargo test -p print                       # the host print transform, PCL goldens, fake printer servers
cargo test -p ftp                         # FTP sessions in memory, the client against the server over loopback
cargo test -p tape -p optical -p imgclg -p medio   # tape, optical, image catalogs, saves on media
cargo test --release -p saverst --test media_bench -- --ignored --nocapture   # save/restore MiB/s to virtual tape and optical
cargo test -p conformance --test ftp_replay   # the 192 recorded pub400 FTP sessions; report in target/conformance-ftp/
cargo test -p servers                     # the servers framework, CHGTELNA, the HTTP admin listener over loopback
cargo test -p qsweb -p httpd -p httpadmin # web layer, httpd.conf, the admin pages against tests/golden/
cargo test -p x509kit -p certs            # certificates without the store; the store over them
cargo test -p termlook -p srcdata         # the terminal's look, its exchange and script; the reference codes
cargo test -p accessweb --test console_look   # the sign-on from a 5250 session and from console frames, one picture; QSMC_IMG_DIR + QSMC_USER also check QS/MC's pictures
cargo run -p httpadmin --bin httpadmin-demo [PORT]   # the admin over the fixture (QSECOFR / QS400)
cargo test -p navigator                   # Navigator's pages against tests/golden/, the crawler
cargo run -p navigator --bin navigator-demo [PORT]   # Navigator over the fixture (QSECOFR / QS400)
cargo test -p ntp -p lpd -p mail          # SNTP, the LPD with LPR over loopback, MIME and SMTP against a fake host
cargo test -p sys-cpps --test smallsvr    # CHGNTPA, CHGLPDA, CHGSMTPA, SNDTCPSPLF, LPR against the oracle
cargo test -p sshd                        # the SSH server end to end in memory
cargo test -p netserver -p netsvrcfg -p ntlm   # NetServer: shares over a MemBackend IFS, two jobs, leases, print; config, APIs; NTLM
(cd net/smb-server && cargo test)         # the vendored SMB library and its QS/400 patches (tests/qs400_*.rs); own target dir
cargo test --manifest-path tools/smbtest/Cargo.toml   # the test client against the library on loopback; --test interop -- --ignored for smbclient/cifs
cargo run -p conformance -- --only 166,167,168,169,170,171   # NetServer under QEMU: start, every smbtest scenario, the 1 GB copy, APIs and SQL, smbprobe (leases, locks, print), Samba's smbclient and kernel CIFS mounts (skipped without smbclient)
cargo test -p xdrgen -p nfs -p fhandle     # NFS: the XDR compiler, RPC, the binder, the servers over an IFS in memory, the client against them on loopback
cargo test -p ifs --test remote_mount --test remote_ops --test remote_fail --test remote_cache --test remote_data   # remote mounts over a remote in memory
cargo test --manifest-path tools/nfstest/Cargo.toml   # the independent NFS client against the server on loopback; --test interop -- --ignored for a Linux nfsd and the kernel client
cargo test -p ldap -p dirsrv -p ldapclnt   # LDAP: the protocol and client, the directory server over a store in memory (store, schema, ops, ACLs, policy, publishing, the connection loop), QGLDCLNT (IR and RPG programs)
cargo test --manifest-path tools/ldaptest/Cargo.toml   # the independent LDAP test client; `cargo run --manifest-path tools/ldaptest/Cargo.toml -- oracle` records the primary's anonymous answers
cargo test -p sys-cpps --test nfs_prompts  # the NFS command prompts against the primary's screens
cargo clippy -p slic -p qsjob --all-targets --target x86_64-unknown-linux-musl   # also runs on Windows with the musl target installed (lint only)
cargo run -p conformance -- --only 51,53,172   # telnet sign-on and recovery, named display sessions (DEVNAME, QMAXSGNACN vary-off, VRYCFG)
cargo run -p conformance -- --only 173,174,175,176,177,178,185   # NFS on the main guest: STRNFSSVR, nfstest v3/4.0/4.1 and bench (1 GiB) from the host, a Linux export (QS400_NFS_LINUX, else skipped), UNMOUNT *ALL and ENDNFSSVR, a v3 handle across a restart and an IPL
cargo run -p conformance -- --only 179,180,181,182,183,184   # NFS between two guests on a private link: v3, v4 and /QSYS.LIB, locks both ways, crash and reclaim, soft and intr, 1 GiB copies (QS400_NFS_COPY_MIB)
cargo run -p conformance -- --only 193,186,187,188,189,190,191,192,199   # the directory server: QSSECCHK on the shipped instance, STRTCPSVR *DIRSRV, ldaptest from the host (diffed with the primary), projected binds, TLS and EXTERNAL, the QSH tools and QGLDCLNT (a host-table name), publishing, persistence, Navigator's and QAP's directory pages; 194 the bench (QS400_DIRSRV_BENCH_ENTRIES)
cargo test -p snmp -p snmpmgr             # SNMP: BER, USM, VACM, the agent and its MIBs in memory, the trap manager; QTOMEAPI
cargo test --manifest-path tools/snmptest/Cargo.toml   # the independent SNMP test manager against the agent in process; --test interop -- --ignored for Net-SNMP
cargo run -p conformance -- --only 211,212,213,214,215,216,217,218   # SNMP under QEMU: start, snmptest's suites, a SET kept, traps and the trap manager (host UDP 162), QTOMEAPI and QSH, Navigator and QAP, ports and end, the bench (docs/SNMP.md §17)
cargo run -p conformance -- --only 219   # statement and INSTEAD OF triggers in a guest
cargo run -p conformance -- --only 220   # the shipped QSECOFR password on every network path: refused or a forced change (docs/SECURITY.md §12.8)
ci/smb-upstream.sh                        # fails when crates.io has an smb-server newer than QS400-PATCHES.md's "Compared through" (weekly smb-upstream.yml)
QS400_RELEASE=V1R2M0 QS400_OLD_ISO=<V1R1M0 dev ISO> cargo run -p conformance -- --media iso --install --only 10   # the slip install from V1R1M0 (docs/INSTALL.md §4 builds the old media)
cargo test -p licpgm -p lpstore -p lpbuild -p osobjects   # products, payloads, APIs, keys; the store; build lp
cargo test -p uim --test licpgm_panels    # GO LICPGM panels; QS400_UPDATE_GOLDEN=1 rewrites tests/golden/licpgm/
cargo test -p sshd --test openssh -- --ignored   # real ssh/sftp/scp against the daemon
wsl -d Ubuntu -u root -- bash ifs/ifs/tests/linux-xfs.sh   # LinuxBackend over an xfs loop image
```

Lint the Linux-only crates for the musl target too: their real code is
`cfg(target_os = "linux")` and the host build only sees stubs.

A line at the service console is a CL command string run through the
analyzer (`crtlib LIB(X) TEXT('made')`, `?crtpf`); the dev words below are
reached with the `svc.` prefix only (`svc.obj ls QGPL`, `svc.xfer put`).
Service console (serial, dev builds): `help`, `srcs [table]`, `hist`, `hw`,
`lic`, `sysval NAME [VALUE]`, `mode manual|normal`, `screen`, `pwrdwn
[restart]`, `release`, `qshwqual [usb]` (QSHWQUAL); store: `asp`, `lib ls`, `obj ls|crt|dlt|rnm|mov|dsp|bench|fill|verify`,
`dtaara get|set`, `dtaq snd|rcv`, `usrspc rd|wr`, `rclstg [*CHECK]`, `chkstg`,
`txn stats`, `ifs` (the IFS mount at /run/qs400/ifs, capacity, free space),
`sysdump [take|list|show N|delete N|copy N TO]` (system dumps), `liclog [MAJOR]` (the LIC log),
`unit add|rmv`, `mirror start|stop|suspend|resume|replace|status`,
`key NAME`, `type TEXT` (`QTEMP/NAME` addresses the temporary ASP); database:
`xfer put|get|ls|rm` (named line buffers pushed over serial), `crtpf`, `crtlf`,
`dltf`, `addpfm`, `rmvm`, `clrpfm`, `rgzpfm`, `cpyf`, `cpytoimpf`, `cpyfrmimpf`,
`inzpfm`, `chgpf` (SRCFILE), `dspfd`, `dspffd`, `dsppfm`, `dspdbr`, `srcput`, `srcget`, `crtjrnrcv`, `crtjrn`,
`chgjrn`, `dltjrn`, `dltjrnrcv`, `dspjrnrcva`, `strjrnpf`, `endjrnpf`, `dspjrn`,
`apyjrnchg`, `rmvjrnchg`, `strcmtctl`, `commit`, `rollbck`, `endcmtctl`, `ovrdbf`,
`dltovr`, `ovrmsgf`, `opnqryf`, `clof`, `sql` (line mode, `;` ends a statement, `quit` leaves), `sqlrun NAME`
(RUNSQLSTM over an xfer buffer), `naming`, `curlib`, `rla [NAME]` (scripted RLA
with expected status codes), `dbbench N`; ILE: `qir asm|check|dis`, `crtpgm`,
`crtsrvpgm`, `updpgm`, `crtbnddir`, `addbnddire`, `call LIB/PGM [parms]`, `dsppgm`,
`dspsrvpgm`, `dspmod`, `dsppgmref`, `dspbnddir`, `dspactgrp`, `rclactgrp`,
`dspcallstk`, `dspmsgq`, `rpy`, `dmp`, `wrkmsgd`, `dspmsgd`, `strdbg`, `addbkp`,
`rmvbkp`, `dspbkp`, `enddbg` (at a stop: `step`, `go`, `eval`, `dspvar`); work
management: `wrkactjob [VIEW(1|2|3)]`, `wrkjob`, `dspjob`, `chgjob`, `dspjoblog`,
`crtjobd`/`chgjobd`/`dspjobd`, `crtcls`/`dspcls`, `dsplibl`, `chglibl`, `addlible`,
`rmvlible`, `chgcurlib`, `sndmsg`, `sndbrkmsg`, `sndrpymsg`, `dspmsg`, `rcvmsg`,
`crtmsgq`, `chgmsgq`, `dsplog`, `wrkrpyle`, `addrpyle`, `rmvrpyle`, `crtsbsd`,
`dspsbsd`, `addrtge`, `addaje`, `addjobqe`, `chgjobqe`, `strsbs`, `endsbs`, `wrksbs`,
`wrksbsjob`, `wrkshrpool`, `chgshrpool`, `sbmjob`, `wrkjobq`, `crtjobq`, `hldjobq`,
`rlsjobq`, `clrjobq`, `hldjob`, `rlsjob`, `endjob`, `dlyjob`, `chgjobq`, `addjobscde`,
`chgjobscde`, `rmvjobscde`, `hldjobscde`, `rlsjobscde`, `wrkjobscde`, `crtoutq`,
`chgoutq`, `dltoutq`, `hldoutq`, `rlsoutq`, `clroutq`, `wrkoutq`, `wrkoutqd`,
`wrksplf`, `wrksplfa`, `dspsplf`, `cpysplf`, `chgsplfa`, `hldsplf`, `rlssplf`,
`dltsplf`, `crtprtf`, `chgprtf`, `ovrprtf`, `strprtwtr`, `endwtr`, `hldwtr`,
`rlswtr`, `chgwtr`, `wrkwtr`, `prtcapture list|get|clear`, `wrksyssts`, `wrkdsksts`,
`wrksysact`, `wmstats`, `pwrdwnsys`, `endsys`; security: `whoami`, `crtusrprf`,
`chgusrprf`, `dltusrprf`, `dspusrprf`, `wrkusrprf`, `dspautusr`, `anzdftpwd`,
`grtobjaut`, `rvkobjaut`, `dspobjaut`, `edtobjaut`, `chgobjown`, `chgobjpgp`, `chkobj`,
`grtusraut`, `wrkobjown`, `crtautl`, `addautle`, `chgautle`, `rmvautle`, `dspautl`,
`dspautlobj`, `chgsecaud`, `dspsecaud`, `chgobjaud`, `chgusraud`, `dspaudjrne`,
`cpyaudjrne`, `prtadpobj`, `prtusrobj`, `prtpvtaut`, `prtpubaut`, `prtsysseca`,
`prtjobdaut`, `prtsbsdaut`, `prtqaut`, `prtusrprf`, `anzprfact`; IFS: `ifs` (the mount),
`ifs ls [PATH]|cat PATH|put PATH TEXT|mkdir PATH|rm PATH|stat PATH|df [PATH]` (through the
service's Ifs as the line's job); and `dbgkill JOB()` (slic's debug hook:
SIGKILL a job; `*STG` the storage service, `*QSID` the partition service
channel's daemon, `*QSIDHLD` it until the next IPL). Parameters are IBM-style `KEYWORD(value)`. Boot parameters: `qs400.slot=A|B`, `qs400.mode=normal|manual`,
`qs400.svc=1`, `qs400.ipl=D`, `qs400.media=iso`, `qs400.pace=MS` (each IPL code and
install step stays up this long; 400 by default, 0 for none).

`QS400_JOBS=N` caps the kernel build's `make -j` (default: every core). `QS400_TARGET_DIR` relocates `target/` (use an ext4 path when the repo is on
`/mnt/c`; drvfs is far too slow for a kernel build). `-v` streams tool output;
otherwise logs go to `target/logs/`.

Two checkouts (worktrees) must not share a `QS400_TARGET_DIR` or a
`CARGO_TARGET_DIR` as they are: cargo names a workspace crate by its path
from the workspace root and judges freshness by file times, so a build
links the other checkout's artifacts without a word (the userland's cargo
target is inside `QS400_TARGET_DIR`). Give each checkout its own, or, when
disk is short, build one at a time and touch the checkout's tracked files
first (`git ls-files -z | xargs -0 touch -c`).

## Conventions

- Edition 2024, toolchain pinned in `rust-toolchain.toml`.
- Workspace lints: `unsafe_op_in_unsafe_fn = deny`, clippy `pedantic` warn,
  `missing_docs` warn. Clippy must stay clean.
- Every `unsafe` block has a `// SAFETY:` comment. `unsafe` lives only in
  `lic/slic/src/platform/sys.rs` (signals), `lic/slic/src/platform/rtc.rs` (one
  ioctl), `lic/console/src/fb/raw.rs` (framebuffer ioctls),
  `lic/console/src/keyboard/raw.rs` (`EVIOCGABS`, a tablet's axes),
  `lic/slic/src/platform/blk.rs` (BLKRRPART), `lic/blockdev/src/aligned.rs`
  (aligned buffer views), `lic/blockdev/src/linux.rs` (BLKDISCARD),
  `runtime/mi/src/rtlib/mem.rs` (the storage and job behind a runtime call),
  `runtime/mi/src/act.rs` (calling into generated code: entries and handlers),
  `work/qsjob/src/platform/stack.rs` (the stack guard's signal handler),
  `lic/ublk/src/sys.rs` (the `io_uring` rings and the ublk descriptors mapped
  from the kernel, xfs's grow ioctl),
  `net/nettools/src/sys/raw.rs` (`setsockopt`, `recvmsg` with control data,
  `AF_PACKET`, the guest agent's `AF_VSOCK` listener), `media/tape/src/st/raw.rs` (the `st` and `sg` ioctls),
  `work/qsjob/src/platform/clock.rs` (`adjtimex`, which musl's libc binding lacks) and
  `lic/slic/src/stgsvc/fiber.rs` (the running statement's yielder, on its own stack),
  `ifs/fhandle/src/raw.rs` (`name_to_handle_at` and `open_by_handle_at`
  through `libc::syscall`, the IFS opening an object by its xfs handle),
  `qsh/pase/src/platform.rs` (fork, unshare, the ID maps, pivot_root and exec of a PASE
  program) and `tools/fuzz/src/cov.rs` (the fuzzer reading LLVM's coverage counters; host
  tool only). Tests that call generated code (`runtime/codegen/tests/`,
  `runtime/mi/tests/heap.rs`) use it too, each block with its `SAFETY` line.
  The vendored `net/smb-server` keeps upstream's `unsafe`; built as QS/400
  builds it (no `localfs`, no `discovery`) only `host_name` in its
  `src/builder.rs` (`gethostname`) is compiled.
- Errors: `thiserror` enums in libraries, `anyhow` only in binaries.
- Logs: `tracing`.
- Small documented modules, one responsibility each. Private modules in
  binaries, `pub` only where a sibling needs it.
- Downloaded sources live under `target/src/` and are untrusted. Nothing is
  executed from there except the kernel's own `make` and `merge_config.sh`,
  always invoked with explicit paths.
- SRC codes live in one table, `lic/srcdata` (`slic`'s `src.rs` re-exports
  it); see docs/PHASE1.md.
- Every string a user sees is Quartz-written; never reproduce IBM message
  or help text. IBM names (system values, SRC families, screen geometry,
  DST menu titles and option numbers) are the compatibility interface.
- Every DST and installer screen has a golden file under
  `tools/conformance/golden/`; `QS400_UPDATE_GOLDEN=1 cargo test -p svctools`
  rewrites them after a deliberate change.
- IPL state (slots, history, keylock, the IPL subset of the system
  values) stays in `licpart`; everything else persists in the object
  store.
- On-disk store structures are specified in `docs/STORE_FORMAT.md` before
  they are coded; `storage/store/tests/spec.rs` compares the code's `Layout`s with
  the spec tables, so both change together. `docs/DB_FORMAT.md` and
  `database/db/tests/spec.rs` do the same for the database layouts.
- Oracle credentials live only in `tools/conformance/oracle/.env`
  (gitignored); tools read them from the environment, probe scripts
  write the account as `{user}`, and `phase8_hygiene` fails on any
  value of it (in any case) in the tree.
- Framebuffer writes: one `pwrite` per frame spanning every line, then
  `fsync`. Partial-line writes lose damage at line ends and `mmap` never
  flushes under simpledrm's fbdev emulation (see docs/PHASE1.md).
