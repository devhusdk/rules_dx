use alloc::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use super::ReportError;
use crate::args::{Command, ReportRequest};
use crate::plan::spec;
use dx_output::{OutputError, OutputMode, check_output_conflict};
use std::fs;
use std::fs::OpenOptions;
use std::io;
use std::process;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StandardFormat {
    Cyclonedx = 7,
    Failures = 4,
    Junit = 1,
    Lcov = 2,
    Results = 5,
    Sarif = 0,
    Sources = 3,
    Spdx = 6,
}

impl StandardFormat {
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sarif => "sarif",
            Self::Junit => "junit",
            Self::Lcov => "lcov",
            Self::Sources => "sources",
            Self::Failures => "failures",
            Self::Results => "results",
            Self::Spdx => "spdx",
            Self::Cyclonedx => "cyclonedx",
        }
    }

    #[must_use]
    #[inline]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "sarif" => Some(Self::Sarif),
            "junit" => Some(Self::Junit),
            "lcov" => Some(Self::Lcov),
            "sources" => Some(Self::Sources),
            "failures" => Some(Self::Failures),
            "results" => Some(Self::Results),
            "spdx" => Some(Self::Spdx),
            "cyclonedx" => Some(Self::Cyclonedx),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Destination {
    File(String) = 1,
    Stdout = 0,
}

impl Destination {
    #[must_use]
    #[inline]
    pub fn display(&self) -> &str {
        match *self {
            Self::Stdout => "-",
            Self::File(ref path) => path,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedReport {
    pub destination: Destination,
    pub format: StandardFormat,
    pub path: Option<PathBuf>,
}

#[must_use]
#[inline]
pub fn format_names(formats: &[StandardFormat]) -> Vec<&'static str> {
    formats.iter().map(|format| format.name()).collect()
}

#[must_use]
#[inline]
pub fn resolve_destination(workspace: &Path, raw: &str) -> PathBuf {
    let candidate = Path::new(raw);
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        workspace.join(candidate)
    };
    normalize_lexical(&joined)
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if out
                    .components()
                    .next_back()
                    .is_some_and(|last| matches!(last, Component::Normal(_)))
                {
                    let _popped = out.pop();
                } else if !out.has_root() {
                    out.push("..");
                }
            }
            other @ (Component::Prefix(_) | Component::RootDir | Component::Normal(_)) => {
                out.push(other.as_os_str());
            }
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

fn identity_key(resolved: &Path) -> PathBuf {
    let anchored = if let Ok(canonical) = fs::canonicalize(resolved) {
        canonical
    } else if let Some(parent) = resolved.parent() {
        match fs::canonicalize(parent) {
            Ok(canonical_parent) => match resolved.file_name() {
                Some(name) => canonical_parent.join(name),
                None => resolved.to_path_buf(),
            },
            Err(_) => resolved.to_path_buf(),
        }
    } else {
        resolved.to_path_buf()
    };
    let (Some(parent), Some(name)) = (anchored.parent(), anchored.file_name()) else {
        return anchored;
    };
    if directory_ignores_case(parent) {
        parent.join(name.to_string_lossy().to_lowercase())
    } else {
        anchored
    }
}

fn directory_ignores_case(dir: &Path) -> bool {
    probe_case_insensitive(dir).unwrap_or(cfg!(any(windows, target_os = "macos")))
}

fn probe_case_insensitive(dir: &Path) -> io::Result<bool> {
    let lower = format!(".dx-case-probe-{}-{}", process::id(), probe_counter());
    let probe = dir.join(&lower);
    drop(
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)?,
    );
    let found = dir.join(lower.to_uppercase()).exists();
    dx_atomic_fs::discard_file(&probe);
    Ok(found)
}

fn probe_counter() -> u64 {
    static COUNTER: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    COUNTER.fetch_add(1, core::sync::atomic::Ordering::Relaxed)
}

