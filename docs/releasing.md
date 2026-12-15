# Releasing

`VERSION`, at the root, holds QS/400's version as MAJOR.MINOR.PATCH, and
the release follows it: `1.1.0` is V1R1M0. `lic/release` reads it at build
time, so every panel, `DSPSFWRSC`, the media's volume ID, the release
directory (`target/release/V1R1M0/`), the ISO's name
(`QS400-V1R1M0-<hash>.iso`) and the GitHub release all come from it. A
test build still claims another release with `QS400_RELEASE=VxRyMz`
(the upgrade path, `INSTALL.md` §4). The crates keep version 0.1.0:
they are not published.

`ci/version.sh check`, run in CI, fails when `lic/release`'s `KNOWN` does
not list the release `VERSION` names (the upgrade rule looks there).

## Changelog

`CHANGELOG.md` has one section per release, newest first. Add each change
under `## Unreleased` as you make it. The release's section becomes its
GitHub release's notes; the full notes are `docs/RELEASE_NOTES_VxRyMz.md`,
which `build release` also puts at the root of the media and into the
Knowledge Center.

## The keys

A release is signed with two keys. Neither is in the repository or in a
CI log: they are secrets of the repository's `release` environment, whose
deployment rule admits `v*` tags only, so no branch or pull request build
ever sees them (GitHub never gives secrets to a fork's pull request
either). GitHub cannot show a secret again once it is set, so an offline
copy of each key is kept as well.

| Key | Variable | Signs | If it leaks / is lost |
|---|---|---|---|
| Release signing key, ed25519: a file of 64 hexadecimal characters (the 32-byte seed) | `QS400_SIGNING_KEY` | the media manifest, `SHA256SUMS`, every licensed program and every PTF; installed systems trust its public key | anyone can make products and PTFs installed systems accept / no fix can reach installed systems without a new trust anchor |
| Secure Boot db key, RSA-2048, PKCS#8, and its X.509 certificate | `QS400_SB_KEY`, `QS400_SB_CERT` | the UKIs (Authenticode); `qs400-db.cer` ships on the media for firmware enrolment | anyone can boot code on a machine that enrolled it / every machine that enrolled it must enrol a new certificate |

Make them once, on a trusted machine, into a directory outside the
checkout (an encrypted USB stick, say):

```sh
openssl rand -hex 32 > /media/keys/qs400-release.ed25519
cargo run -p pesign -- keygen /media/keys "CN=Quartz Systems QS/400 Secure Boot db 2026"
```

Then put them in the `release` environment, the certificate in base64
(a secret is text):

```sh
gh secret set QS400_SIGNING_KEY --env release < /media/keys/qs400-release.ed25519
gh secret set QS400_SB_KEY --env release < /media/keys/qs400-db.key
base64 -w0 /media/keys/qs400-db.cer | gh secret set QS400_SB_CERT_B64 --env release
```

