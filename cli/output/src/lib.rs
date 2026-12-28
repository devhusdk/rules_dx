pub mod changes;
pub mod defaults;
pub mod diagnostics;
pub mod findings;
pub mod lifecycle;
pub mod modes;
pub mod severity;
pub mod validation;

pub use changes::{
    ChangeEffect, ChangeEvent, ChangeKind, FileWrite, change_event, change_value, refusal_value,
    written_value,
};
pub use diagnostics::{
    ColorMode, DEFAULT_LOG_FILTER, EXCERPT_BYTES, EXCERPT_LINES, Excerpt, VERBOSE_LOG_FILTER,
    color_enabled, color_enabled_for, color_override, colors_allowed, colors_allowed_for,
    diagnostic_excerpt, first_diagnostic_line, init_diagnostics, init_diagnostics_with_color,
    set_color_override, stdout_is_terminal, truncate_line, write_next_step, write_stderr,
};
pub use dx_clap_errors::{
    first_line, missing_value_flag, parse_error, rejected_value, unknown_token,
};
pub use findings::{
    DiagnosticEvent, FindingRecord, NoticeEvent, Origin, PackageRef, Position, RelatedEvent,
    Resolution, SkippedTargets, Snapshot, Span, diagnostic_event, finding_value, notice_event,
    notice_value, skipped_event, sort_diagnostics,
};
pub use lifecycle::{
    ActionCounts, BenchmarkEvent, BenchmarkResult, BuildFailureEvent, CapabilityEvent,
    ChangedLineCoverageEvent, ConfigFileEvent, CoverageEvent, EVENT_MESSAGE_LIMIT, EVENTS,
    FAILING_CASE_LIMIT, FailureDiagnostic, FailureFacts, FailureRelated, FamilyToolsEvent,
    FindingCounts, FindingsAcceptedEvent, FinishedCounts, GenerationDetail, LeftCount, MnemonicCpu,
    OwnedFileEvent, PhaseWall, PlanFindingEvent, SCHEMA_MAJOR, SCHEMA_MINOR, ServerRss, SlotEvent,
    StatusEvent, SummaryEvent, TestCase, TestCounts, TestOutcome, benchmark_event,
    build_failure_event, capability_event, capability_value, changed_line_coverage_event,
    command_finished, command_started, config_file_event, coverage_event, error_event,
    failure_event, family_tools_event, findings_accepted_event, generation_error_event,
    init_plan_event, located_event, nest_phase_event, operation_event, owned_file_event,
    quality_started, read_event, report_event, schema, selection_event, slot_event, status_event,
    summary_event, test_outcome_event, test_result_record, with_correlation, write_event,
};
pub use modes::{
    OutputMode, OutputModeName, StdoutOwner, check_output_conflict, dx_text_visible, stdout_owner,
};
pub use severity::{Severity, Threshold, meets_threshold};
pub use validation::{Edit, OutputError, check_correlation, check_edits, check_path, parse_digest};

#[cfg(test)]
mod schema_tests;
