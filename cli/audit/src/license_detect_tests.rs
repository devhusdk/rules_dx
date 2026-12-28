use alloc::collections::BTreeSet;

use super::LicenseDetector;

fn text(id: &str) -> String {
    spdx::license_id(id)
        .map(|found| found.text().to_owned())
        .unwrap_or_default()
}

fn kinds(labels: &[&str]) -> BTreeSet<String> {
    labels
        .iter()
        .map(|label| format!("@@rules_license+//licenses/{label}"))
        .collect()
}

#[test]
fn a_license_is_named_only_when_the_evidence_is_clear() {
    let detector = LicenseDetector::new().expect("detector");
    let mit = text("MIT");
    let apache = text("Apache-2.0");
    let gpl = text("GPL-2.0-only");
    let named_bsd = text("BSD-3-Clause")
        .replace(
            "name of the copyright holder",
            "name of Example Project Inc.",
        )
        .replace("THE COPYRIGHT HOLDERS AND CONTRIBUTORS", "Example Project");
    let prose = "Ask the authors before you use this.".to_owned();
    let cases: [(&[&str], Vec<String>, Option<&str>); 13] = [
        (&[], vec![mit.clone()], Some("MIT")),
        (&[], vec![mit.replace('\n', "\r\n")], Some("MIT")),
        (&[], vec![named_bsd], Some("BSD-3-Clause")),
        (
            &[],
            vec![apache.clone(), apache.clone()],
            Some("Apache-2.0"),
        ),
        (&[], vec![mit.clone(), apache.clone()], None),
        (&[], vec![prose.clone()], None),
        (&[], vec![gpl.clone()], None),
        (&[], Vec::new(), None),
        (&["spdx:MIT"], Vec::new(), Some("MIT")),
        (&["spdx:MIT"], vec![prose], Some("MIT")),
        (&["spdx:MIT"], vec![apache.clone()], None),
        (
            &["spdx:GPL-2.0-or-later"],
            vec![gpl],
            Some("GPL-2.0-or-later"),
        ),
        (&["spdx:MIT", "spdx:Apache-2.0"], vec![mit], None),
    ];
    for (row, (declared, files, expected)) in cases.into_iter().enumerate() {
        assert_eq!(
            detector.conclude(&kinds(declared), &files).as_deref(),
            expected,
            "case {row}"
        );
    }
    let twice = BTreeSet::from([
        "@@rules_license+//licenses/spdx:MIT".to_owned(),
        "@@package_metadata+//licenses/spdx:MIT".to_owned(),
    ]);
    assert_eq!(detector.conclude(&twice, &[]).as_deref(), Some("MIT"));
    assert_eq!(
        detector
            .conclude(&kinds(&["generic:notice"]), &[apache])
            .as_deref(),
        Some("Apache-2.0")
    );
}
