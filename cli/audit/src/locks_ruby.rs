use crate::locks::sort_unique;
use crate::registry::registry_source;
use crate::vuln::{LockedPackage, PackageSource, split_gem_lock_version};
use dx_error::DxError;
use dx_lockfiles::gemfile_lock::{self, Gem};

const RUBYGEMS: &str = "https://rubygems.org";

#[inline]
pub fn parse_gemfile_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let lock = gemfile_lock::parse(input)
        .map_err(|error| DxError::failure(format!("invalid Gemfile.lock: {error}")))?;
    let mut out = Vec::new();
    for gem in &lock.gems {
        let (version, platform) = split_gem_lock_version(gem.version);
        for source in sources(gem) {
            out.push(LockedPackage {
                platform: platform.map(str::to_owned),
                revision: gem.revision.map(str::to_owned),
                source,
                ..LockedPackage::new("ruby", gem.name, version)
            });
        }
    }
    sort_unique(&mut out);
    Ok(out)
}

fn sources(gem: &Gem<'_>) -> Vec<PackageSource> {
    let remote = || gem.remotes.first().copied().unwrap_or_default().to_owned();
    match gem.section {
        "GIT" => vec![PackageSource::Git(remote())],
        "PATH" => vec![PackageSource::Directory(remote())],
        "PLUGIN SOURCE" => vec![PackageSource::Url(remote())],
        _ => {
            let mut private: Vec<PackageSource> = gem
                .remotes
                .iter()
                .map(|url| registry_source(url, &[RUBYGEMS]))
                .filter(|source| *source != PackageSource::Registry)
                .collect();
            if private.is_empty() {
                private.push(PackageSource::Registry);
            }
            private
        }
    }
}
