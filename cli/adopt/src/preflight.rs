use alloc::collections::BTreeSet;
use std::path::Path;

use dx_module_bazel::{
    Call, ModuleFile, Value, compare_module_versions, include_rel, load_with_includes_labeled,
    rules_dx_repo,
};

use crate::includes::include_text;
use crate::module_pin::{read_if_exists, read_listed};
use crate::preset_fragment::{PRESET_FILE, collision_lines, render};

pub const RULES_DX_DEPS: &[(&str, &str)] = &[
    ("rules_rs", "0.2.7"),
    ("package_metadata", "0.0.15"),
    ("rules_cc", "0.2.31"),
    ("rules_cc_autoconf", "0.39.0"),
    ("fmt", "12.2.0.bcr.1"),
    ("llvm", "0.8.28"),
    ("make", "4.4.1.bcr.3"),
    ("pkgconf", "3.0.10"),
    ("windows_support", "0.5.0"),
    ("google_benchmark", "1.10.0"),
    ("libpfm", "4.11.0.bcr.2"),
    ("rules_python", "2.5.2"),
    ("zlib", "1.4"),
    ("rules_go", "0.66.0"),
    ("gazelle", "0.54.0"),
    ("rules_shell", "0.10.0"),
    ("apple_support", "2.14.0"),
    ("rules_apple", "5.5.0"),
    ("platforms", "1.1.0"),
    ("bazel_skylib", "1.9.2"),
    ("protobuf", "37.1"),
    ("rules_java", "10.0.0"),
    ("rules_android", "0.8.2"),
    ("rules_kotlin", "2.5.0"),
    ("bazel_worker_api", "0.0.11"),
    ("bazel_lib", "3.9.0"),
    ("rules_license", "1.0.0"),
    ("rules_jvm_external", "7.2"),
    ("bazel_features", "1.58.0"),
    ("rules_swift", "4.5.0"),
    ("bazel_linux_packages", "0.5.0"),
    ("rules_dart", "0.12.1"),
    ("rules_flutter", "0.4.1"),
    ("tar.bzl", "0.10.9"),
    ("toml.bzl", "0.5.0"),
    ("rules_batch", "0.1.1"),
    ("lua", "5.5.0"),
    ("rules_oci", "2.3.5"),
    ("aspect_bazel_lib", "2.22.5"),
    ("jq.bzl", "0.4.0"),
    ("yq.bzl", "0.3.5"),
    ("rules_pkg", "1.4.0"),
    ("hermetic_launcher", "1.0.0"),
    ("rules_py", "2.0.0-rc1"),
    ("aspect_rules_js", "3.6.1"),
    ("aspect_rules_ts", "3.10.1"),
    ("aspect_rules_jest", "0.26.0"),
    ("rules_nodejs", "6.7.7"),
];

struct Source<'src> {
    file: String,
    module: &'src ModuleFile,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    BazelrcConflict,
    OverrideConflict,
    ToolchainConflict,
}