fn stdout_conflict(error: OutputError) -> ReportError {
    match error {
        OutputError::SecondStdoutReport => ReportError::MultipleStdoutReports,
        OutputError::ConflictingStdoutReport { mode } => {
            ReportError::StdoutReportConflictsMode { mode }
        }
        unexpected @ (OutputError::UnknownOutputMode { .. }
        | OutputError::EmptyField { .. }
        | OutputError::BadCommandMode { .. }
        | OutputError::BadSeverity { .. }
        | OutputError::BadSource { .. }
        | OutputError::BadAvailability { .. }
        | OutputError::BadValue { .. }
        | OutputError::BadThreshold { .. }
        | OutputError::BadColor { .. }
        | OutputError::BadPath { .. }
        | OutputError::BadDigest { .. }
        | OutputError::BadEdit { .. }
        | OutputError::RangeWithoutPath
        | OutputError::InvertedRange
        | OutputError::UnexpectedResolution
        | OutputError::MissingReason { .. }
        | OutputError::UnexpectedReason { .. }
        | OutputError::NotAnEvent
        | OutputError::UnregisteredEvent { .. }
        | OutputError::UnsupportedSchema { .. }
        | OutputError::Io { .. }
        | OutputError::BadCorrelation { .. }) => ReportError::UnexpectedOutputConflict {
            detail: unexpected.to_string(),
        },
    }
}

