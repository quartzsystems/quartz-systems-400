# PTFs

A program temporary fix replaces objects of a licensed program, and
sometimes the Licensed Internal Code, without reinstalling it. QS/400
PTFs are named `QS` and five digits (`QS00001`), cumulative packages
`C` + `yyddd` + `110`, PTF groups `QS99nnn`, as the `release` crate
defines. This document is the PTF format (Quartz's own), the states
(IBM's), how apply and remove work, and the slots a LIC PTF uses.
`ptf/ptf/tests/spec.rs` checks the layouts against the tables here.

## 1. Format

A PTF is a save stream (`docs/SAVE_FORMAT.md`, kind 8) and nothing else:

1. object 0, type `0xFFF0` (`*PTFHDR`, never stored): typed part 16 is
   the `PtfHeader` with its lists, typed part 17 the cover letter
   (UTF-8 text, Quartz-written);
2. the replacement objects, in save order, each with its library;
3. with a LIC replacement: an object of type `0xFFF1` (`*LICIMG`, never
   stored) whose space part is the new UKI;
4. data migration programs: ordinary `*PGM` objects that the header
   names.

Every object is signed (`SAVE_FORMAT.md` §5) by the key the system
trusts for system objects; the header object too, so its digest covers
the header and the cover letter. A PTF whose objects do not verify is
not loaded (`LODPTF`, `CPF3586`).

### `PtfHeader` (128 bytes)

Then `prereq_count` × `PtfRef`, `coreq_count` × `PtfRef`,
`supersedes_count` × `PtfRef`, `exit_count` × `ExitProgram`.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 8 | magic | `QS400PTF`, ASCII |
| 8 | 2 | version | 1 |
| 10 | 1 | kind | 0 immediate, 1 delayed (applied at the next IPL) |
| 11 | 1 | flags | bit 0 replaces the LIC, bit 1 has migration programs, bit 2 cover letter only |
| 12 | 8 | ptf | `QSnnnnn`, ASCII |
| 20 | 7 | product | product ID, `QS00SS1`, ASCII |
| 27 | 4 | option | `0000` for `*BASE`, ASCII |
| 31 | 6 | release | `VxRyMz`, ASCII |
| 37 | 4 | load | load ID, `5050` for code, ASCII |
| 41 | 6 | target_release | the oldest release it applies to, ASCII |
| 47 | 1 | reserved | 0 |
| 48 | 8 | created | Unix seconds |
| 56 | 2 | prereq_count | |
| 58 | 2 | coreq_count | |
| 60 | 2 | supersedes_count | |
| 62 | 2 | exit_count | |
| 64 | 4 | object_count | replacement objects in the stream |
| 68 | 4 | store_format | the store format version a migration program brings the system to, 0 for none |
| 72 | 56 | reserved2 | 0 |

### `PtfRef` (16 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 8 | ptf | `QSnnnnn`, ASCII |
| 8 | 7 | product | ASCII |
| 15 | 1 | reserved | 0 |

### `ExitProgram` (32 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 10 | library | CP037 |
| 10 | 10 | program | CP037 |
| 20 | 1 | when | 0 before apply, 1 after apply, 2 before remove, 3 after remove, 4 data migration |
| 21 | 11 | reserved | 0 |

## 2. States

The status `DSPPTF` shows, IBM's names:

| Status | Meaning here |
|---|---|
| Not loaded | ordered or known, not on the system |
| Loaded | `LODPTF` checked it and keeps it; nothing applied |
| Temporarily applied | its objects are in place; the replaced ones wait in `QRPLOBJ` |
| Permanently applied | applied, and the replaced objects are gone |
| Temporarily removed | removed after a temporary apply; the PTF is still loaded |
| Permanently removed | removed and its save file deleted |
| Superseded | a later PTF that supersedes it is loaded |
| Damaged | its save file or a replaced object did not verify |
| Apply at next IPL | a delayed PTF waiting for the IPL that applies it |
| Remove at next IPL | waiting for the IPL that removes it |
| On order | `SNDPTFORD` asked for it |
| Save file only | its save file is here, not loaded |
| Cover letter only | only the cover letter is here |

## 3. Apply and remove

- `LODPTF` checks the signatures, the product, option and release, and
  the prerequisites that must already be loaded, then keeps the stream
  as save file `QGPL/QSnnnnn` and records the PTF as Loaded. Loading a
  PTF that supersedes others marks those Superseded.
- `APYPTF APY(*TEMP)` of an immediate PTF: each replacement object
  that exists is moved to `QRPLOBJ` under a generated name (its
  original library, name and type recorded), the new object restored
  in its place with its signature; migration programs run; the PTF is
  Temporarily applied. One object failing puts every moved object back.
- A delayed PTF (`DELAYED(*YES)`, or a LIC PTF) becomes Apply at next
  IPL; the IPL applies it before the OS phase (`C6004xxx`, §5).
- `APYPTF APY(*PERM)`: the `QRPLOBJ` copies are deleted.
- `RMVPTF RMV(*TEMP)`: the replacement objects are deleted and the
  `QRPLOBJ` copies moved back: Temporarily removed. `RMV(*PERM)` also
  deletes the save file: Permanently removed. A PTF that another
  applied PTF names as a prerequisite cannot be removed alone.
- Prerequisites must be applied first or in the same request;
  co-requisites are applied together; a superseded PTF is not applied.

## 4. Groups and cumulative packages

A PTF group is a TOML manifest (`QS99nnn`, level, text, PTFs, related
groups) signed by the build key. Its status comes from its PTFs:
Installed when each is applied or superseded, Apply at next IPL when
any waits for the IPL, Not installed when any is missing, Error when
any is damaged, Unknown when the manifest does not verify. A cumulative
package is a group named `Cyyddd110` that lists the current PTF of
every product on the media.

## 5. Slots and IPL codes

A LIC PTF writes its UKI into the inactive slot of the ESP (the A/B
slots, `docs/PHASE1.md`) and records Apply at next IPL; the IPL that
boots the other slot makes the PTF Temporarily applied. Removing it is
an IPL from the slot that still holds the old image; a permanent apply
copies the new image into both slots. A power loss before the apply
IPL finishes leaves the old slot bootable, so the next IPL retries.

| SRC | Meaning |
|---|---|
| `C6004501` | applying delayed PTFs |
| `C6004502` | removing PTFs marked for the next IPL |
| `C6004503` | a LIC PTF took effect from the other slot |
| `C6004504` | a delayed PTF failed to apply; it is Damaged |

### How the slots are switched

`ptf::slot` is the logic, over two traits a test fakes: the ESP
(`lic/slic/src/cpp/ptflic.rs` writes the slot file through
`diskimg::fat::write_file`, a new file renamed over the old, then
`fsync`) and the firmware (`lic/slic/src/platform/efivar.rs`: efivarfs,
mounted on first use). The state is IPL state, so it is in the LIC
record, TLV `0x0107`: the slot IPLs boot by default, the PTF waiting
for its slot, a removal waiting, and each temporarily applied LIC PTF
with the slot that holds it. In a partition with no firmware the boot
choice itself goes into the record too (TLV `0x010B`, docs/PHASE1.md
"The side of the next IPL in a partition"), where `BootNext` and
`BootOrder` are named below.

- `APYPTF` of a LIC PTF writes its image (slot A's build, or slot B's
  when the PTF carries one, `Package::lic_b`) into the slot not booted
  and records it pending only once the write is durable.
- At power down `slic` sets `BootNext` to that slot's entry
  (`Boot5141` slot A, `EFI/BOOT/BOOTX64.EFI`; `Boot5142` slot B,
  `EFI/QS400/B.EFI`; both written when missing). `BootNext` is used
  once, so an IPL that dies before it ends leaves the next power-on on
  the default slot, which still holds the old image; the PTF stays
  Apply at next IPL and the next power down arms it again.
- The IPL that comes up on the pending slot (the service's
  `ipl_pending`) makes the PTF Temporarily applied, puts the slot's
  entry first in `BootOrder` (IPLs boot it from now on) and emits
  `C6004503`. `DSPPTF` shows the slot as the IPL source (`##MACH#B`).
- A power loss while the image was written leaves no pending slot; the
  IPL finds the PTF Apply at next IPL without one and writes it again.
- `RMVPTF` of it records the removal; the next IPL boots the old slot
  once, and coming up there makes it Temporarily removed and the old
  slot the default.
- `APYPTF APY(*PERM)` writes the image into the other slot too.
- One LIC PTF at a time: while one is temporarily applied the other
  slot holds the image before it, so a second waits for the first to
  be made permanent (`CPF3601`); `INSPTF` stages the newest LIC PTF of
  a package and leaves older ones loaded.
- `PWRDWNSYS IPLSRC(A|B)` sets `BootNext` to that slot for one IPL;
  `*PANEL` leaves the default (or a pending LIC PTF's slot).
  `IPLSRC(D)` and `*IMGCLG` are refused.

Without UEFI variables (no efivarfs, or firmware that keeps none, as
QEMU's OVMF without a variable store) the image is still written and
the state kept; the boot choice is reported on the serial console as
not set, and the slot is chosen at the firmware's boot menu.

## 6. Trusted signers

`LODPTF`, `INSPTF`, the save engine's signature checks, group manifests
and the update service's catalog all verify against one file,
`/qs400/keys/system.pub` in the initramfs: the ed25519 public keys of
the signers the system trusts for its own objects, 32 raw bytes each,
back to back, read on every check. `build initramfs` writes the build
key's first (`QS400_SIGNING_KEY`, or the dev key under `target/keys/`),
then each key of the file `QS400_TRUSTED_KEYS` names.

A third party that ships PTFs (built with `QSCRTPTF` and its own key)
is trusted this way:

1. the vendor sends its public key as 64 hex digits (the ed25519
   public key of its seed);
2. the security officer checks its key ID (the first eight bytes of its
   SHA-256, which every save stream it signs carries) with the vendor
   out of band;
3. the key goes on a line of the `QS400_TRUSTED_KEYS` file (`#` starts
   a comment), and the image is built again: `build all`, or a LIC PTF
   whose UKI carries the new list.

Removing a key is the same with its line deleted. The list is part of
the signed image on purpose: nothing a running system can write widens
whom it trusts.

## 7. `QSCRTPTF` manifests

`QSCRTPTF MANIFEST('/home/me/ptf.toml') KEYFILE('/home/me/key.hex')`
builds a PTF from objects on this system. The key file is the build's
form: the 32-byte ed25519 seed as 64 hex digits (or the 32 raw bytes).
The save file is `QGPL/QSnnnnn` unless `TOSAVF` names another. The
manifest (`ptf::manifest`):

```toml
ptf = "QS00042"              # required
product = "QS00SS1"          # required (IBM's 5770SS1 is read as QS00SS1)
option = "0000"              # default *BASE
release = "V1R0M0"           # default: this system's
target_release = "V1R0M0"    # default: release
load = "5050"                # default
kind = "immediate"           # or "delayed"
prereqs = ["QS00041"]        # same product
coreqs = []
supersedes = ["QS00030"]
cover = "What the PTF corrects."     # or cover_file = "/path/cover.txt"
lic = "/path/uki-a.efi"      # a LIC PTF: slot A's build of the UKI
lic_b = "/path/uki-b.efi"    # and slot B's (else slot A's serves both)
store_format = 0             # the format a migration program brings

[[object]]                   # each replacement object
library = "QSYS"
name = "QWCSTRUP"
type = "*PGM"

[[exit]]                     # exit and data migration programs
library = "QSYS"
program = "QSMIG42"
when = "migration"           # before-apply, after-apply, before-remove,
                             # after-remove, migration
```

Unknown keys are refused, so a misspelt field does not build a PTF that
silently lacks it. The objects are signed where they are (their headers
carry the signature they are saved with) and saved in library order.

## 8. Building and publishing

A PTF Quartz ships is built on the build host, not on a system, from a
manifest in the tree, `ptf/fixes/QSnnnnn.toml`: the `QSCRTPTF` manifest
(§7) with its paths relative to the manifest, and `lic = "*BUILD"` for
this build's slot A and B UKIs. Code that runs in the UKI (`slic`, every
job's program, the web products compiled into it) can only reach an
installed system as a LIC PTF.

- `cargo run -p build -- ptf ptf/fixes/QSnnnnn.toml` builds it (with
  the release keys set, else with `--dev-signed`; `docs/releasing.md`)
  (`ptf/ptfbuild`): replacement objects come from a store in memory
  holding what the product ships (as `build lp` makes it), the UKIs are
  signed for Secure Boot with the db key, and the whole PTF with the
  build's ed25519 key (`QS400_SIGNING_KEY`, else the development key).
  The result, `target/images/ptf/QSnnnnn.savf`, is checked to open
  against that key; its cover letter is beside it as `QSnnnnn.txt`,
  followed by how to install it, which is the PTF release's notes. A PTF
  is padded to whole 528-byte records (`docs/SAVE_FORMAT.md`, "Whole
  records") so that the FTP server of every V1R1M0 system takes it into
  a save file.

A PTF is installed from a save file `QGPL/QSnnnnn`: `CRTSAVF`, then an
FTP `put` in binary (`put QSnnnnn.savf QGPL/QSnnnnn`), or `SNDPTFORD`
from the update service; then `LODPTF LICPGM(QS00SS1) DEV(*SAVF)
SELECT(QSnnnnn)` and `APYPTF`. `INSPTF DEV(*SAVF)` takes the same save
files. A PTF does not load from a stream file directly; copy it into the
save file first (`CPYFRMSTMF` to `/QSYS.LIB/QGPL.LIB/QSnnnnn.FILE`, from
the PTF that brings that copy).
- `cargo run -p build -- ptf-catalog DIR` (the release key set, else
  `--dev-signed`) publishes every PTF under
  `DIR/ptf/` as the update service's directory
  (`docs/UPDATE_PROTOCOL.md` §7): the signed catalog one sequence past
  the one already in `DIR` (the release's baseline is 1), the HIPER marks
  it had plus `--hiper`, and a cumulative package `Cyyddd110` of the day
  listing every PTF of the build's release, a level higher when
  republished the same day. The catalog holds every release's PTFs;
  another release's groups stay as they were (a system reads only its
  own release's). The name carries the day alone, so a package of the
  day another release's package already has is refused.
- A tag `ptf-QSnnnnn` runs `.github/workflows/ptf.yml`: the manifest must
  name the PTF, `VERSION` must be a published release, `ci.yml` runs, then
  the PTF and the catalog are built with the `release` environment's keys
  and published (`docs/releasing.md`, "PTFs").

QEMU step 164 takes a LIC PTF through the whole path in a guest of its
own with a writable OVMF variable store: built as `build ptf` builds it,
served by the reference server on the host, ordered with `SNDPTFORD`,
loaded, applied (slot B written), the IPL from slot B (`C6004503`,
Temporarily applied, `##MACH#B`), removed, and the IPLs back on slot A.

## Frozen at V1R1M0

Frozen: the PTF header (now with an explicit `VERSION` constant, the value the header always carried), the signed package, the manifest of `QSCRTPTF` and PTF groups.

Changes require a format version bump and a migration: a reader of the old version kept beside the new one, or a conversion run at IPL or on restore, and a row in the release notes. `tools/fmtcheck` holds the frozen definitions (`tools/fmtcheck/formats.toml`) and their hashes (`formats.lock`); `cargo test -p fmtcheck` and `build test` fail when a definition changes and its version does not.
