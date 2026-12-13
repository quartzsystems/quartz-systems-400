// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `build ptf` and `build ptf-catalog` (`docs/PTF.md` §8). `build ptf
//! MANIFEST` packages a PTF from a manifest in the tree
//! (`ptf/fixes/QSnnnnn.toml`) into `target/images/ptf/QSnnnnn.savf`
//! (its cover letter and how to install it beside it, `.txt`), signed with the build key; `lic = "*BUILD"` takes this build's slot
//! UKIs, signed for Secure Boot first. `build ptf-catalog DIR` publishes
//! every PTF under `DIR/ptf/` as the update service's directory: the
//! signed catalog one sequence past the last, every release's PTFs, and
//! a cumulative package listing this release's (other releases' groups
//! kept as they were).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use tracing::{info, warn};

use buildkit::Ctx;
use buildkit::UkiKind;
use buildkit::host::hash::sha256_bytes;
use buildkit::host::paths;

/// The manifest's `lic` value that takes this build's UKIs.
pub const FROM_BUILD: &str = "*BUILD";

/// The PTF's creation time: `SOURCE_DATE_EPOCH` when set (a rebuild of
/// the same commit gives the same bytes), else now.
fn now() -> Result<u64> {
    if let Ok(v) = std::env::var("SOURCE_DATE_EPOCH") {
        return v
            .trim()
            .parse()
            .context("SOURCE_DATE_EPOCH is not a number");
    }
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

/// A path in the manifest, relative to the manifest's directory.
fn beside(manifest: &Path, p: &str) -> PathBuf {
    let p = Path::new(p);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        manifest.parent().unwrap_or(Path::new(".")).join(p)
    }
}

/// This build's slot UKIs, signed with the Secure Boot db key.
fn build_ukis(ctx: &Ctx) -> Result<(Vec<u8>, Vec<u8>)> {
    let key = pesign::DbKey::from_env()?;
    if key.development {
        warn!(
            "ptf: signing the UKIs with the DEVELOPMENT Secure Boot key (set {} and {})",
            pesign::keys::KEY_ENV,
            pesign::keys::CERT_ENV
        );
    }
    let mut out = Vec::new();
    for kind in [UkiKind::SlotA, UkiKind::SlotB] {
        let p = paths::read_pointer(&ctx.paths.uki_pointer(kind))
            .context("no UKI from this build; run `build all --release` first")?;
        let signed = pesign::sign(&fs::read(&p)?, &key)?;
        info!("ptf: UKI {kind:?} {} ({} bytes)", p.display(), signed.len());
        out.push(signed);
    }
    let b = out.pop().context("slot B")?;
    let a = out.pop().context("slot A")?;
    Ok((a, b))
}

/// `build ptf MANIFEST`: the PTF's save file. Its path.
pub fn ptf(ctx: &Ctx, manifest: &Path, dev_signed: bool) -> Result<PathBuf> {
    let text = fs::read_to_string(manifest)
        .with_context(|| format!("cannot read {}", manifest.display()))?;
    let m = ptf::manifest::Manifest::parse(&text).map_err(|e| anyhow::anyhow!("{e}"))?;
    crate::image::keys::require(
        "build ptf",
        &ctx.product.env_name("SIGNING_KEY"),
        crate::image::keys::Have::from_env(ctx),
        m.lic == FROM_BUILD,
        dev_signed,
    )?;
    let cover = if m.cover_file.is_empty() {
        m.cover.clone()
    } else {
        fs::read_to_string(beside(manifest, &m.cover_file))
            .with_context(|| format!("cover_file {}", m.cover_file))?
    };
    if cover.trim().is_empty() {
        bail!("{}: a PTF needs a cover letter", manifest.display());
    }
    let (lic, lic_b) = if m.lic == FROM_BUILD {
        if !m.lic_b.is_empty() {
            bail!("lic = \"{FROM_BUILD}\" takes slot B's UKI too; drop lic_b");
        }
        let (a, b) = build_ukis(ctx)?;
        (Some(a), Some(b))
    } else {
        let read = |p: &str| -> Result<Option<Vec<u8>>> {
            if p.is_empty() {
                return Ok(None);
            }
            let path = beside(manifest, p);
            Ok(Some(fs::read(&path).with_context(|| {
                format!("cannot read {}", path.display())
            })?))
        };
        (read(&m.lic)?, read(&m.lic_b)?)
    };
    if lic.is_some() && m.kind != "delayed" {
        warn!("ptf: a LIC PTF takes effect at the next IPL whatever its kind says");
    }
    let key = buildkit::image::manifest::signing_key(ctx)?;
    let built = ptfbuild::build(&ptfbuild::Input {
        manifest: &m,
        cover: cover.clone(),
        lic: lic.as_deref(),
        lic_b: lic_b.as_deref(),
        key: &key,
        now: now()?,
    })?;
    // What a system trusting this key will load.
    ptf::package::open(&built.stream, &[key.verifying_key().to_bytes()])
        .map_err(|e| anyhow::anyhow!("the PTF does not open: {e}"))?;
    // And what the frozen save format says, read apart from savfmt.
    fmtcheck::savf::check(&built.stream)
        .map_err(|v| anyhow::anyhow!("the PTF is not the frozen save format: {v}"))?;
    let out = ctx.paths.images().join("ptf");
    fs::create_dir_all(&out)?;
    let path = out.join(format!("{}.savf", built.ptf));
    fs::write(&path, &built.stream)?;
    let notes = install_notes(
        &built.ptf,
        release::product_id(&m.product),
        lic.is_some(),
        &m.prereqs,
    );
    fs::write(
        out.join(format!("{}.txt", built.ptf)),
        format!("{}\n\n{notes}", cover.trim()),
    )?;
    info!(
        "ptf: {} ({} bytes{}, sha256 {})",
        path.display(),
        built.stream.len(),
        if lic.is_some() { ", LIC" } else { "" },
        sha256_bytes(&built.stream)
    );
    Ok(path)
}

