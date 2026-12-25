use crate::locks;
use crate::vuln::{LockedPackage, PackageSource};
use dx_error::DxError;
use dx_lockfiles::uv::{self, Source};

const PYPI_HOST: &str = "pypi.org";

pub(crate) const UV_SET: &str = "uv";

#[inline]
pub fn parse_uv_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    uv_packages(text, false)
}

#[inline]
pub fn parse_uv_lock_with_members(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    uv_packages(text, true)
}

fn uv_packages(text: &str, with_members: bool) -> Result<Vec<LockedPackage>, DxError> {
    let lock =
        uv::lock(text).map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    if lock.packages.is_empty() {
        return Err(DxError::failure("invalid lock: missing [[package]]"));
    }
    let mut out = Vec::new();
    for package in lock.packages {
        let source = match package.source {
            Source::Editable(ref path) | Source::Virtual(ref path)
                if path == "." || !with_members && lock.members.contains(&package.name) =>
            {
                continue;
            }
            Source::Git(url) => PackageSource::Git(url),
            Source::Registry(url) if is_pypi(&url) => PackageSource::Registry,
            Source::Registry(url) => PackageSource::PrivateRegistry(url),
            Source::Directory(path) | Source::Editable(path) | Source::Virtual(path) => {
                PackageSource::Directory(path)
            }
            Source::Path(path) => PackageSource::Archive(path),
            Source::Url(url) => PackageSource::Url(url),
        };
        out.push(LockedPackage {
            revision: package.revision,
            source,
            ..LockedPackage::new(UV_SET, package.name, package.version.unwrap_or_default())
        });
    }
    locks::sort_unique(&mut out);
    Ok(out)
}

fn is_pypi(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|parsed| {
        parsed.scheme() == "https"
            && parsed.host_str() == Some(PYPI_HOST)
            && parsed.path().trim_end_matches('/') == "/simple"
    })
}
