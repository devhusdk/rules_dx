use crate::locks::sort_unique;
use crate::vuln::{LockedPackage, PackageSource};
use crate::vuln_address::is_public_address;
use dx_error::DxError;
use dx_lockfiles::package_resolved;

const SWIFT_SET: &str = "swifturl";

#[inline]
pub fn parse_package_resolved(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let mut out: Vec<_> = package_resolved::pins(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?
        .into_iter()
        .map(|pin| {
            let is_public = is_public_address(&pin.location);
            let name = if pin.is_local || is_public {
                pin.name()
            } else {
                pin.identity.clone()
            };
            let source = if pin.is_local {
                PackageSource::Directory(pin.location)
            } else if pin.revision.is_none() {
                PackageSource::UnnamedRegistry
            } else if pin.version.is_none() || !is_public {
                PackageSource::Git(pin.location)
            } else {
                PackageSource::Registry
            };
            let version = pin.version.or(pin.branch).or_else(|| pin.revision.clone());
            LockedPackage {
                revision: pin.revision,
                source,
                ..LockedPackage::new(SWIFT_SET, name, version.unwrap_or_default())
            }
        })
        .collect();
    sort_unique(&mut out);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const V2: &str = r#"{"pins":[
        {"identity":"a","kind":"remoteSourceControl","location":"https://github.com/apple/swift-argument-parser.git","state":{"revision":"x","version":"1.8.2"}},
        {"identity":"b","kind":"remoteSourceControl","location":"https://github.com/vapor/vapor","state":{"revision":"y","version":"4.50.0"}},
        {"identity":"c","kind":"remoteSourceControl","location":"https://github.com/o/branchy","state":{"branch":"main","revision":"z"}},
        {"identity":"d","kind":"remoteSourceControl","location":"https://github.com/o/rev","state":{"revision":"z"}}
    ],"version":2}"#;

    fn pairs(packages: &[LockedPackage]) -> Vec<(&str, &str)> {
        packages
            .iter()
            .map(|package| (package.name.as_str(), package.version.as_str()))
            .collect()
    }

    #[test]
    fn a_pin_is_named_by_its_url_and_one_without_a_version_is_a_git_package() {
        let packages = parse_package_resolved(V2).expect("parses");
        assert_eq!(
            pairs(&packages),
            [
                ("github.com/apple/swift-argument-parser", "1.8.2"),
                ("github.com/o/branchy", "main"),
                ("github.com/o/rev", "z"),
                ("github.com/vapor/vapor", "4.50.0")
            ]
        );
        let git: Vec<&str> = packages
            .iter()
            .filter(|package| matches!(package.source, PackageSource::Git(_)))
            .map(|package| package.name.as_str())
            .collect();
        assert_eq!(git, ["github.com/o/branchy", "github.com/o/rev"]);
        assert!(packages.iter().all(|package| package.set == "swifturl"));
    }
}
