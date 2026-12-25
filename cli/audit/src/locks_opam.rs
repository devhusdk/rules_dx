use crate::vuln::LockedPackage;
use dx_error::DxError;
use dx_lockfiles::opam;

#[inline]
pub fn parse_opam_locked(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    Ok(opam::pins(text)
        .map_err(|error| DxError::failure(format!("invalid opam.locked: {error}")))?
        .into_iter()
        .filter(|item| !opam::is_toolchain(&item.0))
        .map(|(name, pin)| LockedPackage::new("opam", name, pin.version))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vuln;

    #[test]
    fn every_pin_but_the_toolchain_is_audited() {
        let text = "depends: [\n  \"ocaml\" {= \"5.2.0\"}\n  \"dune\" {= \"3.20.2\"}\n  \"ocaml-options-only-flambda\" {= \"1\"}\n  \"zarith\" {= \"1.13\"}\n  \"alcotest\" {= \"1.7.0\" & with-test}\n]\n";
        let pins: Vec<_> = parse_opam_locked(text)
            .expect("parsed")
            .into_iter()
            .map(|package| (package.name, package.version))
            .collect();
        assert_eq!(
            pins,
            [
                ("alcotest".to_owned(), "1.7.0".to_owned()),
                ("zarith".to_owned(), "1.13".to_owned())
            ]
        );
    }

    #[test]
    fn a_pinned_package_with_a_known_advisory_is_reported() {
        let locked =
            parse_opam_locked("depends: [ \"opam-client\" {= \"2.1.4\"} ]\n").expect("parsed");
        let snapshot = r#"[{"id":"OSV-TEST-opam","modified":"2026-09-18T00:00:00Z","affected":[{"package":{"ecosystem":"opam","name":"opam-client"},"ranges":[{"type":"ECOSYSTEM","events":[{"introduced":"0"},{"fixed":"2.1.5"}]}]}]}]"#;
        let advisories = vuln::parse_snapshot(snapshot).expect("snapshot");
        let (findings, _) = vuln::match_packages(&locked, &advisories);
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn only_opam_advisories_match_opam_pins() {
        let locked =
            parse_opam_locked("depends: [ \"ghc\" {= \"9.4.1\"} \"fmt\" {= \"0.9.0\"} ]\n")
                .expect("parsed");
        let below = |fixed: &str| {
            format!(
                r#""ranges":[{{"type":"ECOSYSTEM","events":[{{"introduced":"0"}},{{"fixed":"{fixed}"}}]}}]"#
            )
        };
        let snapshot = format!(
            r#"[{{"id":"OSV-TEST-ghc","modified":"2026-09-18T00:00:00Z","affected":[{{"package":{{"ecosystem":"GHC","name":"ghc"}},{ghc}}}]}},
            {{"id":"OSV-TEST-mixed","modified":"2026-09-18T00:00:00Z","affected":[
                {{"package":{{"ecosystem":"GHC","name":"fmt"}},{ghc}}},
                {{"package":{{"ecosystem":"opam","name":"fmt"}},{fmt}}}]}}]"#,
            ghc = below("9.4.8"),
            fmt = below("0.9.1"),
        );
        let advisories = vuln::parse_snapshot(&snapshot).expect("snapshot");
        let (findings, _) = vuln::match_packages(&locked, &advisories);
        let matched: Vec<(&str, &str)> = findings
            .iter()
            .map(|finding| (finding.advisory.as_str(), finding.package.as_str()))
            .collect();
        assert_eq!(matched, [("OSV-TEST-mixed", "fmt")]);
    }
}
