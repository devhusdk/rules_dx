use alloc::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;
use std::path::PathBuf;

use build_event_stream_proto::failure_details_proto::failure_details::FailureDetail;
use build_event_stream_proto::failure_details_proto::failure_details::failure_detail::Category;
use build_event_stream_proto::failure_details_proto::failure_details::spawn::Code as SpawnCode;

use super::ledger::{configuration_id, non_empty};
use super::proto::aborted::AbortReason;
use super::proto::build_event::Payload;
use super::proto::build_event_id::Id;
use super::proto::{
    Aborted, ActionExecuted, BuildEvent, File, TargetComplete, TargetConfigured, TestSize,
};
use super::{Events, file_uri_to_path};

const CANCELLED: &str = "cancelled";
const MESSAGE_LIMIT: usize = 1000;
const TRACEBACK: &str = "Traceback ";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureStage {
    Analysis,
    Compilation,
    Linking,
    Other,
    TestExecution,
    ToolAcquisition,
    Unknown,
}

impl FailureStage {
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Analysis => "analysis",
            Self::ToolAcquisition => "tool_acquisition",
            Self::Compilation => "compilation",
            Self::Linking => "linking",
            Self::TestExecution => "test_execution",
            Self::Other => "other",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailedTargetKind {
    Other,
    Test,
    Unknown,
}

impl FailedTargetKind {
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Test => "test",
            Self::Other => "other",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StderrRef {
    Absent,
    Local(PathBuf),
    Remote,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildFailure {
    pub category: &'static str,
    pub configuration: Option<String>,
    pub exit_code: Option<i64>,
    pub message: Option<String>,
    pub mnemonic: Option<String>,
    pub primary_output: Option<String>,
    pub stage: FailureStage,
    pub stderr: StderrRef,
    pub target: Option<String>,
    pub target_kind: FailedTargetKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuildFailures {
    pub failures: Vec<BuildFailure>,
    pub problem: Option<String>,
}

impl BuildFailures {
    #[must_use]
    #[inline]
    pub fn without_cancelled(mut self) -> Self {
        self.failures
            .retain(|failure| failure.category != CANCELLED);
        self
    }
}

struct ActionFailure {
    configuration: Option<String>,
    detail_stage: Option<(FailureStage, &'static str)>,
    exit_code: Option<i64>,
    label: Option<String>,
    mnemonic: Option<String>,
    primary_output: Option<String>,
    stderr: StderrRef,
}

struct TargetFailure {
    category: &'static str,
    configuration: Option<String>,
    follow_on: bool,
    label: String,
    message: Option<String>,
    stage: FailureStage,
}

fn summary_line(text: &str) -> Option<String> {
    let raised = text
        .lines()
        .any(|line| line.starts_with(TRACEBACK))
        .then(|| text.lines().rfind(|line| line.starts_with("Error")))
        .flatten();
    let line = raised.or_else(|| {
        let mut lines = text.lines();
        let first = lines.next()?;
        Some(if first.starts_with(TRACEBACK) {
            lines.next_back().unwrap_or(first)
        } else {
            first
        })
    })?;
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    Some(line.chars().take(MESSAGE_LIMIT).collect())
}

fn detail_stage(detail: &FailureDetail) -> Option<(FailureStage, &'static str)> {
    let category = detail.category.as_ref()?;
    if matches!(*category, Category::Analysis(_)) {
        return Some((FailureStage::Analysis, "analysis_failed"));
    }
    if matches!(*category, Category::PackageLoading(_)) {
        return Some((FailureStage::Analysis, "loading_failed"));
    }
    if matches!(*category, Category::ExternalRepository(_)) {
        return Some((FailureStage::ToolAcquisition, "tool_unavailable"));
    }
    let missing_tool = matches!(*category, Category::Spawn(ref spawn) if spawn.code() == SpawnCode::ExecutionFailed)
        && detail.message.contains("No such file or directory");
    missing_tool.then_some((FailureStage::ToolAcquisition, "tool_missing"))
}

fn stderr_ref(stderr: Option<&File>) -> StderrRef {
    let Some(source) = stderr.and_then(|file| file.file.as_ref()) else {
        return StderrRef::Absent;
    };
    let super::proto::file::File::Uri(ref uri) = *source else {
        return StderrRef::Absent;
    };
    if super::is_bytestream_uri(uri) {
        return StderrRef::Remote;
    }
    file_uri_to_path(uri).map_or(StderrRef::Absent, StderrRef::Local)
}

fn classify_mnemonic(mnemonic: Option<&str>) -> (FailureStage, &'static str) {
    match mnemonic {
        Some(name) if name.starts_with("TestRunner") => {
            (FailureStage::TestExecution, "test_execution_failed")
        }
        Some(name) if name.contains("Link") || name == "CppArchive" => {
            (FailureStage::Linking, "link_failed")
        }
        Some(name)
            if name.starts_with("Rustc")
                || name == "Clippy"
                || name.contains("Compile")
                || name.starts_with("HaskellBuild")
                || name.starts_with("ZigBuild")
                || name == "LuacCheck"
                || name == "Javac" =>
        {
            (FailureStage::Compilation, "compile_failed")
        }
        Some(_) => (FailureStage::Other, "action_failed"),
        None => (FailureStage::Unknown, "action_failed"),
    }
}

const fn aborted_class(reason: AbortReason) -> Option<(FailureStage, &'static str)> {
    match reason {
        AbortReason::AnalysisFailure => Some((FailureStage::Analysis, "analysis_failed")),
        AbortReason::LoadingFailure => Some((FailureStage::Analysis, "loading_failed")),
        AbortReason::UserInterrupted => Some((FailureStage::Unknown, CANCELLED)),
        AbortReason::Skipped | AbortReason::NoBuild | AbortReason::NoAnalyze => None,
        AbortReason::Unknown
        | AbortReason::TimeOut
        | AbortReason::RemoteEnvironmentFailure
        | AbortReason::Internal
        | AbortReason::Incomplete
        | AbortReason::OutOfMemory => Some((FailureStage::Unknown, "aborted")),
    }
}

fn target_of(id: &Id) -> Option<(String, Option<String>)> {
    match *id {
        Id::TargetCompleted(ref target) => Some((
            target.label.clone(),
            configuration_id(target.configuration.as_ref()),
        )),
        Id::ConfiguredLabel(ref target) => Some((
            target.label.clone(),
            configuration_id(target.configuration.as_ref()),
        )),
        Id::UnconfiguredLabel(ref target) => Some((target.label.clone(), None)),
        Id::TargetConfigured(ref target) => Some((target.label.clone(), None)),
        Id::Package(ref package) => Some((package.name.clone(), None)),
        Id::Pattern(ref expanded) | Id::PatternSkipped(ref expanded) => {
            Some((expanded.pattern.join(" "), None))
        }
        _ => None,
    }
}

fn record_configured(
    id: &Id,
    configured: &TargetConfigured,
    kinds: &mut BTreeMap<String, FailedTargetKind>,
) {
    let Id::TargetConfigured(ref target) = *id else {
        return;
    };
    let is_test = configured.target_kind.ends_with("_test rule")
        || configured.test_size() != TestSize::Unknown;
    let kind = if is_test {
        FailedTargetKind::Test
    } else {
        FailedTargetKind::Other
    };
    let _replaced = kinds.insert(target.label.clone(), kind);
}

fn record_action(id: Option<&Id>, action: &ActionExecuted, actions: &mut Vec<ActionFailure>) {
    if action.success {
        return;
    }
    let identity = id.and_then(|kind| {
        if let Id::ActionCompleted(ref completed) = *kind {
            Some(completed)
        } else {
            None
        }
    });
    actions.push(ActionFailure {
        configuration: identity.and_then(|entry| configuration_id(entry.configuration.as_ref())),
        detail_stage: action.failure_detail.as_ref().and_then(detail_stage),
        exit_code: (action.exit_code != 0i32).then_some(i64::from(action.exit_code)),
        label: identity.and_then(|entry| non_empty(&entry.label)),
        mnemonic: non_empty(&action.r#type),
        primary_output: identity.and_then(|entry| non_empty(&entry.primary_output)),
        stderr: stderr_ref(action.stderr.as_ref()),
    });
}

fn record_aborted(id: &Id, aborted: &Aborted, targets: &mut Vec<TargetFailure>) {
    let Some((label, configuration)) = target_of(id) else {
        return;
    };
    let reason = aborted.reason();
    if matches!(*id, Id::Pattern(_) | Id::PatternSkipped(_)) && reason == AbortReason::Incomplete {
        return;
    }
    let Some((stage, category)) = aborted_class(reason) else {
        return;
    };
    targets.push(TargetFailure {
        category,
        configuration,
        follow_on: reason == AbortReason::Incomplete,
        label,
        message: summary_line(&aborted.description),
        stage,
    });
}

fn record_completed(id: &Id, completed: &TargetComplete, targets: &mut Vec<TargetFailure>) {
    if completed.success {
        return;
    }
    let Id::TargetCompleted(ref target) = *id else {
        return;
    };
    let detail = completed.failure_detail.as_ref();
    let (stage, category) = detail
        .and_then(detail_stage)
        .unwrap_or((FailureStage::Unknown, "target_not_built"));
    targets.push(TargetFailure {
        category,
        configuration: configuration_id(target.configuration.as_ref()),
        follow_on: false,
        label: target.label.clone(),
        message: detail
            .filter(|_| stage != FailureStage::Unknown)
            .and_then(|found| summary_line(&found.message)),
        stage,
    });
}

fn assemble(
    actions: &[ActionFailure],
    targets: Vec<TargetFailure>,
    kinds: &BTreeMap<String, FailedTargetKind>,
) -> Vec<BuildFailure> {
    let kind_of = |label: Option<&str>| {
        label
            .and_then(|name| kinds.get(name).copied())
            .unwrap_or(FailedTargetKind::Unknown)
    };
    let mut failures = Vec::new();
    let mut seen_actions = BTreeSet::new();
    let mut labels_with_action: BTreeSet<&str> = BTreeSet::new();
    for action in actions {
        let key = (
            action.label.clone(),
            action.configuration.clone(),
            action.primary_output.clone(),
        );
        if !seen_actions.insert(key) {
            continue;
        }
        if let Some(label) = action.label.as_ref() {
            let _fresh = labels_with_action.insert(label);
        }
        let (stage, category) = action
            .detail_stage
            .unwrap_or_else(|| classify_mnemonic(action.mnemonic.as_deref()));
        failures.push(BuildFailure {
            category,
            configuration: action.configuration.clone(),
            exit_code: action.exit_code,
            message: None,
            mnemonic: action.mnemonic.clone(),
            primary_output: action.primary_output.clone(),
            stage,
            stderr: action.stderr.clone(),
            target: action.label.clone(),
            target_kind: kind_of(action.label.as_deref()),
        });
    }
    let explained = !failures.is_empty() || targets.iter().any(|target| !target.follow_on);
    let mut seen_targets = BTreeSet::new();
    for target in targets {
        if explained && target.follow_on {
            continue;
        }
        let explicit = !matches!(target.category, "target_not_built" | "aborted");
        if labels_with_action.contains(target.label.as_str()) && !explicit {
            continue;
        }
        if !seen_targets.insert((target.label.clone(), target.configuration.clone())) {
            continue;
        }
        let target_kind = kind_of(Some(&target.label));
        failures.push(BuildFailure {
            category: target.category,
            configuration: target.configuration,
            exit_code: None,
            message: target.message,
            mnemonic: None,
            primary_output: None,
            stage: target.stage,
            stderr: StderrRef::Absent,
            target: Some(target.label),
            target_kind,
        });
    }
    failures
}

#[must_use]
#[inline]
pub fn collect_build_failures<R>(reader: R) -> BuildFailures
where
    R: BufRead,
{
    let mut scan = FailureScan::default();
    let mut stream = Events::new(reader);
    let mut problem = None;
    loop {
        match stream.next_event() {
            Ok(Some((_, event))) => scan.observe(&event),
            Ok(None) => break,
            Err(error) => {
                problem = Some(error.to_string());
                break;
            }
        }
    }
    scan.finish(problem.or_else(|| stream.tail_problem()))
}

#[derive(Default)]
pub(crate) struct FailureScan {
    actions: Vec<ActionFailure>,
    kinds: BTreeMap<String, FailedTargetKind>,
    targets: Vec<TargetFailure>,
}

impl FailureScan {
    pub(crate) fn finish(self, problem: Option<String>) -> BuildFailures {
        BuildFailures {
            failures: assemble(&self.actions, self.targets, &self.kinds),
            problem,
        }
    }

    pub(crate) fn observe(&mut self, event: &BuildEvent) {
        let event_id = event.id.as_ref().and_then(|wrapper| wrapper.id.as_ref());
        match (event_id, event.payload.as_ref()) {
            (Some(target), Some(Payload::Configured(configured))) => {
                record_configured(target, configured, &mut self.kinds);
            }
            (identity, Some(Payload::Action(action))) => {
                record_action(identity, action, &mut self.actions);
            }
            (Some(target), Some(Payload::Aborted(aborted))) => {
                record_aborted(target, aborted, &mut self.targets);
            }
            (Some(target), Some(Payload::Completed(completed))) => {
                record_completed(target, completed, &mut self.targets);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::stream;
    use dx_path::host::Os;

    fn collect(lines: &[&str]) -> BuildFailures {
        collect_build_failures(stream(&lines.join("\n")))
    }

    fn action_line(label: &str, config: &str, mnemonic: &str, output: &str) -> String {
        let root = if Os::host() == Os::Windows {
            "C:/out"
        } else {
            "out"
        };
        let stderr = format!("file:///{root}/stderr-1");
        format!(
            r#"{{"id":{{"actionCompleted":{{"primaryOutput":"{output}","label":"{label}","configuration":{{"id":"{config}"}}}}}},"action":{{"success":false,"type":"{mnemonic}","exitCode":1,"stderr":{{"name":"stderr","uri":"{stderr}"}}}}}}"#
        )
    }

    #[test]
    fn a_failed_action_carries_its_identity() {
        let line = action_line("//a:lib", "c1", "Rustc", "bazel-out/k8/bin/a/liblib.rlib");
        let found = collect(&[&line]);
        assert_eq!(found.problem, None);
        assert_eq!(found.failures.len(), 1);
        let failure = &found.failures[0];
        assert_eq!(failure.target.as_deref(), Some("//a:lib"));
        assert_eq!(failure.configuration.as_deref(), Some("c1"));
        assert_eq!(failure.stage, FailureStage::Compilation);
        assert_eq!(failure.category, "compile_failed");
        assert_eq!(failure.mnemonic.as_deref(), Some("Rustc"));
        assert_eq!(failure.exit_code, Some(1));
        assert!(matches!(failure.stderr, StderrRef::Local(_)));
    }

    #[test]
    fn compiler_actions_are_compile_failures() {
        for mnemonic in [
            "Clippy",
            "HaskellBuildLibrary",
            "LuacCheck",
            "RustcMetadata",
            "ZigBuildExe",
        ] {
            let line = action_line("//a:lib", "c1", mnemonic, "out/a");
            let found = collect(&[&line]);
            assert_eq!(found.failures.len(), 1, "{mnemonic}");
            assert_eq!(
                found.failures[0].stage,
                FailureStage::Compilation,
                "{mnemonic}"
            );
            assert_eq!(found.failures[0].category, "compile_failed", "{mnemonic}");
        }
    }

    #[test]
    fn two_configurations_of_one_target_stay_two_failures() {
        let one = action_line("//a:lib", "c1", "Rustc", "out/a");
        let two = action_line("//a:lib", "c2", "Rustc", "out/a");
        let found = collect(&[&one, &two, &one]);
        assert_eq!(found.failures.len(), 2);
    }

    #[test]
    fn link_and_compile_mnemonics_are_distinct_stages() {
        let link = action_line("//a:bin", "c", "CppLink", "out/bin");
        let compile = action_line("//a:lib", "c", "CppCompile", "out/lib.o");
        let found = collect(&[&link, &compile]);
        assert_eq!(found.failures[0].stage, FailureStage::Linking);
        assert_eq!(found.failures[1].stage, FailureStage::Compilation);
    }

    #[test]
    fn analysis_failure_has_no_action_and_unknown_facts() {
        let line = r#"{"id":{"targetCompleted":{"label":"//a:t"}},"aborted":{"reason":"ANALYSIS_FAILURE","description":"Analysis of target '//a:t' failed\nsecond"}}"#;
        let found = collect(&[line]);
        assert_eq!(found.failures.len(), 1);
        let failure = &found.failures[0];
        assert_eq!(failure.stage, FailureStage::Analysis);
        assert_eq!(failure.mnemonic, None);
        assert_eq!(failure.configuration, None);
        assert_eq!(failure.stderr, StderrRef::Absent);
        assert_eq!(
            failure.message.as_deref(),
            Some("Analysis of target '//a:t' failed")
        );
    }

    #[test]
    fn a_failed_test_target_is_marked_as_a_test() {
        let configured = r#"{"id":{"targetConfigured":{"label":"//a:t"}},"configured":{"targetKind":"rust_test rule","testSize":"SMALL"}}"#;
        let completed = r#"{"id":{"targetCompleted":{"label":"//a:t","configuration":{"id":"c"}}},"completed":{"success":false}}"#;
        let found = collect(&[configured, completed]);
        assert_eq!(found.failures.len(), 1);
        assert_eq!(found.failures[0].target_kind, FailedTargetKind::Test);
        assert_eq!(found.failures[0].category, "target_not_built");
    }

    #[test]
    fn a_target_with_a_failed_action_is_not_reported_twice() {
        let action = action_line("//a:t", "c", "Rustc", "out/t");
        let completed = r#"{"id":{"targetCompleted":{"label":"//a:t","configuration":{"id":"c"}}},"completed":{"success":false}}"#;
        let found = collect(&[&action, completed]);
        assert_eq!(found.failures.len(), 1);
    }

    #[test]
    fn non_ascii_paths_survive() {
        let line = action_line(
            "//\u{fc}:\u{df}",
            "c",
            "Rustc",
            "bazel-out/\u{fc}/\u{65e5}\u{672c}.rlib",
        );
        let found = collect(&[&line]);
        assert_eq!(
            found.failures[0].primary_output.as_deref(),
            Some("bazel-out/\u{fc}/\u{65e5}\u{672c}.rlib")
        );
        assert_eq!(found.failures[0].target.as_deref(), Some("//\u{fc}:\u{df}"));
    }

    #[test]
    fn a_truncated_stream_keeps_earlier_failures_and_names_the_event() {
        let line = action_line("//a:lib", "c", "Rustc", "out/a");
        let mut bytes = stream(&[line.as_str(), line.as_str()].join("\n")).into_inner();
        let _last = bytes.pop();
        let found = collect_build_failures(bytes.as_slice());
        assert_eq!(found.failures.len(), 1);
        let problem = found.problem.expect("problem");
        assert!(problem.starts_with("event 2: cut off"), "{problem}");
    }

    #[test]
    fn a_missing_tool_is_tool_acquisition() {
        let line = r#"{"id":{"actionCompleted":{"primaryOutput":"o","label":"//a:b"}},"action":{"success":false,"type":"Rustc","failureDetail":{"message":"exec: No such file or directory","spawn":{"code":"EXECUTION_FAILED"}}}}"#;
        let found = collect(&[line]);
        assert_eq!(found.failures[0].stage, FailureStage::ToolAcquisition);
        assert_eq!(found.failures[0].category, "tool_missing");
        assert_eq!(found.failures[0].message, None);
    }

    #[test]
    fn remote_stderr_is_not_a_local_path() {
        let line = r#"{"id":{"actionCompleted":{"primaryOutput":"o","label":"//a:b"}},"action":{"success":false,"type":"Rustc","stderr":{"uri":"bytestream://host/blobs/1/2"}}}"#;
        let found = collect(&[line]);
        assert_eq!(found.failures[0].stderr, StderrRef::Remote);
    }

    #[test]
    fn cancellation_is_its_own_category() {
        let line = r#"{"id":{"targetCompleted":{"label":"//a:t"}},"aborted":{"reason":"USER_INTERRUPTED"}}"#;
        let found = collect(&[line]);
        assert_eq!(found.failures[0].category, "cancelled");
    }

    #[test]
    fn successful_actions_and_targets_report_nothing() {
        let ok = r#"{"id":{"targetCompleted":{"label":"//a:t"}},"completed":{"success":true}}"#;
        let action = r#"{"id":{"actionCompleted":{"label":"//a:t"}},"action":{"success":true,"type":"Rustc"}}"#;
        assert_eq!(collect(&[ok, action]).failures, Vec::<BuildFailure>::new());
    }

    #[test]
    fn stage_and_kind_names_are_stable() {
        let stages = [
            (FailureStage::Analysis, "analysis"),
            (FailureStage::ToolAcquisition, "tool_acquisition"),
            (FailureStage::Compilation, "compilation"),
            (FailureStage::Linking, "linking"),
            (FailureStage::TestExecution, "test_execution"),
            (FailureStage::Other, "other"),
            (FailureStage::Unknown, "unknown"),
        ];
        for (stage, name) in stages {
            assert_eq!(stage.name(), name);
        }
        let kinds = [
            (FailedTargetKind::Test, "test"),
            (FailedTargetKind::Other, "other"),
            (FailedTargetKind::Unknown, "unknown"),
        ];
        for (kind, name) in kinds {
            assert_eq!(kind.name(), name);
        }
    }

    fn action_with(extra: &str) -> String {
        format!(
            r#"{{"id":{{"actionCompleted":{{"primaryOutput":"o","label":"//a:b"}}}},"action":{{"success":false,{extra}}}}}"#
        )
    }

    #[test]
    fn failure_details_classify_the_stage() {
        let cases = [
            (r#""failureDetail":{"analysis":{}}"#, "analysis_failed"),
            (r#""failureDetail":{"packageLoading":{}}"#, "loading_failed"),
            (
                r#""failureDetail":{"externalRepository":{}}"#,
                "tool_unavailable",
            ),
            (
                r#""failureDetail":{"spawn":{}},"type":"Genrule""#,
                "action_failed",
            ),
        ];
        for (extra, category) in cases {
            let found = collect(&[&action_with(extra)]);
            assert_eq!(found.failures[0].category, category, "{extra}");
        }
    }

    #[test]
    fn mnemonics_pick_the_stage() {
        let cases = [
            (r#""type":"TestRunner""#, FailureStage::TestExecution),
            (r#""type":"CppArchive""#, FailureStage::Linking),
            (r#""type":"Javac""#, FailureStage::Compilation),
            (r#""type":"Genrule""#, FailureStage::Other),
            (r#""exitCode":2"#, FailureStage::Unknown),
        ];
        for (extra, stage) in cases {
            let found = collect(&[&action_with(extra)]);
            assert_eq!(found.failures[0].stage, stage, "{extra}");
        }
    }

    #[test]
    fn unset_exit_codes_and_foreign_stderr_uris_are_absent() {
        let seven = collect(&[&action_with(r#""exitCode":7"#)]);
        assert_eq!(seven.failures[0].exit_code, Some(7));
        let unset = collect(&[&action_with(r#""exitCode":0"#)]);
        assert_eq!(unset.failures[0].exit_code, None);
        let bad_uri = collect(&[&action_with(r#""stderr":{"uri":"https://host/x"}"#)]);
        assert_eq!(bad_uri.failures[0].stderr, StderrRef::Absent);
    }

    #[test]
    fn a_stop_leaves_only_the_failures_bazel_found_before_it() {
        let failed = action_line("//a:lib", "c1", "Rustc", "a/liblib.rlib");
        let stopped = r#"{"id":{"targetCompleted":{"label":"//a:t"}},"aborted":{"reason":"USER_INTERRUPTED"}}"#;
        let targets: Vec<Option<String>> = collect(&[&failed, stopped])
            .without_cancelled()
            .failures
            .into_iter()
            .map(|failure| failure.target)
            .collect();
        assert_eq!(targets, [Some("//a:lib".to_owned())]);
    }

    #[test]
    fn aborted_targets_are_classified_by_reason() {
        let aborted = |reason: &str| {
            format!(
                r#"{{"id":{{"targetCompleted":{{"label":"//a:t"}}}},"aborted":{{"reason":"{reason}"}}}}"#
            )
        };
        let cases = [
            ("LOADING_FAILURE", Some("loading_failed")),
            ("SKIPPED", None),
            ("INTERNAL", Some("aborted")),
            ("NO_BUILD", None),
            ("NO_ANALYZE", None),
        ];
        for (reason, category) in cases {
            let found = collect(&[&aborted(reason)]);
            assert_eq!(
                found.failures.first().map(|failure| failure.category),
                category,
                "{reason}"
            );
        }
    }

    #[test]
    fn packages_and_patterns_that_do_not_load_are_failures() {
        let syntax = r#"{"id":{"package":{"name":"//broken"}},"aborted":{"reason":"LOADING_FAILURE","description":"syntax error at 'newline': expected ,"}}"#;
        let target = r#"{"id":{"pattern":{"pattern":["//broken:t"]}},"aborted":{"reason":"LOADING_FAILURE","description":"no such target '//broken:t'"}}"#;
        let glob = r#"{"id":{"package":{"name":"//globs"}},"aborted":{"reason":"LOADING_FAILURE","description":"Traceback (most recent call last):\n\tFile \"/w/globs/BUILD.bazel\", line 1, column 30, in <toplevel>\n\t\tfilegroup(name = \"x\", srcs = glob([\"*.none\"]))\nError in glob: no match"}}"#;
        let rest = r#"{"id":{"pattern":{"pattern":["//a:b","//broken:t"]}},"aborted":{"reason":"INCOMPLETE"}}"#;
        let found = collect(&[syntax, target, glob, rest]);
        let reported: Vec<_> = found
            .failures
            .iter()
            .map(|failure| {
                (
                    failure.target.as_deref(),
                    failure.category,
                    failure.message.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            reported,
            [
                (
                    Some("//broken"),
                    "loading_failed",
                    Some("syntax error at 'newline': expected ,")
                ),
                (
                    Some("//broken:t"),
                    "loading_failed",
                    Some("no such target '//broken:t'")
                ),
                (
                    Some("//globs"),
                    "loading_failed",
                    Some("Error in glob: no match")
                ),
            ]
        );
    }

    #[test]
    fn skipped_targets_do_not_bury_the_real_failures() {
        let analysis = r#"{"id":{"targetCompleted":{"label":"//a:bad"}},"aborted":{"reason":"ANALYSIS_FAILURE","description":"Analysis of target '//a:bad' failed"}}"#;
        let mut lines = vec![analysis.to_owned()];
        for index in 0..50 {
            lines.push(format!(
                r#"{{"id":{{"targetCompleted":{{"label":"//b:t{index}"}}}},"aborted":{{"reason":"SKIPPED","description":"Target //b:t{index} build was skipped."}}}}"#
            ));
        }
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let found = collect(&refs);
        assert_eq!(found.failures.len(), 1);
        assert_eq!(found.failures[0].target.as_deref(), Some("//a:bad"));
        assert_eq!(found.failures[0].category, "analysis_failed");
    }

    #[test]
    fn targets_bazel_gave_up_on_appear_only_when_nothing_explains_them() {
        let given_up = [0, 1].map(|index| {
            format!(
                r#"{{"id":{{"targetCompleted":{{"label":"//b:t{index}"}}}},"aborted":{{"reason":"INCOMPLETE"}}}}"#
            )
        });
        let action = action_line("//a:lib", "c1", "Rustc", "a/lib.rlib");
        let not_built =
            r#"{"id":{"targetCompleted":{"label":"//a:lib"}},"completed":{"success":false}}"#;
        let cases: [(Option<&str>, &[&str]); 3] = [
            (None, &["//b:t0", "//b:t1"]),
            (Some(&action), &["//a:lib"]),
            (Some(not_built), &["//a:lib"]),
        ];
        for (failure, expected) in cases {
            let lines: Vec<&str> = given_up.iter().map(String::as_str).chain(failure).collect();
            let found = collect(&lines);
            let targets: Vec<&str> = found
                .failures
                .iter()
                .filter_map(|record| record.target.as_deref())
                .collect();
            assert_eq!(targets, expected, "{failure:?}");
        }
    }

    #[test]
    fn idless_and_undecodable_events_are_handled() {
        let mut bytes = stream(r#"{"completed":{"success":false}}"#).into_inner();
        bytes.extend_from_slice(&[0x02, 0xff, 0xfe]);
        let found = collect_build_failures(bytes.as_slice());
        assert_eq!(found.failures, Vec::<BuildFailure>::new());
        let problem = found.problem.expect("problem");
        assert!(problem.starts_with("event 2: undecodable"), "{problem}");
    }

    #[test]
    fn configured_kinds_label_failed_targets() {
        let other = r#"{"id":{"targetConfigured":{"label":"//a:lib"}},"configured":{"targetKind":"rust_library rule"}}"#;
        let kind = r#"{"id":{"targetConfigured":{"label":"//a:t"}},"configured":{"targetKind":"rust_test rule"}}"#;
        let failed = |label: &str| {
            format!(
                r#"{{"id":{{"targetCompleted":{{"label":"{label}"}}}},"completed":{{"success":false}}}}"#
            )
        };
        let found = collect(&[other, kind, &failed("//a:lib"), &failed("//a:t")]);
        assert_eq!(found.failures[0].target_kind, FailedTargetKind::Other);
        assert_eq!(found.failures[1].target_kind, FailedTargetKind::Test);
    }

    #[test]
    fn events_without_labels_or_classes_are_dropped() {
        let nameless_abort = r#"{"id":{"progress":{}},"aborted":{"reason":"SKIPPED"}}"#;
        let silent_abort =
            r#"{"id":{"targetCompleted":{"label":"//a:t"}},"aborted":{"reason":"NO_BUILD"}}"#;
        let nameless_completion = r#"{"id":{"progress":{}},"completed":{"success":false}}"#;
        let found = collect(&[nameless_abort, silent_abort, nameless_completion]);
        assert_eq!(found.failures, Vec::<BuildFailure>::new());
    }

    #[test]
    fn a_target_failure_repeats_once() {
        let failed =
            r#"{"id":{"targetCompleted":{"label":"//a:t"}},"completed":{"success":false}}"#;
        assert_eq!(collect(&[failed, failed]).failures.len(), 1);
    }

    #[test]
    fn identity_less_actions_fall_back_to_the_event_id() {
        let line = r#"{"id":{"actionCompleted":{"label":"//a:b","configuration":{"id":"c9"}}},"action":{"success":false,"type":"Rustc"}}"#;
        let found = collect(&[line]);
        assert_eq!(found.failures[0].target.as_deref(), Some("//a:b"));
        assert_eq!(found.failures[0].configuration.as_deref(), Some("c9"));
    }

    #[test]
    fn a_fail_call_keeps_its_message_and_not_the_rule_line() {
        let text = "in sql_library rule //q:sql:\nTraceback (most recent call last):\n\tFile \"/w/sql.bzl\", line 3, column 9, in _impl\nError in fail: wrong dialect";
        assert_eq!(
            summary_line(text).as_deref(),
            Some("Error in fail: wrong dialect")
        );
    }

    #[test]
    fn odd_ids_and_descriptions_leave_no_message() {
        let blank = r#"{"id":{"configuredLabel":{"label":"//a:t"}},"aborted":{"reason":"INTERNAL","description":"  \n"}}"#;
        let found = collect(&[blank]);
        assert_eq!(found.failures[0].message, None);
        let other_id = r#"{"id":{"progress":{}},"configured":{"targetKind":"rust_test rule"}}"#;
        assert_eq!(collect(&[other_id]).failures, Vec::<BuildFailure>::new());
    }
}
