use super::file_checks::read_failed;
use super::hubs::load_modules;
use super::types::DependencySetsError;
use crate::preset::own_rc_lines;
use dx_error::DxError;
use dx_gomod::GoSetting;
use std::path::Path;

const ENV_FLAGS: [&str; 2] = ["--action_env", "--repo_env"];

#[inline]
pub fn go_settings(workspace: &Path) -> Result<Vec<GoSetting>, DependencySetsError> {
    let mut found = go_module_settings(workspace)?;
    found.extend(bazelrc_settings(workspace)?);
    Ok(found)
}

#[inline]
pub fn go_module_settings(workspace: &Path) -> Result<Vec<GoSetting>, DependencySetsError> {
    let refused = |detail: DxError| DependencySetsError::Module { detail };
    let mut found = Vec::new();
    for module in load_modules(workspace, &refused)? {
        let env = module
            .go_deps_env()
            .map_err(|error| refused(DxError::failure(error.to_string())))?;
        found.extend(env.into_iter().map(|(name, value)| GoSetting {
            name: name.to_owned(),
            value: value.map(str::to_owned),
        }));
    }
    Ok(found)
}

pub(super) fn bazelrc_settings(workspace: &Path) -> Result<Vec<GoSetting>, DependencySetsError> {
    let lines = own_rc_lines(workspace).map_err(|unread| read_failed(&unread.rel)(unread.error))?;
    let mut found = Vec::new();
    for line in lines {
        let mut tokens = line.tokens().iter();
        while let Some(token) = tokens.next() {
            let (flag, inline) = token
                .split_once('=')
                .map_or((token.as_str(), None), |(flag, value)| (flag, Some(value)));
            if !ENV_FLAGS.contains(&flag) {
                continue;
            }
            let Some(entry) = inline.or_else(|| tokens.next().map(String::as_str)) else {
                continue;
            };
            let (name, value) = entry
                .split_once('=')
                .map_or((entry, None), |(name, value)| (name, Some(value)));
            found.push(GoSetting {
                name: name.to_owned(),
                value: value.map(str::to_owned),
            });
        }
    }
    Ok(found)
}
