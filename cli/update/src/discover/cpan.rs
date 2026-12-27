use dx_error::DxError;

use super::{Fetch, Findings, Latest, Scope, compare_declared};
use core::cmp::Ordering;
use dx_lockfiles::cpanfile::Requirement;
use dx_version_order::CpanVersion;
use serde_json::Value;

pub const DEFAULT_BASE: &str = "https://fastapi.metacpan.org";

#[inline]
pub fn outdated(
    set: &str,
    cpanfiles: &[Vec<Requirement>],
    only: &[String],
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let declared = cpanfiles.iter().flatten().filter_map(declaration);
    compare_declared(set, declared, Scope::public(only), version_cmp, |name| {
        let url = format!("{base}/v1/module/{name}?fields=version,date,maturity");
        let (latest, published, prerelease) = fetch.get(&url).and_then(|body| newest(&body))?;
        if prerelease && !prereleases {
            return Ok(None);
        }
        Ok(Some(Latest {
            version: latest,
            published,
            prerelease,
            repo: None,
        }))
    })
}

#[inline]
pub fn latest_stable(name: &str, base: &str, fetch: &dyn Fetch) -> Result<String, DxError> {
    let body = fetch.get(&format!(
        "{base}/v1/module/{name}?fields=version,date,maturity"
    ))?;
    match newest(&body)? {
        (version, _, false) => Ok(version),
        (_, _, true) => Err(DxError::failure("no stable version")),
    }
}

fn declaration(requirement: &Requirement) -> Option<(String, String)> {
    if requirement.keyword != "requires" {
        return None;
    }
    let version = requirement.version.as_ref()?;
    let literal = version.text.trim_start_matches(['>', '<', '=', '!', ' ']);
    let digits = literal.strip_prefix('v').unwrap_or(literal);
    let single = digits.starts_with(|ch: char| ch.is_ascii_digit()) && !digits.contains(',');
    (single && digits != "0").then(|| (requirement.module.clone(), literal.to_owned()))
}

fn newest(body: &str) -> Result<(String, Option<String>, bool), DxError> {
    let json: Value =
        serde_json::from_str(body).map_err(|error| DxError::failure(error.to_string()))?;
    let Some(raw) = json.get("version") else {
        return Err(DxError::failure("no version"));
    };
    let version = match *raw {
        Value::String(ref text) => text.clone(),
        Value::Number(ref number) => number.to_string(),
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => {
            return Err(DxError::failure("no version"));
        }
    };
    Ok((
        version,
        json.get("date").and_then(Value::as_str).map(str::to_owned),
        json.get("maturity").and_then(Value::as_str) == Some("developer"),
    ))
}

fn version_cmp(left: &str, right: &str) -> Ordering {
    CpanVersion::parse(left).cmp(&CpanVersion::parse(right))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::Candidate;
    use dx_lockfiles::cpanfile;

    const CPANFILE: &str = "requires 'Clone::PP', '== 1.09';\nrequires 'Carton', '== v1.0.35';\nrequires 'Fresh', '0.5';\nrequires 'NoVersion';\nrequires 'Gone', '1.0';\n  requires 'Dev', '>= 1.0';\n";

    fn read(cpanfile: &str) -> [Vec<Requirement>; 1] {
        [cpanfile::requirements(cpanfile).expect("cpanfile")]
    }

    fn api(url: &str) -> Result<String, DxError> {
        let path = url.strip_prefix("https://fastapi.metacpan.org/v1/module/");
        let module = path
            .and_then(|path_item| path_item.split('?').next())
            .unwrap_or(url);
        Ok(match module {
            "Clone::PP" => {
                r#"{"version":"1.10","date":"2026-01-01T00:00:00","maturity":"released"}"#
            }
            "Carton" => {
                r#"{"version":"v1.0.36","date":"2026-02-01T00:00:00","maturity":"released"}"#
            }
            "Fresh" => r#"{"version":0.5,"maturity":"released"}"#,
            "Dev" => r#"{"version":"2.0","maturity":"developer"}"#,
            _ => return Err(DxError::failure("HTTP 404")),
        }
        .to_owned())
    }

    #[test]
    fn lists_newer_releases_and_reports_failed_lookups() {
        let found = outdated("perl", &read(CPANFILE), &[], false, DEFAULT_BASE, &api);
        let listed: Vec<_> = found
            .candidates
            .iter()
            .map(|ch| (ch.package.as_str(), ch.current.as_str(), ch.latest.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("Carton", "v1.0.35", "v1.0.36"),
                ("Clone::PP", "1.09", "1.10")
            ]
        );
        assert_eq!(
            found.candidates[0].published.as_deref(),
            Some("2026-02-01T00:00:00")
        );
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].package, "Gone");
    }

    #[test]
    fn every_form_of_a_requires_statement_is_looked_up() {
        for cpanfile in [
            "requires('Clone::PP', '== 1.09');\n",
            "requires 'Clone::PP' => '== 1.09';\n",
            "requires 'Clone::PP',\n    '== 1.09';\n",
            "requires 'Clone::PP', 1.09;\n",
            "on 'test' => sub { requires 'Clone::PP', '== 1.09'; };\n",
        ] {
            let found = outdated("perl", &read(cpanfile), &[], false, DEFAULT_BASE, &api);
            let listed: Vec<_> = found
                .candidates
                .iter()
                .map(|item| (item.package.as_str(), item.current.as_str()))
                .collect();
            assert_eq!(listed, [("Clone::PP", "1.09")], "{cpanfile}");
        }
    }

    #[test]
    fn a_requirement_without_one_version_is_not_looked_up() {
        for requirement in ["0", ">= 1.0, < 2.0", "$VERSION"] {
            let found = outdated(
                "perl",
                &read(&format!("requires 'Clone::PP', '{requirement}';\n")),
                &[],
                false,
                DEFAULT_BASE,
                &api,
            );
            assert_eq!(found.candidates, Vec::<Candidate>::new(), "{requirement}");
        }
    }

    #[test]
    fn developer_releases_need_the_prerelease_flag() {
        let only = ["Dev".to_owned()];
        let text = read(CPANFILE);
        assert_eq!(
            outdated("perl", &text, &only, false, DEFAULT_BASE, &api).candidates,
            Vec::<Candidate>::new()
        );
        let found = outdated("perl", &text, &only, true, DEFAULT_BASE, &api);
        assert!(found.candidates[0].prerelease);
    }

    #[test]
    fn an_underscore_is_part_of_the_number() {
        for (declared, published, expected) in [
            ("1.23_01", "1.20", None),
            ("1.23_01", "1.2301", None),
            ("1.23_01", "1.24", Some("1.24")),
            ("1.23", "1.23_01", Some("1.23_01")),
        ] {
            let body = serde_json::json!({"version": published}).to_string();
            let found = outdated(
                "perl",
                &read(&format!("requires 'Demo', '== {declared}';\n")),
                &[],
                false,
                DEFAULT_BASE,
                &|_: &str| Ok(body.clone()),
            );
            let latest = found.candidates.first().map(|item| item.latest.as_str());
            assert_eq!(latest, expected, "{declared} with {published}");
        }
    }
}
