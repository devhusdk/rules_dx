use dx_bep::{EventGap, EventLedger, configured_target, for_each_event};
use dx_error::notice::NoticeCode;
use dx_exec_core::common::emit_built;
use dx_output::{NoticeEvent, OutputMode, SkippedTargets, skipped_event};
use dx_plan::plan::host_platform_key;
use dx_platform_names::PLATFORM_LABEL_PREFIXES;
use dx_platforms::UNSUPPORTED_HOSTS;
use dx_unsupported::{HUB_TOOLS, LANGUAGES, LIMITS, Reasons, Subject};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufReader, Write};
use std::path::Path;

#[must_use]
#[inline]
pub fn read_skipped(bep: &Path) -> Vec<EventGap> {
    let Ok(file) = File::open(bep) else {
        return Vec::new();
    };
    let mut ledger = EventLedger::default();
    let mut libraries = BTreeSet::new();
    let _read = for_each_event(BufReader::new(file), |event| {
        if let Some((label, kind)) = configured_target(&event)
            && (kind.ends_with("library rule") || kind.ends_with("library_forward rule"))
        {
            let _new = libraries.insert(label.to_owned());
        }
        ledger.observe(&event);
    });
    ledger
        .gaps(&["targetCompleted"])
        .into_iter()
        .filter(|gap| gap.is_skipped() && gap.aspect.is_none())
        .filter(|gap| !waits_for_a_dep_group(gap, &libraries))
        .collect()
}

fn waits_for_a_dep_group(gap: &EventGap, libraries: &BTreeSet<String>) -> bool {
    let is_library = gap
        .label
        .as_ref()
        .is_some_and(|label| libraries.contains(label));
    is_library && gap.detail.as_deref().and_then(ungrouped_package).is_some()
}

fn ungrouped_package(detail: &str) -> Option<&str> {
    let (dependency, constraint) = detail.lines().last()?.split_once("<-- ")?;
    let (repository, target) = dependency.trim_start().split_once("//")?;
    let (package, _) = target.split_once(':')?;
    (repository.contains("++uv+") && constraint.ends_with("constraint @@platforms//:incompatible"))
        .then_some(package)
}

#[inline]
pub fn skip_subjects() -> impl Iterator<Item = &'static Subject> {
    LANGUAGES.iter().chain(HUB_TOOLS).chain(LIMITS)
}

#[inline]
#[must_use]
pub fn unsupported_reason(message: &str, host: &str) -> Option<String> {
    if !message.contains("explicitly requested") {
        return None;
    }
    subject_reason(message, host)
}

fn skip_reason(detail: &str, host: &str) -> Option<String> {
    subject_reason(detail, host).or_else(|| {
        if let Some(package) = ungrouped_package(detail) {
            return Some(format!("its dep_group lacks {package}"));
        }
        let (_, unmet) = detail.rsplit_once("<-- ")?;
        Some(unmet.trim().to_owned())
    })
}

#[inline]
#[must_use]
pub fn gap_reason(gap: &EventGap, platform: Option<&str>) -> Option<String> {
    let host = host_platform_key().unwrap_or_default();
    skip_reason(gap.detail.as_ref()?, platform.unwrap_or(&host))
}

fn subject_reason(message: &str, host: &str) -> Option<String> {
    let subject = skip_subjects().find(|subject| {
        message.contains(&format!("//core/platforms:{}_unsupported", subject.name))
    })?;
    let title = subject.title;
    let target = target_platform(message);
    [target, Some((host, host))]
        .into_iter()
        .flatten()
        .find_map(|(name, row)| {
            reason_on(subject.reasons, row)
                .or_else(|| reason_on(&UNSUPPORTED_HOSTS, row))
                .map(|reason| not_supported(title, name, reason))
        })
        .or_else(|| {
            Some(match target {
                Some((name, row)) if subject.platforms.contains(&row) => format!(
                    "{title} is supported on {name}, but this target needs a host or a tool that is not available here"
                ),
                _ => format!(
                    "{title} is not supported on {}; it runs on {}",
                    target.map_or("this platform", |(name, _)| name),
                    subject.platforms.join(", ")
                ),
            })
        })
}

fn target_platform(message: &str) -> Option<(&'static str, &'static str)> {
    let (_, printed) = message.rsplit_once("target platform (")?;
    let (_, label) = printed.split_once("//")?;
    let mut matching: Vec<_> = PLATFORM_LABEL_PREFIXES
        .iter()
        .filter(|entry| label.starts_with(entry.0))
        .collect();
    matching.sort_by_key(|entry| entry.0.len());
    Some((matching.last()?.1, matching.first()?.1))
}

