//! Lcov crate.

extern crate alloc;

// LCOV_EXCL_START - reason: re-export only, issue: 1055

/// The accounting module.
pub mod accounting;
/// The changed module.
pub mod changed;
mod clover;
mod cobertura;
/// The ignores module.
pub mod ignores;
mod keep;
mod lang;
/// The parse module.
pub mod parse;
mod sancov;
/// The to lcov module.
pub mod to_lcov;
mod xml;

pub use accounting::{
    CellAccount, Disposition, SOURCES_ASPECT, SOURCES_OUTPUT_GROUP, SourceManifest, SourceRow,
    account, orphan_candidates, parse_source_manifest,
};
pub use changed::{
    AddedLines, ChangedAccount, ChangedLine, ChangedResult, all_lines, changed_account,
    parse_added_lines,
};
pub use clover::clover_to_lcov;
pub use cobertura::cobertura_to_lcov;
pub use ignores::{Ignores, find_ignores, is_ignored};
pub use keep::keep_sources;
pub use lang::is_covered_language;
pub use parse::{FileHits, merge_lcov_reports, parse_lcov, validate_lcov_report};
pub use sancov::sancov_to_lcov;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
/// The lcov error type.
pub enum LcovError {
    #[error(
        "coverage ignore with bare policy at {path}:{lineno}: {directive} requires reason: plus issue: (bare policy: without reason: is rejected)"
    )]
    /// The bare policy without reason case.
    BarePolicyWithoutReason {
        /// The path field.
        path: String,
        /// The lineno field.
        lineno: usize,
        /// The directive field.
        directive: String,
    },
    #[error("LCOV branch record outside any SF record: {line}")]
    /// The branch outside sf case.
    BranchOutsideSf {
        /// Offending line.
        line: String,
    },
    #[error(
        "incomplete LCOV branch summary in {path}: BRF declares {declared} branches but {recorded} BRDA records are present"
    )]
    /// The branch summary mismatch case.
    BranchSummaryMismatch {
        /// The path field.
        path: String,
        /// The declared field.
        declared: u32,
        /// The recorded field.
        recorded: usize,
    },
    #[error("LCOV DA record outside any SF record: {line}")]
    /// The da outside sf case.
    DaOutsideSf {
        /// Offending line.
        line: String,
    },
    #[error("LCOV record with empty SF path")]
    /// The empty sf path case.
    EmptySfPath,
    #[error("LCOV end_of_record outside any SF record")]
    /// The end of record outside sf case.
    EndOfRecordOutsideSf,
    #[error("{message}")]
    /// The io case.
    Io {
        /// Message of the failure.
        message: String,
    },
    #[error("malformed LCOV BRDA record in {path}: {line}")]
    /// The malformed branch case.
    MalformedBranch {
        /// Path of the source file.
        path: String,
        /// Offending line.
        line: String,
    },
    #[error("malformed LCOV DA hit count in {path}: {line}")]
    /// The malformed hit count case.
    MalformedHitCount {
        /// Path of the source file.
        path: String,
        /// Offending line.
        line: String,
    },
    #[error("malformed LCOV DA line number in {path}: {line}")]
    /// The malformed line number case.
    MalformedLineNumber {
        /// Path of the source file.
        path: String,
        /// Offending line.
        line: String,
    },
    #[error(
        "coverage ignore without issue tracking at {path}:{lineno}: {directive} requires issue: <number> on the same or previous line for budget/expiry review"
    )]
    /// The missing issue case.
    MissingIssue {
        /// The path field.
        path: String,
        /// The lineno field.
        lineno: usize,
        /// The directive field.
        directive: String,
    },
    #[error(
        "coverage ignore without nearby reason at {path}:{lineno}: {directive} requires a reason: comment on the same or previous line"
    )]
    /// The missing reason case.
    MissingReason {
        /// The path field.
        path: String,
        /// The lineno field.
        lineno: usize,
        /// The directive field.
        directive: String,
    },
    #[error("nested range START at {path}:{lineno}")]
    /// The nested start case.
    NestedStart {
        /// Path of the source file.
        path: String,
        /// One-based line number.
        lineno: usize,
    },
    #[error("LCOV has no SF records")]
    /// The no sf records case.
    NoSfRecords,
    #[error(
        "coverage ignore reason too long at {path}:{lineno}: {directive} reason is {len} chars, max {max}"
    )]
    /// The reason too long case.
    ReasonTooLong {
        /// The path field.
        path: String,
        /// The lineno field.
        lineno: usize,
        /// The directive field.
        directive: String,
        /// The len field.
        len: usize,
        /// The max field.
        max: usize,
    },
    #[error("LCOV SF record before end_of_record")]
    /// The sf before end of record case.
    SfBeforeEndOfRecord,
    #[error("LCOV SF record without end_of_record")]
    /// The sf without end of record case.
    SfWithoutEndOfRecord,
    #[error("range STOP without START at {path}:{lineno}")]
    /// The stop without start case.
    StopWithoutStart {
        /// Path of the source file.
        path: String,
        /// One-based line number.
        lineno: usize,
    },
    #[error("unclosed range START at {path}:{start}")]
    /// The unclosed start case.
    UnclosedStart {
        /// Path of the source file.
        path: String,
        /// Line number where the block starts.
        start: usize,
    },
    #[error("unrecognized coverage ignore directive at {path}:{lineno}")]
    /// The unrecognized directive case.
    UnrecognizedDirective {
        /// Path of the source file.
        path: String,
        /// One-based line number.
        lineno: usize,
    },
}
// LCOV_EXCL_STOP - reason: end re-export only, issue: 1055
