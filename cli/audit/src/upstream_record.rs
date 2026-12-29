use osv::schema::{self, Event, RangeType};
use serde_json::Value;

use crate::vuln::osv_severity_text;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Record {
    pub(crate) fixed: Vec<String>,
    pub(crate) id: String,
    pub(crate) lists_versions: bool,
    pub(crate) severity: String,
    pub(crate) withdrawn: bool,
}

impl Record {
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, String> {
        let mut value: Value = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        for affected in value
            .get_mut("affected")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object_mut)
        {
            let _package = affected.remove("package");
        }
        let vuln: schema::Vulnerability =
            serde_json::from_value(value).map_err(|error| error.to_string())?;
        let cve = |id: &&String| id.starts_with("CVE-");
        let id = Some(&vuln.id)
            .filter(cve)
            .or_else(|| vuln.aliases.iter().flatten().find(cve))
            .unwrap_or(&vuln.id)
            .clone();
        let mut record = Self {
            fixed: Vec::new(),
            id,
            lists_versions: false,
            severity: String::new(),
            withdrawn: vuln.withdrawn.is_some(),
        };
        for affected in vuln.affected.iter().flatten() {
            record.lists_versions |= affected
                .versions
                .as_ref()
                .is_some_and(|versions| !versions.is_empty());
            if record.severity.is_empty() {
                record.severity = osv_severity_text(&vuln, affected);
            }
            for range in affected.ranges.iter().flatten() {
                if matches!(range.range_type, RangeType::Git) {
                    continue;
                }
                for event in &range.events {
                    if let Event::Fixed(version) = event
                        && !record.fixed.contains(version)
                    {
                        record.fixed.push(version.clone());
                    }
                }
            }
        }
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::Record;

    #[test]
    fn a_record_lists_versions_only_when_an_affected_entry_names_one() {
        for (affected, listed) in [
            ("[{}]", false),
            (r#"[{"versions":[]}]"#, false),
            (r#"[{"versions":["1.0"]}]"#, true),
            (r#"[{"versions":["1.0"]},{}]"#, true),
        ] {
            let record = format!(
                r#"{{"id":"OSV-1","modified":"2026-01-01T00:00:00Z","affected":{affected}}}"#
            );
            let parsed = Record::parse(record.as_bytes()).expect("record");
            assert_eq!(parsed.lists_versions, listed, "{affected}");
        }
    }
}