fn reason_on(reasons: Reasons, row: &str) -> Option<&'static str> {
    reasons
        .iter()
        .find_map(|&(platform, reason)| (platform == row).then_some(reason))
}

fn not_supported(title: &str, platform: &str, reason: &str) -> String {
    format!("{title} is not supported on {platform}. Reason: {reason}")
}

#[inline]
#[must_use]
pub fn unsupported_on(name: &str, reasons: Reasons, host: &str) -> Option<String> {
    reason_on(reasons, host).map(|reason| not_supported(name, host, reason))
}

#[inline]
#[must_use]
pub fn skip_reason_on(subject: &Subject, host: &str) -> Option<String> {
    if subject.platforms.is_empty() {
        return reason_on(subject.reasons, host)
            .map(|reason| format!("{} can be skipped. Reason: {reason}", subject.title));
    }
    unsupported_on(subject.title, subject.reasons, host)
}

#[inline]
pub fn skipped_notice(
    output: OutputMode,
    platform: Option<&str>,
    out: &mut dyn Write,
    err: &mut dyn Write,
    skipped: &[EventGap],
) -> Result<(), i32> {
    let (ungrouped, incompatible): (Vec<&EventGap>, Vec<&EventGap>) = skipped
        .iter()
        .filter(|gap| gap.label.is_some())
        .partition(|gap| gap.detail.as_deref().and_then(ungrouped_package).is_some());
    if !incompatible.is_empty() {
        let message = format!(
            "skipped {} incompatible with {}; dx status --all lists what it lacks",
            counted(&incompatible),
            platform.unwrap_or("this platform")
        );
        report_skipped(output, platform, out, err, &incompatible, message)?;
    }
    let example = ungrouped
        .iter()
        .filter_map(|gap| {
            Some((
                gap.label.as_deref()?,
                ungrouped_package(gap.detail.as_ref()?)?,
            ))
        })
        .min();
    if let Some((label, package)) = example {
        let message = format!(
            "skipped {} whose dep_group lacks a package, such as {package} for {label}; dx generate --apply sets the dep_group",
            counted(&ungrouped)
        );
        report_skipped(output, platform, out, err, &ungrouped, message)?;
    }
    Ok(())
}

fn counted(gaps: &[&EventGap]) -> String {
    let labels: BTreeSet<_> = gaps.iter().map(|gap| &gap.label).collect();
    let noun = if labels.len() == 1 {
        "target"
    } else {
        "targets"
    };
    format!("{} {noun}", labels.len())
}

