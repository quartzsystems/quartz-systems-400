# QS/400 patches to rust-smb-server

This directory is [rust-smb-server](https://github.com/paltaio/rust-smb-server)
0.12.2 from crates.io (MIT, `LICENSE`, copyright Palta.io), committed
unmodified in `3e314c0e9` ("Vendor rust-smb-server 0.12.2 unmodified";
0.10.0 was `8c1a0bdc4`), without the crate's `.github/`, `Cargo.lock`,
`Cargo.toml.orig` and `.cargo_vcs_info.json`. It is excluded from the
workspace (`Cargo.toml` `exclude`), so the workspace's lints do not apply
to it, and is used by `net/netserver` with `default-features = false` (no
`localfs`, no `discovery`, no `s3`, no `encryption`).

Each change is marked `QS/400:` in the source. `git diff 3e314c0e9 --
net/smb-server` shows all of them. They are candidates for upstream.

| Patch | Files | Why |
|---|---|---|
| Logon verifier | `src/verifier.rs` (new), `src/proto/auth/ntlm.rs` (`authenticate_with`, `local_session_base_key`), `src/handlers/session_setup.rs`, `src/builder.rs` (`logon_verifier`), `src/server.rs` (`ServerConfig::verifier`), `src/lib.rs` | The server keeps its users as NT hashes in memory. On QS/400 the NT hash stays in the storage service (`docs/NETSERVER.md` section 5), so the server hands the NTLMv2 response to a `LogonVerifier`, which returns the session base key and the profile name. Without a verifier the server behaves as upstream |
| Any-user grant | `src/builder.rs` (`Share::any_user`), `src/server.rs` (`ShareAcl::authorize`, `add_share`), `src/verifier.rs` (`ANY_USER`) | On QS/400 every signed-on profile may connect to a share and the IFS authorities decide the rest; upstream grants shares only to named users |
| One connection | `src/server.rs` (`SmbServer::serve_connection`) | `QZLSSERVER` accepts and hands each connection to its own `QZLSFILE` job (`docs/NETSERVER.md` section 3), which serves it with this |
| Guest logons and the client address for the verifier | `src/verifier.rs` (`Logon::guest`, `LogonVerifier::verify_from`), `src/proto/auth/ntlm.rs` (`authenticate_with` takes `Option<Option<key>>`), `src/handlers/session_setup.rs`, `src/conn/state.rs` (`Session::keyless`), `src/dispatch.rs`, `src/handlers/tree_connect.rs` | NetServer's guest profile: an unknown user name signs on as the guest profile, an `IS_GUEST` session named for the profile with no key, so nothing is signed or encrypted and its MIC is not checked; the share grants apply to the profile; `verify_from` gives the verifier the connection's address for the audit entry |
| Share modes to the backend | `src/backend.rs` (`OpenOptions::share_access`), `src/handlers/create.rs`, the `OpenOptions` literals in `src/` (`src/tests/aapl.rs`'s Unix-only ones too) and `tests/suites/files_create_action.rs` | one `QZLSFILE` job per client connection: share modes the server keeps in its own table do not reach other jobs, so the backend also opens the IFS descriptor with the share mode |
| Byte-range locks to the backend | `src/backend.rs` (`Handle::lock_range`, `Handle::unlock_range`), `src/handlers/lock.rs` | as above, for locks: after the server grants a lock in its table the backend takes it in the IFS too, and a refusal there undoes it |
| Minimum dialect | `src/builder.rs` (`min_dialect`), `src/server.rs` (`ServerConfig::min_dialect`), `src/handlers/negotiate.rs` (`select_dialect`), `src/handlers/ioctl.rs`, `src/dispatch.rs` | NetServer's SMB2 minimum dialect attribute |
| Print shares | `src/builder.rs` (`Share::print`), `src/server.rs` (`ShareBindings::is_print`, `print_files`), `src/handlers/tree_connect.rs` (share type PRINT), `src/handlers/create.rs` (every CREATE makes `PRINTnnnnnnnn`), `src/rpc/srvsvc.rs` (`STYPE_PRINTQ`) | NetServer print shares; upstream has disk shares and IPC$ only |
| Durable opens across `serve_connection` | `src/server.rs` (`serve_connection` keeps them; `disconnected_opens`, `client_guids`, `finish`), `src/files/durable.rs` (`disconnected`, `disconnected_clients`) | `QZLSSERVER` routes a reconnecting client back to the job holding its durable opens (`docs/NETSERVER.md` section 3); the job ends once it serves no connection and keeps no open |
| Domain and server comment | `src/builder.rs` (`domain`, `comment`), `src/server.rs`, `src/handlers/session_setup.rs` (the CHALLENGE's NetBIOS domain), `src/rpc/srvsvc.rs` (SERVER_INFO_101's comment) | NetServer's domain (workgroup) and text attributes |
| NetBIOS keepalives | `src/conn/reader.rs` | on port 139 clients send SESSION KEEP ALIVE packets between messages; upstream closed the connection on them |
| Leases shared with other processes | `src/outside.rs` (new: `LeaseKey`, `LeaseObserver`), `src/backend.rs` (`Handle::lease_limit`), `src/handlers/create.rs` (the grant capped by it), `src/files/table.rs` (`StateGuard` reports a file's leases when they change or a grant asks; `FileState::break_outside`, `FileTable::break_outside`), `src/server.rs` (`SmbServer::break_leases`, `ShareBindings::observer`, `ServerConfig::lease_observer`), `src/builder.rs` (`lease_observer`), `src/lib.rs` | each `QZLSFILE` job keeps its leases in its own process, but other jobs (another client's job, FTP, programs) change the same files (`docs/NETSERVER.md` section 6): the job puts every lease in the IFS's lease table as the observer hears it, caps a grant by what other jobs hold and have open, and breaks a file's leases when another job's change orders it. Without an observer and a limit the server behaves as upstream |
| Tree changes from a backend watch | `src/files/watch.rs` (`deep_change`, `WatchTable::hear_deep`), `src/backend.rs` (`Handle::watch` docs) | QS/400's IFS reports changes below a watched directory made by other jobs (`docs/NETSERVER.md` section 6), so a client's tree watch hears them; upstream drops a reported name that is not one component |
| Tree admission and the sessions' view | `src/admission.rs` (new: `TreeAdmission`, `TreeRequest`, `SessionView`, `TreeView`), `src/builder.rs` (`tree_admission`), `src/server.rs` (`ServerConfig::admission`, `ShareBindings::share_type`, `SmbServer::sessions`, `SmbServer::end_session`), `src/handlers/tree_connect.rs`, `src/lib.rs` | NetServer counts a share's users across the `QZLSFILE` jobs (the storage service's session table), so the application admits each tree connect (a refusal is `STATUS_REQUEST_NOT_ACCEPTED`), reads the sessions, trees and open counts it reports, and ends a session `QZLSENSS` names |
| 8.3 short names | `src/short_name.rs` (new: `is_8dot3`, `needs_short_name`, `candidate`, `assign`, `resolve`), `src/backend.rs` (`FileInfo::short_name`, `Handle::short_name`), `src/info_class.rs` (ShortName of FileBothDirectoryInformation and FileIdBothDirectoryInformation), `src/handlers/query_info.rs` (FileAlternateNameInformation), the `FileInfo` literals in `src/`, `src/lib.rs` | Windows clients ask for short names (`dir /x`, older programs, FileAlternateNameInformation); the IFS stores none, so the backend gives each entry one made by `short_name::assign` from its file number (Windows' hash form, stable while the directory keeps it unique; `docs/NETSERVER.md` section 6) and opens a file by it. Without them every listing carries an empty ShortName and the query fails with STATUS_OBJECT_NAME_NOT_FOUND, as upstream |
| Fuzzing feature | `Cargo.toml` (`fuzzing`), every `cfg(fuzzing)`, `src/lib.rs` (`fuzzing::frames`, `fuzzing::messages`) | `smb_server::fuzzing` for `tools/fuzz`, which builds without `--cfg fuzzing`; `frames` serves a client's bytes on a fresh connection as the reader does and `messages` runs the pre-authentication parsers (`tools/fuzz` targets `smbconn` and `smbmsg`) |
| spoolss | `src/print.rs` (new: `PrintService`, `PrintJob`, `PrinterInfo`, `DriverFiles`, `DocInfo`, `JobInfo`, `PrintError`), `src/rpc/spoolss/` (new: the MS-RPRN calls, custom-marshaled INFO structures, forms, handles, a print service in memory for tests and fuzzing), `src/rpc/mod.rs` (`Interface`), `src/rpc/pdu.rs` (`SPOOLSS`), `src/rpc/association.rs` (the interface a pipe binds, its request size limit), `src/rpc/ndr.rs` (u16, handles, byte arrays, longer strings), `src/rpc/pipe.rs` (the pipe's interface and handles), `src/handlers/pipe.rs` (CREATE and FSCTL_PIPE_WAIT of `spoolss`), `src/builder.rs` (`print_service`), `src/server.rs` (`ServerConfig::print_service`), `src/lib.rs` (`print`, `fuzzing::spoolss_request`) | Point and print (`docs/NETSERVER.md` section 7): `\pipe\spoolss` on IPC$ serves the print spooler calls Windows uses to connect a printer and print through it, over a `PrintService` the application implements. Without one the pipe does not exist, as upstream |
| rustfmt over missing files | `src/encrypted/mod.rs` (`#[rustfmt::skip]` on `wycheproof_gcm` and `wycheproof_siv`) | the published crate leaves out the two test-vector files these test-only modules name, and `cargo fmt --all` follows every module declaration, whatever its `cfg` |
| Tests | `tests/qs400_hooks.rs`, `tests/qs400_patches.rs`, `tests/qs400_spoolss.rs`, `tests/qs400_leases.rs`, `tests/qs400_notify.rs`, `tests/qs400_short_names.rs`, `Cargo.toml` (`[[test]]` entries) | the hooks and patches above; spoolss over a connection; leases observed, capped and broken from outside; tree changes from a backend; short names in listings, the alternate name and opens |

## Tests

`cargo test --no-fail-fast` in this directory (target dir outside the tree), at
0.12.2 on Windows from PowerShell: 1560 pass, none fail. Under Git Bash
the upstream Windows-host test
`files_eas_windows::listings_report_reparse_points_as_their_opens_do`
fails (its `mklink` call), with and without the patches.

## Upstream watch

This crate is a path dependency, so no advisory database or Dependabot
will ever name it, and it is the largest parser of bytes from the network
before sign-on in the system. Its upstream is watched instead.

Vendored: 0.12.2 (crates.io, published 2026-12-03; taken 2026-12-15).

Compared through: 0.12.2 (2026-12-12)

The line above is machine-read: `ci/smb-upstream.sh`, run weekly by
`.github/workflows/smb-upstream.yml` (read-only, no secrets), asks
crates.io for the newest `smb-server` and fails when it is newer than
the version recorded there. Moving it on records that a release was
compared, not that it was taken.

Releases after 0.10.0, compared on 2026-12-12 (`diff -r` of the
published crates; upstream keeps no changelog in the crate):

| Release | Published | What changed |
|---|---|---|
| 0.11.0 | 2026-11-13 | an `s3` feature (an S3 bucket as a share), `src/host.rs` split out of `localfs`; protocol code unchanged |
| 0.12.0 | 2026-11-17 | an `encryption` feature (an encrypted backend, `aes-siv`), `aes-gcm` raised to 0.10.3, rename documentation (MS-FSA 2.1.5.15.12), more `s3`; protocol code unchanged |
| 0.12.1 | 2026-11-18 | `localfs` and `s3` only: name spelling on create and rename, Windows directory and trash handling |
| 0.12.2 | 2026-12-03 | delete on close removes the file the open was on: `ShareBackend::unlink_open(path, file_index)`, called from `src/files/table.rs`, so a file renamed onto the name while the delete was pending survives; the default falls back to `unlink(path)` |

From 0.10.0 to 0.12.2 nothing under `src/proto/`, `src/conn/`,
`src/dispatch.rs`, `src/handlers/` or `src/rpc/` changed: the
pre-authentication surface QS/400 compiles is the same. The
security-relevant change: 0.12.2's delete on close by file identity
closes a race in which one client's pending delete removes another
file. `aes-gcm` 0.10.3 is the release that fixed RUSTSEC-2023-0096;
QS/400's `Cargo.lock` already resolves 0.10.3. The `s3` and
`encryption` features are off, so their dependencies (`hyper`,
`rustls` with `ring`, `aes-siv`, `zeroize`) are not in QS/400's graph.

Decided 2026-12-15 (Cody): 0.12.2 taken, for its delete-on-close fix.
The `QS/400:` patches carried over unchanged (`src/files/table.rs` takes
upstream's change beside QS/400's lease reporting), and
`net/netserver`'s IFS backend implements `unlink_open`: it removes the
name only while the IFS file ID found there (`Qp0lGetAttr`'s `*FILEID`,
the xfs handle's file number and generation) is the one the open
reported, and leaves a file put under the name meanwhile. The check
and the removal are two IFS requests in the job's IFS thread; a
change by another job between them is not caught (the IFS has no
removal conditional on a file ID).

### Taking an upstream release

1. Download the release from crates.io (`curl -sL -A <client name>
   https://static.crates.io/crates/smb-server/smb-server-X.Y.Z.crate`)
   into an empty directory outside the tree and unpack it there.
2. Read upstream's changes since the vendored version (`diff -r` of the
   two published crates, and the repository's commits); note each one
   that touches parsing, authentication, signing, encryption, limits or
   path handling in the table above.
3. Commit the release unmodified over this directory, keeping this file
   (one commit, so the next `git diff` shows only QS/400's changes);
   then reapply the `QS/400:` changes (`git diff 3e314c0e9 --
   net/smb-server` lists them, the table above says why each exists;
   `git apply --3way` of the upstream diff between the two published
   crates does most of it) and keep upstream's Windows, macOS,
   discovery, `s3` and `encryption` code even though QS/400 does not
   compile it.
4. Raise the version here, in `Cargo.toml` and in `net/netserver`,
   `tools/smbtest` and `tools/smbprobe` (`=X.Y.Z`), and move `Compared
   through:` and the commit named at the top of this file.
5. Run this directory's tests, `cargo test -p netserver`, `tools/smbtest`
   (loopback), `tools/smbprobe`, the `smb`, `smbconn`, `smbmsg` and `nbss`
   fuzz targets and QEMU steps 166 to 171.

A release only compared, not taken, moves `Compared through:` and adds
its row to the table.