/// `build ptf-catalog DIR`: the update service's directory over the
/// PTFs in `DIR/ptf/`. `hiper` names the high-impact ones. The catalog
/// holds every release's PTFs; this build's release gets a new
/// cumulative package, the others keep the groups they had.
pub fn catalog(ctx: &Ctx, dir: &Path, hiper: &[String], dev_signed: bool) -> Result<()> {
    crate::image::keys::require(
        "build ptf-catalog",
        &ctx.product.env_name("SIGNING_KEY"),
        crate::image::keys::Have::from_env(ctx),
        false,
        dev_signed,
    )?;
    let mut files: Vec<PathBuf> = fs::read_dir(dir.join("ptf"))
        .with_context(|| format!("cannot read {}", dir.join("ptf").display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "savf"))
        .collect();
    files.sort();
    let key = buildkit::image::manifest::signing_key(ctx)?;
    let trusted = [key.verifying_key().to_bytes()];
    let mut streams = Vec::new();
    let mut ids = Vec::new();
    for f in &files {
        let bytes = fs::read(f)?;
        let p = ptf::package::open(&bytes, &trusted)
            .map_err(|e| anyhow::anyhow!("{}: {e}", f.display()))?;
        fmtcheck::savf::check(&bytes)
            .map_err(|v| anyhow::anyhow!("{}: not the frozen save format: {v}", f.display()))?;
        // Another release's PTFs stay in the catalog, outside this
        // release's package.
        if p.header.release == release::RELEASE.to_string() {
            ids.push(p.header.ptf.clone());
        }
        streams.push(bytes);
    }
    if streams.is_empty() {
        bail!("no PTFs under {}", dir.join("ptf").display());
    }
    // One past the catalog already there (the release's baseline is 1);
    // its HIPER marks stay, and a package republished the same day goes
    // up a level so systems that have it see the change.
    let prev = match fs::read_to_string(dir.join("catalog.toml")) {
        Ok(t) => Some(
            ptf_update::catalog::Catalog::parse(&t, &trusted)
                .map_err(|e| anyhow::anyhow!("the catalog there: {e}"))?,
        ),
        Err(_) => None,
    };
    let sequence = prev.as_ref().map_or(2, |c| c.sequence + 1);
    let mut hiper = hiper.to_vec();
    if let Some(c) = &prev {
        hiper.extend(c.ptfs.iter().filter(|p| p.hiper).map(|p| p.id.clone()));
    }
    // The real time: the package is named for the day it is published.
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let (year, day) = crate::image::release::year_day(now);
    let name = release::Cumulative { year, day }.to_string();
    let this = release::RELEASE.to_string();
    let groups = groups(prev.as_ref(), &ids, &name, &this)?;
    let cat = ptf_update::publish::publish(
        dir,
        &ptf_update::publish::Publication {
            ptfs: &streams,
            hiper: &hiper,
            groups: &groups,
            sequence,
            now,
        },
        &key,
    )?;
    info!(
        "ptf-catalog: {} sequence {}, {} PTF(s), {} of {this}; groups {}",
        dir.join("catalog.toml").display(),
        cat.sequence,
        streams.len(),
        ids.len(),
        cat.groups
            .iter()
            .map(|g| format!("{} {} level {}", g.release, g.name, g.level))
            .collect::<Vec<_>>()
            .join(", ")
    );
    Ok(())
}

