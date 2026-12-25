use crate::locks::sort_unique;
use crate::registry::{all_sources, registry_source};
use crate::vuln::{LockedPackage, PackageSource, split_gem_lock_version};
use dx_error::DxError;
use dx_lockfiles::gemfile::{self, Statement};
use dx_lockfiles::gemfile_lock::{self, Gem};

const RUBYGEMS: &str = "https://rubygems.org";

const MIRROR_OF_ALL: &str = "BUNDLE_MIRROR__ALL";
const MIRROR_OF_RUBYGEMS: [&str; 2] = [
    "BUNDLE_MIRROR__HTTPS://RUBYGEMS__ORG",
    "BUNDLE_MIRROR__HTTPS://RUBYGEMS__ORG/",
];

#[inline]
pub fn configured_gem_sources(
    gemfile: &str,
    bundle_config: Option<&str>,
) -> Result<Vec<PackageSource>, DxError> {
    let statements = gemfile::statements(gemfile)
        .map_err(|error| DxError::failure(format!("invalid Gemfile: {error}")))?;
    let mut found: Vec<PackageSource> = statements
        .iter()
        .filter(|statement| statement.word == "source" && !statement.block)
        .map(global_source)
        .collect();
    if found.is_empty() {
        found.push(PackageSource::Registry);
    }
    let mirrors = bundle_config
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once(": "))
        .filter(|&(key, _)| key == MIRROR_OF_ALL || MIRROR_OF_RUBYGEMS.contains(&key))
        .map(|(_, url)| registry_source(url.trim().trim_matches(['"', '\'']), &[RUBYGEMS]));
    found.extend(mirrors);
    Ok(found)
}

fn global_source(statement: &Statement<'_>) -> PackageSource {
    let literals: Vec<&str> = statement
        .args
        .iter()
        .flat_map(|arg| &arg.literals)
        .map(|literal| literal.text.as_str())
        .collect();
    match *literals.as_slice() {
        [url] if url.contains("://") => registry_source(url, &[RUBYGEMS]),
        _ => PackageSource::UnnamedRegistry,
    }
}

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
        _ => all_sources(
            gem.remotes
                .iter()
                .map(|url| registry_source(url, &[RUBYGEMS])),
        ),
    }
}
