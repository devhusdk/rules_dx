use crate::locks;
use crate::vuln::LockedPackage;
use dx_error::DxError;
use dx_lockfiles::uv::{self, Source};

const PYPI_HOST: &str = "pypi.org";

pub(crate) const UV_SET: &str = "uv";

#[inline]
pub fn parse_uv_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let lock =
        uv::lock(text).map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    if lock.packages.is_empty() {
        return Err(DxError::failure("invalid lock: missing [[package]]"));
    }
    let mut out = Vec::new();
    for package in lock.packages {
        let (is_git, is_private) = match package.source {
            Source::Editable(ref path) | Source::Virtual(ref path)
                if path == "." || lock.members.contains(&package.name) =>
            {
                continue;
            }
            Source::Git(_) => (true, false),
            Source::Registry(ref url) => (false, !is_pypi(url)),
            Source::Directory(_)
            | Source::Editable(_)
            | Source::Path(_)
            | Source::Url(_)
            | Source::Virtual(_) => (false, true),
        };
        out.push(LockedPackage {
            is_git,
            is_private,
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