/// The catalog's groups: the previous catalog's groups of other
/// releases as they were, and `this` release's cumulative package
/// `name` over `ids` (one level up when republished the same day). With
/// no PTF of `this` release its groups stay as they were.
fn groups(
    prev: Option<&ptf_update::Catalog>,
    ids: &[String],
    name: &str,
    this: &str,
) -> Result<Vec<ptf_update::publish::GroupDef>> {
    let def = |g: &ptf_update::CatalogGroup| ptf_update::publish::GroupDef {
        name: g.name.clone(),
        kind: g.kind,
        level: g.level,
        release: g.release.clone(),
        text: g.text.clone(),
        ptfs: g.ptfs.clone(),
    };
    let old = prev.into_iter().flat_map(|c| &c.groups);
    if ids.is_empty() {
        return Ok(old.map(def).collect());
    }
    let mut out: Vec<_> = old.filter(|g| g.release != this).map(def).collect();
    // A name is the day alone (`Cyyddd110`), so two releases' packages
    // of one day would share it.
    if let Some(g) = out.iter().find(|g| g.name == name) {
        bail!(
            "cumulative package {name} is {}'s; publish {this}'s another day",
            g.release
        );
    }
    let level = prev.and_then(|c| c.group(name)).map_or(1, |g| g.level + 1);
    out.push(ptf_update::publish::GroupDef {
        name: name.to_string(),
        kind: ptf_update::GroupKind::Cumulative,
        level,
        release: this.to_string(),
        text: format!("Cumulative PTF package of {this}: {}", ids.join(", ")),
        ptfs: ids.to_vec(),
    });
    Ok(out)
}

/// How to install a PTF, after its cover letter in the release notes.
/// Every step works on the release the PTF is for, as shipped.
#[must_use]
pub fn install_notes(ptf: &str, product: &str, lic: bool, prereqs: &[String]) -> String {
    let first = if prereqs.is_empty() {
        String::new()
    } else {
        format!(
            "This PTF needs {}: install {} first, the same way.\n",
            prereqs.join(", needs "),
            if prereqs.len() == 1 { "it" } else { "them" }
        )
    };
    let ipl = if lic {
        "   The PTF replaces the Licensed Internal Code: APYPTF puts the new\n   \
         image in the slot not in use, and the next IPL starts from it:\n\n   \
         PWRDWNSYS OPTION(*IMMED) RESTART(*YES)\n\n"
    } else {
        ""
    };
    format!(
        "Installing this PTF:
{first}
1. Check the download: sha256sum -c {ptf}.savf.sha256
2. Make a save file for it on the system:

   CRTSAVF FILE(QGPL/{ptf})

3. Send the file into it by FTP, in binary:

   ftp yoursystem
   binary
   put {ptf}.savf QGPL/{ptf}

   (with NAMEFMT 1: put {ptf}.savf /QSYS.LIB/QGPL.LIB/{ptf}.FILE)
   A system that reaches the update service can order it instead:
   SNDPTFORD PTFID(({ptf})) puts it in QGPL/{ptf}.
4. Load it, apply it and check it:

   LODPTF LICPGM({product}) DEV(*SAVF) SELECT({ptf})
   APYPTF LICPGM({product}) SELECT({ptf})

{ipl}   DSPPTF LICPGM({product}) SELECT({ptf})

   RMVPTF LICPGM({product}) SELECT({ptf}) takes it off again;
   APYPTF LICPGM({product}) SELECT({ptf}) APY(*PERM) keeps it.
"
    )
}

/// Where a stream's objects are: from the end of its `Parameters`
/// record to its index (or its trailer, with no index).
fn objects_span(stream: &[u8]) -> Result<std::ops::Range<usize>> {
    let len = |at: usize| -> Result<usize> {
        let b = stream
            .get(at..at + 4)
            .context("a stream shorter than its Parameters record")?;
        Ok(u32::from_be_bytes(b.try_into()?) as usize)
    };
    let start = savfmt::header::LEN + savfmt::record::LEN + len(savfmt::header::LEN + 8)?;
    let (_, trailer, _) = savfmt::read_index(&mut std::io::Cursor::new(stream))
        .map_err(|e| anyhow::anyhow!("the trailer: {e}"))?;
    let end = if trailer.index_offset == 0 {
        trailer.bytes
    } else {
        trailer.index_offset
    };
    Ok(start..usize::try_from(end)?)
}

