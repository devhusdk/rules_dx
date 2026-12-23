use crate::vuln::{LockedPackage, split_gem_lock_version};
use dx_error::DxError;
use dx_lockfiles::gemfile_lock;

#[inline]
pub fn parse_gemfile_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let lock = gemfile_lock::parse(input)
        .map_err(|error| DxError::failure(format!("invalid Gemfile.lock: {error}")))?;
    let mut out: Vec<LockedPackage> = lock
        .gems
        .iter()
        .map(|gem| {
            let (version, platform) = split_gem_lock_version(gem.version);
            LockedPackage {
                is_git: gem.section == "GIT",
                is_private: matches!(gem.section, "PATH" | "PLUGIN SOURCE"),
                platform: platform.map(str::to_owned),
                ..LockedPackage::new("ruby", gem.name, version)
            }
        })
        .collect();
    out.sort_by(|left, right| {
        (&left.name, &left.version, &left.platform).cmp(&(
            &right.name,
            &right.version,
            &right.platform,
        ))
    });
    Ok(out)
}
