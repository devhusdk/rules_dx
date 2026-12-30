use alloc::collections::BTreeSet;

use super::{LicenseDetector, LicenseFile};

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

fn files(named: &[(&str, &str)]) -> Vec<LicenseFile> {
    named
        .iter()
        .map(|(name, text)| LicenseFile {
            name: (*name).to_owned(),
            text: (*text).to_owned(),
        })
        .collect()
}

fn unnamed(texts: &[String]) -> Vec<LicenseFile> {
    texts
        .iter()
        .map(|text| LicenseFile {
            name: "LICENSE".to_owned(),
            text: text.clone(),
        })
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
    let two_names = text("BSD-3-Clause").replace(
        "name of the copyright holder",
        "name Example, nor Example Labs,",
    );
    let prose = "Ask the authors before you use this.".to_owned();
    let cases: [(&[&str], Vec<String>, Option<&str>); 14] = [
        (&[], vec![mit.clone()], Some("MIT")),
        (&[], vec![mit.replace('\n', "\r\n")], Some("MIT")),
        (&[], vec![named_bsd], Some("BSD-3-Clause")),
        (&[], vec![two_names], Some("BSD-3-Clause")),
        (
            &[],
            vec![apache.clone(), apache.clone()],
            Some("Apache-2.0"),
        ),
        (
            &[],
            vec![mit.clone(), apache.clone()],
            Some("Apache-2.0 AND MIT"),
        ),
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
            detector
                .detect(&kinds(declared), &unnamed(&files), None)
                .license
                .as_deref(),
            expected,
            "case {row}"
        );
    }
    let twice = BTreeSet::from([
        "@@rules_license+//licenses/spdx:MIT".to_owned(),
        "@@package_metadata+//licenses/spdx:MIT".to_owned(),
    ]);
    assert_eq!(
        detector.detect(&twice, &[], None).license.as_deref(),
        Some("MIT")
    );
    assert_eq!(
        detector
            .detect(&kinds(&["generic:notice"]), &unnamed(&[apache]), None)
            .license
            .as_deref(),
        Some("Apache-2.0")
    );
}

#[test]
fn evidence_that_names_no_one_license_still_offers_its_candidates() {
    let detector = LicenseDetector::new().expect("detector");
    let gpl = text("GPL-2.0-only");
    let declared = kinds(&["spdx:MIT"]);
    let found = detector
        .detect(&declared, &unnamed(&[gpl]), None)
        .candidates;
    let expected = ["GPL-2.0-only", "GPL-2.0-or-later", "MIT"];
    assert_eq!(found, expected.map(str::to_owned).into());
}

#[test]
fn a_choice_counts_only_when_the_project_states_it() {
    let detector = LicenseDetector::new().expect("detector");
    let mit = text("MIT");
    let apache = text("Apache-2.0");
    let gpl = text("GPL-2.0-only");
    let linked = format!(
        "Dual [a](https://spdx.org/licenses/Apache-2.0.html)\nOR \
         [b](https://spdx.org/licenses/GPL-2.0-or-later.html).\n\n{apache}\n\n{gpl}"
    );
    let identified = format!("SPDX-License-Identifier: MIT OR Apache-2.0\n\n{mit}\n\n{apache}");
    let stating = "Licensed [MIT](LICENSE) OR [GPL](./COPYING).";
    let pair = [("COPYING", gpl.as_str()), ("LICENSE", mit.as_str())];
    let with_extra = [
        ("COPYING", gpl.as_str()),
        ("LICENSE", mit.as_str()),
        ("LICENSE-data", apache.as_str()),
    ];
    let linked_and_other = [("LICENSE", linked.as_str()), ("LICENSE-data", mit.as_str())];
    let cases = [
        (
            files(&[("LICENSE", &linked)]),
            None,
            Some("Apache-2.0 OR GPL-2.0-or-later"),
        ),
        (
            files(&[("LICENSE", &identified)]),
            None,
            Some("Apache-2.0 OR MIT"),
        ),
        (files(&pair), Some(stating), Some("GPL-2.0-only OR MIT")),
        (files(&pair), None, None),
        (files(&pair), Some("Pick [MIT](LICENSE) or ask us."), None),
        (files(&with_extra), Some(stating), None),
        (files(&linked_and_other), None, None),
        (
            files(&[("LICENSE", &mit)]),
            Some("Runs on [a](linux) OR [b](macos)."),
            Some("MIT"),
        ),
        (
            files(&[("LICENSE", &mit)]),
            Some("[MIT](LICENSE) OR [other](COMMERCIAL)"),
            None,
        ),
    ];
    for (row, (files, readme, expected)) in cases.into_iter().enumerate() {
        assert_eq!(
            detector
                .detect(&BTreeSet::new(), &files, readme)
                .license
                .as_deref(),
            expected,
            "case {row}"
        );
    }
}
