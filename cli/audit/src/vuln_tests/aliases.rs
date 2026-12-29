use super::{advisory, exception};
use crate::vuln::{Advisory, LockedPackage, VulnFinding, apply_exceptions, match_packages};

type Record = (&'static str, &'static [&'static str], &'static str);
type Case = (&'static [Record], &'static [(&'static str, &'static str)]);

fn found(records: &[Record]) -> Vec<VulnFinding> {
    let advisories: Vec<Advisory> = records
        .iter()
        .map(|&(id, aliases, severity)| Advisory {
            aliases: aliases.iter().map(|&alias| alias.to_owned()).collect(),
            severity: severity.to_owned(),
            ..advisory("uv", id, "jinja2", "*")
        })
        .collect();
    match_packages(&[LockedPackage::new("uv", "jinja2", "2.10")], &advisories).0
}

#[test]
fn records_of_one_vulnerability_are_one_finding_with_its_rated_severity() {
    let cases: [Case; 4] = [
        (
            &[
                ("PYSEC-1", &["CVE-1", "GHSA-1"], ""),
                ("GHSA-1", &["CVE-1"], "MODERATE"),
            ],
            &[("GHSA-1", "warning")],
        ),
        (
            &[("GHSA-1", &["CVE-1"], "LOW"), ("PYSEC-1", &["CVE-1"], "")],
            &[("GHSA-1", "info")],
        ),
        (
            &[
                ("GHSA-1", &[], "LOW"),
                ("RUSTSEC-1", &[], "HIGH"),
                ("PYSEC-1", &["GHSA-1", "RUSTSEC-1"], ""),
            ],
            &[("GHSA-1", "error")],
        ),
        (
            &[("GHSA-1", &["CVE-1"], "LOW"), ("GHSA-2", &["CVE-2"], "")],
            &[("GHSA-1", "info"), ("GHSA-2", "error")],
        ),
    ];
    for (records, want) in cases {
        let findings = found(records);
        let got: Vec<(&str, &str)> = findings
            .iter()
            .map(|finding| (finding.advisory.as_str(), finding.level))
            .collect();
        assert_eq!(got, want, "{records:?}");
    }
}

#[test]
fn an_exception_for_any_name_of_a_vulnerability_accepts_it() {
    let findings = found(&[("GHSA-1", &["CVE-1"], "HIGH"), ("PYSEC-1", &["GHSA-1"], "")]);
    for name in ["GHSA-1", "CVE-1", "PYSEC-1"] {
        let accepted = exception("uv", name, "jinja2", "*");
        let (unexempted, problems) = apply_exceptions(&findings, &[accepted], "2026-09-18");
        assert_eq!((unexempted, problems), (Vec::new(), Vec::new()), "{name}");
    }
}
