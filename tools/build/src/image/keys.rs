// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Which keys a build signs with (`docs/releasing.md`, "The keys").
//! `build release`, `build ptf` and `build ptf-catalog` make what is
//! published: without the release keys they stop, unless `--dev-signed`
//! lets the development keys sign. The userland learns the answer
//! through `QS400_SIGNING` (`release::signing()` at run time).

use std::ffi::OsString;

use anyhow::{Result, bail};
use release::Signing;
use tracing::warn;

use buildkit::Ctx;

/// The variable the userland's build reads (`lic/release/build.rs`).
pub const SIGNING_ENV: &str = "QS400_SIGNING";

/// Which release keys the environment names.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Have {
    /// The ed25519 release key (`QS400_SIGNING_KEY`).
    pub signing: bool,
    /// The Secure Boot db key and its certificate (`QS400_SB_KEY`,
    /// `QS400_SB_CERT`), both.
    pub secure_boot: bool,
}

impl Have {
    /// From a variable lookup; an empty value is no value.
    pub fn from_lookup(signing_env: &str, get: impl Fn(&str) -> Option<OsString>) -> Self {
        let set = |k: &str| get(k).is_some_and(|v| !v.is_empty());
        Self {
            signing: set(signing_env),
            secure_boot: set(pesign::keys::KEY_ENV) && set(pesign::keys::CERT_ENV),
        }
    }

    /// From this process's environment.
    pub fn from_env(ctx: &Ctx) -> Self {
        Self::from_lookup(&ctx.product.env_name("SIGNING_KEY"), |k| {
            std::env::var_os(k)
        })
    }

    /// Both release keys: what a build so made is.
    #[must_use]
    pub fn signing(self) -> Signing {
        if self.signing && self.secure_boot {
            Signing::Release
        } else {
            Signing::Development
        }
    }
}

/// The word `QS400_SIGNING` carries.
#[must_use]
pub fn word(s: Signing) -> &'static str {
    match s {
        Signing::Release => "release",
        Signing::Development => "development",
    }
}

/// How this invocation's userland is signed, handed to its build as
/// [`SIGNING_ENV`]: for `build release` (`release` holds its
/// `--dev-signed`) as [`require`] decides, else as the keys set say.
///
/// # Errors
/// `build release` without the keys or the flag.
pub fn for_build(ctx: &mut Ctx, release: Option<bool>) -> Result<Signing> {
    let have = Have::from_env(ctx);
    let signing = match release {
        Some(dev_signed) => require(
            "build release",
            &ctx.product.env_name("SIGNING_KEY"),
            have,
            true,
            dev_signed,
        )?,
        None => have.signing(),
    };
    ctx.build_env
        .push((SIGNING_ENV.to_string(), word(signing).to_string()));
    Ok(signing)
}

/// Whether `what` may go on: with the keys it needs (the Secure Boot
/// pair too when `secure_boot`), or with `dev_signed`. The signing of
/// what it makes.
///
/// # Errors
/// A key is missing and `dev_signed` is not given.
pub fn require(
    what: &str,
    signing_env: &str,
    have: Have,
    secure_boot: bool,
    dev_signed: bool,
) -> Result<Signing> {
    let mut missing = Vec::new();
    if !have.signing {
        missing.push(signing_env.to_string());
    }
    if secure_boot && !have.secure_boot {
        missing.push(format!(
            "{} and {}",
            pesign::keys::KEY_ENV,
            pesign::keys::CERT_ENV
        ));
    }
    if missing.is_empty() {
        return Ok(if secure_boot {
            Signing::Release
        } else {
            have.signing()
        });
    }
    if !dev_signed {
        bail!(
            "{what}: the release keys are missing ({}); set them (docs/releasing.md, \"The keys\") \
             or pass --dev-signed to sign with the development keys",
            missing.join(", ")
        );
    }
    warn!(
        "{what}: DEVELOPMENT-SIGNED (--dev-signed; missing {}): not for distribution",
        missing.join(", ")
    );
    Ok(Signing::Development)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENV: &str = "QS400_SIGNING_KEY";

    fn have(vars: &[&str]) -> Have {
        Have::from_lookup(ENV, |k| {
            vars.contains(&k).then(|| OsString::from("/keys/x"))
        })
    }

    #[test]
    fn release_without_keys_and_without_the_flag_fails() {
        let e = require("build release", ENV, have(&[]), true, false).unwrap_err();
        let t = e.to_string();
        assert!(
            t.contains("QS400_SIGNING_KEY") && t.contains("QS400_SB_KEY"),
            "{t}"
        );
        assert!(t.contains("--dev-signed"), "{t}");
        // One key of the two is not enough.
        assert!(require("build release", ENV, have(&[ENV]), true, false).is_err());
        assert!(
            require(
                "build release",
                ENV,
                have(&["QS400_SB_KEY", "QS400_SB_CERT"]),
                true,
                false
            )
            .is_err()
        );
        // A key without its certificate is no Secure Boot pair.
        assert!(
            require(
                "build release",
                ENV,
                have(&[ENV, "QS400_SB_KEY"]),
                true,
                false
            )
            .is_err()
        );
    }

    #[test]
    fn the_flag_lets_the_development_keys_sign() {
        assert_eq!(
            require("build release", ENV, have(&[]), true, true).unwrap(),
            Signing::Development
        );
        assert_eq!(
            require("build release", ENV, have(&[ENV]), true, true).unwrap(),
            Signing::Development
        );
    }

    #[test]
    fn the_release_keys_sign_a_release_flag_or_not() {
        let all = have(&[ENV, "QS400_SB_KEY", "QS400_SB_CERT"]);
        for flag in [false, true] {
            assert_eq!(
                require("build release", ENV, all, true, flag).unwrap(),
                Signing::Release
            );
        }
    }

    #[test]
    fn a_catalog_needs_the_ed25519_key_only() {
        assert!(require("build ptf-catalog", ENV, have(&[]), false, false).is_err());
        require("build ptf-catalog", ENV, have(&[ENV]), false, false).unwrap();
    }

    #[test]
    fn empty_is_unset() {
        let h = Have::from_lookup(ENV, |_| Some(OsString::new()));
        assert_eq!(h, Have::default());
        assert_eq!(h.signing(), Signing::Development);
    }
}
