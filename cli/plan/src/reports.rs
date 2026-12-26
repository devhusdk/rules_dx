mod identity;
pub mod junit;
mod junit_parse;
mod junit_render;
mod junit_types;
pub mod lcov;
pub mod planning;
pub mod sarif;

pub use identity::finding_identity;
pub use junit::{JunitCase, JunitMessage, junit_infrastructure_case, parse_test_xml, render_junit};
pub use lcov::validate_lcov;
pub use planning::{
    Destination, PlannedReport, StandardFormat, format_names, plan_reports, resolve_destination,
};
pub use sarif::{render_sarif, render_sarif_with_failures, render_sarif_with_notes};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ReportError {
    #[error("byte offset {offset} is not a character boundary in {path:?}")]
    BadOffset { path: String, offset: u64 },
    #[error(
        "conflicting reports {first} and {second} resolve to the same file {destination}: use distinct destinations"
    )]
    ConflictingReports {
        first: String,
        second: String,
        destination: String,
    },
    #[error("duplicate report {format} for destination {destination}")]
    DuplicateReport { format: String, destination: String },
    #[error("{0}")]
    Fingerprint(#[from] dx_fingerprint::FingerprintError),
    #[error("invalid finding for SARIF export: {detail}")]
    InvalidFinding { detail: &'static str },
    #[error("invalid Bazel test XML artifact: {detail}")]
    InvalidJunit { detail: String },
    #[error("invalid Bazel combined LCOV tracefile: {detail}")]
    InvalidLcov { detail: String },
    #[error("a byte range starts after its end")]
    InvertedRange,
    #[error("junit report serialization failed: {detail}")]
    JunitRender { detail: String },
    #[error("missing source snapshot for ranged finding in {path:?}")]
    MissingSnapshot { path: String },
    #[error("{path} is not UTF-8 (invalid byte at offset {offset})")]
    NonUtf8Snapshot { path: String, offset: usize },
    #[error("more than one standard report targets stdout")]
    MultipleStdoutReports,
    #[error("a byte range without a path cannot be located")]
    RangeWithoutPath,
    #[error("{path} changed after the tools read it")]
    StaleSnapshot { path: String },
    #[error(
        "a stdout report conflicts with --output {mode}: use --output text or a file destination"
    )]
    StdoutReportConflictsMode { mode: &'static str },
    #[error("unexpected output conflict: {detail}")]
    UnexpectedOutputConflict { detail: String },
    #[error("finding references unknown tool {tool:?}")]
    UnknownTool { tool: String },
    #[error("cannot read {path}: {reason}")]
    UnreadableSnapshot { path: String, reason: String },
    #[error(
        "{msg}",
        msg = unsupported_format_message(command, format, supported)
    )]
    UnsupportedFormat {
        command: &'static str,
        format: String,
        supported: Vec<&'static str>,
    },
}

fn unsupported_format_message(command: &str, format: &str, supported: &[&str]) -> String {
    if supported.is_empty() {
        format!("unsupported report format {format:?} for {command}: no standard report exists")
    } else {
        format!(
            "unsupported report format {format:?} for {command}: want {}",
            supported.join("|")
        )
    }
}
