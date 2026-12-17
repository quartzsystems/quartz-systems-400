# TCP/IP

QS/400 uses the Linux kernel's TCP/IP stack. Everything that configures
it, reads its state and serves on it is Quartz Rust. This document
starts with the layer next to the kernel; the configuration objects,
commands and servers built on it are described in later sections as
they land.

## Kernel interfaces

The `netlink` crate (`net/netlink`) is the only code that talks to the
kernel about networking. It is a netlink client written from scratch:
a codec (`codec`: `nlmsghdr`, family headers, 4-byte aligned
attributes, nesting) and one client per bus. No netlink crate is used;
the only dependency beyond `thiserror` is `rustix` for the socket calls,
so the crate itself has no `unsafe`. Off Linux the socket cannot be
opened (`Error::Unsupported`); the codec, the `/proc` parsers and the
sysctl mapping work everywhere, and their tests run on the build host.

| Bus | Client | What QS/400 uses it for |
| --- | --- | --- |
| `NETLINK_ROUTE` | `route::Rtnl` | links (list, get, up/down, MTU, MAC), bonds with mode and slaves, 802.1Q VLANs, addresses v4/v6 with flags and lifetimes, routes v4/v6 with gateway, metric, table, MTU and TOS, the neighbor cache |
| `NETLINK_ROUTE`, group `RTNLGRP_LINK` | `route::LinkEvents` | link added/removed, up/down and carrier changes, for line status and recovery |
| `NETLINK_SOCK_DIAG` | `diag::Diag` | TCP and UDP sockets v4/v6 with addresses, state, uid, inode and `tcp_info` counters (NETSTAT); `SOCK_DESTROY` to end a connection |
| `NETLINK_NETFILTER` | `nft::Nft` | the `qs400` nftables table that backs port restrictions |

Two more readers sit beside them: `procnet` parses
`/proc/net/{tcp,tcp6,udp,udp6}` and maps socket inodes to the process
holding them through `/proc/<pid>/fd` (NETSTAT shows the owning job of
a connection), and `sysctl` reads and writes `/proc/sys/net` with the
`CHGTCPA` mappings below.

### Conventions

- Requests carry increasing sequence numbers and wait for their own
  reply; a request socket times out after 10 seconds.
- Errors from the kernel come back as `Error::Kernel(errno)`;
  `is_exists`, `is_not_found` and `is_not_supported` cover the cases
  callers branch on.
- Routes QS/400 adds carry protocol `RTPROT_QS400` (81) so they can be
  told from kernel, boot and router-advertisement routes. The number
  and the nftables table's name (`qs400`) are QS/400's, in
  `tcpcfg::net::kernel`; `netlink` takes both from its caller.
- A route without a gateway but with an interface is installed
  link-scoped. Tables above 255 go in `RTA_TABLE`.
- Bonds are created with `IFLA_INFO_KIND bond`; slaves are taken down,
  enslaved through `IFLA_MASTER` and brought back up. VLANs are
  `IFLA_INFO_KIND vlan` with `IFLA_VLAN_ID` and protocol 802.1Q on a
  parent link. Virtual IP interfaces are `dummy` links.
- `SOCK_DESTROY` needs `CONFIG_INET_DIAG_DESTROY`, which the QS/400
  kernel has. Kernels without it answer `EOPNOTSUPP`
  (`is_not_supported`), and NETSTAT option 4 then reports that the
  connection cannot be ended.

### Port restriction backstop

`ADDTCPPORT` restrictions are enforced in the sockets API: every
`bind()` by a QS/400 job is checked against them. A socket that does not
come through the API (a PASE program, a direct system call) would not
be checked, so nftables drops inbound traffic to restricted ports
unless the receiving socket was bound through the API.

The API marks every socket it binds with `SO_MARK` = `0x5153xxxx`
(`nft::SOCKET_MARK`, "QS" in the high half; the low 16 bits are free).
QS/400 owns one table and chain:

```
table inet qs400 {
    chain input {
        type filter hook input priority filter; policy accept;
        meta l4proto tcp th dport 8000-8100 socket mark & 0xffff0000 != 0x51530000 counter drop comment "qs400 tcp 8000-8100"
    }
}
```

One rule per restriction (`nft::PortRule`: protocol and port range),
identified by its comment so it can be found and removed. Changes go in
one nftables batch, so the table, chain and rule appear together or not
at all.

The match is `socket mark`, not `meta mark`: `SO_MARK` marks the
packets a socket sends, while an inbound packet's own mark is 0. The
`socket` expression looks up the socket the packet will be delivered
to and reads that socket's mark; connections a listener accepts inherit
its mark. When no socket would receive the packet the rule stops
without matching and the kernel answers as it does for any closed port.
This needs `CONFIG_NFT_SOCKET`; the WSL kernel lacks it, which is why
the nftables test proves the drop under QEMU on the QS/400 kernel.

Built in, bonding and dummy each create one device at boot (`bond0`,
`dummy0`; the baked command line cannot set `max_bonds` or
`numdummies` to 0). TCP/IP configuration either uses them or deletes
them at `STRTCP`.

Setting `SO_MARK` needs `CAP_NET_ADMIN`, so the sockets layer sets it
where that capability is held (the storage service or the job before it
drops privileges).

### CHGTCPA and sysctls

`sysctl::CHGTCPA` lists the attributes with a kernel equivalent; the
rest are stored by TCP/IP configuration only.

| CHGTCPA | Path under `/proc/sys/net` | Conversion |
| --- | --- | --- |
| `TCPKEEPALV` | `ipv4/tcp_keepalive_time` | minutes to seconds |
| `TCPURGPTR` | `ipv4/tcp_stdurg` | `*BSD` 0, `*RFC` 1 |
| `TCPRCVBUF` | `ipv4/tcp_rmem` | middle (default) value |
| `TCPSNDBUF` | `ipv4/tcp_wmem` | middle (default) value |
| `TCPR1CNT` | `ipv4/tcp_retries1` | same |
| `TCPR2CNT` | `ipv4/tcp_retries2` | same |
| `TCPCLOTIMO` | `ipv4/tcp_fin_timeout` | same (seconds) |
| `IPDTGFWD` | `ipv4/ip_forward`, `ipv6/conf/all/forwarding` | `*YES` 1 |
| `IPSRCRTG` | `ipv4/conf/all/accept_source_route` | `*YES` 1 |
| `IPRSBTIMO` | `ipv4/ipfrag_time`, `ipv6/ip6frag_time` | same (seconds) |
| `IPTTL` | `ipv4/ip_default_ttl`, `ipv6/conf/default/hop_limit` | same |
| `ARPTIMO` | `ipv4/neigh/default/gc_stale_time` | minutes to seconds |
| `ECN` | `ipv4/tcp_ecn` | `*YES` 1 |

### Kernel options

The fragment (`kernel/config/qs400.config`) has, and `build kernel`
verifies: `INET_DIAG`, `INET_TCP_DIAG`, `INET_UDP_DIAG`,
`INET_DIAG_DESTROY`, `PACKET` (communications trace), `BONDING`,
`VLAN_8021Q`, `DUMMY`, `NETFILTER`, `NF_TABLES`, `NF_TABLES_INET`,
`NF_TABLES_IPV4`, `NF_TABLES_IPV6`, `NFT_SOCKET`, `TLS` with
`CRYPTO_AES`, `CRYPTO_GCM`, `CRYPTO_CHACHA20POLY1305` (and AES-NI),
`NET_SCHED` with only the default FIFO qdisc (the defconfig's
classifiers and actions are turned off), and the NIC drivers `E1000`,
`E1000E`, `IGB`, `IXGBE`, `I40E`, `ICE`, `MLX5_CORE`, `MLX5_CORE_EN`
next to `VIRTIO_NET`. In Kconfig the TCP and UDP diag options are
spelled `INET_TCP_DIAG` and `INET_UDP_DIAG`. These additions grew the
bzImage (no initramfs) from 14,238,720 to 15,897,600 bytes (+1.66 MB, +11.7%).

### Tests

- Codec and parser tests run anywhere: byte-level builder checks, and
  replies captured from the kernel under `net/netlink/tests/fixtures/`
  (a bond, a VLAN, addresses, routes, an `EEXIST` error, `inet_diag`
  with `tcp_info`, `/proc/net/tcp{,6}`, the nftables rule dump).
- `net/netlink/tests/netns.sh` runs the live tests as root in a fresh
  network namespace: dummy links, a bond with two slaves, a VLAN on it,
  addresses, routes, link events with carrier, a listener found through
  `inet_diag` with its inode and pid, and the nftables backstop.
  `netns.sh capture` rewrites the fixtures.
