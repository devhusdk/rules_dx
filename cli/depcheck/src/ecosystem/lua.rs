use alloc::collections::BTreeMap;
use dx_manifest::Format as _;
use dx_rockspec::Rockspec;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::put;

#[inline]
pub fn parse_lua_manifest(text: &str) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let mut deps = BTreeMap::new();
    for rock in Rockspec
        .read(text)
        .map_err(DepcheckError::Manifest)?
        .dependencies
    {
        put(
            &mut deps,
            rock.name.clone(),
            DepInfo {
                category: if rock.group.is_empty() {
                    "prod".to_owned()
                } else {
                    rock.group
                },
                optional: false,
                package: String::new(),
                peer: false,
                platform: false,
                raw: rock.name,
                sha256: String::new(),
                spec: if rock.requirement.is_empty() {
                    "*".to_owned()
                } else {
                    rock.requirement
                },
            },
        );
    }
    Ok(deps)
}

#[inline]
pub fn parse_lua_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let mut locked = super::locked_versions(path, str::to_owned)?;
    for version in locked.values_mut() {
        if let Some((release, _)) = version.rsplit_once('-') {
            *version = release.to_owned();
        }
    }
    Ok(locked)
}