/// `build ptf-repad DIR`: every `QSnnnnn.savf` in `DIR` in whole save
/// file records (`docs/SAVE_FORMAT.md` "Whole records"), its object
/// records byte for byte as they were, so every signature still holds
/// with no key; its `.sha256` and notes written again.
pub fn repad(dir: &Path) -> Result<()> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .with_context(|| format!("cannot read {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "savf"))
        .collect();
    files.sort();
    if files.is_empty() {
        bail!("no PTF save files in {}", dir.display());
    }
    for f in &files {
        let old = fs::read(f)?;
        let (h, cover) = ptf::package::peek(&old)
            .map_err(|e| anyhow::anyhow!("{}: not a PTF: {e}", f.display()))?;
        let new = savfmt::pad::pad(&old, savfmt::pad::SAVF_RECORD)
            .map_err(|e| anyhow::anyhow!("{}: {e}", f.display()))?;
        let (a, b) = (objects_span(&old)?, objects_span(&new)?);
        if old[a] != new[b] {
            bail!("{}: padding changed the object records", f.display());
        }
        fmtcheck::savf::check(&new)
            .map_err(|v| anyhow::anyhow!("{}: not the frozen save format: {v}", f.display()))?;
        let name = format!("{}.savf", h.ptf);
        let sum = sha256_bytes(&new);
        fs::write(f, &new)?;
        fs::write(
            dir.join(format!("{name}.sha256")),
            format!("{sum}  {name}\n"),
        )?;
        let prereqs: Vec<String> = h.prereqs.iter().map(|r| r.ptf.clone()).collect();
        let notes = install_notes(&h.ptf, release::product_id(&h.product), h.lic, &prereqs);
        fs::write(
            dir.join(format!("{}.txt", h.ptf)),
            format!("{}\n\n{notes}", cover.trim()),
        )?;
        info!(
            "ptf-repad: {} {} -> {} bytes, sha256 {sum}",
            h.ptf,
            old.len(),
            new.len()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::groups;
    use ptf_update::{Catalog, CatalogGroup, GroupKind};

    fn cum(name: &str, release: &str, level: u32, ptfs: &[&str]) -> CatalogGroup {
        CatalogGroup {
            name: name.into(),
            kind: GroupKind::Cumulative,
            level,
            release: release.into(),
            text: String::new(),
            ptfs: ptfs.iter().map(|p| (*p).to_string()).collect(),
            related: Vec::new(),
        }
    }

    fn cat(groups: Vec<CatalogGroup>) -> Catalog {
        Catalog {
            format: 1,
            sequence: 7,
            generated: 0,
            products: Vec::new(),
            ptfs: Vec::new(),
            groups,
        }
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|p| (*p).to_string()).collect()
    }

    #[test]
    fn a_new_release_keeps_the_old_package() {
        let prev = cat(vec![cum("C26327110", "V1R1M0", 1, &["QS00001", "QS00004"])]);
        let g = groups(Some(&prev), &ids(&["QS00005"]), "C26328110", "V1R2M0").unwrap();
        assert_eq!(g.len(), 2);
        assert_eq!(
            (g[0].name.as_str(), g[0].release.as_str(), g[0].level),
            ("C26327110", "V1R1M0", 1)
        );
        assert_eq!(g[0].ptfs, ids(&["QS00001", "QS00004"]));
        assert_eq!(
            (g[1].name.as_str(), g[1].release.as_str(), g[1].level),
            ("C26328110", "V1R2M0", 1)
        );
        assert_eq!(g[1].ptfs, ids(&["QS00005"]));
    }

    #[test]
    fn the_same_day_goes_up_a_level() {
        let prev = cat(vec![
            cum("C26327110", "V1R1M0", 1, &["QS00004"]),
            cum("C26330110", "V1R2M0", 1, &["QS00005"]),
        ]);
        let g = groups(
            Some(&prev),
            &ids(&["QS00005", "QS00006"]),
            "C26330110",
            "V1R2M0",
        )
        .unwrap();
        assert_eq!(g.len(), 2);
        assert_eq!(g[1].level, 2);
        assert_eq!(g[1].ptfs, ids(&["QS00005", "QS00006"]));
    }

    #[test]
    fn another_day_replaces_the_package() {
        let prev = cat(vec![cum("C26330110", "V1R2M0", 1, &["QS00005"])]);
        let g = groups(
            Some(&prev),
            &ids(&["QS00005", "QS00006"]),
            "C26335110",
            "V1R2M0",
        )
        .unwrap();
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].name.as_str(), g[0].level), ("C26335110", 1));
    }

    #[test]
    fn another_release_on_the_same_day_is_refused() {
        let prev = cat(vec![cum("C26328110", "V1R1M0", 1, &["QS00004"])]);
        let e = groups(Some(&prev), &ids(&["QS00005"]), "C26328110", "V1R2M0").unwrap_err();
        assert!(e.to_string().contains("V1R1M0's"), "{e}");
    }

    #[test]
    fn no_ptf_of_this_release_keeps_every_group() {
        let prev = cat(vec![
            cum("C26327110", "V1R1M0", 1, &["QS00004"]),
            cum("C26330110", "V1R2M0", 1, &["QS00005"]),
        ]);
        let g = groups(Some(&prev), &[], "C26340110", "V1R2M0").unwrap();
        assert_eq!(g.len(), 2);
        assert_eq!(g[1].name, "C26330110");
    }
}
