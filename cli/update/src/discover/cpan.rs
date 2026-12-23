use dx_error::DxError;

use super::{Fetch, Findings, Latest, compare_declared, unquote};
use core::cmp::Ordering;
use dx_version_order::CpanVersion;
use serde_json::Value;

pub const DEFAULT_BASE: &str = "https://fastapi.metacpan.org";

#[inline]
pub fn outdated(
    set: &str,
    cpanfiles: &[String],
    only: &[String],
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let declared = cpanfiles
        .iter()
        .flat_map(|text| text.lines())
        .filter_map(declaration);
    compare_declared(set, declared, only, version_cmp, |name| {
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

fn declaration(line: &str) -> Option<(String, String)> {
    let rest = line.trim().strip_prefix("requires")?;
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let mut args = rest.split(',').map(str::trim);
    let name = unquote(args.next()?)?;
    let requirement = unquote(args.next()?)?;
    let literal = requirement.trim_start_matches(['>', '<', '=', '!', ' ']);
    let digits = literal.strip_prefix('v').unwrap_or(literal);
    digits
        .starts_with(|ch: char| ch.is_ascii_digit())
        .then(|| (name.to_owned(), literal.to_owned()))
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

    const CPANFILE: &str = "requires 'Clone::PP', '== 1.09';\nrequires 'Carton', '== v1.0.35';\nrequires 'Fresh', '0.5';\nrequires 'NoVersion';\nrequires 'Gone', '1.0';\n  requires 'Dev', '>= 1.0';\n";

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
        let found = outdated(
            "perl",
            &[CPANFILE.to_owned()],
            &[],
            false,
            DEFAULT_BASE,
            &api,
        );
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
    fn developer_releases_need_the_prerelease_flag() {
        let only = ["Dev".to_owned()];
        let text = [CPANFILE.to_owned()];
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
                &[format!("requires 'Demo', '== {declared}';\n")],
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
