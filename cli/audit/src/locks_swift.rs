use crate::locks;
use crate::vuln::LockedPackage;
use dx_error::DxError;

const SWIFT_SET: &str = "swifturl";

/// Parse package resolved.
#[inline]
pub fn parse_package_resolved(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    let root: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    match root.get("version").and_then(serde_json::Value::as_u64) {
        Some(2 | 3) => {}
        Some(other) => {
            return Err(DxError::failure(format!(
                "unsupported lock version {other}; resolve with Swift 5.6 or newer (version 2 or 3)"
            )));
        }
        None => {
            return Err(DxError::failure("invalid lock: missing version"));
        }
    }
    let pins = root
        .get("pins")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| DxError::failure("invalid lock: pins is not a list"))?;
    let mut out = Vec::new();
    for pin in pins {
        let location = pin
            .get("location")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| DxError::failure("invalid lock: pin without location"))?;
        let Some(version) = pin
            .get("state")
            .and_then(|state| state.get("version"))
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        out.push(LockedPackage::new(
            SWIFT_SET,
            swift_url_name(location),
            version,
        ));
    }
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    out.dedup_by(|later, earlier| earlier.name == later.name && earlier.version == later.version);
    Ok(out)
}

fn swift_url_name(location: &str) -> String {
    let url = location.trim().trim_end_matches('/');
    let url_stripped = url.strip_suffix(".git").unwrap_or(url);
    let url_schemeless = url_stripped
        .strip_prefix("https://")
        .or_else(|| url_stripped.strip_prefix("http://"))
        .or_else(|| url_stripped.strip_prefix("ssh://"))
        .unwrap_or(url_stripped);
    let url_path = url_schemeless.strip_prefix("git@").map_or_else(
        || url_schemeless.to_owned(),
        |scp| scp.replacen(':', "/", 1),
    );
    url_path
        .split_once('@')
        .map_or_else(|| url_path.clone(), |(_, rest)| rest.to_owned())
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
    fn v2_strips_git_suffix_and_skips_branch_and_revision_pins() {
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

    #[test]
    fn v3_reads_the_same_pins() {
        let text = V2.replace("\"version\":2}", "\"originHash\":\"abc\",\"version\":3}");
        assert_eq!(parse_package_resolved(&text).expect("parses").len(), 2);
    }

    #[test]
    fn v1_is_refused() {
        let error =
            parse_package_resolved(r#"{"object":{"pins":[]},"version":1}"#).expect_err("v1");
        assert!(error.message().contains("version 1"), "{error}");
    }

    #[test]
    fn scp_and_credentialed_locations_normalise() {
        assert_eq!(swift_url_name("git@github.com:o/r.git"), "github.com/o/r");
        assert_eq!(
            swift_url_name("https://u@github.com/o/r/"),
            "github.com/o/r"
        );
    }
}