- The same tests ran under QEMU on the QS/400 kernel (KVM, a static
  musl build of the test binaries as `/init`'s children): all pass,
  including the nftables drop and `SOCK_DESTROY`.
- On a kernel without `NFT_SOCKET` or `INET_DIAG_DESTROY` the live tests
  say so and skip those parts; with `QS400_OWN_KERNEL=1` (the QS/400
  kernel under QEMU) they must pass.

## Configuration

The `tcpcfg` crate (`net/tcpcfg`) is TCP/IP configuration without the
store or the kernel: the model and the commands' rules (`model`), the
`QUSRSYS` files and their record codecs (`files`), the run-time state
(`state`), the engine that applies a configuration (`apply`) over a
small trait of kernel operations (`net::NetOps`), the panels' data
(`panel`) and what the sockets layer reads (`resolver`). The storage
service holds the configuration and the state
(`lic/slic/src/stgsvc/tcp`); jobs reach them through the `tcp` request
(tag 690, `stg::tcp`).

### The files

The storage service creates the files in `QUSRSYS` when they are
missing, each with a new system's records: the loopback interface
(`127.0.0.1`, `*LOOPBACK`, mask `255.0.0.0`, MTU 576, alias
`LOCALHOST`, as IBM ships it), the loopback host names (`LOOPBACK`,
`LOCALHOST`, `IPV6-LOOPBACK`, `IPV6-LOCALHOST`), the attributes' and the
domain's defaults, the servers' autostart (`*TELNET` and `*FTP` on), the
services table (the well-known services and the host servers' `as-*`)
and the protocols (`icmp`, `ip`, `tcp`, `udp`). A command rewrites the
files of the table it changes; `STRTCP` reads them all again, so a file
changed by other means takes effect at the next start.

| File | Format | Holds | Layout |
| --- | --- | --- | --- |
| `QATOCIFC` | `QIFC` | IPv4 interfaces and `*IP4DHCP` | IBM's (1024 bytes, 32 fields); the full 25-character alias and `PREFIFC` sit in `RESERVED2` |
| `QATOCIFC6` | `QIFC6` | IPv6 interfaces and `*IP6SAC` | ours |
| `QATOCRTE` | `QROUTE` | IPv4 routes | IBM's (512, 23); `DUPRTEPTY` in `PRECEDENCE`, `METRIC` in `RIPMETRIC` |
| `QATOCRTE6` | `QROUTE6` | IPv6 routes | ours |
| `QATOCHOST` | `QHOSTS` | the host table's IPv4 entries, four names a record, continued in records with the same address | IBM's (1152, 8) |
| `QATOCHST6` | `QHOSTS6` | its IPv6 entries | ours |
| `QATOCTCPIP` | `QATTR` | every `CHGTCPA` keyword and the domain's (`HOSTNAME`, `DMNNAME`, `DMNSCHLIST`, `HOSTSCHPTY`, `INTNETADR`, `PORT`, `PROTOCOL`, `INLDMNSVR`, `DMNSVRRTY`, `DNSSEC`), one keyword a record | IBM's (2048, 2) |
| `QATOCPORT` | `QPORT` | port restrictions; `UPPERPORT` -1 is `*ONLY` | IBM's (128, 5) |
| `QATOCSTART` | `QTOCSTRT` | each server's autostart (`S`) and the user-defined servers (`U`; name and type in `EXTSTRCMD`, text in `EXTENDCMD`) | IBM's (240, 8) |
| `QATOCSVRA` | `QSVRA` | the servers' own attributes, keyword and value | ours |
| `QATOCPS`, `QATOCPP`, `QATOCPN` | `PRCD` | the services, protocol and network tables | IBM's (246, 214, 1344) |
| `QATOCRSI` | `QRSI` | remote system information (X.25; created, kept empty) | IBM's (128) |

`net/tcpcfg/tests/layouts.rs` compares the IBM formats field by field
with the oracle's `DSPFFD` (`tools/conformance/oracle/net/pub400/
config-file-fields.txt`). The IPv6 files exist because IBM's formats
have 15 characters for an address. Graphic `TEXT` fields are UCS-2
(CCSID 13488).

### Commands

The configuration commands run in the storage service
(`lic/slic/src/cpp/tcpcmd.rs`); their definitions are generated from
the oracle's `QCDRCMDD` capture (keywords, types, lengths, defaults,
special values, minimum and maximum; `command/sys-cpps/tests/tcp_defs.rs`
checks them) with our prompt texts. A change needs `*IOSYSCFG`.

| Command | What it does |
| --- | --- |
| `ADDTCPIFC`, `CHGTCPIFC`, `RMVTCPIFC` | interfaces; an active interface's line and mask cannot change, and it cannot be removed |
| `STRTCPIFC`, `ENDTCPIFC` | start (`*AUTOSTART`: every autostart one) and end interfaces; a line that is off is varied on first |
| `ADDTCPRTE`, `CHGTCPRTE`, `RMVTCPRTE` | routes, found by destination, mask (prefix length for IPv6), type of service and next hop |
| `ADDTCPHTE`, `CHGTCPHTE`, `RMVTCPHTE`, `RNMTCPHTE` | the host table; names are kept upper case, up to 65 an address; `CHGTCPHTE HOSTNAME` rebuilds the list position by position (`*SAME` keeps a name, `*BLANK` drops it) |
| `MRGTCPHT` | merges a file: `*OPSYS`/`*AS400` records in the `QHOSTS` format, `*AIX` (`address name...  # text`) or `*NIC` (`HOST : address : names :`) lines; `REPLACE(*YES)` replaces the table, otherwise an address present gains the names it lacks and a new one is added; `FROMOBJ` reads a stream file (in its CCSID) as `*AIX` lines, or `*NIC` with `FILEFMT(*NIC)` |
| `CPYTCPHT` | copies the IPv4 entries to a file in the `QHOSTS` format, or with `TOOBJ` to a stream file as `/etc/hosts` lines in UTF-8 (CCSID 1208; an existing file only with `REPLACE(*YES)`) |
| `CHGTCPDMN` | the local names, the search list, `*LOCAL`/`*REMOTE`, up to three name servers, port, protocol, retries; the host name, domain name and search list are kept upper case, as pub400's prompt shows its own (`'WWW'`, `'PUB400.COM'`, `'RZKH.DE'` in `golden/phase10/prompts/prompt-chgtcpdmn.txt`) and as the host table keeps names; DNS compares names without case, so lookups are the same |
| `CHGTCPA` | every attribute of the definition; below |
| `ADDTCPPORT`, `RMVTCPPORT` | port restrictions (at most 100); a range of a protocol may repeat for more profiles but not overlap partly |
| `ADDTCPSVR`, `CHGTCPSVR`, `RMVTCPSVR` | user-defined servers in `QATOCSTART`; `CHGTCPSVR AUTOSTART()` also of a standard server without a `CHGxxxA` (`*NETSVR`, `*HOSTSVR`, `*SSHD`); its refusals below |
| `ADDSRVTBLE`, `RMVSRVTBLE`, `ADDPCLTBLE`, `RMVPCLTBLE`, `ADDNETTBLE`, `RMVNETTBLE` | the related tables |
| `STRTCP`, `ENDTCP`, `ENDTCPABN` | in the job: the service applies or ends the configuration; the job starts and ends the servers |
| `CFGTCP`, `CFGTCPAPP`, `CFGTCPSNMP`, `CFGTCPRTD`, `CFGTCPBP`, `CFGTCPTELN`, `CFGTCPSMTP`, `CFGTCPPTP`, `WRKSRVTBLE`, `WRKPCLTBLE`, `WRKNETTBLE` | the menus and lists, below |

`CHGTCPSVR` refuses as IBM's does: a diagnostic, then the escape
`TCP1631` (server not changed), each with IBM's data (`*CHAR 10`
server, `*CHAR 30` name, `*CHAR 30` type, `*CHAR 10`). The diagnostic is
`TCP1623` for a special value no server has, and `TCP1626` (not added
with `ADDTCPSVR`) for a standard server: any value but `AUTOSTART` on
`*NETSVR`, `*HOSTSVR` or `*SSHD`, anything on another (its `CHGxxxA`
has its autostart). The evidence: IBM's CHGTCPSVR page at 7.1 and 7.5
names the one escape `TCP1631` and says the command changes a server
`ADDTCPSVR` defined; `QSYS/QTCPMSG` on pub400 holds `TCP1623` and
`TCP1626` for that change with the layout above
(`tools/conformance/oracle/net/pub400/messages-qtcpmsg-svr.txt`); IBM i
users set `*SSHD`'s autostart with `CHGTCPSVR SVRSPCVAL(*SSHD)
AUTOSTART(*YES)` (midrange.com, 2015 and 2019). The command was not run
on an oracle (it changes configuration), so which diagnostic IBM sends
for `PGM` on `*SSHD` is inferred from the texts, not seen.

Messages are in `QSYS/QTCPMSG` (`runtime/msgf/msgs/qtcpmsg.toml`): the
identifiers the oracle's `QTCP/QTCPMSGF` shows keep its numbers and
substitution layouts (`TCP2640`, `TCP2658`, `TCP8007`, `TCP9509`,
`TCP9515`, `TCP9517`, `TCP9518`, `TCP9640`, `TCP9642`, `TCP9644`,
`TCP9650`, `TCP9880`); the oracle's `QSYS/QTCPMSG` was not captured, so
`TCP1A00`-`TCP1A14` (start, end, interfaces, servers) and
`TCP1D03`-`TCP1D0D` (added, changed, removed, exists, not found, value
not valid) are ours in IBM's families (`docs/NET_OPEN_QUESTIONS.md`).

### Operation

`QTCPCTL` and `QTCPWRK` are system jobs (type `SYS`, no subsystem, as
the oracle runs them on V7R5M0; V7R1M0's `QTCPIP` and `QTCPMONITR` were
not captured). `QTCPWRK` asks the service every five seconds to look at
the lines and carriers under the interfaces. The startup program runs
`STRTCP` (in place of Phase 8's `STRTCPSVR SERVER(*TELNET)`).

`STRTCP` (`apply::start_tcp`): the attributes into their sysctls, the
host name into the kernel's, the loopback link up with `127.0.0.1/8` and
`::1`, every `*LOOPBACK` interface, then with `STRIFC(*YES)` every
autostart interface (IPv6 ones with `STRIP6(*YES)`), the port rules into
nftables and every route whose next hop an active interface reaches.
The service answers with the autostart servers; the job starts each
through its `ServerStarter`. An interface that cannot start is a
diagnostic, not an escape: TCP/IP still starts.

An interface starts on its line's kernel link (`lo` for `*LOOPBACK`,
`dummy0` for `*VIRTUALIP`, created when missing; `link.vid` for a VLAN,
created and removed with the interface), which is brought up and given
the MTU when one is set (the loopback keeps the kernel's MTU; IBM's 576
is a figure). `*IP6SAC` turns on the link's `autoconf` and `accept_ra`;
`*IP4DHCP` starts the DHCP client on the link (below). Routes go into the main table
with protocol `RTPROT_QS400`, metric `11 - DUPRTEPTY` (IBM's 10 is the
most preferred), the TOS bits of `TOS` (RFC 1349) and the MTU.

`ENDTCP`: the job ends the servers (`ENDSVR(*YES)`), then every
interface ends (addresses TCP/IP added and the links it made are
removed; the loopback addresses stay, the system uses them), routes and
port rules go. `OPTION(*CNTRLD)` and `*IMMED` differ only for the
servers. `ENDTCPABN` is `ENDTCP OPTION(*IMMED)`.

Statuses, as `NETSTAT *IFC` will show them: an interface is `Inactive`,
`Starting`, `Active`, `Ending`, `Failed` (its last error is kept) or
`RCYPND` (its line lost its carrier; it is `Active` again with the
carrier). A `*IP4DHCP` interface is `Acquiring` (IBM's `QTOC_IP4_LI_ACQUIRING`)
until it holds a lease. An interface whose line is varied off ends. A route is
`Inactive`, `Active` or `Failed`. TCP/IP itself is `Inactive`,
`Starting`, `Active` or `Ending`.

`svc.tcp [ifc|rte|port|attr|host]` at the service console lists the
configuration with its status beside what the kernel has (addresses,
routes marked `qs400`, port rules, each mapped sysctl wanted and read).

### DHCP client

`ADDTCPIFC INTNETADR(*IP4DHCP) LIND(line)` (with `DHCPDYNDNS` and
`DHCPCLTID`, the oracle's V7R5M0 definitions) is an interface whose
address comes from a DHCP server; `STRTCPIFC INTNETADR(*IP4DHCP)` (or
`STRTCP` for an autostart one, as at IPL) starts the client on the
line's kernel link. The client is `net/dhcp`, pure Rust: the BOOTP/DHCP
codec (RFC 2131, RFC 2132, option overload, RFC 3396 long options),
the client's states as a machine fed the time and the messages
(`DISCOVER`, `OFFER`, `REQUEST`, `ACK` with the broadcast flag set, so
the kernel takes the answers on a link with no address; retransmission
at 4, 8, 16, 32 and 64 seconds with a second of jitter; renewal at T1
unicast to the server, rebinding at T2 broadcast, each retried at half
the time left and at least a minute apart; expiry; `NAK` back to
`INIT`), and an agent thread per link in the storage service over a UDP
socket bound to port 68 on the link (`SO_BINDTODEVICE`, socket2). The
agent puts the leased address on the link and a default route through
the lease's router at metric 20 (after the configured ones), and takes
off only what it put on.

`DHCPCLTID(*ADPTADR)` sends option 61 as the hardware type and address;
`*DHCPUNQID` an RFC 4361 node identifier (type 255, an IAID from the
MAC, a DUID-LL). `DHCPDYNDNS(*YES)` sends option 81 with the S flag and
the host name of `CHGTCPDMN` (option 12 always carries it). Option 55
asks for the mask, router, name servers, host and domain names, the
three times and the boot file.

Leases are kept across IPLs (IBM documents no form for its client's;
this follows RFC 2131 §3.2), in
`/QIBM/UserData/OS400/TCPIP/DHCP/LEASES`, a `[LINE]` section each, and
the next start asks for the same address first (`INIT-REBOOT`; three
unanswered requests or a `NAK` fall back to `DISCOVER`, which still
asks for it). `ENDTCPIFC INTNETADR(*IP4DHCP)` sends `RELEASE` and
forgets the lease; `ENDTCP` and a line varied off stop the client and
take the address off but keep the lease. The engine reads what each
agent holds when `QTCPWRK` looks at the lines and before every display,
so a lease shows as soon as it is granted. One `*IP4DHCP` interface
exists at a time (the table is keyed by the address as typed; IBM allows
one per line).

The displays, as IBM's API and view describe them (`QtocLstNetIfc`'s
"DHCP created", `NETSTAT_INTERFACE_INFO`'s `DHCP_CREATED`,
`DHCP_LEASE_OBTAINED`, `DHCP_LEASE_EXPIRATION`, `DHCP_SERVER_ADDRESS`
and status `ACQUIRING`; neither oracle has a leased interface to show):
CFGTCP option 1 and `NETSTAT *IFC` keep the `*IP4DHCP` entry (status
blank while inactive, as pub400 shows it, then `Acquiring` or `Active`)
and list the leased address after it as an interface of its own, on the
same line, `Active`, with `DHCP created . . . : *YES` on option 5. The
row layouts are the captured ones (`tools/conformance/golden/phase10/`);
only rows are added. `svc.tcp ifc` adds a `lease` line (address, server,
expiry).

The IPL has its own use of the client: `qs400.ip=dhcp` on the command
line, a response file named by URL, or a D IPL the firmware booted over
the network asks for an address before TCP/IP starts (no renewal; see
`INSTALL.md`, "Network install").

Tests: `cargo test -p dhcp` (codec, states, leases, the agent against a
server in memory), `cargo test -p tcpcfg` (`dhcp_interface_acquires_releases_and_keeps`
over the fake kernel); QEMU step 96 against QEMU's own DHCP server
(`dhcpstart=10.0.2.50`), install step 15.

### CHGTCPA parameters

Every parameter of the captured definition is kept in `QATOCTCPIP`;
those with a kernel equivalent are written at `STRTCP` and at once when
`CHGTCPA` runs while TCP/IP is active.

| Parameter | Kernel (`/proc/sys/net`) | Conversion |
| --- | --- | --- |
| `TCPKEEPALV` | `ipv4/tcp_keepalive_time` | minutes to seconds |
| `TCPURGPTR` | `ipv4/tcp_stdurg` | `*BSD` 0, `*RFC` 1 |
| `TCPRCVBUF` | `ipv4/tcp_rmem` | the middle (default) of the triple |
| `TCPSNDBUF` | `ipv4/tcp_wmem` | the middle (default) of the triple |
| `TCPR1CNT` | `ipv4/tcp_retries1` | same |
| `TCPR2CNT` | `ipv4/tcp_retries2` | same |
| `TCPMINRTM` | stored only | (the kernel's minimum RTO is per route) |
| `TCPCLOTIMO` | `ipv4/tcp_fin_timeout` | seconds |
| `TCPCNNMSG` | stored only | |
| `UDPCKS` | stored only | (the kernel always checksums) |
| `IPPATHMTU` | `ipv4/ip_no_pmtu_disc` | `*YES` 0, `*NO` 1; the interval is stored only |
| `IPDTGFWD` | `ipv4/ip_forward`, `ipv6/conf/all/forwarding` | `*YES` 1 |
| `IPSRCRTG` | `ipv4/conf/all/accept_source_route` | `*YES` 1 |
| `IPRSBTIMO` | `ipv4/ipfrag_time`, `ipv6/ip6frag_time` | seconds |
| `IPTTL` | `ipv4/ip_default_ttl`, `ipv6/conf/default/hop_limit` | same |
| `IPQOSENB`, `IPQOSBCH`, `IPQOSTMR` | stored only | |
| `IPDEADGATE` | stored only | |
| `ARPTIMO` | `ipv4/neigh/default/gc_stale_time` | minutes to seconds |
| `ECN` | `ipv4/tcp_ecn` | `*YES` 1, `*NO` 0 |
| `NFC` | stored only | |
| `LOGPCLERR` | stored only | |
| `DHCPUNQID` | stored only | |
| `IP6ERRLMT`, `IP6ERRRATE` | stored only | |
| `IP6HOPLMT` | `ipv6/conf/default/hop_limit`, `ipv6/conf/all/hop_limit` | same (written after `IPTTL`) |
| `IP6DUPRTLS` | stored only | |
| `IP6TMPAVL` | `ipv6/conf/default/temp_valid_lft` | days to seconds |
| `IP6TMPAPL` | `ipv6/conf/default/temp_prefered_lft` | days to seconds |
| `IP6TMPAXP` | stored only | |

The table under *Kernel interfaces* is netlink's share of this; the
four after it (`IPPATHMTU`, `IP6HOPLMT`, `IP6TMPAVL`, `IP6TMPAPL`) are
`tcpcfg`'s (`model::attr::Attributes::sysctls`).

### Port restrictions

`model::port::PortRestrictions::allows(port, protocol, user)` is the
rule every `bind()` of a QS/400 job is checked against: a port no entry
covers is open; one that entries cover is open to the profiles they name
only. The service answers the list (`TcpOp::PortRules`) for the sockets
layer. The distinct ranges go to the nftables backstop above (one rule a
range and protocol), replaced whole when the table changes.

### What other parts implement or read

| Interface | Implemented by | Now |
| --- | --- | --- |
| `tcpcfg::line::LineState` (a line exists, its kernel link, varied on, vary on) | communications configuration (`*LIND`, `VRYCFG`) | `Described`: a line description's status in `stgsvc::cmn` (on unless varied off; its interface the one it was varied on over; `STRTCPIFC` varies it on with `RANGE(*NET)`), and for a name no description has, `KernelNames`: a line named like a kernel link (`LIND(ETH0)` is `eth0`), always varied on. A line vary off ends its interfaces at once; carrier changes reach them at the next `QTCPWRK` tick |
| `tcpcfg::server::ServerStarter` (start, end, active) | the TCP servers framework | the job's `JobStarter`: `*TELNET` through `STRTCPSVR`, the others answer `TCP1A04` |
| `tcpcfg::resolver::HostConfig` (`TcpOp::HostConfig`) | read by the resolver | the host table, `HOSTNAME`, `DMNNAME`, the search list, `*LOCAL`, name servers, port, protocol, `INITQRYINT`, `QRYTIMOUT` (V7R5M0's `CHGTCPDMN` has `DMNSVRRTY` in their place: the interval, and attempts times the interval) |
| `tcpcfg::resolver::port_rules` (`TcpOp::PortRules`) | read by the sockets layer's `PortRules` | the restrictions |
| `tcpcfg::model::tables::ServicesTable` (`TcpOp::Services`) | read by `getservbyname`, `getservbyport` | the services table |
| `ServerAttrs` (`TcpOp::Servers`, `TcpOp::SetServer`) | the servers' `CHGxxxA` commands | autostart and a keyword bag per server |
| `tcpcfg::state::Snapshot` (`TcpOp::Snapshot`) | read by `NETSTAT` | the status of TCP/IP, every interface and route |

### The displays

`CFGTCP` is a menu (`QTOCCFG`): options 1, 2, 4 and 10 show the lists of
interfaces, routes, port restrictions and host table entries
(`QTOCIFC`, `QTOCRTE`, `QTOCPORT`, `QTOCHTE`) with their option 5
displays; 3, 11 and 12 prompt `CHGTCPA`, `MRGTCPHT` and `CHGTCPDMN`; 20
is `CFGTCPAPP` (`QTOCAPP`, with the applications' menus); 21 the
related tables (`QTOCTBL`); 22 `CFGTCPPTP`; 23 says IP filters are not
available. A user without `*IOSYSCFG` sees the lists with `5=Display`
only, as the oracle's profile shows them; with it, `1=Add 2=Change
4=Remove 5=Display 9=Start 10=End` (interfaces) and the like. An
application option whose command this release does not have says so.
`GO TCPADM`'s options run these commands; `GO CFGTCP` (a `*PGM` menu on
IBM) does not exist yet.

The panels follow the pub400 goldens (`ui/uim/tests/tcp_panels.rs`).
Two UIM additions of ours serve them: `:LIST HEADSEP` (a blank row
between the headings and the entries) and `SCROLL=IND` on `:MENU` and
`:DATA` (the `More...`/`Bottom` row kept on every page); and a
non-breaking blank now shows as a blank and is not trimmed from text, so
`Configure BOOTP` keeps its name inline and a heading row can be held
off its field's edge. Two goldens are not matched: the port
restrictions list (the oracle's headings follow no single alignment:
`Opt`, `Lower` and `Protocol` on the middle row, `*ONLY` under `Upper`
on the third, `User` over `Profile` on the first two) and the host
table's second key row (`F22` sits under `F6`, a column R7 does not give
it); the host table's other rows are compared.

## Network tools

`NETSTAT`, `PING`/`VFYTCPCNN`, `TRACEROUTE`/`TRCTCPRTE` and the
communications trace (`STRCMNTRC`, `ENDCMNTRC`, `DLTCMNTRC`,
`CHKCMNTRC`, `PRTCMNTRC`). The logic is the `net/nettools` crate, pure
and host-tested; its `sys` module is the only part that touches the
kernel.

| Module | What it holds |
|---|---|
| `nettools::icmp` | echo request and reply, v4 and v6, the RFC 1071 checksum, ICMP errors by type and code |
| `nettools::cmsg` | the control buffer of `recvmsg` (x86_64 `cmsghdr`): the received TTL or hop limit, `sock_extended_err` with the offender's address |
| `nettools::ping` | the echo loop over an `Echoer` and its messages |
| `nettools::route` | the hop loop over a `Prober` and its messages |
| `nettools::netstat` | the `NETSTAT` lists and displays as `QTOCNETS` panel variables, from plain records the storage service fills |
| `nettools::cmntrc` | the trace (`Trace`, its byte form), the registry with the commands' rules, the frame decoder, the `PRTCMNTRC` listing |
| `nettools::sys` | `Pinger`, `RouteProber`, `Capture` on Linux (`sys/raw.rs` holds the `unsafe` libc calls); off Linux every open fails |

### NETSTAT

`NETSTAT` (a job-site command) shows the `QTOCNETS` panels at a display
(`work/qsjob/src/panels/tcp/netstat.rs`) and its views as text in a job
without one (`command/nettools.rs`, `OPTION(*SELECT)` printing the IPv4
views and the stack status). The data comes from the storage service
through the `tcp` request (`TcpOp::Netstat { what, args }`; the views
`IFC`, `IFC6`, `RTE`, `RTE6`, `CNN`, `CNN6`, `STS`, and with a key
`IFC5`, `RTE5`, `RTEOF` (option 8 on an interface), `CNN5`, `CNN8`),
answered by `lic/slic/src/stgsvc/tcp/netstat.rs`:

- Interfaces: the configured ones with their run-time status, then
  every address the kernel has that TCP/IP did not configure (the IPL's
  own address, link-local IPv6), on the line varied on over the link
  (`*LOOPBACK` for `lo`, else the link's name).
- Routes: the kernel's main table, unicast, plus `127.0.0.0/8` (which
  Linux keeps in its local table); a route matching an `ADDTCPRTE`
  entry shows its type of service, priority and text.
- Connections: `sock_diag` for TCP and UDP, v4 and v6, with
  `tcp_info` counters; the owning job from `/proc/<pid>/fd` and the job
  table. An IPv6 socket bound to `::` shows in the IPv4 list too unless
  an IPv4 socket has its port. Port names come from the services table,
  cut to the column (`ftp-con >`).
- Option 4 on a connection (`TcpOp::EndCnn`, `*IOSYSCFG`) ends it with
  `SOCK_DESTROY`; options 9 and 10 on an interface run `STRTCPIFC` and
  `ENDTCPIFC`; option 12 runs `WRKCFGSTS` on the line; option 14
  (multicast groups) says it is not shown.
- Option 10: TCP/IP's status, when it started, how long, and which job
  last started and ended it (recorded by the `Start` and `End` requests).

Every NETSTAT golden of pub400 (`golden/phase10/netstat`, 18 displays)
is matched by `ui/uim/tests/netstat_panels.rs`. The layouts needed one
renderer change: a key's text keeps a trailing non-breaking blank, as a
heading already did, so a key can sit at the column the oracle shows.

### PING and TRACEROUTE

Both run in the job's own process. `RMTSYS` resolves through the host
table and the name servers (`TcpOp::HostConfig`, then the sockets
crate's resolver); `RMTSYS(*INTNETADR)` takes `INTNETADR`; `ADRVERFMT`
picks the family (`TCP3219` on a mismatch); an unknown name is the
escape `TCP3202`.

`PING` sends from an ICMP datagram socket (`SOCK_DGRAM`,
`IPPROTO_ICMP` or `IPPROTO_ICMPV6`) connected to the address, with
`IP_RECVTTL`/`IPV6_RECVHOPLIMIT` for the TTL the reply shows, `IP_TTL`
for `IPTTL` and `IP_TOS` for `TOS`. The kernel lets a process open one
when its group is in `net.ipv4.ping_group_range`; `slic` writes
`0 2147483647` there at IPL (after the loopback comes up), so no job
needs `CAP_NET_RAW`. The messages are the oracle's: `TCP3203` (a name)
or `TCP3204` (an address), a `TCP3215` per reply (`TCP3217` for IPv6,
`TCP3216`/`TCP3218` for a duplicate), `TCP3206` per packet unanswered
within `WAITTIME`, then `TCP3211` (when any answered) and `TCP3210`.
`MSGMODE(*QUIET)` keeps the summaries; `MSGMODE(* *ESCAPE)` makes
`TCP3210` the escape when a packet went unanswered. `PKTLEN` is the
echo's data length, as the oracle's reply line counts it.

`TRACEROUTE` sends `PROBES` probes per TTL from `RANGE`'s first value:
echo requests on an ICMP datagram socket (`PROBEPCL(*ICMP)`, IBM's
default) or UDP datagrams to `RMTPORT` and up (`*UDP`), each with
`IP_RECVERR`. A router's "time exceeded" and the destination's "port
unreachable" arrive on the socket's error queue (`MSG_ERRQUEUE`) with
the sender in `SO_EE_OFFENDER`; an echo reply is the destination. The
output is `TCP3260` and a `TCP3261` per hop: the hop, the node (`NAME
(address)` from the host table with `NAMELOOKUP(*YES)`, else the
address), each probe's time in milliseconds to three significant digits
or `*`, and `!H`, `!N`, `!P`, `!X`, `!F` for unreachables, which end
the trace like the destination does. `PKTLEN` counts the IP and
transport headers (28 bytes for IPv4, 48 for IPv6). `OUTPUT(*DTAQ)` and
`OUTPUT(*VERBOSE)` print as `*MSG`; `FRAGMENT` is accepted.

### Communications trace

`STRCMNTRC CFGOBJ CFGTYPE(*LIN)` starts a trace of the kernel link the
line is varied on over (a line with no description, or not varied on,
is taken as a link of its name: `CFGOBJ(ETH0)` traces `eth0`). The
storage service keeps the system's traces in memory
(`lic/slic/src/stgsvc/cmntrc.rs`) and gives each active one a thread
reading an `AF_PACKET` socket bound to the link (`ETH_P_ALL`; the
`sockaddr_ll` packet type tells sent from received). A frame is kept
when `DTADIR` wants its direction, cut to `USRDTA` bytes (`*CALC` and
`*MAX` keep it whole); the frames take up to `MAXSTG` bytes (16 per
frame plus its data) and `TRCFULL(*WRAP)` drops the oldest, `*STOPTRC`
stops the trace (`Stopped`). `ENDCMNTRC` stops the capture and keeps
the data; `DLTCMNTRC` deletes an ended trace; `CHKCMNTRC` sends a
`CPF39A5` per trace (`Active`, `Inactive`, `Stopped`, `Failed`) and
`CPF39A4`; `PRTCMNTRC` spools the listing to `QSYSPRT`. Each needs
`*SERVICE` (`CPF39A8`). Traces are lost at IPL, as the system's trace
buffers are.

The byte form of a trace (`Trace::encode`, for a later `TOSTMF`):

| Field | Bytes |
|---|---|
| magic `QSCMNTRC`, version 1 | 8, 2 |
| `CFGOBJ`, the type (1 `*LIN`, 2 `*NWI`, 3 `*NWS`), the link, the protocol | text, 1, text, text |
| `MAXSTG`, wrap (0/1), `USRDTA` (0 `*CALC`), direction (1 sent, 2 received, 3 both), `TEXT` | 8, 1, 4, 1, text |
| started, ended (0 none), microseconds since the epoch; status (1 active, 2 inactive, 3 stopped, 4 failed) | 8, 8, 1 |
| records numbered so far, bytes seen, records kept | 8, 8, 4 |
| per record: time (µs), sent (0/1), length on the wire, bytes kept, the bytes | 8, 1, 4, 4, n |

Text is a 2-byte length and UTF-8; numbers are big-endian.

The listing (132 columns): the trace's description as labelled values
(the dots on even columns, values at column 35), the selection
(`FMTTCP(*YES)` keeps IP and ARP frames, narrowed by `TCPIPADR` and
`SLTPORT`; `FMTBCST(*NO)` drops broadcasts and multicasts), then per
record its number, `S` or `R`, length, time, MAC addresses and frame
format, the decoded VLAN, ARP, IP (type of service, length, protocol,
identifier, TTL, flags, the addresses and the header in hex), TCP
(ports, sequence, acknowledgment, window, flags, header), UDP or ICMP,
and the data, 16 bytes a line in four words with the characters
(`CODE(*EBCDIC)` reads them as CCSID 37).

### Tests

`cargo test -p nettools` (the codecs, the loops over fakes, the trace,
its byte form and listing, the `NETSTAT` rows, every message id against
the oracle's layouts); `cargo test -p uim --test netstat_panels`;
`cargo test -p sys-cpps --test nettools_defs` (the definitions against
`QCDRCMDD` and the prompts against the captured displays); QEMU step 66
(`tools/conformance/src/nettools.rs`): `PING` of the guest's own
address, `LOOPBACK`, `::1` and QEMU's gateway, an unknown name,
`TRACEROUTE` to the gateway, `NETSTAT` as text, and a trace of `eth0`
started, checked, ended, printed (the listing must hold the pings) and
deleted.

## Diagnostic commands

The inventory for the network diagnostics work: what each command is on
the two oracles, where QS/400's engine for it lives or will live, and
what it is in QS/400 today. Captured 2026-12-15 from the primary
(V7R1M0, `QSECOFR`) and pub400 (V7R5M0, read-only). The definitions are
`QCDRCMDD` and `QCDRCMDI` answers under
`tools/conformance/oracle/netdiag/` (`cmdd71/`, `cmdd75/`, summarized in
`command-definitions-71.txt` and `-75.txt`), the prompts are
`tools/conformance/golden/netdiag/` (names ending `-75` are pub400's),
and that directory's `README.md` lists every file and how it was made.

| Command | Alias | Oracle, release | Engine module | Status |
|---|---|---|---|---|
| `NSLOOKUP` | `STRDNSQRY` (same definition) | pub400 V7R5M0 (`QDNS` absent on the primary) | `nettools::dns` | exists (see DNS tools) |
| `STRDNSQRY` | `NSLOOKUP` | pub400 V7R5M0 | `nettools::dns` | exists (see DNS tools) |
| `DIG` | `STRDIGQRY` | pub400 V7R5M0 | `nettools::dns` | exists (see DNS tools) |
| `STRDIGQRY` | `DIG` | pub400 V7R5M0 | `nettools::dns` | exists (see DNS tools) |
| `HOST` | `STRHOSTQRY` | pub400 V7R5M0 | `nettools::dns` | exists (see DNS tools) |
| `STRHOSTQRY` | `HOST` | pub400 V7R5M0 | `nettools::dns` | exists (see DNS tools) |
| `NSUPDATE` | `RUNDNSUPD` | pub400 V7R5M0 | `nettools::dns` | exists (see DNS tools) |
| `RUNDNSUPD` | `NSUPDATE` | pub400 V7R5M0 | `nettools::dns` | exists (see DNS tools) |
| `WRKTCPSTS` | `NETSTAT` (same CPP and `OPTION`) | primary V7R1M0 (refused to pub400's profile) | `nettools::netstat` | exists |
| `NETSTAT` | `WRKTCPSTS` | primary V7R1M0, pub400 V7R5M0 | `nettools::netstat` | exists |
| `TRCCNN` | none | primary V7R1M0 (refused to pub400's profile) | `nettools::trace` | exists ("The traces") |
| `TRCTCPAPP` | none | primary V7R1M0 (refused to pub400's profile) | `nettools::trace` | exists: `*FTP`, `*TELNET`, `*NTP` |
| `DMPCMNTRC` | none | primary V7R1M0 (refused to pub400's profile) | `nettools::cmntrc` | exists |
| `VFYTCPCNN` | `PING` | primary V7R1M0, pub400 V7R5M0 | `nettools::ping` | exists |
| `PING` | `VFYTCPCNN` | primary V7R1M0, pub400 V7R5M0 | `nettools::ping` | exists |
| `TRCTCPRTE` | `TRACEROUTE` | primary V7R1M0, pub400 V7R5M0 | `nettools::route` | exists |
| `TRACEROUTE` | `TRCTCPRTE` | primary V7R1M0, pub400 V7R5M0 | `nettools::route` | exists |

Every command of the list is an IBM i command; none is "not an IBM i
command". The names `STRDNSUPD`, `NSUPD`, `DNSLOOKUP` and `WRKDNSSTS`
exist on neither oracle (`CPF9801`) and are not to be defined.

**Where they live.** Every command above is in `QSYS` on both releases.
The eight DNS commands are proxy commands in `QSYS` whose targets are
the same names in `QDNS` (the DNS product's library); the definition,
CPP and messages are the `QDNS` ones. `QDNS` is not installed on the
primary, so the DNS definitions come from V7R5M0 only. `QDNS` at 7.5
also holds `ADDDNSSIG`, `CHGDNSA`, `CHKDNSCFG`, `CHKDNSZNE`,
`CRTDDNSCFG`, `CRTRNDCCFG`, `DMPDNSJRNF`, `GENDNSDSRR`, `GENDNSKEY`,
`RNDC`, `RUNRNDCCMD` and `SETDNSRVK` (DNS server administration, out of
scope here). Whether QS/400 ships the DNS commands as `QSYS` proxies
over a `QDNS` library or as plain `QSYS` commands is the builders'
choice; `DSPCMD` and `QCDRCMDI` show the difference (proxy flag, target
in the CPP field).

The other pairs are not proxies: each name is its own `*CMD` with the
same CPP, help panel group and parameters (the help identifier names
the long form: `PING` has `VFYTCPCNN`'s, `TRACEROUTE` `TRCTCPRTE`'s,
`NSLOOKUP` `STRDNSQRY`'s).

| Commands | CPP | Help panel group | Message file |
|---|---|---|---|
| `NETSTAT`, `WRKTCPSTS` | `QTONSTAT` | `QHTONCMD` | `QCPFMSG` |
| `PING`, `VFYTCPCNN` | `QTONPING` | `QHTONCMD` | `QTCPMSG` |
| `TRACEROUTE`, `TRCTCPRTE` | `QTONTRCRTE` | `QHTONCMD` | `QTCPMSG` |
| `TRCCNN` | `QSCCNN1` | `QHSCCMD` | `QCPFMSG` |
| `TRCTCPAPP` | `QTOCTRCA` | `QHTOCCMD` | `QTCPMSG` |
| `DMPCMNTRC` | `QSCPRTCT` (`PRTCMNTRC`'s) | `QHSCCMD` | `QCPFMSG` |
| `NSLOOKUP`, `STRDNSQRY` | `QDNS/QTOBLOOKUP` | `QHTOBCMD` | `QTOBMSGF` |
| `DIG`, `STRDIGQRY` | `QDNS/QTOBDIG` | `QHTOBCMD` | `QTOBMSGF` |
| `HOST`, `STRHOSTQRY` | `QDNS/QTOBHOST` | `QHTOBCMD` | `QTOBMSGF` |
| `NSUPDATE`, `RUNDNSUPD` | `QDNS/QTOBUPDATE` | `QHTOBCMD` | `QTOBMSGF` |

`PING`/`VFYTCPCNN`, `TRACEROUTE`/`TRCTCPRTE` and `NETSTAT` are the same
at V7R1M0 and V7R5M0. Near relatives seen on the way: `ARPING` and
`SNDARPRQS` (CPP `QTONAPNG`) exist at both releases, `NDPING` and
`SNDNGHSOL` (`QTONNPNG`) only at V7R5M0.

### The parameters

Types are the definition's (`CHAR`, `NAME`, `PNAME` a path, `INT4`,
`UINT2`, `DEC`), lengths in bytes; a parameter with no default is
required where marked. Values a special value stands for are given
where the CPP sees a code, not the word.

**`NSLOOKUP`/`STRDNSQRY`.** `HOSTNAME` (character 255, default
`*NONE`: with no name the command is interactive), `DMNNAMSVR`
(character 255, default `*CFG`: the configured name server).

**`DIG`/`STRDIGQRY`.** `HOSTNAME` (character 255, `*DFT`), `TYPE`
(`*A` by default; `*AAAA *ANY *AXFR *CNAME *MX *NS *PTR *SOA *SRV
*TXT`), `CLASS` (`*IN`; `*CH *HS *ANY`), `REVERSE` (`*NO`; `*YES`,
`*IP6INT`), `DMNNAMSVR` (`*CFG`), `PORT` (unsigned 2, 53). The rest
are additional parameters (F10): `TIMEOUT` (5), `USEDMNSCHL` (`*NO`),
`DMNSCHLIST` (`*CFG`; `*NONE`), `SRCADR` (character 53, `*DFT`;
`*ANY4 *LOOPBACK4 *ANY6 *LOOPBACK6`), `BCHFILE` (path, `*NONE`),
`IPVSN` (`*ALL`; `*IPV4ONLY *IPV6ONLY`), `PROTOCOL` (`*UDP`; `*TCP`),
the header flags `SETRDFLAG` (`*YES`), `SETAAFLAG`, `SETADFLAG`,
`SETCDFLAG` (`*NO`), the output switches `MULTILINE`, `SHORT`,
`IDENTIFY`, `PRTQRY` (`*NO`), `PRTCLASS`, `PRTTTL`, `PRTALL` (`*YES`),
`CMD`, `COMMENTS`, `STATS`, `QUESTION`, `ANSWER`, `AUTHORITY`,
`ADDITIONAL` (`*DFT`; `*YES *NO`), `KEYFILE` (path, `*NONE`), `KEYNAME`
(character 255, `*NONE`), `STOPFAIL` (`*YES`), `UDPTRUNC` (`*RETRY`;
`*IGNORE`), `NSSCH`, `TRACE` (`*NO`), `UDPTRIES` (3), `UDPNBRRTY` (2),
`NBRDOTS` (1), `BUFSIZE` (0), `EDNS` (0), `NOEDNS`, `BESTEFFORT`,
`DNSSEC`, `SIGCHASE` (`*NO`), `TRUSTEDKEY` (path, `*NONE`), `TOPDOWN`,
`EDNSIDRQS` (`*NO`), `TOSTMF` (path, `*STDOUT`). Each yes/no value is
passed as the text of the matching `dig` option (its character length
is the option's), so the CPP builds a `dig` command line.

**`HOST`/`STRHOSTQRY`.** `HOSTNAME` (character 255, required), `TYPE`
and `CLASS` as `DIG`, `DMNNAMSVR` (`*CFG`), `SOA`, `AXFR`, `IP6INT`
(`*NO`), `SETRDFLAG` (`*YES`), `PROTOCOL` (`*UDP`), `DEBUG` (`*NO`),
`IPVSN` (`*ALL`), `NBRDOTS` (1), `TIMEOUT` (5), `UDPNBRRTY` (2),
`TOSTMF` (`*STDOUT`).

**`NSUPDATE`/`RUNDNSUPD`.** `BCHFILE` (path, `*NONE`: read the update
from the display), `DEBUG` (`*NO`), `KEYNAME` (character 255, `*NONE`),
`KEYFILE` (path, `*NONE`), `TIMEOUT` (300; `*NOMAX`), `UDPRTYITV` (3;
`*CALC`), `UDPNBRRTY` (3), `PROTOCOL` (`*UDP`; `*TCP`), `LOCALHOST`
(`*NO`), `TOSTMF` (`*STDOUT`). Threadsafe `*COND`.

**`NETSTAT`/`WRKTCPSTS`.** One parameter, `OPTION` (integer, default
`*SELECT`=0; `*IFC`=1, `*RTE`=2, `*CNN`=3, `*IFC6`=4, `*RTE6`=5,
`*CNN6`=6, `*STATUS`=10). The selection menu has options 1 to 6 and 10
at both releases (`golden/netdiag/netstat-menu`, `wrktcpsts-menu`, the
same display). The IPv4 and IPv6 interface lists offer 5, 8, 9, 10,
12 and 14 to `QSECOFR` on the primary (`netstat-1-ifc`,
`netstat-4-ifc6`); there is no ARP or neighbour cache display in
`NETSTAT` at either release, and `OPTION(*NBRCACHE)` is refused at
V7R5M0 (`golden/phase10`). Option 10 is the stack status display
(`netstat-10-status`).

QS/400: `WRKTCPSTS` is a `*CMD` of its own with `NETSTAT`'s processing
program, `OPTION` and help (`HLPID(WRKTCPSTS)`); both have `MAXPOS(1)`
as captured. The job's driver serves both names, so every option and
panel is the same (QEMU step 227 compares each screen). The interface
lists `QSECOFR` sees have the primary's layout (`IFCSTS`, `IFC6STS`:
two heading rows and `F11=Display line information`); the display-only
variants keep pub400's.

**`PING`/`VFYTCPCNN`.** `RMTSYS` (character 255, required;
`*INTNETADR`), `INTNETADR` (character 64, shown when `RMTSYS` is
`*INTNETADR`), `ADRVERFMT` (`*CALC`; `*IP4 *IP6`), `MSGMODE` (two
elements), `PKTLEN` (256), `NBRPKT` (5), `WAITTIME` (1), `LCLINTNETA`
(character 64, `*ANY`), `TOS` (`*NORMAL`; `*MINDELAY *MAXTHRPUT *MAXRLB
*MINCOST`), `IPTTL` (`*DFT`). As QS/400 has them; the definitions now
match both captures in every parameter, the `MSGF(QTCPMSG)` and help
identifier `VFYTCPCNN`, and the three dependency checks: `RMTSYS(*INTNETADR)`
without `INTNETADR` is `CPD0150`, an address with a host name or a name
with an address `TCP9095` (`sys-cpps` test
`netdiag_definitions_match_both_releases`).

**`TRACEROUTE`/`TRCTCPRTE`.** `RMTSYS` (required), `RANGE`, `PROBES`
(3), `WAITTIME` (3), `PKTLEN` (40), `OUTPUT` (`*MSG`; `*VERBOSE
*DTAQ`), `DTAQ` (shown for `OUTPUT(*DTAQ)`), `ADRVERFMT` (`*CALC`),
`LCLINTNETA` (`*ANY`), `RMTPORT` (33434), `NAMELOOKUP` (`*YES`),
`PROBEPCL` (`*ICMP`; `*UDP`), `FRAGMENT` (`*TCPA`; `*NO *YES`). As
QS/400 has them, with the help identifier `TRCTCPRTE`, `MSGF(QTCPMSG)`
and the dependency checks `TCP3250` (`OUTPUT(*DTAQ)` without `DTAQ`)
and `TCP3251` (`DTAQ` without `OUTPUT(*DTAQ)`). What each does here:

- `OUTPUT(*VERBOSE)`: after each probe, every packet sent and received
  for it as `CPF9898` (direction, length, the two addresses, what it is
  and the ICMP type and code) and its bytes as `CPF9897` lines (16 to
  a line in groups of two). The messages' wording is QS/400's; the
  oracle's verbose form was not captured.
- `OUTPUT(*DTAQ)`: each message the run sends goes to the data queue
  as one entry instead of the job log: the message identifier (7) and
  its text, in CCSID 37; the escape that ends a failed run is still
  sent to the caller.
- `FRAGMENT`: `*NO` sets don't-fragment (`IP_MTU_DISCOVER` `DO`, IPv6
  likewise), `*YES` clears it (`DONT`), `*TCPA` leaves the kernel's
  path MTU setting.

Nothing of either command's definition is refused.

**`TRCCNN`.** `SET` (character 2, required; `*ON`=`ON`, `*OFF`=`OF`,
`*END`=`CN`, `*FORMAT`=`FT`). Every other parameter is conditioned on
`SET`: `TRCTYPE` (up to 2 of `*IP *SSL *IPV4 *IPV6`; on `*ON` and
`*FORMAT`), `TRCFULL` (`*WRAP`; `*STOPTRC`), `SIZE` (16000 `*KB` by
default; `*MAX *MIN`) and `TCPDTA` (protocol `*TCP *UDP *ICMP *IGMP
*ARP *ICMP6`, up to two local and two remote ports, local and remote
address of 46 characters, a line) on `*ON`; `TRCTBL` (character 30,
`*GEN`) on anything but `*FORMAT`; `OUTPUT` (`*PRINT`; `*STMF`) on
`*OFF`; `FMTDTA` (`*CALC`) and `CCSID` (`*EBCDIC`=37; `*ASCII`=819) on
`*OFF` or `*FORMAT` with `*PRINT`; `JOB`, `SPLNBR` (`*LAST`; `*ONLY`),
`JOBSYSNAME` (`*ONLY`; `*CURRENT *ANY`) and `CRTDATE` (`*ONLY`;
`*LAST`) on `*FORMAT`; `TOSTMF` on `OUTPUT(*STMF)`; and the watch
parameters (`WCHMSG`, `WCHMSGQ`, `WCHJOB`, `WCHLICLOG`, `WCHPAL`,
`WCHTIMO`, `TRCPGM`, `TRCPGMITV`, `RUNPTY`). The dependency checks
send `CPD368D`-`CPD368F`, `CPD3881`, `CPD3883`, `CPD39D0`-`CPD39D3` and
`CPD39C1`-`CPD39C3`.

**`TRCTCPAPP`.** `APP` (integer, required; `*FTP`=1, `*SMTPSVR`,
`*SMTPCLT`, `*TELNET`, `*VTAPI`, `*CENTRAL`, `*DTAQ`, `*RMTCMD`,
`*SIGNON`, `*NETPRT`, `*SVRMAP`, `*DDM`, `*VPN`, `*CERTSRV`, `*L2TP`,
`*PPP`, `*QOS`, `*NTP`, `*HTTP`, `*DIRSRV`, `*DATABASE`, `*PKTRULES`,
`*POP`, `*MSF`, `*SMTPAPI`, `*REXEC`=26), `SET` (character 4, `*ON`;
`*OFF *END *CHK`). On `SET(*ON)`: `MAXSTG` (`*APP`), `TRCFULL`
(`*WRAP`), `ADLTRC` (up to 11 of `*CMNARB *CMNTRC *DEVD *DEVMGR *JOB
*SOCKETS *SRCSINK *SYSARB *TCPIP *USER *USERDEVD`, `*NONE`), `TITLE`
(character 50, `*DFT`; also on `*OFF`), and by application `USER`,
`MAILADR`, `HOST`, `RMTNETADR`, `LCLNETADR`, `DEVD`, `DEVTYPE` (up to
6), `TRCPNT` (up to 12), `ARGLIST`, `VPNSVR` (`*KEYMGR *CNNMGR`),
`CERTTYPE` (`*ALL`), `DNS` (`*NO`), `PPPCNNPRF`, `TCPTRCDTA`
(`*PPPALL`; `*LCPNCP`), `QOSTRCTYPE` (`*ALL`; `*POLICYD *RSVPD`),
`HTTPSVR`, `INSTANCE` (`*DFT`; `*ALL`), `TRCLVL` (`*ERROR`),
`PKTTRCPNT` (`*TRAFFIC`), `CFGOBJ`, `CFGTYPE`, `JOB` (up to 16), and
the watch parameters as `TRCCNN`. Up to 99 positional parameters. The
dependency checks send `TCP4520`-`TCP4535`, `TCP452A`-`TCP452F`,
`TCP453A`-`TCP453C`, `TCP4542`, `TCP458C`-`TCP458E`,
`TCP4591`-`TCP4597`, `TCP1618`, `TCP3230` and `CPD39C1`-`CPD39C3`.

**`DMPCMNTRC`.** `CFGOBJ` (name, required), `CFGTYPE` (required;
`*LIN`=1, `*NWI`=2, `*NWS`=3), `TOSTMF` (path, required), `REPLACE`
(`*NO`; `*YES`), `FORMAT` (`*CMNTRC`, IBM's own trace form, by
default; `*PCAP`). IBM's file format is classic pcap, not pcapng.

The communications trace commands QS/400 already has were captured
too, which settles `NET_OPEN_QUESTIONS.md` "Network tools" item 2:
`STRCMNTRC`'s `MAXSTG` is 128K by default (`*MIN`, `*MAX`, 128K to 4G,
the value in KB), and it has `CMNTRCOPTS` (`*ALLDTA` and the remote
controller, MAC, SAP, protocol and address filters), `RMTCTL`,
`RMTMAC`, `RMTSAP`, `LCLSAP`, `IPPCLNUM`, `RMTIPADR`, `LMITRCOPTS`,
`NWSTRCOPTS` and the watch parameters beside QS/400's set
(`command-definitions-71.txt`).

### Prompt control

`command/sys-cpps/tests/nettools_defs.rs` ignored `ping_prompts_f10`:
the oracle's F10 display of `PING` shows `INTNETADR` (conditioned on
`RMTSYS(*INTNETADR)`) while `RMTSYS` is blank. The primary does the
same at V7R1M0, and the other captures say what the rule is:

- F4 with nothing typed hides a conditioned parameter whose controlling
  parameter has only its default: `TRCTCPAPP` with `SET` left at `*ON`
  does not show `MAXSTG` or `TITLE`, even with `APP(*FTP)` typed
  (`prompt-trctcpapp-ftp`).
- A value typed before F4 is tested: `TRCCNN SET(*ON)` shows
  `TRCTYPE`, `TRCFULL`, `TRCTBL` and `SIZE` (`prompt-trccnn-on`), each
  other `SET` its own set; `PING RMTSYS(*INTNETADR)` shows `INTNETADR`
  (`prompt-ping-intnetadr`); `TRCTCPAPP SET(*OFF)` shows `TITLE`.
- F10 shows every conditioned parameter whose controlling parameter
  has no value at all, as well as the additional ones: `INTNETADR`
  sits above the additional parameters' heading with `RMTSYS` blank. `TRCCNN` and
  `TRCTCPAPP` have no additional parameters, and F10 is refused there
  with a message.

QS/400's prompter does this (`command/cmd/src/prompt/layout.rs`,
`pmtctl_holds`; `docs/CMD.md`): a condition is tested only against a
value that was entered (typed or from the command string), an empty
controlling parameter shows its conditioned parameters once F10 is
pressed, and F10 answers only on a command with `PMTRQS` parameters.
`ping_prompts_f10` runs; `command/cmd/tests/prompt.rs`
(`pmtctl_tests_entered_values_only`) holds the `TRCTCPAPP` cases.

### Messages

Identifiers, severities and replacement data layouts only, in
`tools/conformance/oracle/netdiag/`: `messages-qtcpmsg-71.txt` (all
2035 `QTCPMSG` identifiers at V7R1M0: 285 `TCP1`, 210 `TCP2`, 75
`TCP3`, 138 `TCP4`, 439 `TCP5`, 168 `TCP6`, 22 `TCP7`, 521 `TCP8`, 177
`TCP9`), `messages-qtcpmsg-75.txt`, `messages-qcpfmsg-71.txt` (the
`CPF39`, `CPC39`, `CPI39`, `CPD39`, `CPF36`/`CPF38` families and every
`CPD` a definition's dependency names) and `messages-qtobmsgf-75.txt`
(`QDNS/QTOBMSGF`, the `DNS0001` family, about 126 identifiers, mostly
`*VARY` data). No `DNS` identifier is in a `QSYS` message file.
Authority refusals: `TCP4583` (`*SERVICE` needed), `TCP4588` (more
authority for `TRCTCPAPP`), `TCP4544` (`ADLTRC`), `CPF39A8` (the
communications trace's `*SERVICE`).

### Authority and auditing

`TRCCNN`, `TRCTCPAPP`, `DMPCMNTRC`, `STRCMNTRC`, `ENDCMNTRC`,
`PRTCMNTRC`, `DLTCMNTRC`, `CHKCMNTRC` and `TRCINT` are `*PUBLIC
*EXCLUDE` on the primary, with `QSRV` given `*USE` on each but
`DMPCMNTRC`, and `QSRVBAS` `*USE` on `TRCTCPAPP`. `PING`, `NETSTAT`,
`WRKTCPSTS`, `TRACEROUTE` and the DNS commands are `*PUBLIC *USE`.
The CPPs check `*SERVICE` as well (the messages above); V7R5M0 has the
function usage IDs `QIBM_SERVICE_TRACE`, `QIBM_SERVICE` and
`QIBM_ALLOBJ_TRACE_ANY_USER` for it (`audit-and-usage.txt`).

A trace writes the `ST` (service tools) audit entry; its outfile
layouts `QASYSTJ4`/`QASYSTJ5` have `STFUNC` (the service tool),
`STTAPP` (the application traced), `STTRCI` (the trace option),
`STETRC` and `STTPRF`. The code values were not seen: the primary has
no `QAUDJRN`, and starting a trace there to make one was ruled out.

### The traces

`TRCCNN`, `TRCTCPAPP` and `DMPCMNTRC` run in the storage service
(`lic/slic/src/cpp/trccmd.rs`, `cpp/cmntrc.rs`) over
`lic/slic/src/stgsvc/nettrace.rs`; the tables, filters, listings and
the pcap writer and reader are `net/nettools/src/trace/`. Traces live in
memory and are gone after an IPL. Each command needs `*SERVICE` or the
function `QIBM_SERVICE_TRACE` (`CPF39A8` for `TRCCNN` and
`DMPCMNTRC`, `TCP4583` for `TRCTCPAPP`); the commands are `*PUBLIC
*EXCLUDE` with the private authorities the primary ships
(`sys_cpps::inventory::PRIVATE_USE`: `QSRV` `*USE` on `TRCCNN`,
`TRCTCPAPP` and the communications trace commands, `QSRVBAS` on
`TRCTCPAPP`), given when a command is made or replaced and when the
shipped profiles are first made. `TCP4588` and `TCP4544` are not sent:
QS/400 has no further authority to ask for and starts no additional
traces.

**`TRCCNN`.** `SET(*ON)` makes a table (`*GEN` names it `QTRCCNNnnn`;
a name in use is `CPF39C0`) and a thread reading every link's frames
(`AF_PACKET`, no link chosen) into it, `CPC3901`. `TRCTYPE(*IP)` keeps
IPv4 and IPv6, `*IPV4` and `*IPV6` one of them. `SIZE` is the table's
storage: `*MIN` 128 KB, `*MAX` and anything above it 1 GB (more is
refused). `TRCFULL(*WRAP)` drops the oldest records, `*STOPTRC` stops
the table (`CPF39A9` when it is written). `TCPDTA` selects by protocol,
local and remote port (two values are a range, inclusive), local and
remote address (an address, or an address and a prefix length) and the
line the frame came over. `SET(*OFF)` stops it and writes the listing
to `QSYSPRT` (`OUTPUT(*PRINT)`, `FMTDTA` bytes of each record's data,
the characters in `CCSID`) or, `OUTPUT(*STMF)`, to `TOSTMF` in UTF-8
(`REPLACE(*NO)` and a file there: `CPFA0A0`), `CPC3902`; `SET(*END)`
discards it, `CPC3903`. An unknown table is `CPF39C1`.

The listing is QS/400's (NEEDS-CODY: a `TRCCNN` listing of the primary
to match the layout): the table's description as labelled values, then
per record its number, `S` or `R`, length, time and the link and line,
the decoded Ethernet, ARP, IP, TCP, UDP and ICMP headers as
`PRTCMNTRC` shows them, and the data, 16 bytes a line.

Refused with `CPD0084` naming the parameter: `TRCTYPE(*SSL)`
(BLOCKED(rel): the TLS stack has no tap for plain data yet),
`SET(*FORMAT)` (BLOCKED(rel): no trace is kept as a spooled file to
format again), the watch parameters (`WCHMSG`, `WCHMSGQ`, `WCHJOB`,
`WCHLICLOG`, `WCHPAL`, `WCHTIMO`), `TRCPGM`, `TRCPGMITV`, a `RUNPTY`
other than 25, a `SIZE` above 1 GB, a `TCPDTA` value the filter cannot
read, and a `CCSID` whose characters cannot be shown. The dependency
checks are the definition's and send the captured `CPD` identifiers.

**`TRCTCPAPP`.** The applications traced are those whose servers send
records (`work/qsjob/src/work/apptrc.rs`, tags 1610 and 1611 of the
storage service protocol): `*FTP` (every command line, the password of
`PASS` hidden, every reply, the connection, the sign-on and the end),
`*TELNET` (each connection's start and end, its peer and whether it is
TLS) and `*NTP` (each poll's server, stratum, offset, delay and
decision, and each request the server answered or refused). Any other
application is `TCP45B0`. `SET(*ON)` starts it (`TCP45B2`, `TCP4580`
when it is on); `MAXSTG` in MB (`*APP`: 1 MB for `*TELNET` and `*NTP`,
4 MB for the others), `TRCFULL`, `USER` (records of other users are
not kept; telnet's and NTP's records have no user, so a `USER` keeps
none of them), `RMTNETADR` and `LCLNETADR` (an address, mask or prefix
and port; `TCP4582` for one that is not an address) select the
records. `SET(*OFF)` prints the records to `QSYSPRT` under `TITLE`
(`TCP45B3`), `*END` discards them (`TCP45B4`), `*CHK` says whether it
is on and how many records it holds (`TCP45B5`, `TCP45B6`); an
application not traced is `TCP4581`. Refused with `CPD0084`: `ADLTRC`
other than `*NONE`, `TRCPGM` and the watch parameters, and the
parameters of the applications QS/400 does not trace (`MAILADR`,
`HOST`, `DEVD`, `DEVTYPE`, `TRCPNT`, `ARGLIST`, `VPNSVR`, `CERTTYPE`,
`DNS`, `PPPCNNPRF`, `TCPTRCDTA`, `QOSTRCTYPE`, `HTTPSVR`, `INSTANCE`,
`TRCLVL`, `PKTTRCPNT`, `CFGOBJ`, `CFGTYPE`, `JOB`) when given, and a
`*UNIX` local address.

**`DMPCMNTRC`.** A communications trace `STRCMNTRC` made, as it
stands, to `TOSTMF` (tagged 65535): `FORMAT(*CMNTRC)` the trace's byte
form ("Communications trace" above), `*PCAP` a classic libpcap file
(magic `a1b2c3d4`, microseconds, link type 1, Ethernet frames, the
snapshot length the trace's `USRDTA` or the longest frame).
`REPLACE(*NO)` and a file there is `CPFA0A0`; done, `CPC3929`.

**Auditing.** Each setting writes an `ST` entry when `QAUDLVL` has
`*SERVICE` (`docs/SECURITY.md`, `AuditST`). The function codes are
QS/400's (NEEDS-CODY: the primary's codes, from an `ST` entry of each
command): `STFUNC` `TC` `TRCCNN`, `TA` `TRCTCPAPP`, `CT` `DMPCMNTRC`;
`STTRCI` `A` started, `O` ended and written, `E` ended and discarded,
`C` checked, `F` written by `DMPCMNTRC`; `STONAM` the table or the
configuration object, `STETRC` the trace types or the file's format,
`STTAPP` the application, `STTPRF` `TRCTCPAPP`'s `USER`, `STFLRP` the
stream file.

**Tests.** `cargo test -p nettools` (tables, filters, listings, pcap
both ways, the application traces' registry and listing),
`cargo test -p sys-cpps --test trace_defs` (the definitions and
authorities against the capture, the prompts against
`golden/netdiag/`; 33 prompts wait for the prompter's rules, "Prompt
control"), `cargo test -p ftp --test session` (the session's trace
without the password), the fuzz target `trccnn-filter`, and QEMU steps
224 (`TRCCNN` over a `PING` and an FTP sign-on, to `QSYSPRT` and, port
21 only, to a stream file; `*SSL` refused), 225 (`TRCTCPAPP APP(*FTP)`
over an FTP session; `*DDM` refused) and 226 (`DMPCMNTRC` as pcap,
fetched over FTP and read back; a user without `*SERVICE` refused by
the commands' authority and, given `*USE`, by the programs)
(`tools/conformance/src/trcstep.rs`).

### APIs and SQL services

`QSYSINC/H(QTOCNETSTS)` is on both releases; the `QTOCNETSTS` service
program exports `QtocLstPhyIfcARPTbl`, `QtocLstNeighborTbl`,
`QtocRmvARPTblE`, `QtocLstNetCnn`, `QtocLstNetIfc`, `QtocLstNetRte`,
`QtocLstPhyIfcDta`, `QtocRtvNetCnnDta`, `QtocRtvNetIfcDta`,
`QtocRtvTCPA` and `QtocCvtIfcID` (`apis.txt`). QS/400 has the two
neighbour lists and refuses `QtocRmvARPTblE` (`docs/SYSAPI.md` §15);
the header `QSYSINC/H(QTOCNETSTS)` at V7R5M0 is
`tools/conformance/oracle/qsysinc/H/QTOCNETSTS.txt`, whose entries are
longer than the V7R1M0 sizes below: a line name and a virtual LAN
identifier follow, 92 bytes for `ARPT0100` and 168 for `NNCT0100`.

`QtocLstPhyIfcARPTbl` takes a qualified user space (20), a format (8),
a line name (10) and the error code; the list header adds the user
space and library used and the line used (10 each). `ARPT0100`, 76
bytes an entry:

| Offset | Field | Type |
|---|---|---|
| 0 | Internet address, dotted | character 15 |
| 15 | reserved | 1 |
| 16 | Internet address | unsigned 4 |
| 20 | line type | binary 4 |
| 24 | Ethernet type | binary 4 |
| 28 | type of entry | binary 4 |
| 32 | data link connection identifier | unsigned 4 |
| 36 | routing information field valid mask | binary 4 |
| 40 | routing information field | character 18 |
| 58 | physical address | character 17 |
| 75 | reserved | 1 |

`QtocLstNeighborTbl`'s `NNCT0100`, 164 bytes: the address (character
45, at 0), its binary form (16, at 48), the link-layer address
(character 17, at 64) and its binary form (8, at 88), the line (10, at
96), then binary 4 fields at 108 (reachability state: -1 error, 1
incomplete, 2 reachable, 3 stale, 4 delay, 5 probe, 6 deleting), date
(8, at 112) and time (9, at 120), and binary 4 at 132 (error), 136
(reachable time), 140 (is a router), 144 and 148 (unicast and multicast
solicitations), 152 (first probe delay), 156 and 160 (maximum unicast
and multicast solicitations).

SQL (`sql-services.txt`): at V7R1M0 only `QSYS2.TCPIP_INFO`. At V7R5M0:
`QSYS2.DNS_LOOKUP` (table function; `SEARCH_NAME`, `DOMAIN_SERVER`
default null; columns `ADDRESS_SPACE_TYPE` character 4, `IP_ADDRESS`
varchar 45, `AUTHORITATIVE` and `AUTHENTICATED_DATA` varchar 3),
`QSYS2.DNS_LOOKUP_IP` (scalar; `IP_ADDRESS` varchar 45, returns varchar
255), `SYSTOOLS.PING` (table function written in SQL; `REMOTE_SYSTEM`
`'*INTNETADR'`, `REMOTE_IP_ADDRESS` null, `ADDRESS_VERSION_FORMAT`
`'*CALC'`, `NUMBER_PACKETS_TO_SEND` 5, `PACKET_LENGTH_TO_SEND` 256,
`WAIT_TIME` 1, `LOCAL_IP_ADDRESS` `'*ANY'`; columns `RESULT` varchar 7,
`PERCENT_SUCCESSFUL`, `PACKETS_SENT`, `RESPONSES_RETURNED`,
`ROUND_TRIP_AVG`, `ROUND_TRIP_MIN`, `ROUND_TRIP_MAX` integer,
`REMOTE_HOST_NAME` varchar 255, `REMOTE_IP_ADDRESS` varchar 45), and
the views `NETSTAT_INFO`, `NETSTAT_INTERFACE_INFO`, `NETSTAT_JOB_INFO`,
`NETSTAT_ROUTE_INFO` and `TCPIP_INFO`. There is no `QSYS2.PING` and no
trace route service. QS/400 has `SYSTOOLS.PING` as a table function of
the engine's own (`docs/SQL.md` §9), not as IBM's SQL body.

### Not captured

- `PRTCMNTRC`'s listing and a `DMPCMNTRC` file: a trace was not run on
  either oracle.
- The `ST` audit codes (above).
- The help text of every command: `QHTONCMD`, `QHSCCMD`, `QHTOCCMD`
  and `QHTOBCMD` give nothing through the API (`CPF6E3B`) and F1 on the
  primary has none to show; it would not be copied anyway.
- `WRKTCPSTS`, `TRCCNN`, `TRCTCPAPP` and `DMPCMNTRC` prompts at V7R5M0
  (`CPF9802` for pub400's profile); the primary's V7R1M0 prompts stand.

### DNS tools

The engine is `net/nettools/src/dns/`, one for every DNS client in
QS/400: `wire` messages with every record type the tools print,
`client` UDP with retries and TCP when an answer is truncated, EDNS0,
zone transfers and the search list, `tsig` transaction signatures
(HMAC-MD5, SHA-1, SHA-224, SHA-256, SHA-384, SHA-512; `-y` specs, BIND
key files and `K*.private` files), `update` the `nsupdate` language
(RFC 2136 prerequisites and updates), `dig`, `host` and `nslookup` what
each tool prints, laid out as BIND 9.16 prints it, `run` each tool from
an argument list, `resolve` names to addresses and back for SQL,
`fixture` a small authoritative server that takes updates, for the
tests and the QEMU steps, and `fuzzing` the fuzz target `dns-response`.
QSH's `dig`, `host` and `nslookup` (docs/QSH.md) are front ends over it,
and the job's resolver (`work/qsjob/src/qsh/side.rs`, the sockets'
`res_*` calls) asks through `client::search`.

**The commands.** The eight are in library `QDNS` (`PRDLIB(QDNS)`,
messages `QDNS/QTOBMSGF`, help `QHTOBCMD`) with a proxy of each name in
`QSYS` (`sys_cpps::install`, `inventory.toml`'s `lib`). Their CPPs run
in the job (`work/qsjob/src/command/dns.rs`) and work as IBM's do: the
special values map to the BIND option texts captured in the definitions
(`SHORT(*YES)` is `+short`), the CPP puts them on a command line and
runs the tool (`nettools::dns::run`). The name servers, port, protocol,
retries and search list are `CHGTCPDMN`'s unless the command names a
server. Output goes to the terminal display of an interactive job
(Enter or F3 leaves it), a spooled file of `QPRINT` in a batch job, the
service console's text, or `TOSTMF` (a stream file in UTF-8, replaced;
`DNS0042` completion). A tool that ends with a status other than 0 (no
answer, `NXDOMAIN` for `HOST`, a refused update) ends the command with
`DNS0024` after its output.

| Command | Supported | Refused (`DNS0001`, escape) |
|---|---|---|
| `NSLOOKUP`, `STRDNSQRY` | every parameter; `HOSTNAME(*NONE)` starts the session at the display, where names and `nslookup`'s commands (`server`, `lserver`, `set` with BIND 9.16's options, `exit`) are typed; a job without a display gets `CPF9B71` | none |
| `DIG`, `STRDIGQRY` | the server and port, types, classes, reverse (`*IP6INT` too), the search list, source address, batch file, IP version, TCP, the four header flags, every output switch, TSIG by `KEYFILE` or `KEYNAME`, `STOPFAIL`, `UDPTRUNC`, `NSSCH`, `TRACE`, tries, retries, dots, EDNS version and buffer size, `NOEDNS`, `BESTEFFORT`, `DNSSEC` (the `DO` bit and the records shown), `EDNSIDRQS` (NSID) | `SIGCHASE(*YES)`, `TOPDOWN(*YES)` and a `TRUSTEDKEY` file (QS/400 does not validate DNSSEC chains itself); a `SETAAFLAG` value other than `*YES` and `*NO` |
| `HOST`, `STRHOSTQRY` | every parameter | none |
| `NSUPDATE`, `RUNDNSUPD` | a batch file, or lines typed at the display (BLOCKED(rel): IBM's display was not captured; the QSH terminal display is used); TSIG, the update timeout, UDP interval and retries, TCP, debug, `TOSTMF` | `LOCALHOST(*YES)` (`nsupdate -l`: QS/400 runs no local name server with a session key) |

The interactive `NSLOOKUP` session is on the same terminal display for
the same reason. `QTOBMSGF` keeps all 125 identifiers of the capture
with their severities and data; QS/400 sends `DNS0001` (a value
refused: parameter, value), `DNS0004` (a batch file that cannot be
read: path, reason), `DNS0016` (a key that cannot be used), `DNS0024`
(the tool's status: command, last line, status), `DNS0035` (`TOSTMF`
cannot be written) and `DNS0042` (output written); the others' text
says QS/400 does not send them. Every text is Quartz-written.

**SQL.** `QSYS2.DNS_LOOKUP` and `DNS_LOOKUP_IP` go to the storage
service (`lic/slic/src/stgsvc/sqlhost.rs`), which asks through `resolve`
with `CHGTCPDMN`'s servers, search list and host table (first or last as
`HOSTSCHPTY` says); `DOMAIN_SERVER` is an address or a host table name, asked on `CHGTCPDMN`'s `PORT`.
`AUTHORITATIVE` and `AUTHENTICATED_DATA` are the answers' `AA` and `AD`
flags. An unknown name gives no rows; `DNS_LOOKUP_IP` of an address with
no name is null, of text that is not an address SQL0443. A lookup holds
the service until the servers answer (BLOCKED(rel)).

**Tests.** `cargo test -p nettools` (the engine against the fixture:
every tool's output, truncation and TCP, time-outs, TSIG, updates,
transfers), `QSH_CORPUS_FILES=net cargo test -p qsh-utils --test corpus`
(the QSH tools' output pinned before the move, byte for byte),
`cargo test -p sys-cpps --test dns_prompts` (the definitions against
`cmdd75/`, the prompts against `golden/netdiag/prompt-*-75`: the choices
view matches; the keyword view is ignored while the prompter draws
V7R1's layout), `cargo test -p sql --test services` (the SQL services
over a host), `cargo run -p build -- fuzz --target dns-response`, and
QEMU steps 221 to 223 (`tools/conformance/src/dnsstep.rs`): the
commands against the fixture on the host, a time-out, TCP after
truncation, `TOSTMF`, refusals, the SQL services, a signed update.

## Hardware resources

One process walks sysfs: the hardware resource service (`/init qshwr`,
`lic/slic/src/hwsvc/`, the table in `lic/hwrsrc`), which `slic` starts
first in the LIC phase. It names the resources once, follows
`NETLINK_KOBJECT_UEVENT` (an event of a subsystem that makes resources
walks sysfs again; a resource seen before keeps its name by device path
or key, a new one takes the next free name of its kind, one gone is *Not
detected*), and answers on `/run/qs400/hwrsrc.sock`. Names last across
IPLs and hardware changes: each is saved in the LIC partition with what
identifies the device, an Ethernet port by its permanent MAC
(docs/HARDWARE_NOTES.md "Names that last"), so a new card does not move
the `CMNnn` a line description names. `slic` (DST, the
installer, `svc.hw`), the storage service and, through its `hw_table`
request, every job (WRKHDWRSC, DSPHDWRSC, `QGYRHRL`, `QGYRHRI`) ask it.
Each resource carries its packaging parent (the nearest resource above
it in sysfs: bridge, adapter, port or unit) and its logical parent (a
port's network function, a unit's storage controller). Processors are
`PNnn` and main storage `MS01` (`*PRC`).

Every Ethernet port with a device behind it (`/sys/class/net/*/device`)
is a `CMNnn` resource, numbered at a system's first IPL in PCI address
order, then port number (`dev_port`), then interface name, so names do
not move when the kernel renames interfaces; a port added later takes
the next free `CMN` name wherever it sits. Ports are named before serial ports, which
share the `CMN` numbering. The PCI function stays `LINnn`; it takes the
type and model of its ports. Each port records its driver, PCI address
and ids, MAC, carrier and speed; the `hw` console word re-reads carrier
and speed before it prints.

Types are four characters in the Quartz range `QNxx`, which IBM does
not use, one per driver family; the model is `001`.

| Type | Driver | Description |
| --- | --- | --- |
| `QN00` | any other | Ethernet port |
| `QN01` | `virtio_net` | Virtio Ethernet port |
| `QN02` | `e1000` | Gigabit Ethernet port |
| `QN03` | `e1000e` | Gigabit Ethernet port |
| `QN04` | `igb` | Gigabit Ethernet port |
| `QN05` | `ixgbe` | 10 Gigabit Ethernet port |
| `QN06` | `i40e` | 40 Gigabit Ethernet port |
| `QN07` | `ice` | 100 Gigabit Ethernet port |
| `QN08` | `mlx5_core` | ConnectX Ethernet port |

## Sockets

ILE programs reach the kernel's sockets through IBM's socket API with
IBM's numbers, structures and `errno` values. Four pieces make it:

| Piece | Where | What |
| --- | --- | --- |
| Descriptor table | `runtime/mi/src/fd/` | one numbering per job for sockets and IFS files; `errno` and `h_errno` cells |
| Socket semantics | `net/sockets` | IBM constants and layouts, the Linux translation, port restrictions, the mark, `AF_UNIX` paths, descriptor passing, the resolver |
| Bound procedures | `runtime/sysapi/src/net/` | every export as a C-style procedure: arguments by value, a value returned |
| Service program table | `runtime/ile/src/binder/sysproc.rs` | export name to IBM service program; the binder resolves them as `*SYSTEM` imports and `DSPPGM` names the program |

### Descriptors and errno

A job has one descriptor table (`mi::fd::FdTable`, in `Job::fds`).
A number names an open description: a socket (`Kind::Socket`, the
kernel descriptor in the job process) or an IFS file (`Kind::Ifs`, the
storage service's handle). New numbers are the lowest free one;
`dup`, `dup2` and `F_DUPFD` share the description, so `O_NONBLOCK`
belongs to the description and `FD_CLOEXEC` to the number. Closing the
last number of a description calls its owner's release hook
(`SocketOps` for sockets, `IfsOps` for files, set by the IFS API
layer); `read`, `write`, `readv` and `writev` on a file number go
through `IfsOps` as well. The table holds at most 2,500 numbers
(`EMFILE` past that); `select`'s `fd_set` covers the first 200.

`errno` is a job-owned `int` (`Job::errno`) at an address that never
moves; `__errno()` returns a space pointer to it and RPG reads
`errno` through that pointer. `h_errno` is the same (`__h_errno()`).
Values are IBM's (`ifs::Errno`: 3401 `EACCES`, 3406 `EAGAIN` which is
also `EWOULDBLOCK`, 3425 `ECONNREFUSED`, ...). A Linux `errno` is
translated where the system call returns (`sockets::sys`) and nowhere
else. `strerror` returns Quartz-written text.

### Byte order

Integers in job storage are big-endian (`ABI.md` §1), as on the
machine, so a value a program stores into `sin_port` or `sin_addr` is
already in network order. `htonl`, `htons`, `ntohl` and `ntohs` are
therefore the identity, exactly as IBM's `<netinet/in.h>` defines them;
a byte swap would send `htons(80)` to port 20480. They are exported as
procedures because RPG prototypes them with `EXTPROC`.
`runtime/sysapi/tests/ile.rs` checks the bytes of a `sockaddr_in` an IR
program built with `htons` and `inet_addr`.

### Address structures

The plain call names read and write BSD 4.3 structures (`sa_family` a
2-byte field); the `qso_*98` names, which `_XOPEN_SOURCE` programs bind
to through `#pragma map`, use BSD 4.4 (`sa_len`, then a 1-byte
`sa_family`). Pointers are 16 bytes on 16-byte boundaries and `int`,
`long`, `size_t` and `socklen_t` 4 bytes, which is why `msghdr` and
`addrinfo` are as wide as they are. `hostent`, `servent`, `inet_ntoa`'s
text and `strerror`'s live in storage the job's network state owns, at
addresses that stay valid for the job (each call rewrites the same
buffer, as IBM's do); `getaddrinfo` lists live until `freeaddrinfo`.
Strings are EBCDIC, NUL-terminated. `recvmsg` delivers no ancillary
data; descriptors pass through `givedescriptor`.

### Port restrictions and the mark

Every `bind` of a TCP or UDP socket to a nonzero port asks
`sockets::PortRules` whether the job's user may have it; a refusal is
`EACCES`. TCP/IP configuration implements the trait over its
`ADDTCPPORT` list; `sockets::Restrictions` is IBM's rule over a plain
list (a port no entry covers is free; a covered one is open only to
the profiles of the entries covering it; `*NONE` is nobody).

After a successful bind the socket gets `SO_MARK` = `SOCKET_MARK`, the
value the nftables backstop lets through (see "Port restriction
backstop"). Setting `SO_MARK` needs `CAP_NET_ADMIN`. Jobs have it: slic
starts every job process as root with the full capability set and no
job drops it. A process without it (a future job that drops
privileges, or a test) passes `mark: None` in `NetSetup`; its binds
still work, but traffic to a restricted port it bound would be dropped
by the backstop, so such a process must keep `CAP_NET_ADMIN` as an
ambient capability or have the storage service bind for it. A failed
mark is logged, never a failed bind.

### AF_UNIX

`AF_UNIX` paths are IFS paths. `sockets::IfsPathMap` turns them into
host paths for the kernel (`to_host`, with whether the call binds or
connects) and back for `accept`, `getsockname` and `recvfrom`
(`to_ifs`), and is told after a bind made the socket file (`bound`).
The IFS layer implements it over its resolver, authority checks and
metadata; `sockets::RootedPaths` maps under one host directory.

### Descriptor passing

`givedescriptor(sd, target)` duplicates the kernel descriptor and
queues it for the job whose 16-byte internal identifier is `target`
(what `QUSRJOBI` returns: the job number and name in EBCDIC); the giver
keeps its own number until it closes it. `takedescriptor(source)`
waits for one from `source`, or from any job when `source` is null,
and gives it the lowest free number. The relay is the
`sockets::DescriptorPassing` trait. `sockets::InProcess` relays between
jobs of one process.

Between job processes the storage service runs the descriptor relay
(`sockets::relay`, a thread of the service on the Unix socket
`/run/qs400/fdrelay`): `givedescriptor` connects, sends the target and
its own identifier with the kernel descriptor riding `SCM_RIGHTS`, and
the relay queues it; `takedescriptor` connects and waits for one queued
for it (or for a pool of prestart jobs, which take as `*PROGRAM`). A
job's `net` setup uses `sockets::Relay` when the relay's socket exists
and `sockets::InProcess` otherwise (tests). The host server daemons
hand their connections to their prestart jobs this way
(`docs/HOSTSVR.md` "Jobs").

### Resolver

`sockets::resolver::Resolver` answers `gethostbyname`,
`gethostbyaddr`, `getaddrinfo`, `getnameinfo`, `res_query` and
`res_search`. It reads `HostConfig` at `res_init`: the host table and
the `CHGTCPDMN` attributes (`DomainConfig`: host name, `DMNNAME`,
`DMNSCHLIST`, `HOSTSCHPTY`, up to three servers, `PORT`, `PROTOCOL`,
`INITQRYINT`, `QRYTIMOUT`, retries). `HOSTSCHPTY(*LOCAL)` tries the host
table first, `*REMOTE` the servers first, each falling back to the
other. Host table names match in any case, with or without the local
domain. A name with a dot is tried as given and then in each search
domain; one without is tried in the search domains first.

The stub resolver is written here: the DNS message codec
(`resolver::codec`, compression on decode), one query per server per
round over UDP, TCP when the answer is truncated or `PROTOCOL(*TCP)` /
`RES_USEVC` asks for it. The first round waits `INITQRYINT` per
server, each later round twice as long, all within `QRYTIMOUT`. `A`,
`AAAA`, `CNAME` chains and `PTR` are understood; other records come
back raw through `res_query`. Errors are IBM's `h_errno` values
(`HOST_NOT_FOUND` 5, `NO_DATA` 10, `NO_RECOVERY` 15, `TRY_AGAIN` 20) and,
for `getaddrinfo`, `EAI_*`. Services come from `ServicesTable`
(`getservbyname`, `getservbyport`); `DefaultServices` is the shipped
table. The network path is Unix only.

### Linux only

The socket calls themselves (`sockets::sys` over rustix, socket2 for
`SO_MARK`) exist only on Linux; elsewhere every call is `ENOSYS` and
no descriptor can exist. The resolver's network path needs Unix. The
constants, layouts, the codec, port rules, path maps, the host-table
resolver and the descriptor table work everywhere.

### Tests

- `net/sockets/tests/spec.rs`: the tables below against `consts::ALL`
  and `layout::layouts()`.
- `net/sockets/tests/codecs.rs`: what the codecs write (`sockaddr_in`
  and `sockaddr_in6` in both forms, `timeval`, `linger`, `pollfd`, the
  `hostent`, `servent` and `addrinfo` images) and the `msghdr` and
  `iovec` offsets the APIs read, against the same tables.
- Unit tests: layouts and codecs, the DNS codec, port rules, path maps,
  services, the resolver over the host table; `mi::fd` for the table.
- `net/sockets/tests/linux.rs` (Linux): TCP echo, UDP, `AF_UNIX` under a
  path map, non-blocking sockets and `poll`, options, port refusals,
  descriptor passing between two jobs, `getaddrinfo("localhost")`.
- `net/sockets/tests/dns.rs` (Unix): the resolver against a name server
  on loopback the test runs.
- `runtime/sysapi/tests/ile.rs` (Linux): IR programs doing an HTTP
  client exchange, a refused connect read through `__errno()`, and a
  UDP round trip with pointer arguments on the stack.

### Constants

IBM's values, from `QSYSINC` (`SYS/SOCKET`, `NETINET/IN`,
`NETINET/TCP`, `SYS/POLL`, `SYS/IOCTL`, `H/FCNTL`, `H/NETDB`,
`H/RESOLV`, `ARPA/NAMESER`).

| Name | Value |
| --- | --- |
| `AF_UNSPEC` | 0 |
| `AF_UNIX` | 1 |
| `AF_INET` | 2 |
| `AF_NS` | 6 |
| `AF_INET6` | 24 |
| `AF_UNIX_CCSID` | 98 |
| `AF_TELEPHONY` | 99 |
| `SOCK_STREAM` | 1 |
| `SOCK_DGRAM` | 2 |
| `SOCK_RAW` | 3 |
| `SOCK_SEQPACKET` | 5 |
| `IPPROTO_IP` | 0 |
| `IPPROTO_ICMP` | 1 |
| `IPPROTO_TCP` | 6 |
| `IPPROTO_UDP` | 17 |
| `IPPROTO_IPV6` | 41 |
| `IPPROTO_ICMPV6` | 58 |
| `IPPROTO_RAW` | 255 |
| `SOL_SOCKET` | -1 |
| `SO_BROADCAST` | 5 |
| `SO_ACCEPTECONNABORTED` | 6 |
| `SO_ACCEPTEPERM` | 7 |
| `SO_DEBUG` | 10 |
| `SO_DONTROUTE` | 15 |
| `SO_ERROR` | 20 |
| `SO_KEEPALIVE` | 25 |
| `SO_LINGER` | 30 |
| `SO_OOBINLINE` | 35 |
| `SO_RCVBUF` | 40 |
| `SO_RCVLOWAT` | 45 |
| `SO_RCVTIMEO` | 50 |
| `SO_REUSEADDR` | 55 |
| `SO_SNDBUF` | 60 |
| `SO_SNDLOWAT` | 65 |
| `SO_SNDTIMEO` | 70 |
| `SO_TYPE` | 75 |
| `SO_USELOOPBACK` | 80 |
| `SO_ACCEPTCONN` | 85 |
| `IP_OPTIONS` | 5 |
| `IP_TOS` | 10 |
| `IP_TTL` | 15 |
| `IP_MULTICAST_IF` | 20 |
| `IP_MULTICAST_TTL` | 25 |
| `IP_MULTICAST_LOOP` | 30 |
| `IP_ADD_MEMBERSHIP` | 35 |
| `IP_DROP_MEMBERSHIP` | 40 |
| `IP_DONTFRAG` | 55 |
| `IP_RECVPKTINFO` | 96 |
| `IP_PKTINFO` | 97 |
| `IPV6_V6ONLY` | 100 |
| `IPV6_RECVHOPLIMIT` | 101 |
| `IPV6_UNICAST_HOPS` | 15 |
| `IPV6_MULTICAST_IF` | 20 |
| `IPV6_MULTICAST_HOPS` | 25 |
| `IPV6_MULTICAST_LOOP` | 30 |
| `IPV6_JOIN_GROUP` | 35 |
| `IPV6_LEAVE_GROUP` | 40 |
| `IPV6_DONTFRAG` | 55 |
| `IPV6_CHECKSUM` | 105 |
| `IPV6_HOPLIMIT` | 115 |
| `IPV6_RECVPKTINFO` | 140 |
| `IPV6_PKTINFO` | 145 |
| `IPV6_TCLASS` | 190 |
| `TCP_MAXSEG` | 5 |
| `TCP_NODELAY` | 10 |
| `TCP_KEEPALIVE` | 15 |
| `MSG_DONTROUTE` | 1 |
| `MSG_OOB` | 4 |
| `MSG_PEEK` | 8 |
| `MSG_TRUNC` | 16 |
| `MSG_CTRUNC` | 32 |
| `MSG_WAITALL` | 64 |
| `MSG_EOR` | 128 |
| `IOV_MAX` | 16 |
| `SOMAXCONN` | 512 |
| `SHUT_RD` | 0 |
| `SHUT_WR` | 1 |
| `SHUT_RDWR` | 2 |
| `SCM_RIGHTS` | 1 |
| `INADDR_ANY` | 0 |
| `INADDR_BROADCAST` | 4294967295 |
| `INADDR_LOOPBACK` | 2130706433 |
| `INADDR_NONE` | 4294967295 |
| `INET_ADDRSTRLEN` | 16 |
| `INET6_ADDRSTRLEN` | 46 |
| `IPPORT_RESERVED` | 1024 |
| `POLLIN` | 1 |
| `POLLOUT` | 2 |
| `POLLPRI` | 4 |
| `POLLWRNORM` | 2 |
| `POLLRDNORM` | 16 |
| `POLLRDBAND` | 32 |
| `POLLWRBAND` | 64 |
| `POLLHUP` | 8192 |
| `POLLERR` | 16384 |
| `POLLNVAL` | -32768 |
| `POLLNORM` | 1 |
| `FD_SETSIZE` | 200 |
| `FD_SET_WORDS` | 7 |
| `FIONREAD` | 131073 |
| `FIONBIO` | 131074 |
| `FIOCCSID` | 131085 |
| `FIOASYNC` | 131075 |
| `SIOCATMARK` | 65537 |
| `F_DUPFD` | 0 |
| `F_GETFD` | 1 |
| `F_SETFD` | 2 |
| `F_GETLK` | 3 |
| `F_SETLK` | 4 |
| `F_SETLKW` | 5 |
| `F_GETFL` | 6 |
| `F_SETFL` | 7 |
| `F_GETOWN` | 8 |
| `F_SETOWN` | 9 |
| `FD_CLOEXEC` | 1 |
| `O_RDONLY` | 1 |
| `O_WRONLY` | 2 |
| `O_RDWR` | 4 |
| `O_NONBLOCK` | 128 |
| `O_APPEND` | 256 |
| `HOST_NOT_FOUND` | 5 |
| `NO_DATA` | 10 |
| `NO_ADDRESS` | 10 |
| `NO_RECOVERY` | 15 |
| `TRY_AGAIN` | 20 |
| `NETDB_MAX_HOST_NAME_LENGTH` | 255 |
| `NETDB_MAX_ARRAY_SIZE` | 64 |
| `NETDB_MAX_HOST_ADDR_ARRAY_SIZE` | 100 |
| `NETDB_MAX_ALIASES` | 4 |
| `NETDB_MAX_PROTO_NAME_LENGTH` | 32 |
| `NETDB_MAX_SERV_NAME_LENGTH` | 32 |
| `EAI_AGAIN` | 1 |
| `EAI_BADFLAGS` | 2 |
| `EAI_FAIL` | 3 |
| `EAI_FAMILY` | 4 |
| `EAI_MEMORY` | 5 |
| `EAI_NONAME` | 6 |
| `EAI_SERVICE` | 7 |
| `EAI_SOCKTYPE` | 8 |
| `EAI_SYSTEM` | 9 |
| `EAI_OVERFLOW` | 10 |
| `EAI_BADEXTFLAGS` | 11 |
| `AI_PASSIVE` | 1 |
| `AI_CANONNAME` | 2 |
| `AI_NUMERICHOST` | 4 |
| `AI_NUMERICSERV` | 8 |
| `AI_V4MAPPED` | 16 |
| `AI_ALL` | 32 |
| `AI_ADDRCONFIG` | 64 |
| `AI_EXTFLAGS` | 128 |
| `AI_MASK` | 255 |
| `NI_NOFQDN` | 1 |
| `NI_NUMERICHOST` | 2 |
| `NI_NAMEREQD` | 4 |
| `NI_NUMERICSERV` | 8 |
| `NI_NUMERICSCOPE` | 16 |
| `NI_DGRAM` | 32 |
| `NI_MASK` | 63 |
| `NI_MAXHOST` | 1025 |
| `NI_MAXSERV` | 32 |
| `RES_AAONLY` | 1 |
| `RES_DEFNAMES` | 2 |
| `RES_DNSRCH` | 4 |
| `RES_IGNTC` | 8 |
| `RES_INIT` | 16 |
| `RES_RECURSE` | 32 |
| `RES_STAYOPEN` | 64 |
| `RES_USEVC` | 128 |
| `RES_DEFAULT` | 38 |
| `MAXDNSRCH` | 6 |
| `MAXNS` | 3 |
| `MAXDNAME` | 256 |
| `NS_PACKETSZ` | 512 |
| `PACKETSZ` | 512 |
| `C_IN` | 1 |
| `T_A` | 1 |
| `T_NS` | 2 |
| `T_CNAME` | 5 |
| `T_SOA` | 6 |
| `T_PTR` | 12 |
| `T_MX` | 15 |
| `T_TXT` | 16 |
| `T_AAAA` | 28 |
| `T_SRV` | 33 |
| `T_ANY` | 255 |

### Layouts

Offsets and sizes in bytes; `sockets::layout` has the same tables.
#### `sockaddr (BSD 4.3)` (16 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 2 | `sa_family` |
| 2 | 14 | `sa_data` |

#### `sockaddr (BSD 4.4)` (16 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `sa_len` |
| 1 | 1 | `sa_family` |
| 2 | 14 | `sa_data` |

#### `sockaddr_in (BSD 4.3)` (16 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 2 | `sin_family` |
| 2 | 2 | `sin_port` |
| 4 | 4 | `sin_addr` |
| 8 | 8 | `sin_zero` |

#### `sockaddr_in (BSD 4.4)` (16 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `sin_len` |
| 1 | 1 | `sin_family` |
| 2 | 2 | `sin_port` |
| 4 | 4 | `sin_addr` |
| 8 | 8 | `sin_zero` |

#### `sockaddr_in6 (BSD 4.3)` (28 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 2 | `sin6_family` |
| 2 | 2 | `sin6_port` |
| 4 | 4 | `sin6_flowinfo` |
| 8 | 16 | `sin6_addr` |
| 24 | 4 | `sin6_scope_id` |

#### `sockaddr_in6 (BSD 4.4)` (28 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `sin6_len` |
| 1 | 1 | `sin6_family` |
| 2 | 2 | `sin6_port` |
| 4 | 4 | `sin6_flowinfo` |
| 8 | 16 | `sin6_addr` |
| 24 | 4 | `sin6_scope_id` |

#### `sockaddr_un (BSD 4.3)` (128 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 2 | `sun_family` |
| 2 | 126 | `sun_path` |

#### `sockaddr_un (BSD 4.4)` (128 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `sun_len` |
| 1 | 1 | `sun_family` |
| 2 | 126 | `sun_path` |

#### `sockaddr_storage` (304 bytes)

Opaque to callers.

#### `iovec` (32 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 16 | `iov_base` |
| 16 | 4 | `iov_len` |

#### `msghdr` (96 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 16 | `msg_name` |
| 16 | 4 | `msg_namelen` |
| 32 | 16 | `msg_iov` |
| 48 | 4 | `msg_iovlen` |
| 64 | 16 | `msg_control` |
| 80 | 4 | `msg_controllen` |
| 84 | 4 | `msg_flags` |

#### `cmsghdr` (12 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 4 | `cmsg_len` |
| 4 | 4 | `cmsg_level` |
| 8 | 4 | `cmsg_type` |

#### `linger` (8 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 4 | `l_onoff` |
| 4 | 4 | `l_linger` |

#### `timeval` (8 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 4 | `tv_sec` |
| 4 | 4 | `tv_usec` |

#### `pollfd` (8 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 4 | `fd` |
| 4 | 2 | `events` |
| 6 | 2 | `revents` |

#### `fd_set` (28 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 28 | `fdes` |

#### `ip_mreq` (8 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 4 | `imr_multiaddr` |
| 4 | 4 | `imr_interface` |

#### `ipv6_mreq` (20 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 16 | `ipv6mr_multiaddr` |
| 16 | 4 | `ipv6mr_interface` |

#### `hostent` (64 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 16 | `h_name` |
| 16 | 16 | `h_aliases` |
| 32 | 4 | `h_addrtype` |
| 36 | 4 | `h_length` |
| 48 | 16 | `h_addr_list` |

#### `hostent_data` (21008 bytes)

Opaque to callers.

#### `servent` (64 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 16 | `s_name` |
| 16 | 16 | `s_aliases` |
| 32 | 4 | `s_port` |
| 48 | 16 | `s_proto` |

#### `addrinfo` (96 bytes)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 4 | `ai_flags` |
| 4 | 4 | `ai_family` |
| 8 | 4 | `ai_socktype` |
| 12 | 4 | `ai_protocol` |
| 16 | 4 | `ai_addrlen` |
| 32 | 16 | `ai_canonname` |
| 48 | 16 | `ai_addr` |
| 64 | 16 | `ai_next` |
| 80 | 4 | `ai_eflags` |

## The TELNET client

`TELNET` (and `STRTCPTELN`) makes a 5250 session with another system
from an interactive job's display (`work/qsjob/src/command/telnet.rs`):
the TN5250 negotiation of `ui/tn5250` (terminal `IBM-3179-2`, or
`IBM-3477-FC` on a wide display; `RMTUSER` and `RMTPWD` send the RFC
4777 substitute, `RMTPWDENC(*DES7)` the DES one), then every record
passed through untouched until the remote system closes the connection
(`TCP2504`); the screen as it was comes back. `TCP101A` for a host
that is not found, `TCP10B0` when nothing takes the connection,
`TCP2591` when nothing answers in `INZWAIT`, `TCP2534` when the server
will not run 5250. BLOCKED(rel): VT and 3270 sessions and
`SSL(*YES)` are not made; their parameters are IBM's and are checked.
`STRPASTHR` is refused `CPF8933`: 5250 pass-through needs APPC, which
QS/400 does not have.

## Communications objects

`net/cmncfg` holds the pure parts: the `*LIND` payload, the names of a
line's network controller and device, what a line means to the kernel
(`link::plan`), the message identifiers and the status machine
(`status::State`). The storage service owns the objects and the status
(`lic/slic/src/stgsvc/cmn.rs`); the commands' processing programs are
`lic/slic/src/cpp/cmncmd.rs`, the job's displays
`work/qsjob/src/panels/system/config.rs` (`WRKCFGSTS`) and
`work/qsjob/src/panels/system2/cmn.rs` (`WRKLIND`, `DSPLIND`).

### Line descriptions

`CRTLINETH`, `CHGLINETH`, `DSPLIND`, `WRKLIND` and `DLTLIND` take the
parameters of the pub400 definitions
(`tools/conformance/oracle/net/pub400/command-definitions.txt`), in
their order. The capture leaves out parameters IBM documents for
`CRTLINETH` (`EXCHID`, `MAXCTL`, `COSTCNN`, `COSTBYTE`, `SECURITY`,
`PRPDLY`, `USRDFN1` to `USRDFN3`, `AUTOCRTCTL`, `AUTODLTCTL`,
`LINKSPEED`, `THRESHOLD`, `GENTSTFRM`); they are defined among the
captured ones, prompted on request (`PMTRQS`). `AGGPCY` and `AGGRSCL`
show when `RSRCNAME(*AGG)`, `NWS` and `ASSOCPORT` when
`RSRCNAME(*NWSD)`.

QS/400 acts on `RSRCNAME`, `ONLINE`, `VRYWAIT`, `AGGPCY`, `AGGRSCL`,
`ADPTADR`, `MAXFRAME`, `CMNRCYLMT` and `MSGQ`; every other parameter is
validated and stored, and what has no field of its own (`SSAP`,
`GRPADR`, `SRVOPT`, `NETCTL`, `AUT`) is kept as typed.
`EXCHID(*SYSGEN)` becomes `056` and five hexadecimal digits from the
system and line names. `CHGLINETH` refuses (`CPF2633`) to change
`RSRCNAME`, `ADPTADR`, `MAXFRAME`, `AGGRSCL` or `AGGPCY` while the line
is varied on; `DLTLIND` refuses a varied-on line (`CPF26AB`) and
deletes the controller and device automatic configuration made for it.

The payload of a `*LIND` (type `0x001D`, in `QSYS`) is a fixed record,
then the aggregated resource list (a 2-byte count and 10-byte names)
and the stored parameters as `KWD=value;` text in CP037 after a 2-byte
length.

#### `LineDescription` (272 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 8 | Magic | `QSCMLIND` in ASCII |
| 8 | 2 | Version | 1 |
| 10 | 1 | Online | `ONLINE(*YES)` |
| 11 | 1 | AutoCrtCtl | `AUTOCRTCTL(*YES)` |
| 12 | 1 | GenTstFrm | `GENTSTFRM(*YES)` |
| 13 | 1 | Reserved | zero |
| 14 | 2 | VryWait | seconds, 0 `*NOWAIT` |
| 16 | 10 | RsrcName | `CMNnn`, `*AGG`, `*NWSD` |
| 26 | 10 | Bridge | |
| 36 | 10 | AggStd | `*ETHCHL`, `*LNKAGG` |
| 46 | 10 | AggPcy | `*DFT`, `*SRCPORT`, `*DESTPORT`, `*SRCDESTP`, `*RNDRBN` |
| 56 | 10 | NwsName | |
| 66 | 2 | NwsPort | |
| 68 | 10 | AssocPort | |
| 78 | 12 | AdptAdr | `*ADPT` or 12 hexadecimal digits |
| 90 | 10 | EthStd | |
| 100 | 10 | LineSpeed | |
| 110 | 10 | Duplex | |
| 120 | 4 | MaxFrame | 1496 to 8996 |
| 124 | 2 | MaxCtl | |
| 126 | 8 | ExchId | |
| 134 | 10 | Threshold | |
| 144 | 10 | LinkSpeed | |
| 154 | 1 | CostCnn | |
| 155 | 1 | CostByte | |
| 156 | 10 | Security | |
| 166 | 10 | PrpDly | |
| 176 | 1 | UsrDfn1 | |
| 177 | 1 | UsrDfn2 | |
| 178 | 1 | UsrDfn3 | |
| 179 | 1 | Reserved2 | zero |
| 180 | 4 | AutoDltCtl | minutes, `0xFFFFFFFF` for `*NONE` |
| 184 | 2 | RcyCount | `0xFFFF` for `*SYSVAL` |
| 186 | 2 | RcyInterval | minutes |
| 188 | 10 | MsgqName | `*SYSVAL`, `*SYSOPR` or a name |
| 198 | 10 | MsgqLib | |
| 208 | 50 | Text | |
| 258 | 14 | Reserved3 | zero |

### Network controllers and devices

The first vary on of a line makes, by automatic configuration, a
network controller (`*CTLD` type `*NET`, attached to the line) and a
TCP/IP device under it (`*DEVD` class `*NET`, type `*TCPIP`), as IBM
does for TCP/IP over a LAN line. Both are named from the line, as the
pub400 configuration shows (line `LINETH` with controllers `LINETNET`,
`LINETNET00` to `LINETNET02` and devices `LINETTCP`, `LINETTCP00`):
the first five characters of the line name and `NET` (controller) or
`TCP` (device); when that name is taken by any controller, device or
another line's attachment, a two-digit suffix from `00` to `99` is
added. Controller and device are named independently, so `LINETNET02`
can hold `LINETTCP00`. They are marked as made by automatic
configuration (`Auto` in the controller payload, `Virtual` in the
device's) and go with their line. `CPC2629` and `CPC2630` report them.
`AUTOCRTCTL` is stored only: it is about APPC controllers, which this
release has none of.

The virtual workstation controller `QPACTL01` of Phase 8 and its
displays stay as they were; `WRKCFGSTS` and `VRYCFG` show and vary
them next to the lines' objects, their status from their descriptions.

### Status

Statuses live in the storage service, never on disk: every IPL starts
with every line varied off. `cmncfg::State` holds each line with its
controllers and devices; the service keeps it behind a lock shared
with a thread that reads `RTNLGRP_LINK` events (`stgsvc/cmn/kernel.rs`).

| Status | When |
|---|---|
| `VARIED OFF` | after IPL, `VRYCFG STATUS(*OFF)`, a failed vary on |
| `VARY ON PENDING` | while a vary on brings the interface up |
| `VARIED ON` | up, no carrier yet |
| `ACTIVE` | carrier present |
| `RCYPND` | carrier lost within `CMNRCYLMT`: waiting for it to return |
| `RCYCNL` | carrier lost more often than `CMNRCYLMT` allows |
| `FAILED` | carrier lost with `CMNRCYLMT(0 ...)`: no recovery |
| `VARY OFF PENDING` | defined; a vary off is immediate here |

`CMNRCYLMT(count interval)` counts carrier losses within the last
`interval` minutes (0: since the vary on); `*SYSVAL` takes
`QCMNRCYLMT`. A loss within the count is `RCYPND`, and the carrier
coming back makes the line `ACTIVE` again; the loss past the count is
`RCYCNL`, after which only a vary off and on brings it back. A
controller or device shows its line's status while its own switch is
on (`VRYCFG CFGTYPE(*CTL|*DEV)`, or `RANGE(*NET)` of the line), else
`VARIED OFF`.

Messages go to the line's message queue (`MSGQ`; `*SYSVAL` and
`*SYSOPR` are `QSYS/QSYSOPR`, there is no `QCFGMSGQ` yet) from job
`QSYSARB`, with IBM's identifiers and data layouts from the pub400
`QCPFMSG` and Quartz texts:

| Event | Message |
|---|---|
| carrier present (vary on, or back) | `CPF5908`, controller `&1` contacted on line `&2` (informational) |
| carrier lost, recovery started (`RCYPND`) | `CPI5917`, automatic recovery started for controller `&1` |
| carrier lost past the limit (`RCYCNL`) or with none (`FAILED`) | `CPA58EE` inquiry in the 40-variable layout (`&23` line, `&24` controller), replies `C G R`, default `C` |

`RTVCFGSTS` codes are IBM's: 0 varied off, 10 vary off pending, 20
vary on pending, 30 varied on, 50 sign-on display, 60 active, 80
recovery pending, 90 recovery cancelled, 100 failed.

### Vary

`VRYCFG CFGOBJ(...) CFGTYPE(*LIN|*CTL|*DEV) STATUS(*ON|*OFF)` with
`RANGE` and `VRYWAIT` (the captured definition; `*RESET`, `*NWS` and
the media library values are refused with `CPF2640`). A vary on of a
line:

1. `VARY ON PENDING`; the network controller and device made if
   missing.
2. `link::plan`: the port's interface from the `CMNnn` resource
   (`hwrsrc`), or a bond for `RSRCNAME(*AGG)`; MTU `MAXFRAME` + 4 (the
   1496 default is the 1500-byte Ethernet); the address from `ADPTADR`
   unless `*ADPT`.
3. Netlink: for an aggregate the bond `agg<line>` (lower case, cut to
   15 characters) with mode `balance-xor` for `*ETHCHL` (`*RNDRBN`:
   `balance-rr`) or `802.3ad` for `*LNKAGG`, transmit hash layer 2 for
   `*DFT` and layer 3+4 otherwise, its ports enslaved; the MTU and
   address set while the interface is down; the interface up.
4. With `VRYWAIT` (the command's, else the line's) seconds the vary
   waits for the carrier; the carrier is then read under the status
   lock, so an event the thread saw while the line was pending is not
   lost. `ACTIVE` with a carrier, else `VARIED ON`.

A vary off takes the interface down (a line's bond is taken apart and
deleted). `CPC2607`/`CPC2608` (line), `CPC2609`/`CPC2610`
(controller) and `CPC2605`/`CPC2606` (device) complete; a refusal is a
diagnostic (`CPD2645`, `CPD2646`, `CPD26D4`, `CPD2659`, ...) and the
escape `CPF2640`.

802.1Q: no IBM line parameter names a VLAN; an interface does, as
`ADDTCPIFC LIND`'s second element, kept in the pub400 interface file
`QATOFIPF`'s VLAN identifier (`TFVLANID`). Starting the interface
(`tcpcfg::apply`, `bring_up`) makes the sub-interface `<parent>.<id>`
on the line's port, and ending it removes it.

**In a QS/VS partition** the host's switch port passes only the MAC
address the partition's profile gives the adapter: that is the host's
protection between partitions, and the host records a changed address
without passing it on. So `ADPTADR` other than `*ADPT`, and an
aggregate line (`RSRCNAME(*AGG)`, whose bond puts one address on all
its ports), lose their traffic in a partition: there the adapter's
address is the one its profile gives. `CRTLINETH` and `CHGLINETH` take
them as on any system; the line varies on and nothing arrives.

At service start the lines described `ONLINE(*YES)` are varied on with
`RANGE(*NET)` and no wait. The kernel's boot-time `bond0` (built-in
bonding makes one; the baked command line cannot set `max_bonds=0`) is
deleted then, unless something is enslaved to it; `dummy0` is left
alone and unused.

### Displays and requests

`WRKCFGSTS` (`QUICFG`), `WRKLIND` and `DSPLIND` (`QUILIND`) match the
pub400 captures in `tools/conformance/golden/phase10/cmn`
(`ui/uim/tests/cmn_panels.rs`): objects indented two columns a level,
the job column (name, user, number) or with F11 the type column, two
key sets switched by F24; `DSPLIND` shows each value after its keyword
until F11, an aggregated line on `DSPLINDA` with its policy and ports.
Without a display the service answers the same commands as text.

| `stg` tag | Request |
|---|---|
| 1180 | `cmn_panel(what, args)`: `CFGSTS` (type, description, range, status), `LIND` (generic name), `DSPLIND` (line) |
| 1181 | `cfg_status(name, ty)`: `RTVCFGSTS`'s code and text |
