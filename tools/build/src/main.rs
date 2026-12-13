// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! QS/400 build orchestrator: `cargo run -p build -- <command>`.
//!
//! The pipeline is `buildkit`'s (docs/BUILDKIT.md), which `product`
//! describes QS/400 to. What is QS/400's own stays here: `image` (what
//! goes on the media, product loads, PTFs, the release, the kernel
//! source offer) and `host` (the QEMU suites, soak, bench, fuzz).

mod host;
mod image;
mod product;

use anyhow::Result;
use buildkit::{Ctx, kernel, notices, userland};
use clap::{Parser, Subcommand};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "build", about = "QS/400 build orchestrator", version)]
struct Cli {
    /// Stream tool output instead of writing it to target/logs.
    #[arg(short, long, global = true)]
    verbose: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Download, verify and extract the pinned kernel tarball.
    Fetch,
    /// Configure and build the kernel.
    Kernel,
    /// Build slic for the musl target; verify it is static and stripped.
    Userland,
    /// Write the deterministic newc cpio.
    Initramfs,
    /// Rebuild the kernel with the initramfs embedded; emit the slot A and
    /// slot B UKIs.
    Uki {
        /// Omit the serial service console (`qs400.svc=1`).
        #[arg(long)]
        release: bool,
    },
    /// Write the GPT disk image: two-slot ESP, LIC and ASP1 partitions.
    Disk {
        /// Image size in bytes (default 4 GiB).
        #[arg(long)]
        size: Option<u64>,
    },
    /// Write the UEFI-bootable installation ISO.
    Iso,
    /// Write and sign the artifact manifest.
    Manifest,
    /// Package each product of `licpgm/products/` into a signed product
    /// load save file under `target/images/lp/`.
    Lp,
    /// Package a PTF from its manifest (`ptf/fixes/QSnnnnn.toml`) into
    /// `target/images/ptf/QSnnnnn.savf`; `lic = "*BUILD"` takes this
    /// build's UKIs (`docs/PTF.md` section 8).
    Ptf {
        /// The manifest.
        manifest: std::path::PathBuf,
        /// Sign with the development keys when the release keys are not
        /// set (`docs/releasing.md`, "The keys"); without it, that fails.
        #[arg(long)]
        dev_signed: bool,
    },
    /// Publish the PTFs under `DIR/ptf/` as the update service's
    /// directory: the signed catalog and a cumulative package.
    PtfCatalog {
        /// The directory.
        dir: std::path::PathBuf,
        /// PTFs marked high impact or pervasive.
        #[arg(long)]
        hiper: Vec<String>,
        /// Sign with a development key when `QS400_SIGNING_KEY` is not
        /// set; without it, that fails.
        #[arg(long)]
        dev_signed: bool,
    },
    /// Pad every `QSnnnnn.savf` in `DIR` to whole 528-byte records, its
    /// objects and signatures unchanged, and write its `.sha256` and its
    /// notes (the cover letter and how to install it) again: a PTF
    /// published before PTFs were padded, republished under its own ID.
    PtfRepad {
        /// The directory.
        dir: std::path::PathBuf,
    },
    /// Run the whole pipeline.
    All {
        /// Omit the serial service console (`qs400.svc=1`).
        #[arg(long)]
        release: bool,
    },
    /// Boot under QEMU and run the suite: `--media disk` (default), `iso`,
    /// `iso-raw` (the ISO as a raw disk) or `iso-fat` (its tree on FAT32).
    Test {
        /// What to boot.
        #[arg(long, default_value = "disk")]
        media: conformance::Media,
        /// With `--media iso`: install onto a blank disk, then boot it.
        #[arg(long)]
        install: bool,
        /// Objects in the bench step (disk suite).
        #[arg(long, default_value_t = 20_000)]
        bench: u64,
        /// Power pulls in the disk suite; 0 skips them.
        #[arg(long, default_value_t = 3)]
        pulls: u32,
    },
    /// Boot under QEMU and keep the system under interactive, batch, SQL,
    /// save/restore, journaling and network load, failing on leaks, new
    /// SRCs or jobs left behind.
    Soak {
        /// Seconds of load (one hour by default).
        #[arg(long, default_value_t = 3600)]
        secs: u64,
    },
    /// The host-side benchmarks (no QEMU): SQL (`docs/SQL.md` §11) and
    /// record-level access, release builds.
    Bench {
        /// Rows of the SQL benchmarks' large table (1,000,000 by default).
        #[arg(long)]
        rows: Option<u64>,
    },
    /// Build the fixture product `qsdemo` (`tools/buildkit/fixture`) from a
    /// clean directory, taking this repository's crates as git
    /// dependencies at HEAD, and boot it under QEMU (docs/BUILDKIT.md).
    Fixture,
    /// Check host prerequisites.
    Doctor,
    /// Run cargo-deny plus the C-linkage lockfile check.
    Deny,
    /// Write `NOTICES.txt` (every crate of `Cargo.lock`, its license and
    /// the license texts) into `lic/osobjects/shipped/`.
    Notices {
        /// Fail when the file in the tree is stale instead of writing it.
        #[arg(long)]
        check: bool,
    },
    /// The Knowledge Center (`tools/kcbuild`) into `images/kc`; the ISO
    /// carries it.
    Kc,
    /// The release: the pipeline without the service console, the
    /// Knowledge Center and PTF baseline on the media, and
    /// `target/release/<VRM>/` with `SHA256SUMS` and its signature.
    Release {
        /// Sign with the development keys when the release keys are not
        /// set (`docs/releasing.md`, "The keys"): the media say so.
        /// Without it, a release without the keys fails.
        #[arg(long)]
        dev_signed: bool,
    },
    /// Fuzz every parser of outside bytes (`tools/fuzz`), instrumented.
    Fuzz {
        /// One target (`qsfuzz list` names them); all when absent.
        #[arg(long)]
        target: Option<String>,
        /// Seconds per target.
        #[arg(long, default_value_t = 180)]
        secs: u64,
        /// Targets run at once.
        #[arg(long, default_value_t = 6)]
        jobs: usize,
    },
}