fn report_skipped(
    output: OutputMode,
    platform: Option<&str>,
    out: &mut dyn Write,
    err: &mut dyn Write,
    skipped: &[&EventGap],
    message: String,
) -> Result<(), i32> {
    match output {
        OutputMode::Json => {
            let mut reasons: BTreeMap<Option<String>, BTreeSet<String>> = BTreeMap::new();
            for gap in skipped {
                let Some(label) = gap.label.clone() else {
                    continue;
                };
                let reason = gap_reason(gap, platform);
                let _new = reasons.entry(reason).or_default().insert(label);
            }
            let groups: Vec<SkippedTargets> = reasons
                .into_iter()
                .map(|(reason, grouped)| SkippedTargets {
                    labels: grouped.into_iter().collect(),
                    reason,
                })
                .collect();
            let notice = NoticeEvent::info(NoticeCode::TargetsSkipped, message);
            emit_built(out, skipped_event(&notice, &groups))?;
        }
        OutputMode::Text { quiet: _quiet } => {
            dx_output::write_stderr(err, format_args!("dx: {message}\n"));
        }
        OutputMode::Diff => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::fs;

    fn skipped_line(label: &str, configuration: &str, description: &str) -> String {
        serde_json::json!({
            "id": {"targetCompleted": {"label": label, "configuration": {"id": configuration}}},
            "aborted": {"reason": "SKIPPED", "description": description},
        })
        .to_string()
    }

    fn read_lines(lines: &[String]) -> Vec<EventGap> {
        let scratch = dx_test_scratch::tempdir("dx-skipped-");
        let bep = scratch.path().join("bep.bin");
        let stream = dx_bep_testing::encode_stream(&lines.join("\n")).unwrap();
        fs::write(&bep, stream).unwrap();
        read_skipped(&bep)
    }

    fn gap(label: &str) -> EventGap {
        EventGap {
            kind: "targetCompleted".to_owned(),
            label: Some(label.to_owned()),
            configuration: None,
            detail: None,
            aspect: None,
            run: None,
            shard: None,
            attempt: None,
            aborted: Some("SKIPPED".to_owned()),
        }
    }

    fn configured_line(label: &str, kind: &str) -> String {
        serde_json::json!({
            "id": {"targetConfigured": {"label": label}},
            "configured": {"targetKind": kind},
        })
        .to_string()
    }

    #[test]
    fn a_library_that_only_waits_for_a_dep_group_is_not_reported() {
        let chain = |leaf: &str| {
            format!(
                "Target //a:x build was skipped.\nDependency chain:\n    //a:x (1a2b3c)\n    {leaf} (1a2b3c)   <-- target platform (@@//:board) didn't satisfy constraint @@platforms//:incompatible"
            )
        };
        let package = chain("@@rules_dx++uv+pypi//pytest:pytest");
        let other = chain("//a:windows_only");
        let skipped = read_lines(&[
            configured_line("//a:forwarded", "_python_library_forward rule"),
            configured_line("//a:plain", "py_library rule"),
            configured_line("//a:other", "py_library rule"),
            configured_line("//a:program", "_python_binary_forward rule"),
            skipped_line("//a:forwarded", "c", &package),
            skipped_line("//a:plain", "c", &package),
            skipped_line("//a:other", "c", &other),
            skipped_line("//a:program", "c", &package),
        ]);
        let labels: Vec<_> = skipped
            .iter()
            .filter_map(|gap| gap.label.as_deref())
            .collect();
        assert_eq!(labels, ["//a:other", "//a:program"]);
    }

    #[test]
    fn reads_only_skipped_targets() {
        let done = serde_json::json!({
            "id": {"targetCompleted": {"label": "//a:ok", "configuration": {"id": "c"}}},
            "completed": {"success": true},
        });
        let skipped = read_lines(&[
            skipped_line("//a:x", "c", ""),
            skipped_line("//a:y", "c", ""),
            done.to_string(),
        ]);
        assert_eq!(skipped.len(), 2);
    }

    fn requested(language: &str, platform: &str) -> String {
        format!(
            "Target //a:x is incompatible and cannot be built, but was explicitly requested.\nDependency chain:\n    //a:x (1a2b3c)   <-- target platform ({platform}) didn't satisfy constraints [@@platforms//:incompatible, @@rules_dx+//core/platforms:{language}_unsupported]"
        )
    }

    #[test]
    fn an_explicit_request_says_why_the_subject_is_unsupported() {
        for subject in skip_subjects() {
            let runs_on = subject.platforms.join(", ");
            for &(platform, reason) in subject.reasons {
                let expected = format!(
                    "{} is not supported on {platform}. Reason: {reason}",
                    subject.title
                );
                for (printed, host) in [
                    (format!("@@rules_dx+//tools/platforms:{platform}"), "none"),
                    ("@@platforms//host:host".to_owned(), platform),
                    ("@@//:my_platform".to_owned(), platform),
                ] {
                    let shown = unsupported_reason(&requested(subject.name, &printed), host);
                    assert_eq!(shown.as_ref(), Some(&expected), "{printed} on {host}");
                }
            }
            for &platform in subject.platforms {
                let message = requested(subject.name, "@@//:my_platform");
                let shown = unsupported_reason(&message, platform).unwrap();
                assert!(shown.starts_with(subject.title), "{shown}");
                assert!(shown.ends_with(&runs_on), "{shown}");
            }
        }
        let other = requested("haskell", "@@//:my_platform").replace("explicitly", "never");
        assert_eq!(unsupported_reason(&other, "linux_x86_64"), None);
        assert_eq!(
            unsupported_reason("explicitly requested, no constraint", "linux_x86_64"),
            None
        );
    }

    #[test]
    fn the_target_platform_is_named_before_the_host() {
        for (name, label, expected) in [
            (
                "apple",
                "@@//tools/platforms:windows_arm64_no_msvc",
                "Apple is not supported on windows_arm64. Reason: ",
            ),
            (
                "fortran",
                "@@rules_dx+//android:arm64-v8a",
                "Fortran is not supported on android_arm64; it runs on ",
            ),
            (
                "fortran",
                "@@rules_rust+//rust/platform:wasm32",
                "Fortran is not supported on web_wasm32; it runs on ",
            ),
        ] {
            let shown = unsupported_reason(&requested(name, label), "linux_x86_64").unwrap();
            assert!(shown.starts_with(expected), "{shown}");
        }
    }

    #[test]
    fn a_musl_target_platform_keeps_its_name_and_the_support_of_its_base() {
        for platform in ["linux_x86_64", "linux_x86_64_musl"] {
            let label = format!("@@rules_dx+//tools/platforms:{platform}");
            for (language, expected) in [
                ("cc", format!("C and C++ is supported on {platform}, ")),
                (
                    "apple",
                    format!("Apple is not supported on {platform}. Reason: "),
                ),
            ] {
                let shown =
                    unsupported_reason(&requested(language, &label), "macos_arm64").unwrap();
                assert!(shown.starts_with(&expected), "{shown}");
            }
        }
    }

    #[test]
    fn a_host_no_language_supports_says_why() {
        for (host, reason) in UNSUPPORTED_HOSTS {
            assert_eq!(
                unsupported_reason(&requested("cc", "@@platforms//host:host"), host),
                Some(format!(
                    "C and C++ is not supported on {host}. Reason: {reason}"
                ))
            );
        }
    }

    #[test]
    fn a_supported_target_platform_is_not_called_unsupported() {
        let message = requested("cc", "@@//tools/platforms:linux_arm64");
        assert_eq!(
            unsupported_reason(&message, "linux_arm64").unwrap(),
            "C and C++ is supported on linux_arm64, but this target needs a host or a tool that is not available here"
        );
    }

    fn subject_reasons(name: &str) -> Reasons {
        skip_subjects()
            .find(|subject| subject.name == name)
            .unwrap()
            .reasons
    }

    fn render(output: OutputMode, skipped: &[EventGap]) -> (String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        skipped_notice(output, None, &mut out, &mut err, skipped).unwrap();
        (
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn text_notice_is_one_stderr_line() {
        let output = OutputMode::Text { quiet: false };
        let (out, err) = render(output, &[gap("//a:x"), gap("//a:y")]);
        assert_eq!(
            err,
            "dx: skipped 2 targets incompatible with this platform; dx status --all lists what it lacks\n"
        );
        assert!(out.is_empty(), "{out:?}");
        let (_, one) = render(output, &[gap("//a:x")]);
        assert_eq!(
            one,
            "dx: skipped 1 target incompatible with this platform; dx status --all lists what it lacks\n"
        );
    }

    #[test]
    fn json_notice_lists_sorted_unique_labels() {
        let skipped = [gap("//b:z"), gap("//a:x"), gap("//b:z")];
        let (out, err) = render(OutputMode::Json, &skipped);
        assert!(err.is_empty(), "{err:?}");
        let event: Value = serde_json::from_str(out.trim()).unwrap();
        assert_eq!(event["code"], "targets_skipped");
        assert_eq!(
            event["skipped"],
            serde_json::json!([{"labels": ["//a:x", "//b:z"]}])
        );
        assert_eq!(
            event["message"],
            "skipped 2 targets incompatible with this platform; dx status --all lists what it lacks"
        );
        assert!(event.get("language").is_none(), "{event}");
    }

    #[test]
    fn json_notice_groups_the_labels_by_reason() {
        let chain = |unmet: &str| {
            format!(
                "Target //a:x build was skipped.\nDependency chain:\n    //a:x (1a2b3c)\n    //a:dep (1a2b3c)   <-- target platform (@@//:board) didn't satisfy {unmet}"
            )
        };
        let apple = "constraints [@@platforms//:incompatible, @@rules_dx+//core/platforms:apple_unsupported]";
        let skipped = read_lines(&[
            skipped_line("//b:z", "c1", "Target //b:z build was skipped."),
            skipped_line("//a:x", "c2", &chain("constraint @@//:has_gpu")),
            skipped_line("//a:x", "c1", &chain(apple)),
            skipped_line("//c:y", "c1", &chain("constraint @@//:has_gpu")),
        ]);
        let mut out = Vec::new();
        skipped_notice(
            OutputMode::Json,
            Some("windows_arm64"),
            &mut out,
            &mut Vec::new(),
            &skipped,
        )
        .unwrap();
        let event: Value = serde_json::from_slice(&out).unwrap();
        let language = unsupported_on("Apple", subject_reasons("apple"), "windows_arm64");
        assert_eq!(
            event["skipped"],
            serde_json::json!([
                {"labels": ["//b:z"]},
                {"labels": ["//a:x"], "reason": language.unwrap()},
                {
                    "labels": ["//a:x", "//c:y"],
                    "reason": "target platform (@@//:board) didn't satisfy constraint @@//:has_gpu"
                },
            ])
        );
    }

    #[test]
    fn zero_skipped_prints_nothing() {
        for output in [OutputMode::Json, OutputMode::Text { quiet: false }] {
            assert_eq!(render(output, &[]), (String::new(), String::new()));
        }
    }
}
