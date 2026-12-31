use std::collections::HashMap;
use std::io::BufRead;

use build_event_stream_proto::failure_details_proto::failure_details::FailureDetail;
use build_event_stream_proto::failure_details_proto::failure_details::analysis::Code as AnalysisCode;
use build_event_stream_proto::failure_details_proto::failure_details::failure_detail::Category;
use build_event_stream_proto::failure_details_proto::failure_details::target_patterns::Code as PatternCode;
use build_event_stream_proto::failure_details_proto::failure_details::toolchain::Code as ToolchainCode;

use super::proto::aborted::AbortReason;
use super::proto::build_event::Payload;
use super::proto::build_event_id::{self, Id};
use super::proto::build_metrics::{AnalysisCacheDiscard, analysis_cache_discard};
use super::proto::{File, ServerStart, file, server_start};
use super::{
    ArtifactReader, BepError, file_uri_to_path, is_bytestream_uri, visit_kinds_or_aborted,
};

const KEEP_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError {
    pub command_line: bool,
    pub location: Option<SourcePlace>,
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
pub struct FailureEvidence {
    pub action_output: String,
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
        Id::BuildFinished(build_event_id::BuildFinishedId::default()),
        Id::BuildMetrics(build_event_id::BuildMetricsId::default()),
    ];
    let aborted_kinds = [
        Id::Pattern(build_event_id::PatternExpandedId::default()),
        Id::UnconfiguredLabel(build_event_id::UnconfiguredLabelId::default()),
        Id::ConfiguredLabel(build_event_id::ConfiguredLabelId::default()),
        Id::Package(build_event_id::PackageId::default()),
        Id::TargetConfigured(build_event_id::TargetConfiguredId::default()),
        Id::TargetCompleted(build_event_id::TargetCompletedId::default()),
    ];
    let mut evidence = FailureEvidence::default();
    let mut aborted_details = Vec::new();
    let mut broken_packages = HashMap::new();
    let mut load_details = Vec::new();
    let mut finished_detail = None;
    visit_kinds_or_aborted(reader, &kinds, &aborted_kinds, |event| {
        let id = event.id.and_then(|found| found.id);
        match event.payload {
            Some(Payload::Started(started)) => {
                evidence.server = started.server_start.and_then(server_loss);
            }
            Some(Payload::BuildMetrics(metrics)) => {
                evidence.analysis = metrics.analysis_cache_discard.map(analysis_loss);
            }
            Some(Payload::Action(action)) if !action.success => {
                for output in [action.stderr.as_ref(), action.stdout.as_ref()] {
                    keep(&mut evidence.action_output, output, artifacts);
                }
            }
            Some(Payload::Aborted(aborted)) => {
                let failed = matches!(
                    aborted.reason(),
                    AbortReason::LoadingFailure | AbortReason::AnalysisFailure
                );
                if !failed {
                    return false;
                }
                if let Some(Id::Package(package)) = &id
                    && let Some(at) = aborted.failure_detail.as_ref().and_then(place)
                {
                    let _first = broken_packages
                        .entry(package.name.clone())
                        .or_insert_with(|| (aborted.description.clone(), at));
                }
                let is_target =
                    matches!(id, Some(Id::TargetConfigured(_) | Id::TargetCompleted(_)));
                if !is_target && !aborted.description.is_empty() {
                    load_details.push(aborted.failure_detail.clone());
                    evidence.load_errors.push(LoadError {
                        command_line: matches!(id, Some(Id::Pattern(_))),
                        location: None,
                        message: aborted.description,
                    });
                }
                aborted_details.extend(aborted.failure_detail);
            }
            Some(Payload::Finished(finished)) => finished_detail = finished.failure_detail,
            _ => {}
        }
        false
    })?;
    let users = users_by_subject(&aborted_details);
    for (error, detail) in evidence.load_errors.iter_mut().zip(&load_details) {
        error.location = detail.as_ref().and_then(|own| {
            place(own)
                .or_else(|| place_of_package(own, &broken_packages))
                .or_else(|| {
                    (!error.command_line)
                        .then(|| place_of_user(own, &users))
                        .flatten()
                })
        });
    }
    let cause = finished_detail.and_then(|finished| {
        if sums_up_targets(&finished) {
            most_specific(&aborted_details).cloned()
        } else {
            Some(finished)
        }
    });
    if let Some(detail) = cause {
        evidence.incompatible_target = incompatible_target(&detail);
        evidence.location = place(&detail);
        evidence.unmatched_toolchain = unmatched_toolchain(&detail);
    }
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

fn keep(kept: &mut String, output: Option<&File>, artifacts: &dyn ArtifactReader) {
    let Some(file::File::Uri(uri)) = output.and_then(|found| found.file.as_ref()) else {
        return;
    };
    if is_bytestream_uri(uri) {
        return;
    }
    let Some(bytes) = file_uri_to_path(uri)
        .ok()
        .and_then(|path| artifacts.read_artifact(&path).ok())
    else {
        return;
    };
    kept.push_str(&String::from_utf8_lossy(&bytes));
    if !kept.ends_with('\n') {
        kept.push('\n');
    }
    let excess = kept.len().saturating_sub(KEEP_BYTES);
    let cut = (excess..kept.len())
        .find(|at| kept.is_char_boundary(*at))
        .unwrap_or(kept.len());
    drop(kept.drain(..cut));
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

fn place_of_package(
    own: &FailureDetail,
    broken_packages: &HashMap<String, (String, SourcePlace)>,
) -> Option<SourcePlace> {
    let (package, _) = own.subject.split_once(':')?;
    let (message, at) = broken_packages.get(package)?;
    message
        .contains(&format!("'{}'", own.subject))
        .then(|| at.clone())
}

type Users<'details> = HashMap<&'details str, Vec<(&'details Option<Category>, SourcePlace)>>;

fn users_by_subject(details: &[FailureDetail]) -> Users<'_> {
    let mut users = Users::new();
    for detail in details.iter().filter(|detail| !detail.subject.is_empty()) {
        if let Some(at) = place(detail) {
            let same_subject = users.entry(&detail.subject).or_default();
            if same_subject
                .iter()
                .all(|(kind, _)| **kind != detail.category)
            {
                same_subject.push((&detail.category, at));
            }
        }
    }
    users
}

fn place_of_user(own: &FailureDetail, users: &Users<'_>) -> Option<SourcePlace> {
    users
        .get(own.subject.as_str())?
        .iter()
        .find(|(kind, _)| **kind == own.category)
        .map(|(_, at)| at.clone())
}

fn sums_up_targets(detail: &FailureDetail) -> bool {
    match detail.category {
        Some(Category::Analysis(ref analysis)) => matches!(
            analysis.code(),
            AnalysisCode::GenericLoadingPhaseFailure | AnalysisCode::NotAllTargetsAnalyzed
        ),
        Some(Category::TargetPatterns(ref patterns)) => {
            patterns.code() == PatternCode::TargetPatternParseFailure
        }
        _ => false,
    }
}

fn most_specific(details: &[FailureDetail]) -> Option<&FailureDetail> {
    details
        .iter()
        .find(|detail| {
            incompatible_target(detail).is_some() || unmatched_toolchain(detail).is_some()
        })
        .or_else(|| details.iter().find(|detail| place(detail).is_some()))
}

fn incompatible_target(detail: &FailureDetail) -> Option<String> {
    let incompatible = matches!(
        detail.category,
        Some(Category::Analysis(ref analysis))
            if analysis.code() == AnalysisCode::IncompatibleTargetRequested
    );
    incompatible.then(|| subject(detail)).flatten()
}

fn unmatched_toolchain(detail: &FailureDetail) -> Option<String> {
    let unmatched = matches!(
        detail.category,
        Some(Category::Toolchain(ref toolchain))
            if toolchain.code() == ToolchainCode::NoMatchingToolchain
    );
    unmatched.then(|| subject(detail)).flatten()
}

fn subject(detail: &FailureDetail) -> Option<String> {
    (!detail.subject.is_empty()).then(|| detail.subject.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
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
                r#"{{"id":{{"actionCompleted":{{"label":"//a:x"}}}},"action":{{"stderr":{{"uri":"{}"}},"stdout":{{"uri":"{}"}}}}}}"#,
                uri("err"),
                uri("out")
            ),
            format_args!(
                r#"{{"id":{{"actionCompleted":{{"label":"//a:y"}}}},"action":{{"success":true,"stderr":{{"uri":"{}"}}}}}}"#,
                uri("passed")
            ),
        );
        assert_eq!(
            collected(&json, &files).action_output,
            "on stderr\non stdout\n"
        );
    }

    #[test]
    fn tells_a_command_line_target_from_a_dependency() {
        let evidence = collected(
            concat!(
                r#"{"id":{"pattern":{"pattern":["//a:x"]}},"aborted":{"reason":"LOADING_FAILURE","description":"first","failureDetail":{"subject":"//a:x","packageLoading":{"code":"TARGET_MISSING"}}}}"#,
                "\n",
                r#"{"id":{"unconfiguredLabel":{"label":"//a:y"}},"aborted":{"reason":"LOADING_FAILURE","description":"second","failureDetail":{"subject":"//a:y","packageLoading":{"code":"TARGET_MISSING"}}}}"#,
                "\n",
                r#"{"id":{"package":{"name":"//s"}},"aborted":{"reason":"LOADING_FAILURE","description":"third","failureDetail":{"location":{"file":"/w/s/BUILD","line":1},"subject":"s","packageLoading":{"code":"SYNTAX_ERROR"}}}}"#,
                "\n",
                r#"{"id":{"pattern":{"pattern":["//s"]}},"aborted":{"reason":"LOADING_FAILURE","description":"fourth","failureDetail":{"subject":"//s:s","packageLoading":{"code":"TARGET_MISSING"}}}}"#,
                "\n",
                r#"{"id":{"package":{"name":"//l"}},"aborted":{"reason":"LOADING_FAILURE","description":"Label '//l:sub/bad' is invalid because 'l/sub' is a subpackage","failureDetail":{"location":{"file":"/w/l/BUILD","line":2},"subject":"l","packageLoading":{"code":"LABEL_CROSSES_PACKAGE_BOUNDARY"}}}}"#,
                "\n",
                r#"{"id":{"pattern":{"pattern":["//l:sub/bad"]}},"aborted":{"reason":"LOADING_FAILURE","description":"fifth","failureDetail":{"subject":"//l:sub/bad","packageLoading":{"code":"TARGET_MISSING"}}}}"#,
                "\n",
                r#"{"id":{"pattern":{"pattern":["//l:sub"]}},"aborted":{"reason":"LOADING_FAILURE","description":"sixth","failureDetail":{"subject":"//l:sub","packageLoading":{"code":"TARGET_MISSING"}}}}"#,
                "\n",
                r#"{"id":{"targetConfigured":{"label":"//a:v"}},"aborted":{"reason":"ANALYSIS_FAILURE","failureDetail":{"location":{"file":"/w/a/BUILD","line":9},"subject":"//a:y","toolchain":{"code":"NO_MATCHING_TOOLCHAIN"}}}}"#,
                "\n",
                r#"{"id":{"targetConfigured":{"label":"//a:z"}},"aborted":{"reason":"ANALYSIS_FAILURE","failureDetail":{"location":{"file":"/w/a/BUILD","line":3},"subject":"//a:y","packageLoading":{"code":"TARGET_MISSING"}}}}"#,
                "\n",
                r#"{"id":{"targetConfigured":{"label":"//a:u"}},"aborted":{"reason":"ANALYSIS_FAILURE","failureDetail":{"location":{"file":"/w/a/BUILD","line":5},"subject":"//a:x","packageLoading":{"code":"TARGET_MISSING"}}}}"#,
                "\n",
                r#"{"id":{"targetCompleted":{"label":"//a:w"}},"aborted":{"reason":"ANALYSIS_FAILURE","description":"other kind"}}"#,
                "\n",
                r#"{"id":{"package":{"name":"//a"}},"aborted":{"reason":"SKIPPED","description":"skipped"}}"#,
            ),
            &Files(HashMap::new()),
        );
        assert_eq!(
            evidence.load_errors,
            [
                (true, None, "first"),
                (false, Some(("/w/a/BUILD", 3)), "second"),
                (false, Some(("/w/s/BUILD", 1)), "third"),
                (true, None, "fourth"),
                (
                    false,
                    Some(("/w/l/BUILD", 2)),
                    "Label '//l:sub/bad' is invalid because 'l/sub' is a subpackage",
                ),
                (true, Some(("/w/l/BUILD", 2)), "fifth"),
                (true, None, "sixth"),
            ]
            .map(|(command_line, at, message)| LoadError {
                command_line,
                location: at.map(|(file, line)| SourcePlace {
                    file: file.to_owned(),
                    line,
                }),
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
    fn names_the_incompatible_target_and_not_another_failed_one() {
        let incompatible = r#""failureDetail":{"analysis":{"code":"INCOMPATIBLE_TARGET_REQUESTED"},"subject":"//a:mac"}"#;
        let several = r#""failureDetail":{"analysis":{"code":"NOT_ALL_TARGETS_ANALYZED"}}"#;
        let other = r#"{"id":{"targetConfigured":{"label":"//a:broken"}},"aborted":{"reason":"ANALYSIS_FAILURE","failureDetail":{"analysis":{"code":"CONFIGURED_VALUE_CREATION_FAILED"},"location":{"file":"/w/a/BUILD","line":3},"subject":"//a:broken"}}}"#;
        let broken_at = Some(SourcePlace {
            file: "/w/a/BUILD".to_owned(),
            line: 3,
        });
        for id in ["targetConfigured", "targetCompleted"] {
            let aborted = format!(
                r#"{{"id":{{"{id}":{{"label":"//a:mac"}}}},"aborted":{{"reason":"ANALYSIS_FAILURE",{incompatible}}}}}"#
            );
            for (events, detail, want, place) in [
                (
                    vec![other, aborted.as_str()],
                    several,
                    Some("//a:mac"),
                    None,
                ),
                (vec![aborted.as_str()], incompatible, Some("//a:mac"), None),
                (vec![other], several, None, broken_at.clone()),
            ] {
                let finished =
                    format!(r#"{{"id":{{"buildFinished":{{}}}},"finished":{{{detail}}}}}"#);
                let json = [events.as_slice(), &[finished.as_str()]]
                    .concat()
                    .join("\n");
                let evidence = collected(&json, &Files(HashMap::new()));
                assert_eq!(evidence.incompatible_target.as_deref(), want, "{json}");
                assert_eq!(evidence.location, place, "{json}");
                assert_eq!(evidence.load_errors, [], "{json}");
            }
        }
    }

    #[test]
    fn uses_a_failed_target_only_when_the_command_sums_up_its_targets() {
        let aborted = |line: u32, kind: &str| {
            format!(
                r#"{{"id":{{"targetConfigured":{{"label":"//a:x{line}"}}}},"aborted":{{"reason":"ANALYSIS_FAILURE","failureDetail":{{"location":{{"file":"/w/a/BUILD","line":{line}}},"subject":"//t:type{line}",{kind}}}}}}}"#
            )
        };
        let finished = |detail: &str| {
            format!(
                r#"{{"id":{{"buildFinished":{{}}}},"finished":{{"failureDetail":{{{detail}}}}}}}"#
            )
        };
        let toolchain = r#""toolchain":{"code":"NO_MATCHING_TOOLCHAIN"}"#;
        let at = |line| {
            Some(SourcePlace {
                file: "/w/a/BUILD".to_owned(),
                line,
            })
        };
        let own = format!(
            r#""location":{{"file":"/w/a/BUILD","line":9}},"subject":"//t:type9",{toolchain}"#
        );
        for (detail, location, subject) in [
            (
                r#""analysis":{"code":"NOT_ALL_TARGETS_ANALYZED"}"#,
                at(3),
                Some("//t:type3"),
            ),
            (
                r#""analysis":{"code":"GENERIC_LOADING_PHASE_FAILURE"}"#,
                at(3),
                Some("//t:type3"),
            ),
            (
                r#""targetPatterns":{"code":"TARGET_PATTERN_PARSE_FAILURE"}"#,
                at(3),
                Some("//t:type3"),
            ),
            (own.as_str(), at(9), Some("//t:type9")),
            (
                r#""location":{"file":"/w/a/BUILD","line":7},"spawn":{"code":"NON_ZERO_EXIT"}"#,
                None,
                None,
            ),
            (
                r#""execution":{"code":"ACTION_NOT_UP_TO_DATE"}"#,
                None,
                None,
            ),
        ] {
            let json = [
                aborted(3, toolchain),
                aborted(5, toolchain),
                finished(detail),
            ]
            .join("\n");
            let evidence = collected(&json, &Files(HashMap::new()));
            assert_eq!(evidence.location, location, "{json}");
            assert_eq!(evidence.unmatched_toolchain.as_deref(), subject, "{json}");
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
