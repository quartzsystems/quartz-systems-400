// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Request 1587 (`snmp_mgr`): what the SNMP manager API (`QTOMEAPI`,
//! `runtime/snmpmgr`) asks of the configuration: the versions
//! `ALWSNMPV3` allows and a user's keys localized to the engine of the
//! agent a program speaks to (docs/SNMP.md §14). Any job may ask, as
//! any program may call IBM's API with any SNMP user; the keys from
//! passwords stay here, only their localized form leaves.

use snmp::config::user::{AuthProtocol, KeyType, PrivProtocol};
use stg::snmp_mgr::{SnmpMgrAsk, SnmpMgrKeys, SnmpMgrReply, SnmpMgrUser, SnmpMgrWhy};

use super::snmp::keys;
use crate::ipl::system::System;

/// `snmp_mgr` (1587).
///
/// # Errors
/// `TCP4001` when the configuration cannot be read.
pub fn request(system: &mut System, ask: &SnmpMgrAsk) -> Result<SnmpMgrReply, String> {
    let cfg = super::snmp::load(system)?;
    let allow_v3 = cfg.attrs.v3.keyword().to_string();
    let Some(name) = &ask.user else {
        return Ok(SnmpMgrReply {
            allow_v3,
            user: SnmpMgrUser::NotAsked,
        });
    };
    if !(5..=32).contains(&ask.engine_id.len()) {
        return Ok(SnmpMgrReply {
            allow_v3,
            user: SnmpMgrUser::Unavailable {
                why: SnmpMgrWhy::BadEngineId,
            },
        });
    }
    let user = match cfg.users.iter().find(|u| u.name == *name) {
        None => SnmpMgrUser::Unknown,
        Some(u) if u.key_type == KeyType::Localized => SnmpMgrUser::Localized,
        Some(u) => match crate::stgsvc::certs::sealer(system) {
            None => SnmpMgrUser::Unavailable {
                why: SnmpMgrWhy::NoSealKey,
            },
            Some(sealer) => {
                match keys::agent_keys(
                    keys::maker(),
                    &sealer,
                    &u.name,
                    u.auth,
                    &u.keys,
                    &ask.engine_id,
                ) {
                    Ok(Some((auth_key, privacy_key))) => SnmpMgrUser::Keys {
                        keys: keys_of(u.auth, u.privacy, auth_key, privacy_key),
                    },
                    Ok(None) => SnmpMgrUser::Unavailable {
                        why: SnmpMgrWhy::NotLocalized,
                    },
                    Err(e) => SnmpMgrUser::Unavailable {
                        why: SnmpMgrWhy::Sealed {
                            detail: format!("{e:?}"),
                        },
                    },
                }
            }
        },
    };
    Ok(SnmpMgrReply { allow_v3, user })
}

/// The protocols as the keys have them: a protocol without its key is
/// not used.
fn keys_of(
    auth: AuthProtocol,
    privacy: PrivProtocol,
    auth_key: Vec<u8>,
    privacy_key: Vec<u8>,
) -> SnmpMgrKeys {
    let has_auth = auth != AuthProtocol::None && !auth_key.is_empty();
    let has_priv = has_auth && privacy != PrivProtocol::None && !privacy_key.is_empty();
    SnmpMgrKeys {
        auth: if has_auth { auth.keyword() } else { "*NONE" }.into(),
        privacy: if has_priv { privacy.keyword() } else { "*NONE" }.into(),
        auth_key: if has_auth { auth_key } else { Vec::new() },
        privacy_key: if has_priv { privacy_key } else { Vec::new() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocols_follow_the_keys() {
        let k = keys_of(
            AuthProtocol::HmacSha,
            PrivProtocol::CfbAes,
            vec![1; 20],
            vec![2; 20],
        );
        assert_eq!(
            (k.auth.as_str(), k.privacy.as_str()),
            ("*HMACSHA", "*CFBAES")
        );
        let k = keys_of(
            AuthProtocol::HmacSha,
            PrivProtocol::CfbAes,
            vec![1; 20],
            Vec::new(),
        );
        assert_eq!(k.privacy, "*NONE");
        let k = keys_of(
            AuthProtocol::None,
            PrivProtocol::CfbAes,
            Vec::new(),
            vec![2; 20],
        );
        assert_eq!((k.auth.as_str(), k.privacy.as_str()), ("*NONE", "*NONE"));
        assert!(k.privacy_key.is_empty());
    }
}