impl Kind {
    #[must_use]
    #[inline]
    pub const fn id(self) -> &'static str {
        match self {
            Self::OverrideConflict => "override_conflict",
            Self::ToolchainConflict => "toolchain_conflict",
            Self::BazelrcConflict => "bazelrc_conflict",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    pub after: String,
    pub before: String,
    pub file: String,
    pub hint: String,
    pub kind: Kind,
    pub line: usize,
    pub subject: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Preflight {
    pub applicable: bool,
    pub findings: Vec<Finding>,
    pub notes: Vec<String>,
}

#[must_use]
#[inline]
pub fn preflight(root: &Path) -> Preflight {
    let mut result = Preflight::default();
    let text = match read_if_exists(root, "MODULE.bazel") {
        Ok(Some(text)) => text,
        Ok(None) => return result,
        Err(error) => {
            result.applicable = true;
            result
                .notes
                .push(format!("MODULE.bazel not compared: {error}"));
            return result;
        }
    };
    let loaded = match load_with_includes_labeled(&text, &|label: &str| include_text(root, label)) {
        Ok(loaded) => loaded,
        Err(detail) => {
            result.applicable = true;
            result
                .notes
                .push(format!("MODULE.bazel not compared: {detail}"));
            return result;
        }
    };
    let mut sources = Vec::new();
    for pair in &loaded {
        let (label, module) = (&pair.0, &pair.1);
        let file = label.as_ref().map_or_else(
            || "MODULE.bazel".to_owned(),
            |name| include_rel("", name).unwrap_or_else(|_| name.clone()),
        );
        sources.push(Source { file, module });
    }
    if sources.iter().any(|source| {
        source
            .module
            .calls_named("module")
            .any(|call| call.str("name") == Some("rules_dx"))
    }) {
        return result;
    }
    result.applicable = true;
    result.findings.extend(override_conflicts(&sources));
    match rules_dx_repo(root) {
        Ok(repo) => {
            result.findings.extend(toolchain_conflicts(&sources, &repo));
            let findings = bazelrc_conflicts(root, &repo, &mut result.notes);
            result.findings.extend(findings);
        }
        Err(error) => result
            .notes
            .push(format!("toolchains and bazelrc not compared: {error}")),
    }
    result
}

fn bazelrc_conflicts(root: &Path, repo: &str, notes: &mut Vec<String>) -> Vec<Finding> {
    let owned = collision_lines(&render(repo));
    let mut out = Vec::new();
    let mut pending = vec![".bazelrc".to_owned()];
    let mut seen = BTreeSet::new();
    while let Some(rel) = pending.pop() {
        if rel == PRESET_FILE || !seen.insert(rel.clone()) {
            continue;
        }
        let text = match read_listed(root, &rel) {
            Ok(Some(text)) => text,
            Ok(None) => continue,
            Err(error) => {
                notes.push(format!("bazelrc not compared: {error}"));
                continue;
            }
        };
        for (index, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let words: Vec<&str> = line.split_whitespace().collect();
            if let [verb, path] = *words.as_slice()
                && matches!(verb, "import" | "try-import")
            {
                if let Some(next) = path.strip_prefix("%workspace%/") {
                    pending.push(next.to_owned());
                }
                continue;
            }
            if owned.contains(line) {
                out.push(Finding {
                    after: "dx preset".to_owned(),
                    before: "in your rc".to_owned(),
                    file: rel.clone(),
                    hint: "the dx preset sets this flag; drop the line so dx can import it"
                        .to_owned(),
                    kind: Kind::BazelrcConflict,
                    line: index.saturating_add(1),
                    subject: line.to_owned(),
                });
            }
        }
    }
    out.sort_by(|left, right| (&left.file, left.line).cmp(&(&right.file, right.line)));
    out
}

fn override_conflicts(sources: &[Source<'_>]) -> Vec<Finding> {
    let mut out = Vec::new();
    for source in sources {
        for call in source.module.calls() {
            if !call.name.ends_with("_override") {
                continue;
            }
            let Some(target) = call.str("module_name") else {
                continue;
            };
            let Some(&(_, min)) = RULES_DX_DEPS.iter().find(|&&(name, _)| name == target) else {
                continue;
            };
            if let Some(version) = call.str("version")
                && compare_module_versions(version, min).is_ge()
            {
                continue;
            }
            let before = match call.arg("version") {
                Some(Value::Str(version)) => format!("{} {}", call.name, version.value),
                _ => call.name.clone(),
            };
            let after = format!("rules_dx floor {min}");
            let hint =
                "your override wins in the root module; check it satisfies rules_dx".to_owned();
            out.push(Finding {
                after,
                before,
                file: source.file.clone(),
                hint,
                kind: Kind::OverrideConflict,
                line: call.line,
                subject: target.to_owned(),
            });
        }
    }
    out
}

fn is_python_extension(call: &Call) -> bool {
    matches!(
        *call.positional.as_slice(),
        [Value::Str(ref label), Value::Str(ref name), ..]
            if label.value.starts_with("@rules_python//") && name.value == "python"
    )
}

fn toolchain_conflicts(sources: &[Source<'_>], repo: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    for source in sources {
        let extensions = source.module.calls_named("use_extension");
        for binding in extensions
            .filter(|call| is_python_extension(call))
            .filter_map(|call| call.binding.as_deref())
        {
            for call in source.module.calls_named(&format!("{binding}.toolchain")) {
                out.push(Finding {
                    after: "rules_dx python.toolchain (as a dependency)".to_owned(),
                    before: format!("{binding}.toolchain ({}:{})", source.file, call.line),
                    file: source.file.clone(),
                    hint: format!("rules_dx uses its own Python: name its version with python.toolchain of @{repo}//python:extensions.bzl, or keep yours with register_toolchains(\"@pythons_hub//:all\")"),
                    kind: Kind::ToolchainConflict,
                    line: call.line,
                    subject: "python".to_owned(),
                });
            }
        }
    }
    out
}

#[must_use]
#[inline]
pub fn render_plan_text(module: &str, apply: Option<&str>, plan: &Preflight) -> String {
    let mut out = format!("init plan: {module}\n");
    for (title, kind) in [
        ("override conflicts", Kind::OverrideConflict),
        ("toolchain conflicts", Kind::ToolchainConflict),
        ("bazelrc conflicts", Kind::BazelrcConflict),
    ] {
        out = format!("{out}{title}:\n");
        let items: Vec<&Finding> = plan
            .findings
            .iter()
            .filter(|finding| finding.kind == kind)
            .collect();
        if items.is_empty() {
            out.push_str("  none\n");
        }
        for finding in items {
            out = format!(
                "{out}  {} {} -> {} ({}:{})\n    {}\n",
                finding.subject,
                finding.before,
                finding.after,
                finding.file,
                finding.line,
                finding.hint
            );
        }
    }
    for note in &plan.notes {
        out = format!("{out}note: {note}\n");
    }
    match apply {
        Some(apply) => format!("{out}next: run `{apply}`\n"),
        None => out,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::SystemTime;

    use dx_test_scratch::TempDir;

    use super::*;
    use crate::version::repo_text;

    const PYTHON_TOOLCHAIN: &str = "py = use_extension(\"@rules_python//python/extensions:python.bzl\", \"python\")\npy.toolchain(python_version = \"3.12\")\n";

    fn scratch(files: &[(&str, &str)]) -> TempDir {
        let dir = dx_test_scratch::tempdir("dx-preflight-");
        for &(path, content) in files {
            let _file = dx_testing::write_at(dir.path(), path, content);
        }
        dir
    }

    #[test]
    fn deps_match_the_repo_module_bazel() {
        let text = repo_text("MODULE.bazel");
        let module = ModuleFile::parse(&text).expect("MODULE.bazel parses");
        let mut expected: Vec<(String, String)> = Vec::new();
        for call in module.calls_named("bazel_dep") {
            if matches!(call.arg("dev_dependency"), Some(Value::Ident(ident)) if ident == "True") {
                continue;
            }
            expected.push((
                call.str("name").expect("name").to_owned(),
                call.str("version").expect("version").to_owned(),
            ));
        }
        let actual: Vec<(String, String)> = RULES_DX_DEPS
            .iter()
            .map(|&(name, version)| (name.to_owned(), version.to_owned()))
            .collect();
        let mut rows = String::new();
        for pair in &expected {
            rows = format!("{rows}    (\"{}\", \"{}\"),\n", pair.0, pair.1);
        }
        assert_eq!(actual, expected, "update RULES_DX_DEPS to:\n{rows}");
    }

    #[test]
    fn no_module_is_not_applicable() {
        let dir = scratch(&[]);
        assert!(!preflight(dir.path()).applicable);
    }

    #[test]
    fn clean_module_has_no_findings() {
        let dir = scratch(&[("MODULE.bazel", "module(name = \"app\")\n")]);
        let plan = preflight(dir.path());
        assert!(plan.applicable && plan.findings.is_empty());
        let sections = "init plan: app\noverride conflicts:\n  none\ntoolchain conflicts:\n  none\nbazelrc conflicts:\n  none\n";
        assert_eq!(
            [Some("dx init app --apply"), None].map(|apply| render_plan_text("app", apply, &plan)),
            [
                format!("{sections}next: run `dx init app --apply`\n"),
                sections.to_owned()
            ]
        );
    }

    #[test]
    fn override_in_an_included_file_names_that_file() {
        let dir = scratch(&[
            ("MODULE.bazel", "include(\"//tools:mine.MODULE.bazel\")\n"),
            (
                "tools/mine.MODULE.bazel",
                "\nsingle_version_override(module_name = \"rules_java\", version = \"9.8.0\")\n",
            ),
        ]);
        let plan = preflight(dir.path());
        let finding = plan.findings.first().expect("finding");
        assert_eq!(
            (finding.file.as_str(), finding.line),
            ("tools/mine.MODULE.bazel", 2)
        );
    }

    #[test]
    fn an_override_of_any_dependency_is_found() {
        let dir = scratch(&[(
            "MODULE.bazel",
            "git_override(module_name = \"rules_go\", remote = \"x\", commit = \"y\")\n",
        )]);
        let plan = preflight(dir.path());
        assert_eq!(plan.findings.len(), 1);
        assert_eq!(plan.findings[0].kind, Kind::OverrideConflict);
    }

    #[test]
    fn override_at_or_above_floor_is_not_a_conflict() {
        for version in ["10.0.0", "10.0.1"] {
            let text = format!(
                "single_version_override(module_name = \"rules_java\", version = \"{version}\")\n"
            );
            let dir = scratch(&[("MODULE.bazel", &text)]);
            assert!(preflight(dir.path()).findings.is_empty(), "{version}");
        }
    }

    #[test]
    fn override_below_floor_or_without_version_is_a_conflict() {
        let below = "single_version_override(module_name = \"rules_java\", version = \"9.8.0\")\n";
        let no_version =
            "git_override(module_name = \"rules_java\", remote = \"x\", commit = \"y\")\n";
        for text in [below, no_version] {
            let dir = scratch(&[("MODULE.bazel", text)]);
            let plan = preflight(dir.path());
            assert_eq!(plan.findings.len(), 1, "{text}");
            assert_eq!(plan.findings[0].kind, Kind::OverrideConflict, "{text}");
        }
    }

    #[test]
    fn rules_dx_workspace_is_not_applicable() {
        let dir = scratch(&[("MODULE.bazel", "module(name = \"rules_dx\")\n")]);
        assert!(!preflight(dir.path()).applicable);
    }

    #[test]
    fn bazelrc_repeat_names_its_file_and_line() {
        let dir = scratch(&[
            ("MODULE.bazel", "module(name = \"app\")\n"),
            (
                ".bazelrc",
                "# c\ntry-import %workspace%/extra.bazelrc\nbuild --jobs=2\n",
            ),
            ("extra.bazelrc", "\ntest --test_verbose_timeout_warnings\n"),
        ]);
        let plan = preflight(dir.path());
        let found: Vec<_> = plan
            .findings
            .iter()
            .filter(|finding| finding.kind == Kind::BazelrcConflict)
            .collect();
        assert_eq!(found.len(), 1, "{plan:?}");
        assert_eq!(
            (found[0].file.as_str(), found[0].line),
            ("extra.bazelrc", 2)
        );
    }

    #[test]
    fn rc_files_that_import_each_other_are_compared_once() {
        let dir = scratch(&[
            ("MODULE.bazel", "module(name = \"app\")\n"),
            (
                ".bazelrc",
                "# test --test_verbose_timeout_warnings\nimport %workspace%/z.bazelrc\nimport %workspace%/a.bazelrc\ntest --test_verbose_timeout_warnings\n",
            ),
            (
                "a.bazelrc",
                "import %workspace%/.bazelrc\ntest --test_verbose_timeout_warnings\n",
            ),
            (
                "z.bazelrc",
                "import %workspace%/a.bazelrc\nimport %workspace%/z.bazelrc\n",
            ),
        ]);
        let plan = preflight(dir.path());
        let found: Vec<_> = plan
            .findings
            .iter()
            .map(|finding| (finding.file.as_str(), finding.line))
            .collect();
        assert_eq!(found, [(".bazelrc", 4), ("a.bazelrc", 2)], "{plan:?}");
    }

    #[test]
    fn a_non_utf8_byte_does_not_hide_a_bazelrc_conflict() {
        let dir = scratch(&[("MODULE.bazel", "module(name = \"app\")\n")]);
        fs::write(
            dir.path().join(".bazelrc"),
            b"# caf\xe9\ntest --test_verbose_timeout_warnings\n",
        )
        .expect("bazelrc");
        let plan = preflight(dir.path());
        let found: Vec<_> = plan
            .findings
            .iter()
            .map(|finding| (finding.file.as_str(), finding.line))
            .collect();
        assert_eq!(found, [(".bazelrc", 2)], "{plan:?}");
        assert!(plan.notes.is_empty(), "{plan:?}");
    }

    #[test]
    fn an_unreadable_module_is_noted_and_not_taken_for_an_absent_one() {
        let dir = scratch(&[]);
        fs::write(dir.path().join("MODULE.bazel"), b"# caf\xe9\n").expect("module");
        let plan = preflight(dir.path());
        assert!(plan.applicable && plan.findings.is_empty(), "{plan:?}");
        assert_eq!(plan.notes.len(), 1, "{plan:?}");
        assert!(
            plan.notes[0].starts_with("MODULE.bazel not compared: "),
            "{plan:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_bazelrc_that_cannot_be_read_is_noted() {
        let dir = scratch(&[("MODULE.bazel", "module(name = \"app\")\n")]);
        let rc = dir.path().join(".bazelrc");
        std::os::unix::fs::symlink(&rc, &rc).expect("symlink loop");
        let plan = preflight(dir.path());
        assert_eq!(plan.notes.len(), 1, "{plan:?}");
        assert!(
            plan.notes[0].starts_with("bazelrc not compared: ")
                && plan.notes[0].contains(".bazelrc"),
            "{plan:?}"
        );
    }

    #[test]
    fn telemetry_opt_out_is_not_a_bazelrc_conflict() {
        let dir = scratch(&[
            ("MODULE.bazel", "module(name = \"app\")\n"),
            (".bazelrc", "common --repo_env=DO_NOT_TRACK=1\n"),
        ]);
        let plan = preflight(dir.path());
        assert!(
            plan.findings
                .iter()
                .all(|finding| finding.kind != Kind::BazelrcConflict),
            "{plan:?}"
        );
    }

    fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>, SystemTime)> {
        let mut out = Vec::new();
        let mut pending = vec![dir.to_path_buf()];
        while let Some(path) = pending.pop() {
            for entry in fs::read_dir(&path).expect("dir") {
                let child = entry.expect("entry").path();
                if child.is_dir() {
                    pending.push(child);
                } else {
                    out.push((
                        child.display().to_string(),
                        fs::read(&child).expect("read"),
                        fs::metadata(&child)
                            .expect("meta")
                            .modified()
                            .expect("mtime"),
                    ));
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn preflight_never_writes() {
        let dir = scratch(&[
            (
                "MODULE.bazel",
                "bazel_dep(name = \"rules_rust\", version = \"0.1.0\")\n",
            ),
            (".bazelrc", "test --test_verbose_timeout_warnings\n"),
            ("sub/x.txt", "x"),
        ]);
        let before = snapshot(dir.path());
        let _report = preflight(dir.path());
        assert_eq!(before, snapshot(dir.path()));
    }

    fn toolchain_findings(module: &str) -> Vec<Finding> {
        let dir = scratch(&[("MODULE.bazel", module)]);
        preflight(dir.path())
            .findings
            .into_iter()
            .filter(|finding| finding.kind == Kind::ToolchainConflict)
            .collect()
    }

    #[test]
    fn a_python_toolchain_of_your_own_is_found() {
        let found = toolchain_findings(PYTHON_TOOLCHAIN);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].subject.as_str(), found[0].line), ("python", 2));
        assert!(found[0].hint.contains("@pythons_hub//:all"));
        let renamed = format!(
            "{PYTHON_TOOLCHAIN}bazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\n"
        );
        let hint = &toolchain_findings(&renamed)[0].hint;
        assert!(hint.contains("@dx//python:extensions.bzl"), "{hint}");
    }

    #[test]
    fn conflict_in_an_included_file_names_that_file() {
        let dir = scratch(&[
            ("MODULE.bazel", "include(\"//:tc.MODULE.bazel\")\n"),
            ("tc.MODULE.bazel", PYTHON_TOOLCHAIN),
        ]);
        let plan = preflight(dir.path());
        let finding = plan
            .findings
            .iter()
            .find(|candidate| candidate.kind == Kind::ToolchainConflict)
            .expect("finding");
        assert_eq!(
            (finding.file.as_str(), finding.line),
            ("tc.MODULE.bazel", 2)
        );
    }

    #[test]
    fn toolchain_section_renders() {
        let dir = scratch(&[("MODULE.bazel", PYTHON_TOOLCHAIN)]);
        let text = render_plan_text("m", Some("dx init m --apply"), &preflight(dir.path()));
        assert!(text.contains("toolchain conflicts:\n  python "), "{text}");
        let clean = render_plan_text("m", Some("dx init m --apply"), &Preflight::default());
        assert!(clean.contains("toolchain conflicts:\n  none\n"), "{clean}");
    }
}
