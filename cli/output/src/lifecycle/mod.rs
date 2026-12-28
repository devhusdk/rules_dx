#[cfg(test)]
mod build_failure_tests;
#[cfg(test)]
mod event_tests;
mod events;
mod failures;
mod finished;
#[cfg(test)]
mod outcome_tests;
mod types;
#[cfg(test)]
mod writer_tests;

pub(crate) use events::{base, nonempty};
pub use events::{
    benchmark_event, capability_event, capability_value, changed_line_coverage_event,
    command_started, config_file_event, coverage_event, family_tools_event,
    findings_accepted_event, init_plan_event, nest_phase_event, operation_event, owned_file_event,
    quality_started, read_event, report_event, schema, selection_event, slot_event, status_event,
    summary_event, with_correlation,
};
pub(crate) use failures::opt_str;
pub use failures::{
    build_failure_event, error_event, failure_event, generation_error_event, located_event,
    test_outcome_event, test_result_record,
};
pub use finished::{command_finished, write_event};
pub use types::{
    ActionCounts, BenchmarkEvent, BenchmarkResult, BuildFailureEvent, CapabilityEvent,
    ChangedLineCoverageEvent, ConfigFileEvent, CoverageEvent, FailureDiagnostic, FailureFacts,
    FailureRelated, FamilyToolsEvent, FindingCounts, FindingsAcceptedEvent, FinishedCounts,
    GenerationDetail, LeftCount, MnemonicCpu, OwnedFileEvent, PhaseWall, PlanFindingEvent,
    ServerRss, SlotEvent, StatusEvent, SummaryEvent, TestCase, TestCounts, TestOutcome,
};

pub const SCHEMA_MAJOR: u64 = 5;
pub const SCHEMA_MINOR: u64 = 2;

pub const EVENTS: &[&str] = &[
    "benchmark",
    "build_failure",
    "capability",
    "change",
    "changed_line_coverage",
    "command_finished",
    "command_started",
    "config_file",
    "coverage",
    "diagnostic",
    "error",
    "findings_accepted",
    "init_plan",
    "notice",
    "operation",
    "owned_file",
    "phase_finished",
    "phase_started",
    "report",
    "selection",
    "slot",
    "status",
    "summary",
    "test_outcome",
    "tools",
];

pub const FAILING_CASE_LIMIT: usize = 10;

pub const EVENT_MESSAGE_LIMIT: usize = 1024;

pub const BUILD_FAILURE_RECORD_VERSION: u64 = 1;
