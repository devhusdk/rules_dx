use crate::locks::sort_unique;
use crate::vuln::{LockedPackage, PackageSource, split_gem_lock_version};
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
            let remote = gem.remote.to_owned();
            LockedPackage {
                platform: platform.map(str::to_owned),
                revision: gem.revision.map(str::to_owned),
                source: match gem.section {
                    "GIT" => PackageSource::Git(remote),
                    "PATH" => PackageSource::Directory(remote),
                    "PLUGIN SOURCE" => PackageSource::Url(remote),
                    _ => PackageSource::Registry,
                },
                ..LockedPackage::new("ruby", gem.name, version)
            }
        })
        .collect();
    sort_unique(&mut out);
    Ok(out)
}