#[inline]
pub fn plan_reports(
    workspace: &Path,
    command: Command,
    requests: &[ReportRequest],
    mode: &OutputMode,
) -> Result<Vec<PlannedReport>, ReportError> {
    let entry = spec(command);
    let mut planned = Vec::with_capacity(requests.len());
    let mut seen = BTreeSet::new();
    let mut claimed: Vec<(PathBuf, String)> = Vec::new();
    for request in requests {
        let format = StandardFormat::parse(&request.format).ok_or_else(|| {
            ReportError::UnsupportedFormat {
                command: command.name(),
                format: request.format.clone(),
                supported: format_names(entry.reports),
            }
        })?;
        if !entry.reports.contains(&format) {
            return Err(ReportError::UnsupportedFormat {
                command: command.name(),
                format: request.format.clone(),
                supported: format_names(entry.reports),
            });
        }
        let destination = if request.destination == "-" {
            Destination::Stdout
        } else {
            Destination::File(request.destination.clone())
        };
        if !seen.insert((format, destination.clone())) {
            return Err(ReportError::DuplicateReport {
                format: format.name().to_owned(),
                destination: destination.display().to_owned(),
            });
        }
        let path = match destination {
            Destination::Stdout => None,
            Destination::File(ref raw) => {
                let resolved = resolve_destination(workspace, raw);
                let key = identity_key(&resolved);
                if let Some(found) = claimed.iter().find(|pair| pair.0 == key) {
                    let first = &found.1;
                    return Err(ReportError::ConflictingReports {
                        first: first.clone(),
                        second: format!("{}={}", request.format, request.destination),
                        destination: resolved.display().to_string(),
                    });
                }
                claimed.push((key, format!("{}={}", request.format, request.destination)));
                Some(resolved)
            }
        };
        planned.push(PlannedReport {
            destination,
            format,
            path,
        });
    }
    let stdout_reports = planned
        .iter()
        .filter(|report| report.destination == Destination::Stdout)
        .count();
    check_output_conflict(mode, stdout_reports).map_err(stdout_conflict)?;
    planned.sort_by(|left, right| {
        (left.format, left.destination.display()).cmp(&(right.format, right.destination.display()))
    });
    Ok(planned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_os_sys_core::fs::{link_dir, link_file};
    use dx_path::host::Os;

    #[test]
    fn standard_formats_keep_their_declared_order() {
        let declared = [
            StandardFormat::Sarif,
            StandardFormat::Junit,
            StandardFormat::Lcov,
            StandardFormat::Sources,
            StandardFormat::Failures,
            StandardFormat::Results,
            StandardFormat::Spdx,
            StandardFormat::Cyclonedx,
        ];
        let mut sorted = declared;
        sorted.reverse();
        sorted.sort();
        assert_eq!(sorted, declared);
    }

    #[test]
    fn destinations_order_stdout_before_files_then_by_path() {
        let file = |path: &str| Destination::File(path.to_owned());
        let mut found = vec![file("b"), Destination::Stdout, file("a")];
        found.sort();
        assert_eq!(found, vec![Destination::Stdout, file("a"), file("b")]);
    }

    fn requests(pairs: &[(&str, &str)]) -> Vec<ReportRequest> {
        pairs
            .iter()
            .map(|entry| {
                let (format, destination) = (&entry.0, &entry.1);
                ReportRequest {
                    format: (*format).to_owned(),
                    destination: (*destination).to_owned(),
                }
            })
            .collect()
    }

    fn text_mode() -> OutputMode {
        OutputMode::Text { quiet: false }
    }

    fn workspace() -> dx_test_scratch::TempDir {
        dx_test_scratch::tempdir("dx-plan-")
    }

    #[test]
    fn file_reports_plan_in_destination_order() {
        let workspace = workspace();
        let got = plan_reports(
            workspace.path(),
            Command::Lint,
            &requests(&[("sarif", "b.sarif"), ("sarif", "a.sarif")]),
            &text_mode(),
        )
        .expect("plan");
        assert_eq!(
            got.iter()
                .map(|report| report.destination.display().to_owned())
                .collect::<Vec<_>>(),
            vec!["a.sarif".to_owned(), "b.sarif".to_owned()]
        );
        assert_eq!(
            got.iter()
                .map(|report| report.path.clone().expect("resolved"))
                .collect::<Vec<_>>(),
            vec![
                workspace.path().join("a.sarif"),
                workspace.path().join("b.sarif"),
            ]
        );
    }

    #[test]
    fn stdout_report_plans_with_text_mode() {
        let workspace = workspace();
        let got = plan_reports(
            workspace.path(),
            Command::Typecheck,
            &requests(&[("sarif", "-")]),
            &text_mode(),
        )
        .expect("plan");
        assert_eq!(
            got,
            vec![PlannedReport {
                destination: Destination::Stdout,
                format: StandardFormat::Sarif,
                path: None,
            }]
        );
    }

    #[test]
    fn stdout_report_conflicts_with_diff_and_json_modes() {
        let workspace = workspace();
        for mode in [OutputMode::Diff, OutputMode::Json] {
            assert_eq!(
                plan_reports(
                    workspace.path(),
                    Command::Lint,
                    &requests(&[("sarif", "-")]),
                    &mode
                ),
                Err(ReportError::StdoutReportConflictsMode { mode: mode.name() })
            );
        }
        assert_eq!(
            plan_reports(
                workspace.path(),
                Command::Lint,
                &requests(&[("sarif", "-"), ("sarif", "second.sarif")]),
                &text_mode(),
            ),
            Ok(vec![
                PlannedReport {
                    destination: Destination::Stdout,
                    format: StandardFormat::Sarif,
                    path: None,
                },
                PlannedReport {
                    destination: Destination::File("second.sarif".to_owned()),
                    format: StandardFormat::Sarif,
                    path: Some(workspace.path().join("second.sarif")),
                },
            ])
        );
    }

    #[test]
    fn planning_rejects_duplicates_and_second_stdout() {
        let workspace = workspace();
        assert_eq!(
            plan_reports(
                workspace.path(),
                Command::Lint,
                &requests(&[("sarif", "a.sarif"), ("sarif", "a.sarif")]),
                &text_mode(),
            ),
            Err(ReportError::DuplicateReport {
                format: "sarif".to_owned(),
                destination: "a.sarif".to_owned(),
            })
        );
        assert_eq!(
            plan_reports(
                workspace.path(),
                Command::Lint,
                &requests(&[("sarif", "-"), ("sarif", "-")]),
                &text_mode(),
            ),
            Err(ReportError::DuplicateReport {
                format: "sarif".to_owned(),
                destination: "-".to_owned(),
            })
        );
    }

    #[test]
    fn planning_rejects_unsupported_formats() {
        let workspace = workspace();
        assert_eq!(
            plan_reports(
                workspace.path(),
                Command::Lint,
                &requests(&[("junit", "a.xml")]),
                &text_mode(),
            ),
            Err(ReportError::UnsupportedFormat {
                command: "lint",
                format: "junit".to_owned(),
                supported: vec!["sarif"],
            })
        );
        assert_eq!(
            plan_reports(
                workspace.path(),
                Command::Format,
                &requests(&[("sarif", "a.sarif")]),
                &text_mode(),
            ),
            Err(ReportError::UnsupportedFormat {
                command: "format",
                format: "sarif".to_owned(),
                supported: vec![],
            })
        );
        assert_eq!(
            plan_reports(workspace.path(), Command::Format, &[], &text_mode())
                .expect("plan")
                .len(),
            0
        );
    }

    #[test]
    fn error_display_reports_variant() {
        assert_eq!(
            stdout_conflict(OutputError::SecondStdoutReport),
            ReportError::MultipleStdoutReports
        );
        let boom = || "boom".to_owned();
        for (err, want) in [
            (
                ReportError::UnsupportedFormat {
                    command: "lint",
                    format: "junit".to_owned(),
                    supported: vec![],
                },
                "unsupported report format \"junit\" for lint: no standard report exists",
            ),
            (
                ReportError::UnsupportedFormat {
                    command: "lint",
                    format: "junit".to_owned(),
                    supported: vec!["sarif", "failures"],
                },
                "unsupported report format \"junit\" for lint: want sarif|failures",
            ),
            (
                ReportError::DuplicateReport {
                    format: "sarif".to_owned(),
                    destination: "out.sarif".to_owned(),
                },
                "duplicate report sarif for destination out.sarif",
            ),
            (
                ReportError::ConflictingReports {
                    first: r"failures=C:\w\out.json".to_owned(),
                    second: r"junit=C:\w\.\out.json".to_owned(),
                    destination: r"C:\w\out.json".to_owned(),
                },
                r"conflicting reports failures=C:\w\out.json and junit=C:\w\.\out.json resolve to the same file C:\w\out.json: use distinct destinations",
            ),
            (
                ReportError::MultipleStdoutReports,
                "more than one standard report targets stdout",
            ),
            (
                ReportError::StdoutReportConflictsMode { mode: "diff" },
                "a stdout report conflicts with --output diff: use --output text or a file destination",
            ),
            (
                ReportError::InvalidFinding {
                    detail: "empty tool",
                },
                "invalid finding for SARIF export: empty tool",
            ),
            (
                ReportError::RangeWithoutPath,
                "a byte range without a path cannot be located",
            ),
            (
                ReportError::InvertedRange,
                "a byte range starts after its end",
            ),
            (
                ReportError::MissingSnapshot {
                    path: "src/a.py".to_owned(),
                },
                "missing source snapshot for ranged finding in \"src/a.py\"",
            ),
            (
                ReportError::StaleSnapshot {
                    path: "src/a.py".to_owned(),
                },
                "src/a.py changed after the tools read it",
            ),
            (
                ReportError::UnreadableSnapshot {
                    path: r"src\a b.py".to_owned(),
                    reason: "No such file or directory (os error 2)".to_owned(),
                },
                r"cannot read src\a b.py: No such file or directory (os error 2)",
            ),
            (
                ReportError::NonUtf8Snapshot {
                    path: "src/a.py".to_owned(),
                    offset: 3,
                },
                "src/a.py is not UTF-8 (invalid byte at offset 3)",
            ),
            (
                ReportError::UnknownTool {
                    tool: "other".to_owned(),
                },
                "finding references unknown tool \"other\"",
            ),
            (
                ReportError::BadOffset {
                    path: "src/a.py".to_owned(),
                    offset: 1,
                },
                "byte offset 1 is not a character boundary in \"src/a.py\"",
            ),
            (
                ReportError::InvalidJunit { detail: boom() },
                "invalid Bazel test XML artifact: boom",
            ),
            (
                ReportError::InvalidLcov { detail: boom() },
                "invalid Bazel combined LCOV tracefile: boom",
            ),
            (
                ReportError::UnexpectedOutputConflict {
                    detail: "unknown output mode \"xml\"".to_owned(),
                },
                "unexpected output conflict: unknown output mode \"xml\"",
            ),
            (
                ReportError::JunitRender { detail: boom() },
                "junit report serialization failed: boom",
            ),
            (
                ReportError::Fingerprint(dx_fingerprint::FingerprintError::Json { detail: boom() }),
                "fingerprint JSON serializes: boom",
            ),
        ] {
            assert_eq!(err.to_string(), want);
        }
    }

    #[test]
    fn unexpected_output_conflicts_fail_closed_typed() {
        assert_eq!(
            stdout_conflict(OutputError::UnknownOutputMode {
                value: "xml".to_owned(),
            }),
            ReportError::UnexpectedOutputConflict {
                detail: "unknown output mode \"xml\"".to_owned(),
            }
        );
        assert_eq!(
            stdout_conflict(OutputError::BadDigest {
                field: "d",
                value: "zz".to_owned(),
            }),
            ReportError::UnexpectedOutputConflict {
                detail: "invalid digest for d \"zz\"".to_owned(),
            }
        );
    }

    #[test]
    fn unknown_format_is_unsupported_before_registry() {
        let workspace = workspace();
        let err = plan_reports(
            workspace.path(),
            Command::Lint,
            &requests(&[("bogus", "a.xml")]),
            &text_mode(),
        )
        .expect_err("bogus");
        assert_eq!(
            err,
            ReportError::UnsupportedFormat {
                command: "lint",
                format: "bogus".to_owned(),
                supported: vec!["sarif"],
            }
        );
    }

    #[test]
    fn execution_gaps_report_matrix_is_wont_fix() {
        let workspace = workspace();
        for (command, format) in [
            (Command::Lint, "sarif"),
            (Command::Typecheck, "sarif"),
            (Command::Check, "sarif"),
            (Command::Test, "junit"),
            (Command::Coverage, "lcov"),
            (Command::Coverage, "sources"),
            (Command::Security, "sarif"),
            (Command::License, "sarif"),
        ] {
            drop(
                plan_reports(
                    workspace.path(),
                    command,
                    &requests(&[(format, "out.dat")]),
                    &text_mode(),
                )
                .expect("supported combo must plan"),
            );
        }
        for (command, format) in [
            (Command::Lint, "junit"),
            (Command::Test, "sarif"),
            (Command::Test, "sources"),
            (Command::Coverage, "sarif"),
            (Command::Build, "sarif"),
            (Command::Format, "sarif"),
            (Command::Generate, "sarif"),
            (Command::Update, "sarif"),
            (Command::Run, "junit"),
        ] {
            let err = plan_reports(
                workspace.path(),
                command,
                &requests(&[(format, "out.dat")]),
                &text_mode(),
            )
            .expect_err("unsupported combo must fail");
            let want = spec(command);
            assert_eq!(
                err,
                ReportError::UnsupportedFormat {
                    command: command.name(),
                    format: format.to_owned(),
                    supported: format_names(want.reports),
                },
                "{command:?} {format} must stay unsupported"
            );
        }
        assert_eq!(spec(Command::Format).reports, []);
    }

    #[test]
    fn planning_rejects_cross_format_collisions() {
        let workspace = workspace();
        let err = plan_reports(
            workspace.path(),
            Command::Test,
            &requests(&[("failures", "out.json"), ("junit", "out.json")]),
            &text_mode(),
        )
        .expect_err("cross-format collision");
        assert_eq!(
            err,
            ReportError::ConflictingReports {
                first: "failures=out.json".to_owned(),
                second: "junit=out.json".to_owned(),
                destination: workspace.path().join("out.json").display().to_string(),
            }
        );
        assert!(format!("{err}").contains("same file"), "{err}");
    }

    #[test]
    fn planning_rejects_relative_alias_collisions() {
        let workspace = workspace();
        for alias in ["./a.sarif", "sub/../a.sarif", "sub//../a.sarif"] {
            let err = plan_reports(
                workspace.path(),
                Command::Lint,
                &requests(&[("sarif", "a.sarif"), ("sarif", alias)]),
                &text_mode(),
            )
            .expect_err("alias collision");
            assert_eq!(
                err,
                ReportError::ConflictingReports {
                    first: "sarif=a.sarif".to_owned(),
                    second: format!("sarif={alias}"),
                    destination: workspace.path().join("a.sarif").display().to_string(),
                },
                "alias {alias} must collide"
            );
        }
    }

    #[test]
    fn planning_rejects_absolute_and_relative_aliases() {
        let workspace = workspace();
        let absolute = workspace.path().join("out.sarif").display().to_string();
        let err = plan_reports(
            workspace.path(),
            Command::Lint,
            &requests(&[("sarif", "out.sarif"), ("sarif", &absolute)]),
            &text_mode(),
        )
        .expect_err("absolute alias collision");
        assert_eq!(
            err,
            ReportError::ConflictingReports {
                first: "sarif=out.sarif".to_owned(),
                second: format!("sarif={absolute}"),
                destination: absolute,
            }
        );
    }

    #[test]
    fn planning_accepts_distinct_files_with_resolved_paths() {
        let workspace = workspace();
        let got = plan_reports(
            workspace.path(),
            Command::Test,
            &requests(&[("junit", "a.json"), ("failures", "b.json")]),
            &text_mode(),
        )
        .expect("distinct files plan");
        assert_eq!(
            got.iter()
                .map(|report| report.path.clone().expect("resolved"))
                .collect::<Vec<_>>(),
            vec![
                workspace.path().join("a.json"),
                workspace.path().join("b.json"),
            ]
        );
    }

    #[test]
    fn resolve_destination_anchors_relative_paths_to_the_workspace() {
        let workspace = workspace();
        assert_eq!(
            resolve_destination(workspace.path(), "out.sarif"),
            workspace.path().join("out.sarif")
        );
        assert_eq!(
            resolve_destination(workspace.path(), "./sub/../out.sarif"),
            workspace.path().join("out.sarif")
        );
        let absolute = workspace.path().join("out.sarif").display().to_string();
        assert_eq!(
            resolve_destination(workspace.path(), &absolute),
            workspace.path().join("out.sarif")
        );
        let outside = workspace
            .path()
            .parent()
            .expect("workspace parent")
            .join("shared-out.sarif")
            .display()
            .to_string();
        assert_eq!(
            resolve_destination(workspace.path(), "../shared-out.sarif")
                .display()
                .to_string(),
            outside
        );
    }

    #[test]
    fn planning_rejects_link_alias_collisions() {
        let workspace = workspace();
        let root = workspace.path();
        fs::create_dir_all(root.join("real")).expect("real dir");
        link_dir(&root.join("real"), &root.join("link")).expect("directory link");
        let mut aliases = vec![["real/out.sarif", "link/out.sarif"]];
        if Os::host() != Os::Windows {
            fs::write(root.join("real.sarif"), "{}\n").expect("real");
            link_file(&root.join("real.sarif"), &root.join("link.sarif")).expect("file link");
            aliases.push(["real.sarif", "link.sarif"]);
        }
        for [real, link] in aliases {
            let err = plan_reports(
                root,
                Command::Lint,
                &requests(&[("sarif", real), ("sarif", link)]),
                &text_mode(),
            )
            .expect_err("link collision");
            assert!(
                matches!(err, ReportError::ConflictingReports { .. }),
                "{link} must collide with {real}: {err}"
            );
        }
    }

    #[test]
    fn planning_treats_case_variants_by_directory_case_sensitivity() {
        let workspace = workspace();
        let result = plan_reports(
            workspace.path(),
            Command::Lint,
            &requests(&[("sarif", "out.sarif"), ("sarif", "OUT.sarif")]),
            &text_mode(),
        );
        let ignores_case = directory_ignores_case(&fs::canonicalize(workspace.path()).unwrap());
        if ignores_case {
            assert!(
                matches!(result, Err(ReportError::ConflictingReports { .. })),
                "case variants collide on a case-insensitive directory"
            );
        } else {
            let _planned = result.expect("case variants stay distinct here");
        }
    }
}
