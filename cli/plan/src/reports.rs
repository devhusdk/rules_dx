mod identity;
/// The junit module.
pub mod junit;
mod junit_parse;
mod junit_render;
mod junit_types;
/// The lcov module.
pub mod lcov;
/// The planning module.
pub mod planning;
/// The sarif module.
pub mod sarif;

pub use identity::finding_identity;
pub use junit::{JunitCase, JunitMessage, junit_infrastructure_case, parse_test_xml, render_junit};
pub use lcov::validate_lcov;
pub use planning::{
    Destination, PlannedReport, StandardFormat, format_names, plan_reports, resolve_destination,
};
pub use sarif::{render_sarif, render_sarif_with_failures};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
/// The report error enum.
#[non_exhaustive]
pub enum ReportError {
    #[error("byte offset {offset} is not a character boundary in {path:?}")]
    /// The bad offset variant.
    BadOffset {
        /// The path.
        path: String,
        /// The offset.
        offset: u64,
    },
    #[error(
        "conflicting reports {first:?} and {second:?} resolve to the same file {destination:?}: use distinct destinations"
    )]
    /// The conflicting reports variant.
    ConflictingReports {
        /// The first.
        first: String,
        /// The second.
        second: String,
        /// The destination.
        destination: String,
    },
    #[error("duplicate report {format:?} for destination {destination:?}")]
    /// The duplicate report variant.
    DuplicateReport {
        /// The format.
        format: String,
        /// The destination.
        destination: String,
    },
    #[error("{0}")]
    /// The fingerprint variant.
    Fingerprint(
        /// The fingerprint value.
        #[from]
        dx_fingerprint::FingerprintError,
    ),
    #[error("invalid finding for SARIF export: {detail}")]
    /// The invalid finding variant.
    InvalidFinding {
        /// The detail.
        detail: &'static str,
    },
    #[error("invalid Bazel test XML artifact: {detail}")]
    /// The invalid junit variant.
    InvalidJunit {
        /// The detail.
        detail: String,
    },
    #[error("invalid Bazel combined LCOV tracefile: {detail}")]
    /// The invalid lcov variant.
    InvalidLcov {
        /// The detail.
        detail: String,
    },
    #[error("a byte range starts after its end")]
    /// The inverted range variant.
    InvertedRange,
    #[error("junit report serialization failed: {detail}")]
    /// The junit render variant.
    JunitRender {
        /// The detail.
        detail: String,
    },
    #[error("missing source snapshot for ranged finding in {path:?}")]
    /// The missing snapshot variant.
    MissingSnapshot {
        /// The path.
        path: String,
    },
    #[error("more than one standard report targets stdout")]
    /// The multiple stdout reports variant.
    MultipleStdoutReports,
    #[error("a byte range without a path cannot be located")]
    /// The range without path variant.
    RangeWithoutPath,
    #[error(
        "a stdout report conflicts with --output {mode}: use --output text or a file destination"
    )]
    /// The stdout report conflicts mode variant.
    StdoutReportConflictsMode {
        /// The mode.
        mode: &'static str,
    },
    #[error("unexpected output conflict: {detail}")]
    /// The unexpected output conflict variant.
    UnexpectedOutputConflict {
        /// The detail.
        detail: String,
    },
    #[error("finding references unknown tool {tool:?}")]
    /// The unknown tool variant.
    UnknownTool {
        /// The tool.
        tool: String,
    },
    #[error(
        "{msg}",
        msg = unsupported_format_message(command, format, supported)
    )]
    /// The unsupported format variant.
    UnsupportedFormat {
        /// The command.
        command: &'static str,
        /// The format.
        format: String,
        /// The supported.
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
