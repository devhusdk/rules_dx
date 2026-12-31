use std::io::BufRead;

use build_event_stream_proto::failure_details_proto::failure_details::FailureDetail;
use build_event_stream_proto::failure_details_proto::failure_details::analysis::Code as AnalysisCode;
use build_event_stream_proto::failure_details_proto::failure_details::failure_detail::Category;
use build_event_stream_proto::failure_details_proto::failure_details::toolchain::Code as ToolchainCode;

use super::proto::aborted::AbortReason;
use super::proto::build_event::Payload;
use super::proto::build_event_id::{self, Id};
use super::proto::build_metrics::{AnalysisCacheDiscard, analysis_cache_discard};
use super::proto::{File, ServerStart, file, server_start};
use super::{ArtifactReader, BepError, file_uri_to_path, is_bytestream_uri, visit_kinds};

const KEEP_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError {
    pub command_line: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcePlace {
    pub file: String,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnalysisLoss {
    OptionsChanged(Vec<String>),
    Other,
    PreviousBuild,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerLoss {
    NewOptions(Vec<String>),
    NewVersion,
    Unresponsive,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FailedAction {
    pub label: String,
    pub mnemonic: String,
    pub output: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FailureEvidence {
    pub actions: Vec<FailedAction>,
    pub analysis: Option<AnalysisLoss>,
    pub incompatible_target: Option<String>,
    pub load_errors: Vec<LoadError>,
    pub location: Option<SourcePlace>,
    pub server: Option<ServerLoss>,
    pub unmatched_toolchain: Option<String>,
}

#[inline]
pub fn collect_failure_evidence<R: BufRead>(
    reader: R,
    artifacts: &dyn ArtifactReader,
) -> Result<FailureEvidence, BepError> {
    let kinds = [
        Id::Started(build_event_id::BuildStartedId::default()),
        Id::ActionCompleted(build_event_id::ActionCompletedId::default()),
        Id::Pattern(build_event_id::PatternExpandedId::default()),
        Id::UnconfiguredLabel(build_event_id::UnconfiguredLabelId::default()),
        Id::ConfiguredLabel(build_event_id::ConfiguredLabelId::default()),
        Id::Package(build_event_id::PackageId::default()),
        Id::TargetConfigured(build_event_id::TargetConfiguredId::default()),
        Id::BuildFinished(build_event_id::BuildFinishedId::default()),
        Id::BuildMetrics(build_event_id::BuildMetricsId::default()),
    ];
    let mut evidence = FailureEvidence::default();
    let mut failed_target = None;
    visit_kinds(reader, &kinds, |event| {
        let id = event.id.and_then(|found| found.id);
        match event.payload {
            Some(Payload::Started(started)) => {
                evidence.server = started.server_start.and_then(server_loss);
            }
            Some(Payload::BuildMetrics(metrics)) => {
                evidence.analysis = metrics.analysis_cache_discard.map(analysis_loss);
            }
            Some(Payload::Action(action)) if !action.success => {
                let label = match id {
                    Some(Id::ActionCompleted(completed)) => completed.label,
                    _ => String::new(),
                };
                let output = [action.stderr.as_ref(), action.stdout.as_ref()]
                    .into_iter()
                    .filter_map(|file| read_text(file, artifacts))
                    .collect();
                evidence.actions.push(FailedAction {
                    label,
                    mnemonic: action.r#type,
                    output,
                });
                keep_last(&mut evidence.actions);
            }
            Some(Payload::Aborted(aborted)) => {
                let failed = matches!(
                    aborted.reason(),
                    AbortReason::LoadingFailure | AbortReason::AnalysisFailure
                );
                match id {
                    Some(Id::TargetConfigured(target)) => {
                        if failed && failed_target.is_none() {
                            failed_target = Some(target.label);
                        }
                    }
                    _ if failed && !aborted.description.is_empty() => {
                        evidence.load_errors.push(LoadError {
                            command_line: matches!(id, Some(Id::Pattern(_))),
                            message: aborted.description,
                        });
                    }
                    _ => {}
                }
            }
            Some(Payload::Finished(finished)) => {
                if let Some(detail) = finished.failure_detail {
                    evidence.location = place(&detail);
                    if incompatible_target_requested(&detail) {
                        evidence.incompatible_target = failed_target.take();
                    }
                    evidence.unmatched_toolchain = unmatched_toolchain(detail);
                }
            }
            _ => {}
        }
        false
    })?;
    Ok(evidence)
}

fn server_loss(start: ServerStart) -> Option<ServerLoss> {
    match start.reason() {
        server_start::Reason::NewOptions => {
            Some(ServerLoss::NewOptions(start.changed_startup_options))
        }
        server_start::Reason::NewVersion => Some(ServerLoss::NewVersion),
        server_start::Reason::ServerUnresponsive => Some(ServerLoss::Unresponsive),
        server_start::Reason::Unknown
        | server_start::Reason::NoDaemon
        | server_start::Reason::PidFileButNoServer
        | server_start::Reason::ServerVanished
        | server_start::Reason::WorkspaceDirectoryChanged => None,
    }
}

fn analysis_loss(discard: AnalysisCacheDiscard) -> AnalysisLoss {
    match discard.reason() {
        analysis_cache_discard::Reason::OptionsChanged => {
            AnalysisLoss::OptionsChanged(discard.changed_options)
        }
        analysis_cache_discard::Reason::DiscardedByPreviousBuild => AnalysisLoss::PreviousBuild,
        analysis_cache_discard::Reason::Unknown
        | analysis_cache_discard::Reason::OtherConfigurationChange => AnalysisLoss::Other,
    }
}

fn read_text(output: Option<&File>, artifacts: &dyn ArtifactReader) -> Option<String> {
    let Some(file::File::Uri(uri)) = output.and_then(|found| found.file.as_ref()) else {
        return None;
    };
    if is_bytestream_uri(uri) {
        return None;
    }
    let path = file_uri_to_path(uri).ok()?;
    let bytes = artifacts.read_artifact(&path).ok()?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Some(text)
}

fn keep_last(actions: &mut Vec<FailedAction>) {
    let total = actions
        .iter()
        .map(|action| action.output.len())
        .sum::<usize>();
    let mut excess = total.saturating_sub(KEEP_BYTES);
    for output in actions.iter_mut().map(|action| &mut action.output) {
        let cut = (excess..output.len())
            .find(|at| output.is_char_boundary(*at))
            .unwrap_or(output.len());
        drop(output.drain(..cut));
        excess = excess.saturating_sub(cut);
    }
    actions.retain(|action| !action.output.is_empty());
}

fn place(detail: &FailureDetail) -> Option<SourcePlace> {
    if matches!(detail.category, Some(Category::Spawn(_))) {
        return None;
    }
    let location = detail.location.as_ref()?;
    Some(SourcePlace {
        file: location.file.clone(),
        line: u32::try_from(location.line).ok()?,
    })
    .filter(|found| !found.file.is_empty())
}

fn incompatible_target_requested(detail: &FailureDetail) -> bool {
    matches!(
        detail.category,
        Some(Category::Analysis(ref analysis))
            if analysis.code() == AnalysisCode::IncompatibleTargetRequested
    )
}

fn unmatched_toolchain(detail: FailureDetail) -> Option<String> {
    let unmatched = matches!(
        detail.category,
        Some(Category::Toolchain(ref toolchain))
            if toolchain.code() == ToolchainCode::NoMatchingToolchain
    );
    (unmatched && !detail.subject.is_empty()).then_some(detail.subject)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io;
    use std::path::{Path, PathBuf};

    struct Files(HashMap<PathBuf, Vec<u8>>);

    impl ArtifactReader for Files {
        fn read_artifact(&self, path: &Path) -> io::Result<Vec<u8>> {
            self.0
                .get(path)
                .cloned()
                .ok_or_else(|| io::ErrorKind::NotFound.into())
        }
    }

    fn collected(json: &str, files: &Files) -> FailureEvidence {
        collect_failure_evidence(crate::fixture::stream(json), files).expect("stream")
    }

    #[test]
    fn reads_the_output_of_failed_actions_only() {
        let root = dx_test_scratch::tempdir("dx-bep-");
        let path = |name: &str| root.path().join(name);
        let uri = |name: &str| {
            let text = path(name).display().to_string().replace('\\', "/");
            format!("file:///{}", text.trim_start_matches('/'))
        };
        let files = Files(HashMap::from([
            (path("err"), b"on stderr".to_vec()),
            (path("out"), b"on stdout\n".to_vec()),
            (path("passed"), b"noise".to_vec()),
        ]));
        let json = format!(
            "{}\n{}",
            format_args!(
                r#"{{"id":{{"actionCompleted":{{"label":"//a:x"}}}},"action":{{"type":"CppCompile","stderr":{{"uri":"{}"}},"stdout":{{"uri":"{}"}}}}}}"#,
                uri("err"),
                uri("out")
            ),
            format_args!(
                r#"{{"id":{{"actionCompleted":{{"label":"//a:y"}}}},"action":{{"success":true,"stderr":{{"uri":"{}"}}}}}}"#,
                uri("passed")
            ),
        );
        assert_eq!(
            collected(&json, &files).actions,
            [FailedAction {
                label: "//a:x".to_owned(),
                mnemonic: "CppCompile".to_owned(),
                output: "on stderr\non stdout\n".to_owned(),
            }]
        );
    }

    #[test]
    fn tells_a_command_line_target_from_a_dependency() {
        let evidence = collected(
            concat!(
                r#"{"id":{"pattern":{"pattern":["//a:x"]}},"aborted":{"reason":"LOADING_FAILURE","description":"first"}}"#,
                "\n",
                r#"{"id":{"unconfiguredLabel":{"label":"//a:y"}},"aborted":{"reason":"LOADING_FAILURE","description":"second"}}"#,
                "\n",
                r#"{"id":{"targetConfigured":{"label":"//a:z"}},"aborted":{"reason":"ANALYSIS_FAILURE","description":"other kind"}}"#,
                "\n",
                r#"{"id":{"package":{"name":"//a"}},"aborted":{"reason":"SKIPPED","description":"skipped"}}"#,
            ),
            &Files(HashMap::new()),
        );
        assert_eq!(
            evidence.load_errors,
            [(true, "first"), (false, "second")].map(|(command_line, message)| LoadError {
                command_line,
                message: message.to_owned(),
            })
        );
    }

    #[test]
    fn reads_a_lost_server_or_analysis_and_nothing_from_events_without_one() {
        let names = |found: &[&str]| found.iter().map(|name| (*name).to_owned()).collect();
        for (start, want) in [
            ("", None),
            (r#""serverStart":{}"#, None),
            (r#""serverStart":{"reason":"NO_DAEMON"}"#, None),
            (
                r#""serverStart":{"reason":"NEW_OPTIONS","changedStartupOptions":["host_jvm_args"]}"#,
                Some(ServerLoss::NewOptions(names(&["host_jvm_args"]))),
            ),
            (
                r#""serverStart":{"reason":"NEW_VERSION"}"#,
                Some(ServerLoss::NewVersion),
            ),
            (
                r#""serverStart":{"reason":"SERVER_UNRESPONSIVE"}"#,
                Some(ServerLoss::Unresponsive),
            ),
        ] {
            let json = format!(r#"{{"id":{{"started":{{}}}},"started":{{{start}}}}}"#);
            let evidence = collected(&json, &Files(HashMap::new()));
            assert_eq!((evidence.server, evidence.analysis), (want, None), "{json}");
        }
        for (discard, want) in [
            ("", None),
            (r#""analysisCacheDiscard":{}"#, Some(AnalysisLoss::Other)),
            (
                r#""analysisCacheDiscard":{"reason":"OPTIONS_CHANGED","changedOptions":["copt","//a:flag"]}"#,
                Some(AnalysisLoss::OptionsChanged(names(&["copt", "//a:flag"]))),
            ),
            (
                r#""analysisCacheDiscard":{"reason":"DISCARDED_BY_PREVIOUS_BUILD"}"#,
                Some(AnalysisLoss::PreviousBuild),
            ),
            (
                r#""analysisCacheDiscard":{"reason":"OTHER_CONFIGURATION_CHANGE"}"#,
                Some(AnalysisLoss::Other),
            ),
        ] {
            let json = format!(r#"{{"id":{{"buildMetrics":{{}}}},"buildMetrics":{{{discard}}}}}"#);
            let evidence = collected(&json, &Files(HashMap::new()));
            assert_eq!((evidence.server, evidence.analysis), (None, want), "{json}");
        }
    }

    #[test]
    fn names_the_incompatible_target_only_when_that_failed_the_build() {
        for (code, want) in [
            ("INCOMPATIBLE_TARGET_REQUESTED", Some("//a:mac")),
            ("NOT_ALL_TARGETS_ANALYZED", None),
        ] {
            let json = [
                r#"{"id":{"targetConfigured":{"label":"//a:mac"}},"configured":{"targetKind":"r rule"}}"#.to_owned(),
                r#"{"id":{"targetConfigured":{"label":"//a:mac"}},"aborted":{"reason":"ANALYSIS_FAILURE"}}"#.to_owned(),
                format!(r#"{{"id":{{"buildFinished":{{}}}},"finished":{{"failureDetail":{{"analysis":{{"code":"{code}"}}}}}}}}"#),
            ]
            .join("\n");
            let evidence = collected(&json, &Files(HashMap::new()));
            assert_eq!(evidence.incompatible_target.as_deref(), want, "{code}");
            assert_eq!(evidence.load_errors, [], "{code}");
        }
    }

    #[test]
    fn takes_the_place_and_toolchain_from_the_failure_detail() {
        let finished = |detail: &str| {
            let json = format!(
                r#"{{"id":{{"buildFinished":{{}}}},"finished":{{"failureDetail":{detail}}}}}"#
            );
            collected(&json, &Files(HashMap::new()))
        };
        let toolchain = finished(
            r#"{"location":{"file":"/w/a/BUILD","line":3},"subject":"//t:type","toolchain":{"code":"NO_MATCHING_TOOLCHAIN"}}"#,
        );
        assert_eq!(
            toolchain.location,
            Some(SourcePlace {
                file: "/w/a/BUILD".to_owned(),
                line: 3
            })
        );
        assert_eq!(toolchain.unmatched_toolchain.as_deref(), Some("//t:type"));
        let action = finished(
            r#"{"location":{"file":"/w/a/BUILD","line":3},"subject":"//a:x","spawn":{"code":"NON_ZERO_EXIT"}}"#,
        );
        assert_eq!(action, FailureEvidence::default());
    }
}
