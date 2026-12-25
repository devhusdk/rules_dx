use crate::locks::sort_unique;
use crate::vuln::{LockedPackage, PackageSource, bare_url};
use dx_error::DxError;
use dx_lockfiles::stack::{self, Origin};
use dx_lockfiles::{Error, cabal_freeze};

#[inline]
pub fn parse_cabal_freeze(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let pins = cabal_freeze::pins(text).map_err(|error| invalid(&error))?;
    Ok(locked(pins.into_iter().map(|pin| (pin.name, pin.version))))
}

#[inline]
pub fn parse_stack_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let lock = stack::lock(text).map_err(|error| invalid(&error))?;
    let mut out = locked(
        lock.packages
            .into_iter()
            .map(|package| (package.name, package.version)),
    );
    out.extend(lock.others.into_iter().map(|package| {
        let (source, location) = match package.origin {
            Origin::File(path) => (PackageSource::Archive(path.clone()), path),
            Origin::Git(url) => (PackageSource::Git(url.clone()), bare_url(&url)),
            Origin::Url(url) => (PackageSource::Url(url.clone()), bare_url(&url)),
        };
        LockedPackage {
            source,
            ..LockedPackage::new(
                "hackage",
                package.name.unwrap_or(location),
                package.version.unwrap_or_default(),
            )
        }
    }));
    sort_unique(&mut out);
    Ok(out)
}

fn invalid(error: &Error) -> DxError {
    DxError::failure(format!("invalid lock: {error}"))
}

fn locked(packages: impl Iterator<Item = (String, String)>) -> Vec<LockedPackage> {
    let mut out: Vec<_> = packages
        .map(|(name, version)| LockedPackage::new("hackage", name, version))
        .collect();
    sort_unique(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vuln;

    #[test]
    fn a_pinned_package_with_a_known_advisory_is_reported() {
        let locked =
            parse_cabal_freeze("constraints: any.xml-conduit ==1.9.1.0\n").expect("parsed");
        let snapshot = r#"[{"id":"OSV-TEST-hackage","modified":"2026-09-18T00:00:00Z","affected":[{"package":{"ecosystem":"Hackage","name":"xml-conduit"},"ranges":[{"type":"ECOSYSTEM","events":[{"introduced":"0"},{"fixed":"1.9.1.1"}]}]}]}]"#;
        let advisories = vuln::parse_snapshot(snapshot).expect("snapshot");
        let (findings, _) = vuln::match_packages(&locked, &advisories);
        assert_eq!(findings.len(), 1);
    }
}