Keep the files offline as well (an encrypted stick, or a password
manager's file vault): a release key that exists only as a GitHub secret
is lost with the repository, and PTFs for installed systems can never be
signed again.

What is published refuses to be signed with anything else. Without the
variables `build release` (both keys), `build ptf` (the ed25519 key, and
the Secure Boot pair for a LIC PTF) and `build ptf-catalog` (the ed25519
key) stop with the missing variables named, unless `--dev-signed` is
passed: then the development keys sign (an ed25519 key generated under
`target/keys/`, and the checked-in Secure Boot pair
`tools/pesign/keys/qs400-db-DEV-ONLY.*`), and the build says so. CI's
nightly release and `release-check.yml` pass `--dev-signed` explicitly;
`release.yml`, `ptf.yml`, `ptf-rebuild.yml` and `ptf-republish.yml` have
the keys and never do. `--dev-signed` permits the development keys, it
does not force them: with both keys set the build is release-signed.

A build knows how it was signed: `build` hands the userland
`QS400_SIGNING=release` only when both keys are set (the PTF workflows'
`build all --release` gets both for that reason), and the system reads it
back as `release::signing()`. A development-signed system says so at IPL,
in its firmware boot entries and in DST, and its release media carry
`DEVELOPMENT-SIGNED.txt` (`docs/INSTALL.md`, "Secure Boot"). Plain
development commands (`build all`, `iso`, `lp`, `test`) need no flag:
they publish nothing and are always development-signed.

## Cutting a release

On Windows run `ci\version.ps1` in place of `ci/version.sh`, with the
same arguments (it runs the script with Git for Windows' bash).

1. Prepare it: writes the version to `VERSION` and turns `## Unreleased`
   into `## X.Y.Z (date)` with a new empty Unreleased section above it.
   A new release also goes into `KNOWN` in `lic/release/src/lib.rs`.

   ```sh
   ci/version.sh prepare 1.1.0
   ```

2. Read over the section (`ci/version.sh notes`), then commit and tag,
   one command at a time (Windows PowerShell 5.1 has no `&&`):

   ```sh
   git commit -am "Release 1.1.0 (V1R1M0)"
   git tag v1.1.0
   git push origin main v1.1.0
   ```

Pushing the tag runs `.github/workflows/release.yml`:

1. **version**: the tag is `v` followed by `VERSION`, `KNOWN` lists the
   release, and `CHANGELOG.md` has a non-empty section for it.
2. **ci**: every job of `ci.yml`, the three QEMU suites included.
3. **build**: on a GitHub-hosted runner, `build all --release` and
   `build release`, signed with the `release` environment's keys,
   written to a directory only the job can read and removed when the
   job ends; without all three secrets the job stops rather than publish
   a release signed with the development keys.
4. **publish**: a GitHub release named `QS/400 VxRyMz (x.y.z)` with the
   ISO, the UKIs, `SHA256SUMS` and `SHA256SUMS.sig`, `MANIFEST.json` and
   its signature, `NOTICES.txt`, `SOURCE-OFFER.txt` and `qs400-db.cer`,
   and the changelog section as its notes.

A failed run publishes nothing. Fix the problem on main, then move the
tag, or, if the release was published, prepare the next patch version:

```sh
git tag -f v1.1.0
git push -f origin v1.1.0
```

To build and sign by hand instead (from the offline copy) and publish
with `gh release create`:

```sh
QS400_SIGNING_KEY=/media/keys/qs400-release.ed25519 \
QS400_SB_KEY=/media/keys/qs400-db.key QS400_SB_CERT=/media/keys/qs400-db.cer \
  cargo run -p build -- release
```

## PTFs

A fix for a published release goes out as a PTF (`docs/PTF.md` §8), not
a new release. Code in the UKI needs a LIC PTF (`lic = "*BUILD"`).

1. Write `ptf/fixes/QSnnnnn.toml` on main: the next free number, the
   product, `kind`, the objects or `lic = "*BUILD"`, the cover letter
   (its first line is the catalog's text). Build it once by hand to see
   it package: `cargo run -p build -- ptf ptf/fixes/QSnnnnn.toml
   --dev-signed` (without the keys).
2. Commit, tag and push:

   ```sh
   git commit -am "PTF QSnnnnn"
   git tag ptf-QSnnnnn
   git push origin main ptf-QSnnnnn
   ```

Pushing the tag runs `.github/workflows/ptf.yml`:

1. **manifest**: the tag is `ptf-` and a PTF identifier, the manifest
   names it, and `VERSION` has its release tag (a PTF is for a published
   release; `VERSION` stays at that release until the next one).
2. **ci**: every job of `ci.yml`.
3. **build**: `build all --release` with the release key (the UKIs trust
   it), `build ptf` signed with the release and Secure Boot keys, then
   `build ptf-catalog` over every PTF the `ptf-catalog` release holds
   plus this one.
4. **gate**: the PTF on the release it is for, as shipped. The ISO of
   the GitHub release `v<VERSION>` (checked against its `SHA256SUMS`,
   `ci/gate-media.sh`) is installed under QEMU on a blank disk with a
   writable variable store, and the harness does what a customer does,
   over telnet and FTP (a release has no service console):
   `cargo run -p conformance -- --media iso --iso RELEASE.iso
   --ptf-gate QSnnnnn.savf` (`tools/conformance/src/ptfgate.rs`). It
   checks the download against its `.sha256`, that the notes give the
   steps it runs (`CRTSAVF`, the FTP `put` into `QGPL/QSnnnnn`, `LODPTF`,
   `APYPTF`), then runs them: the FTP put in binary into the save file,
   `LODPTF`, `APYPTF APY(*TEMP)`, an IPL (on the other slot for a LIC
   PTF), `DSPPTF` showing it temporarily applied, `RMVPTF`, an IPL,
   `DSPPTF` temporarily removed, `APYPTF APY(*PERM)`, an IPL, `DSPPTF`
   permanently applied. Nothing is published unless it passes.
5. **publish**: a GitHub release `ptf-QSnnnnn` (not marked latest) with
   the save file, its SHA-256 and the notes (the cover letter and how to
   install it, `build ptf`'s `QSnnnnn.txt`) as its notes, and the
   update service's whole directory uploaded again to the rolling
   `ptf-catalog` release: `catalog.toml`, every `QSnnnnn.savf`, the
   cumulative package manifests. `updates.quartzsystems.net/qs400/v1/` serves
   those files (`docs/UPDATE_PROTOCOL.md` §7).

The `release` environment's deployment rule must admit `ptf-*` tags as
well as `v*` (repository settings, Environments, `release`, Deployment
branches and tags); until it does, GitHub refuses the build job the
environment and the run fails before anything is signed. Runs are one at a time, since each takes the catalog one sequence
further.

On a system the PTF arrives with `SNDPTFORD PTFID((QSnnnnn))`, or by FTP
into a save file as its notes say (`CRTSAVF FILE(QGPL/QSnnnnn)`, then
`put QSnnnnn.savf QGPL/QSnnnnn` in binary); then `LODPTF LICPGM(QS00SS1)
DEV(*SAVF) SELECT(QSnnnnn)`, `APYPTF` and, for a LIC PTF, an IPL.

### Republishing a PTF

A published PTF that fails the gate is republished under its own ID, not
built again: list it in `ptf/republish.txt` and push a tag
`ptf-republish-N` (`.github/workflows/ptf-republish.yml`). The workflow
downloads each PTF's release, pads it to whole 528-byte records with
`cargo run -p build -- ptf-repad DIR` (its object records byte for byte
as signed, so the signatures hold and no key signs it again; its
`.sha256` and notes written again), runs the gate on each, and only
then signs the catalog again with the `release` environment's key and
replaces the files on each `ptf-QSnnnnn` release and on `ptf-catalog`.

### Rebuilding a PTF

A published PTF whose own code is wrong is rebuilt under its own ID from
a branch: its `ptf-QSnnnnn` commit and the fix it needs, nothing else
(`ptf-rebuild/QSnnnnn`). List it with its branch in `ptf/rebuild.txt`,
push the branches, then a tag `ptf-rebuild-N` on main
(`.github/workflows/ptf-rebuild.yml`): each PTF is built and signed from
its branch, padded and given its notes by main's `build ptf-repad`,
gated with its prerequisites (the published ones, or those rebuilt
beside it), and only then are its release's files and the catalog
replaced. QS00002 to QS00004 were rebuilt this way (2026-11-22): their
LIC wrote PTF database records V1R1M0 drops, so `RMVPTF` back to an
older LIC emptied the database.