fn main() -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .without_time()
        .with_target(false)
        .init();

    let cli = Cli::parse();
    let mut ctx = Ctx::new(product::qs400()?, cli.verbose)?;
    let release_flag = match cli.command {
        Command::Release { dev_signed } => Some(dev_signed),
        _ => None,
    };
    let signing = image::keys::for_build(&mut ctx, release_flag)?;
    if !cfg!(target_os = "linux")
        && !matches!(
            cli.command,
            Command::Doctor
                | Command::Deny
                | Command::Notices { .. }
                | Command::Fuzz { .. }
                | Command::Kc
                | Command::PtfCatalog { .. }
                | Command::PtfRepad { .. }
                | Command::Bench { .. }
        )
    {
        tracing::warn!("the pipeline needs a Linux host; run this from WSL");
    }

    match cli.command {
        Command::Fetch => {
            kernel::fetch::fetch(&ctx)?;
        }
        Command::Kernel => kernel::kernel(&ctx)?,
        Command::Userland => {
            userland::userland(&ctx)?;
        }
        Command::Initramfs => {
            buildkit::image::initramfs::initramfs(&ctx)?;
        }
        Command::Uki { release } => {
            kernel::uki(&ctx, !release)?;
        }
        Command::Disk { size } => {
            buildkit::image::disk::disk(&ctx, size)?;
        }
        Command::Iso => {
            buildkit::image::iso::iso(&ctx)?;
        }
        Command::Manifest => {
            buildkit::image::manifest::manifest(&ctx)?;
        }
        Command::Lp => {
            image::lp::lp(&ctx)?;
        }
        Command::Ptf {
            manifest,
            dev_signed,
        } => {
            image::ptf::ptf(&ctx, &manifest, dev_signed)?;
        }
        Command::PtfRepad { dir } => {
            image::ptf::repad(&dir)?;
        }
        Command::PtfCatalog {
            dir,
            hiper,
            dev_signed,
        } => {
            image::ptf::catalog(&ctx, &dir, &hiper, dev_signed)?;
        }
        Command::All { release } => buildkit::all(&ctx, !release)?,
        Command::Test {
            media,
            install,
            bench,
            pulls,
        } => host::testrun::test(&ctx, media, install, bench, pulls)?,
        Command::Soak { secs } => host::soak::soak(&ctx, secs)?,
        Command::Bench { rows } => host::bench::bench(&ctx, rows)?,
        Command::Fixture => {
            host::fixture::fixture(&ctx)?;
        }
        Command::Doctor => buildkit::host::doctor::doctor(&ctx)?,
        Command::Deny => buildkit::host::deny::deny(&ctx)?,
        Command::Notices { check } => {
            notices::notices(&ctx, check)?;
        }
        Command::Fuzz { target, secs, jobs } => {
            host::fuzz::fuzz(&ctx, target.as_deref(), secs, jobs)?;
        }
        Command::Kc => {
            image::release::kc(&ctx)?;
        }
        Command::Release { .. } => {
            image::release::release(&ctx, signing)?;
        }
    }
    Ok(())
}
