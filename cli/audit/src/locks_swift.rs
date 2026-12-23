use crate::vuln::LockedPackage;
use dx_error::DxError;
use dx_lockfiles::package_resolved;

const SWIFT_SET: &str = "swifturl";

#[inline]
pub fn parse_package_resolved(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let mut out: Vec<_> = package_resolved::pins(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?
        .into_iter()
        .filter_map(|pin| {
            let version = pin.version.as_deref()?;
            Some(LockedPackage::new(SWIFT_SET, pin.name(), version))
        })
        .collect();
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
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
    fn a_pin_with_a_version_is_audited_by_its_url() {
        let packages = parse_package_resolved(V2).expect("parses");
        assert_eq!(
            pairs(&packages),
            [
                ("github.com/apple/swift-argument-parser", "1.8.2"),
                ("github.com/vapor/vapor", "4.50.0")
            ]
        );
        assert!(packages.iter().all(|package| package.set == "swifturl"));
    }
}
