use crate::lifecycle::{base, nonempty, opt_str};
use crate::severity::Severity;
use crate::validation::{OutputError, check_path};
use core::cmp::Ordering;
use dx_error::notice::NoticeCode;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Snapshot {
    Initial,
    Terminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Resolution {
    Fixed = 0,
    NotApplied = 2,
    Remaining = 1,
}

impl Resolution {
    const fn name(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Remaining => "remaining",
            Self::NotApplied => "not_applied",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelatedEvent {
    pub applicability: Option<String>,
    pub message: String,
    pub path: Option<String>,
    pub range: Option<(u64, u64)>,
    pub replacement: Option<String>,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub configuration: Option<String>,
    pub producer: String,
    pub target: String,
}

impl Ord for Origin {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        (&self.producer, &self.target, &self.configuration).cmp(&(
            &other.producer,
            &other.target,
            &other.configuration,
        ))
    }
}

impl PartialOrd for Origin {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub column: u64,
    pub line: u64,
}

pub type Span = (Position, Position);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingRecord {
    pub count: u64,
    pub diagnostic: DiagnosticEvent,
    pub related_spans: Vec<Option<Span>>,
    pub span: Option<Span>,
}

impl FindingRecord {
    #[must_use]
    #[inline]
    pub fn single(diagnostic: DiagnosticEvent) -> Self {
        let related_spans = vec![None; diagnostic.related.len()];
        Self {
            count: 1,
            diagnostic,
            related_spans,
            span: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageRef {
    pub fixed: Option<Vec<String>>,
    pub license: Option<String>,
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticEvent {
    pub fixable: bool,
    pub message: String,
    pub origins: Vec<Origin>,
    pub package: Option<PackageRef>,
    pub path: Option<String>,
    pub range: Option<(u64, u64)>,
    pub related: Vec<RelatedEvent>,
    pub resolution: Option<Resolution>,
    pub rule: Option<String>,
    pub severity: Severity,
    pub snapshot: Snapshot,
    pub tool: String,
    pub unfixable_reason: Option<String>,
}

impl DiagnosticEvent {
    #[must_use]
    #[inline]
    pub fn new<T, M>(severity: Severity, tool: T, message: M) -> Self
    where
        T: Into<String>,
        M: Into<String>,
    {
        Self {
            fixable: false,
            message: message.into(),
            origins: Vec::new(),
            package: None,
            path: None,
            range: None,
            related: Vec::new(),
            resolution: None,
            rule: None,
            severity,
            snapshot: Snapshot::Terminal,
            tool: tool.into(),
            unfixable_reason: None,
        }
    }
}

type PackageKey<'a> = Option<(
    &'a str,
    &'a str,
    &'a Option<Vec<String>>,
    &'a Option<String>,
)>;

type RelatedKey<'a> = (
    &'a str,
    &'a str,
    &'a Option<String>,
    &'a Option<(u64, u64)>,
    &'a Option<String>,
    &'a Option<String>,
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeEvent {
    pub code: NoticeCode,
    pub import: Option<String>,
    pub labels: Option<Vec<String>>,
    pub language: Option<String>,
    pub message: String,
    pub path: Option<String>,
    pub related_command: Option<String>,
    pub scope: Option<Vec<String>>,
    pub severity: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SkippedTarget {
    pub label: String,
    pub configuration: Option<String>,
    pub reason: Option<String>,
}

impl SkippedTarget {
    fn value(&self) -> Value {
        let mut map = serde_json::Map::new();
        opt_str(&mut map, "label", Some(&self.label));
        opt_str(&mut map, "configuration", self.configuration.as_ref());
        opt_str(&mut map, "reason", self.reason.as_ref());
        Value::Object(map)
    }
}

impl NoticeEvent {
    fn at_severity(severity: &str, code: NoticeCode, message: String) -> Self {
        Self {
            code,
            import: None,
            labels: None,
            language: None,
            message,
            path: None,
            related_command: None,
            scope: None,
            severity: severity.to_owned(),
        }
    }

    #[must_use]
    #[inline]
    pub fn info<C: Into<NoticeCode>, M: Into<String>>(code: C, message: M) -> Self {
        Self::at_severity("info", code.into(), message.into())
    }

    #[must_use]
    #[inline]
    pub fn warning<C: Into<NoticeCode>, M: Into<String>>(code: C, message: M) -> Self {
        Self::at_severity("warning", code.into(), message.into())
    }
}

#[inline]
pub fn diagnostic_event(diagnostic: &DiagnosticEvent) -> Result<Value, OutputError> {
    check_diagnostic(diagnostic)?;
    Ok(finding_value(&FindingRecord::single(diagnostic.clone())))
}

fn check_diagnostic(diagnostic: &DiagnosticEvent) -> Result<(), OutputError> {
    nonempty("tool", &diagnostic.tool)?;
    nonempty("message", &diagnostic.message)?;
    if let Some(path) = diagnostic.path.as_ref() {
        check_path(path)?;
    } else if diagnostic.range.is_some() {
        return Err(OutputError::RangeWithoutPath);
    }
    if let Some((start, end)) = diagnostic.range
        && start > end
    {
        return Err(OutputError::InvertedRange);
    }
    for item in &diagnostic.related {
        nonempty("related role", &item.role)?;
        if let Some(path) = item.path.as_ref() {
            check_path(path)?;
        } else if item.range.is_some() {
            return Err(OutputError::RangeWithoutPath);
        }
        if item.range.is_some_and(|(start, end)| start > end) {
            return Err(OutputError::InvertedRange);
        }
    }
    for origin in &diagnostic.origins {
        nonempty("origin producer", &origin.producer)?;
        nonempty("origin target", &origin.target)?;
    }
    if let Some(package) = diagnostic.package.as_ref() {
        nonempty("package name", &package.name)?;
        nonempty("package version", &package.version)?;
        for fixed in package.fixed.iter().flatten() {
            nonempty("package fixed", fixed)?;
        }
        if let Some(license) = package.license.as_ref() {
            nonempty("package license", license)?;
        }
    }
    if diagnostic.resolution.is_some() {
        return Err(OutputError::UnexpectedResolution);
    }
    Ok(())
}

const fn location(
    path: Option<&String>,
    range: Option<(u64, u64)>,
    span: Option<Span>,
) -> &'static str {
    match (path, range, span) {
        (None, _, _) => "unknown",
        (Some(_), None, _) => "file",
        (Some(_), Some(_), None) => "bytes",
        (Some(_), Some(_), Some(_)) => "lines",
    }
}

fn range_value(range: (u64, u64), span: Option<Span>) -> Value {
    let (start, end) = range;
    match span {
        Some((first, last)) => json!({
            "start_byte": start,
            "end_byte": end,
            "start_line": first.line,
            "start_column": first.column,
            "end_line": last.line,
            "end_column": last.column,
        }),
        None => json!({"start_byte": start, "end_byte": end}),
    }
}

#[must_use]
#[inline]
pub fn finding_value(record: &FindingRecord) -> Value {
    let diagnostic = &record.diagnostic;
    let mut map = base("diagnostic");
    let _unused1 = map.insert(
        "severity".to_owned(),
        Value::String(diagnostic.severity.name().to_owned()),
    );
    let _unused2 = map.insert("tool".to_owned(), Value::String(diagnostic.tool.clone()));
    let _unused3 = map.insert(
        "message".to_owned(),
        Value::String(diagnostic.message.clone()),
    );
    if let Some(rule) = diagnostic.rule.as_ref() {
        let _unused4 = map.insert("rule".to_owned(), Value::String(rule.clone()));
    }
    let span = diagnostic.range.and(record.span);
    let _unused5 = map.insert(
        "location".to_owned(),
        Value::String(location(diagnostic.path.as_ref(), diagnostic.range, span).to_owned()),
    );
    if let Some(path) = diagnostic.path.as_ref() {
        let _unused6 = map.insert("path".to_owned(), Value::String(path.clone()));
    }
    if let Some(range) = diagnostic.range {
        let _unused7 = map.insert("range".to_owned(), range_value(range, span));
    }
    if let Some(package) = diagnostic.package.as_ref() {
        let _unused8 = map.insert("package".to_owned(), package_value(package));
    }
    let _unused9 = map.insert(
        "snapshot".to_owned(),
        Value::String(
            match diagnostic.snapshot {
                Snapshot::Initial => "initial",
                Snapshot::Terminal => "terminal",
            }
            .to_owned(),
        ),
    );
    let _unused10 = map.insert("fixable".to_owned(), Value::Bool(diagnostic.fixable));
    if let Some(reason) = diagnostic.unfixable_reason.as_ref() {
        let _unused11 = map.insert("unfixable_reason".to_owned(), Value::String(reason.clone()));
    }
    if let Some(resolution) = diagnostic.resolution {
        let _unused12 = map.insert(
            "resolution".to_owned(),
            Value::String(resolution.name().to_owned()),
        );
    }
    let _unused13 = map.insert("count".to_owned(), Value::from(record.count));
    if !diagnostic.origins.is_empty() {
        let _unused14 = map.insert(
            "origins".to_owned(),
            Value::Array(
                diagnostic
                    .origins
                    .iter()
                    .map(|origin| {
                        json!({
                            "producer": origin.producer,
                            "target": origin.target,
                            "configuration": origin.configuration.as_deref().unwrap_or("unknown"),
                        })
                    })
                    .collect(),
            ),
        );
    }
    if !diagnostic.related.is_empty() {
        let _unused15 = map.insert(
            "related".to_owned(),
            Value::Array(
                diagnostic
                    .related
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        related_value(item, record.related_spans.get(index).copied().flatten())
                    })
                    .collect(),
            ),
        );
    }
    Value::Object(map)
}

fn package_value(package: &PackageRef) -> Value {
    let mut map = serde_json::Map::new();
    let _unused16 = map.insert("name".to_owned(), Value::String(package.name.clone()));
    let _unused17 = map.insert("version".to_owned(), Value::String(package.version.clone()));
    if let Some(fixed) = package.fixed.as_ref() {
        let _unused18 = map.insert(
            "fixed".to_owned(),
            Value::Array(
                fixed
                    .iter()
                    .map(|value| Value::String(value.clone()))
                    .collect(),
            ),
        );
    }
    if let Some(license) = package.license.as_ref() {
        let _unused19 = map.insert("license".to_owned(), Value::String(license.clone()));
    }
    Value::Object(map)
}

fn related_value(item: &RelatedEvent, span: Option<Span>) -> Value {
    let item_span = item.range.and(span);
    let mut map = serde_json::Map::new();
    let _unused20 = map.insert("role".to_owned(), Value::String(item.role.clone()));
    let _unused21 = map.insert("message".to_owned(), Value::String(item.message.clone()));
    let _unused22 = map.insert(
        "location".to_owned(),
        Value::String(location(item.path.as_ref(), item.range, item_span).to_owned()),
    );
    if let Some(path) = item.path.as_ref() {
        let _unused23 = map.insert("path".to_owned(), Value::String(path.clone()));
    }
    if let Some(range) = item.range {
        let _unused24 = map.insert("range".to_owned(), range_value(range, item_span));
    }
    if let Some(replacement) = item.replacement.as_ref() {
        let _unused25 = map.insert("replacement".to_owned(), Value::String(replacement.clone()));
    }
    if let Some(applicability) = item.applicability.as_ref() {
        let _unused26 = map.insert(
            "applicability".to_owned(),
            Value::String(applicability.clone()),
        );
    }
    Value::Object(map)
}

#[inline]
pub fn sort_diagnostics(diagnostics: &mut [DiagnosticEvent]) {
    diagnostics.sort_by(|left, right| {
        left.snapshot
            .cmp(&right.snapshot)
            .then_with(|| left.path.is_none().cmp(&right.path.is_none()))
            .then_with(|| left.path.cmp(&right.path))
            .then_with(|| left.range.is_none().cmp(&right.range.is_none()))
            .then_with(|| {
                left.range
                    .map(|item| item.0)
                    .cmp(&right.range.map(|item| item.0))
            })
            .then_with(|| {
                left.range
                    .map(|item| item.1)
                    .cmp(&right.range.map(|item| item.1))
            })
            .then_with(|| left.severity.rank().cmp(&right.severity.rank()))
            .then_with(|| left.tool.cmp(&right.tool))
            .then_with(|| left.rule.is_none().cmp(&right.rule.is_none()))
            .then_with(|| left.rule.cmp(&right.rule))
            .then_with(|| left.message.cmp(&right.message))
            .then_with(|| left.origins.cmp(&right.origins))
            .then_with(|| left.fixable.cmp(&right.fixable))
            .then_with(|| left.unfixable_reason.cmp(&right.unfixable_reason))
            .then_with(|| left.resolution.cmp(&right.resolution))
            .then_with(|| package_key(left).cmp(&package_key(right)))
            .then_with(|| related_key(left).cmp(&related_key(right)))
    });
}

fn package_key(event: &DiagnosticEvent) -> PackageKey<'_> {
    event.package.as_ref().map(|item| {
        (
            item.name.as_str(),
            item.version.as_str(),
            &item.fixed,
            &item.license,
        )
    })
}

fn related_key(event: &DiagnosticEvent) -> Vec<RelatedKey<'_>> {
    event
        .related
        .iter()
        .map(|item| {
            (
                item.role.as_str(),
                item.message.as_str(),
                &item.path,
                &item.range,
                &item.replacement,
                &item.applicability,
            )
        })
        .collect()
}

#[inline]
pub fn notice_event(notice: &NoticeEvent) -> Result<Value, OutputError> {
    check_notice(notice)?;
    Ok(notice_value(notice))
}

#[inline]
pub fn skipped_event(
    notice: &NoticeEvent,
    targets: &[SkippedTarget],
) -> Result<Value, OutputError> {
    check_notice(notice)?;
    let mut map = notice_map(notice);
    let _unused36 = map.insert(
        "targets".to_owned(),
        targets.iter().map(SkippedTarget::value).collect(),
    );
    Ok(Value::Object(map))
}

fn check_notice(notice: &NoticeEvent) -> Result<(), OutputError> {
    if notice.severity != "info" && notice.severity != "warning" {
        return Err(OutputError::BadSeverity {
            value: notice.severity.clone(),
        });
    }
    nonempty("message", &notice.message)?;
    if notice.code == NoticeCode::IgnoredImport {
        let path = notice
            .path
            .as_ref()
            .ok_or(OutputError::EmptyField { field: "path" })?;
        check_path(path)?;
        nonempty("language", notice.language.as_deref().unwrap_or(""))?;
        nonempty("import", notice.import.as_deref().unwrap_or(""))?;
        if let Some(related) = notice.related_command.as_ref() {
            return Err(OutputError::BadValue {
                field: "ignored_import related_command",
                value: related.clone(),
            });
        }
        if let Some(scope) = notice.scope.as_ref() {
            return Err(OutputError::BadValue {
                field: "ignored_import scope",
                value: scope.join(" "),
            });
        }
    }
    Ok(())
}

#[must_use]
#[inline]
pub fn notice_value(notice: &NoticeEvent) -> Value {
    Value::Object(notice_map(notice))
}

fn notice_map(notice: &NoticeEvent) -> serde_json::Map<String, Value> {
    let mut map = base("notice");
    let _unused27 = map.insert(
        "severity".to_owned(),
        Value::String(notice.severity.clone()),
    );
    let _unused28 = map.insert("code".to_owned(), Value::from(notice.code.name()));
    let _unused29 = map.insert("message".to_owned(), Value::String(notice.message.clone()));
    if let Some(related) = notice.related_command.as_ref() {
        let _unused30 = map.insert("related_command".to_owned(), Value::String(related.clone()));
    }
    if let Some(scope) = notice.scope.as_ref() {
        let _unused31 = map.insert(
            "scope".to_owned(),
            Value::Array(
                scope
                    .iter()
                    .map(|item| Value::String(item.clone()))
                    .collect(),
            ),
        );
    }
    if let Some(path) = notice.path.as_ref() {
        let _unused32 = map.insert("path".to_owned(), Value::String(path.clone()));
    }
    if let Some(language) = notice.language.as_ref() {
        let _unused33 = map.insert("language".to_owned(), Value::String(language.clone()));
    }
    if let Some(import) = notice.import.as_ref() {
        let _unused34 = map.insert("import".to_owned(), Value::String(import.clone()));
    }
    if let Some(labels) = notice.labels.as_ref() {
        let _unused35 = map.insert(
            "labels".to_owned(),
            Value::Array(
                labels
                    .iter()
                    .map(|label| Value::String(label.clone()))
                    .collect(),
            ),
        );
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding() -> DiagnosticEvent {
        DiagnosticEvent {
            fixable: true,
            path: Some("src/app.py".to_owned()),
            range: Some((18, 24)),
            rule: Some("F401".to_owned()),
            snapshot: Snapshot::Initial,
            ..DiagnosticEvent::new(Severity::Warning, "ruff", "Imported but unused")
        }
    }

    #[test]
    fn diagnostic_event_rejects_any_resolution() {
        let _unused35 = diagnostic_event(&finding()).expect("check initial");
        let mut initial = finding();
        initial.resolution = Some(Resolution::Fixed);
        assert_eq!(
            diagnostic_event(&initial).expect_err("initial resolution"),
            OutputError::UnexpectedResolution
        );
        let mut terminal = finding();
        terminal.snapshot = Snapshot::Terminal;
        terminal.fixable = false;
        let _unused36 = diagnostic_event(&terminal).expect("terminal");
        terminal.resolution = Some(Resolution::Fixed);
        assert_eq!(
            diagnostic_event(&terminal).expect_err("terminal resolution"),
            OutputError::UnexpectedResolution
        );
        let mut ranged = finding();
        ranged.path = None;
        assert_eq!(
            diagnostic_event(&ranged).expect_err("range without path"),
            OutputError::RangeWithoutPath
        );
    }

    #[test]
    fn related_range_needs_a_path_and_package_fixed_is_nonempty() {
        let mut event = finding();
        event.related = vec![RelatedEvent {
            applicability: None,
            message: "m".to_owned(),
            path: None,
            range: Some((1, 2)),
            replacement: None,
            role: "label".to_owned(),
        }];
        assert_eq!(
            diagnostic_event(&event).expect_err("related range without path"),
            OutputError::RangeWithoutPath
        );
        let mut package_event = finding();
        package_event.package = Some(package(Some(vec![String::new()]), None));
        assert_eq!(
            diagnostic_event(&package_event).expect_err("empty fixed"),
            OutputError::EmptyField {
                field: "package fixed"
            }
        );
    }

    #[test]
    fn new_builds_a_valid_terminal_diagnostic() {
        let event = DiagnosticEvent::new(Severity::Error, "vuln", "m");
        assert_eq!(event.snapshot, Snapshot::Terminal);
        let _unused37 = diagnostic_event(&event).expect("terminal");
    }

    fn package(fixed: Option<Vec<String>>, license: Option<&str>) -> PackageRef {
        PackageRef {
            fixed,
            license: license.map(str::to_owned),
            name: "left-pad".to_owned(),
            version: "1.0.0".to_owned(),
        }
    }

    #[test]
    fn package_is_absent_unless_set() {
        let event = diagnostic_event(&finding()).expect("no package");
        assert!(event.get("package").is_none());
    }

    #[test]
    fn package_keeps_an_empty_fixed_list() {
        let event = diagnostic_event(&DiagnosticEvent {
            package: Some(package(Some(Vec::new()), None)),
            ..DiagnosticEvent::new(Severity::Error, "vuln", "m")
        })
        .expect("vuln package");
        assert_eq!(
            event["package"],
            serde_json::json!({"name": "left-pad", "version": "1.0.0", "fixed": []})
        );
        let fixed = finding_value(&FindingRecord::single(DiagnosticEvent {
            package: Some(package(Some(vec!["1.0.1".to_owned()]), None)),
            ..DiagnosticEvent::new(Severity::Error, "vuln", "m")
        }));
        assert_eq!(fixed["package"]["fixed"], serde_json::json!(["1.0.1"]));
    }

    #[test]
    fn package_carries_a_license() {
        let event = diagnostic_event(&DiagnosticEvent {
            package: Some(package(None, Some("MIT"))),
            ..DiagnosticEvent::new(Severity::Error, "license", "m")
        })
        .expect("license package");
        assert_eq!(
            event["package"],
            serde_json::json!({"name": "left-pad", "version": "1.0.0", "license": "MIT"})
        );
    }

    #[test]
    fn package_rejects_empty_identity() {
        for (name, version, field) in [
            ("", "1.0.0", "package name"),
            ("left-pad", "", "package version"),
        ] {
            let event = DiagnosticEvent {
                package: Some(PackageRef {
                    name: name.to_owned(),
                    version: version.to_owned(),
                    ..package(None, None)
                }),
                ..DiagnosticEvent::new(Severity::Error, "vuln", "m")
            };
            assert_eq!(
                diagnostic_event(&event).expect_err("empty identity"),
                OutputError::EmptyField { field }
            );
        }
    }

    #[test]
    fn diagnostics_that_differ_only_in_package_sort_the_same_either_way() {
        let make = |version: &str| DiagnosticEvent {
            package: Some(PackageRef {
                fixed: None,
                license: None,
                name: "left-pad".to_owned(),
                version: version.to_owned(),
            }),
            ..DiagnosticEvent::new(Severity::Error, "audit", "vulnerable")
        };
        let mut forward = vec![make("1.0.0"), make("2.0.0")];
        let mut reversed = vec![make("2.0.0"), make("1.0.0")];
        sort_diagnostics(&mut forward);
        sort_diagnostics(&mut reversed);
        assert_eq!(forward, reversed);
    }

    #[test]
    fn diagnostics_that_differ_only_in_fix_state_or_related_sort_the_same_either_way() {
        let fixable = DiagnosticEvent {
            fixable: true,
            ..DiagnosticEvent::new(Severity::Warning, "lint", "m")
        };
        let plain = DiagnosticEvent::new(Severity::Warning, "lint", "m");
        let related = DiagnosticEvent {
            related: vec![RelatedEvent {
                applicability: None,
                message: "n".to_owned(),
                path: None,
                range: None,
                replacement: None,
                role: "note".to_owned(),
            }],
            ..DiagnosticEvent::new(Severity::Warning, "lint", "m")
        };
        let mut forward = vec![fixable.clone(), plain.clone(), related.clone()];
        let mut reversed = vec![related, plain, fixable];
        sort_diagnostics(&mut forward);
        sort_diagnostics(&mut reversed);
        assert_eq!(forward, reversed);
    }

    #[test]
    fn diagnostics_sort_deterministically() {
        let mut events = vec![
            DiagnosticEvent::new(Severity::Error, "b", "m"),
            DiagnosticEvent {
                path: Some("z.py".to_owned()),
                snapshot: Snapshot::Initial,
                ..DiagnosticEvent::new(Severity::Info, "a", "m")
            },
            DiagnosticEvent {
                path: Some("a.py".to_owned()),
                range: Some((5, 9)),
                snapshot: Snapshot::Initial,
                ..DiagnosticEvent::new(Severity::Warning, "a", "m")
            },
        ];
        sort_diagnostics(&mut events);
        let paths: Vec<Option<&str>> = events.iter().map(|item| item.path.as_deref()).collect();
        assert_eq!(paths, vec![Some("a.py"), Some("z.py"), None]);
        assert_eq!(events[2].snapshot, Snapshot::Terminal);
    }

    #[test]
    fn ignored_import_notice_shape() {
        let notice = NoticeEvent {
            code: NoticeCode::IgnoredImport,
            import: Some("optional_runtime_module".to_owned()),
            labels: None,
            language: Some("python".to_owned()),
            message: "ignored".to_owned(),
            path: Some("src/plugin.py".to_owned()),
            related_command: None,
            scope: None,
            severity: "warning".to_owned(),
        };
        let event = notice_event(&notice).expect("notice");
        assert!(event.get("scope").is_none());
        assert_eq!(
            event["import"],
            Value::String("optional_runtime_module".to_owned())
        );
        let mut bad = notice;
        bad.language = None;
        let _error1 = notice_event(&bad).expect_err("expected an error");
    }

    #[test]
    fn diagnostic_events_carry_every_field() {
        let event = diagnostic_event(&finding()).expect("check initial");
        assert_eq!(event["severity"], Value::from("warning"));
        assert_eq!(event["tool"], Value::from("ruff"));
        assert_eq!(event["message"], Value::from("Imported but unused"));
        assert_eq!(event["rule"], Value::from("F401"));
        assert_eq!(event["path"], Value::from("src/app.py"));
        assert_eq!(event["range"]["start_byte"], Value::from(18u64));
        assert_eq!(event["range"]["end_byte"], Value::from(24u64));
        assert_eq!(event["snapshot"], Value::from("initial"));
        assert_eq!(event["fixable"], Value::from(true));
        assert!(event.get("resolution").is_none());
    }

    #[test]
    fn diagnostic_events_render_resolution() {
        let mut resolved = finding();
        resolved.resolution = Some(Resolution::Remaining);
        let event = finding_value(&FindingRecord::single(resolved));
        assert_eq!(
            event["resolution"],
            Value::from("remaining"),
            "an unset resolution must still be rendered when the producer set one"
        );
        assert_eq!(event["tool"], Value::from("ruff"));
        assert_eq!(event["range"]["end_byte"], Value::from(24u64));
        let initial = finding_value(&FindingRecord::single(finding()));
        assert!(initial.get("resolution").is_none());
        assert_eq!(initial["snapshot"], Value::from("initial"));
        assert_eq!(initial["rule"], Value::from("F401"));
    }

    #[test]
    fn notice_events_carry_every_field() {
        let notice = NoticeEvent {
            code: NoticeCode::IgnoredImport,
            import: Some("optional_runtime_module".to_owned()),
            labels: None,
            language: Some("python".to_owned()),
            message: "ignored".to_owned(),
            path: Some("src/plugin.py".to_owned()),
            related_command: None,
            scope: None,
            severity: "warning".to_owned(),
        };
        let event = notice_value(&notice);
        assert_eq!(event, notice_event(&notice).expect("ignored import"));
        assert_eq!(event["severity"], Value::from("warning"));
        assert_eq!(event["code"], Value::from("ignored_import"));
        assert_eq!(event["message"], Value::from("ignored"));
        assert_eq!(event["path"], Value::from("src/plugin.py"));
        assert_eq!(event["language"], Value::from("python"));
        assert!(event.get("scope").is_none());

        let plain = NoticeEvent {
            code: NoticeCode::ToolSkipped,
            import: None,
            labels: None,
            language: None,
            message: "m".to_owned(),
            path: None,
            related_command: Some("lint".to_owned()),
            scope: Some(vec!["//src/...".to_owned()]),
            severity: "info".to_owned(),
        };
        let plain_event = notice_value(&plain);
        assert_eq!(plain_event, notice_event(&plain).expect("plain"));
        assert_eq!(plain_event["related_command"], Value::from("lint"));
        assert_eq!(plain_event["scope"][0], Value::from("//src/..."));
        assert!(plain_event.get("path").is_none());
    }

    #[test]
    fn notice_constructors_match_the_literal() {
        for (severity, notice) in [
            ("info", NoticeEvent::info(NoticeCode::ToolSkipped, "m")),
            (
                "warning",
                NoticeEvent::warning(NoticeCode::ToolSkipped, "m"),
            ),
        ] {
            let literal = NoticeEvent {
                code: NoticeCode::ToolSkipped,
                import: None,
                labels: None,
                language: None,
                message: "m".to_owned(),
                path: None,
                related_command: None,
                scope: None,
                severity: severity.to_owned(),
            };
            assert_eq!(notice, literal);
            assert_eq!(
                notice_event(&notice).expect("constructed notice"),
                notice_value(&literal)
            );
        }
    }

    #[test]
    fn inverted_range_fails() {
        let mut bad = finding();
        bad.range = Some((24, 18));
        assert_eq!(
            diagnostic_event(&bad).expect_err("inverted range"),
            OutputError::InvertedRange
        );
    }

    #[test]
    fn pathless_rangeless_diagnostic_renders() {
        let mut tool_level = finding();
        tool_level.path = None;
        tool_level.range = None;
        tool_level.snapshot = Snapshot::Terminal;
        let event = diagnostic_event(&tool_level).expect("tool-level");
        assert_eq!(event["snapshot"], Value::String("terminal".to_owned()));
        assert!(event.get("path").is_none());
        assert!(event.get("range").is_none());
    }

    #[test]
    fn resolutions_render_by_name() {
        for (resolution, name) in [
            (Resolution::Fixed, "fixed"),
            (Resolution::Remaining, "remaining"),
            (Resolution::NotApplied, "not_applied"),
        ] {
            let mut resolved = finding();
            resolved.resolution = Some(resolution);
            let event = finding_value(&FindingRecord::single(resolved));
            assert_eq!(event["resolution"], Value::String(name.to_owned()));
        }
    }

    #[test]
    fn notice_level_and_scope_rules() {
        let mut bad_level = NoticeEvent {
            code: NoticeCode::ToolSkipped,
            import: None,
            labels: None,
            language: None,
            message: "m".to_owned(),
            path: None,
            related_command: None,
            scope: None,
            severity: "debug".to_owned(),
        };
        let _error2 = notice_event(&bad_level).expect_err("expected an error");
        bad_level.severity = "info".to_owned();
        let event = notice_event(&bad_level).expect("plain notice");
        assert_eq!(event["severity"], Value::String("info".to_owned()));
        let mut scoped = bad_level;
        scoped.related_command = Some("lint".to_owned());
        scoped.scope = Some(vec!["//src/...".to_owned()]);
        let scoped_event = notice_event(&scoped).expect("scoped notice");
        assert_eq!(
            scoped_event["related_command"],
            Value::String("lint".to_owned())
        );
        assert_eq!(
            scoped_event["scope"][0],
            Value::String("//src/...".to_owned())
        );
        let mut import = NoticeEvent {
            code: NoticeCode::IgnoredImport,
            import: Some("mod".to_owned()),
            labels: None,
            language: Some("python".to_owned()),
            message: "ignored".to_owned(),
            path: Some("src/plugin.py".to_owned()),
            related_command: Some("lint".to_owned()),
            scope: None,
            severity: "warning".to_owned(),
        };
        assert_eq!(
            notice_event(&import).expect_err("scoped import"),
            OutputError::BadValue {
                field: "ignored_import related_command",
                value: "lint".to_owned(),
            }
        );
        import.related_command = None;
        import.scope = Some(vec!["//src/...".to_owned(), "//lib/...".to_owned()]);
        assert_eq!(
            notice_event(&import).expect_err("scoped import"),
            OutputError::BadValue {
                field: "ignored_import scope",
                value: "//src/... //lib/...".to_owned(),
            }
        );
    }

    #[test]
    fn a_notice_with_an_unknown_severity_names_the_value() {
        let mut notice = NoticeEvent::info(NoticeCode::ToolSkipped, "m");
        for severity in ["error", "debug", ""] {
            notice.severity = severity.to_owned();
            assert_eq!(
                notice_event(&notice).expect_err("unknown severity"),
                OutputError::BadSeverity {
                    value: severity.to_owned()
                }
            );
        }
    }

    #[test]
    fn diagnostics_that_differ_only_in_resolution_sort_the_same_either_way() {
        let make = |resolution| DiagnosticEvent {
            resolution,
            ..DiagnosticEvent::new(Severity::Warning, "lint", "m")
        };
        let all = [
            None,
            Some(Resolution::Fixed),
            Some(Resolution::Remaining),
            Some(Resolution::NotApplied),
        ];
        let mut forward: Vec<DiagnosticEvent> = all.iter().copied().map(make).collect();
        let mut reversed: Vec<DiagnosticEvent> = all.iter().rev().copied().map(make).collect();
        sort_diagnostics(&mut forward);
        sort_diagnostics(&mut reversed);
        assert_eq!(forward, reversed);
    }

    #[test]
    fn resolutions_keep_their_declared_order() {
        assert!(Resolution::Fixed < Resolution::Remaining);
        assert!(Resolution::Remaining < Resolution::NotApplied);
    }

    #[test]
    fn related_context_serializes_in_order() {
        let mut event = finding();
        event.related = vec![
            RelatedEvent {
                applicability: None,
                message: "expected `i32`".to_owned(),
                path: Some("src/b.rs".to_owned()),
                range: Some((1, 4)),
                replacement: None,
                role: "label".to_owned(),
            },
            RelatedEvent {
                applicability: Some("MaybeIncorrect".to_owned()),
                message: "try".to_owned(),
                path: None,
                range: None,
                replacement: Some("1".to_owned()),
                role: "help".to_owned(),
            },
        ];
        let value = diagnostic_event(&event).expect("event");
        let related = value["related"].as_array().expect("related");
        assert_eq!(related.len(), 2);
        assert_eq!(related[0]["role"], Value::from("label"));
        assert_eq!(related[0]["range"]["end_byte"], Value::from(4u64));
        assert_eq!(related[1]["applicability"], Value::from("MaybeIncorrect"));
        assert!(related[1].get("path").is_none());
        event.related[0].range = Some((4, 1));
        assert_eq!(
            diagnostic_event(&event).expect_err("inverted"),
            OutputError::InvertedRange
        );
        let plain = diagnostic_event(&finding()).expect("plain");
        assert!(plain.get("related").is_none());
    }

    const fn at(line: u64, column: u64) -> Position {
        Position { column, line }
    }

    #[test]
    fn locations_say_what_was_verified() {
        let bytes = finding_value(&FindingRecord::single(finding()));
        assert_eq!(bytes["location"], Value::from("bytes"));
        assert_eq!(bytes["count"], Value::from(1u64));
        assert!(bytes["range"].get("start_line").is_none());
        assert!(bytes.get("origins").is_none());
        let mut file = finding();
        file.range = None;
        assert_eq!(
            finding_value(&FindingRecord::single(file.clone()))["location"],
            Value::from("file")
        );
        let mut unknown = finding();
        unknown.path = None;
        unknown.range = None;
        assert_eq!(
            finding_value(&FindingRecord::single(unknown))["location"],
            Value::from("unknown")
        );
        let mut record = FindingRecord::single(finding());
        record.span = Some((at(2, 1), at(2, 7)));
        let lines = finding_value(&record);
        assert_eq!(lines["location"], Value::from("lines"));
        assert_eq!(
            lines["range"],
            serde_json::json!({
                "start_byte": 18u64,
                "end_byte": 24u64,
                "start_line": 2u64,
                "start_column": 1u64,
                "end_line": 2u64,
                "end_column": 7u64,
            })
        );
        let mut stray = FindingRecord::single(file);
        stray.span = Some((at(1, 1), at(1, 1)));
        assert_eq!(finding_value(&stray)["location"], Value::from("file"));
    }

    #[test]
    fn folded_findings_keep_every_origin_and_mark() {
        let mut diagnostic = finding();
        diagnostic.origins = vec![
            Origin {
                producer: "//src:a".to_owned(),
                target: "//src:a".to_owned(),
                configuration: Some("k8-fastbuild".to_owned()),
            },
            Origin {
                producer: "//src:b".to_owned(),
                target: "//src:b".to_owned(),
                configuration: None,
            },
        ];
        let _unused38 = diagnostic_event(&diagnostic).expect("origins validate");
        let record = FindingRecord {
            count: 2,
            ..FindingRecord::single(diagnostic.clone())
        };
        let event = finding_value(&record);
        assert_eq!(event["count"], Value::from(2u64));
        assert_eq!(event["origins"][0]["producer"], Value::from("//src:a"));
        assert_eq!(
            event["origins"][0]["configuration"],
            Value::from("k8-fastbuild")
        );
        assert_eq!(event["origins"][1]["target"], Value::from("//src:b"));
        assert_eq!(event["origins"][1]["configuration"], Value::from("unknown"));
        diagnostic.origins[0].producer = String::new();
        let _error3 = diagnostic_event(&diagnostic).expect_err("expected an error");
    }

    #[test]
    fn related_locations_carry_lines_when_verified() {
        let mut diagnostic = finding();
        diagnostic.related = vec![
            RelatedEvent {
                applicability: None,
                message: "here".to_owned(),
                path: Some("src/b.rs".to_owned()),
                range: Some((1, 4)),
                replacement: None,
                role: "label".to_owned(),
            },
            RelatedEvent {
                applicability: None,
                message: "plain".to_owned(),
                path: None,
                range: None,
                replacement: None,
                role: "note".to_owned(),
            },
        ];
        let mut record = FindingRecord::single(diagnostic);
        record.related_spans = vec![Some((at(1, 2), at(1, 5))), None];
        let event = finding_value(&record);
        assert_eq!(event["related"][0]["location"], Value::from("lines"));
        assert_eq!(
            event["related"][0]["range"]["end_column"],
            Value::from(5u64)
        );
        assert_eq!(event["related"][1]["location"], Value::from("unknown"));
        record.related_spans.clear();
        let cleared = finding_value(&record);
        assert_eq!(cleared["related"][0]["location"], Value::from("bytes"));
    }
}
