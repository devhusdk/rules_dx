use alloc::collections::BTreeSet;
use std::fs;
use std::path::Path;

use dx_error::DxError;
use dx_module_bazel::{
    Call, ModuleFile, Value, compare_module_versions, include_rel, load_with_includes_labeled,
    rules_dx_repo,
};
use dx_path::label::repo_of;

use crate::module_pin::{read_if_exists, read_listed};
use crate::preset_fragment::{PRESET_FILE, collision_lines, render};

pub const RULES_DX_DEPS: &[(&str, &str)] = &[
    ("rules_rs", "0.2.7"),
    ("package_metadata", "0.0.15"),
    ("rules_cc", "0.2.31"),
    ("rules_cc_autoconf", "0.39.0"),
    ("llvm", "0.8.28"),
    ("windows_support", "0.5.0"),
    ("google_benchmark", "1.10.0"),
    ("libpfm", "4.11.0.bcr.2"),
    ("rules_python", "2.5.2"),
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
    ("hermetic_launcher", "0.0.18"),
    ("rules_py", "2.0.0-rc1"),
    ("aspect_rules_js", "3.6.1"),
    ("aspect_rules_ts", "3.10.1"),
    ("aspect_rules_jest", "0.26.0"),
    ("rules_nodejs", "6.7.7"),
];

type EcoMap = Vec<(String, Eco)>;

struct Source<'src> {
    file: String,
    module: &'src ModuleFile,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Eco {
    Cc,
    Llvm,
    Python,
    Rust,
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
    pub hard: bool,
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

impl Preflight {
    #[inline]
    pub fn hard(&self) -> impl Iterator<Item = &Finding> {
        self.findings.iter().filter(|finding| finding.hard)
    }
}

#[cfg(test)]
pub(crate) fn full_consumer_setup() -> String {
    use dx_versions::{
        LLVM_VERSION, RULES_CC_VERSION, RULES_RUST_VERSION, RUST_EDITION, RUST_VERSION,
        RUSTFMT_VERSION,
    };

    use crate::DX_VERSION;

    format!(
        "bazel_dep(name = \"rules_dx\", version = \"{DX_VERSION}\")\nbazel_dep(name = \"rules_cc\", version = \"{RULES_CC_VERSION}\")\nbazel_dep(name = \"llvm\", version = \"{LLVM_VERSION}\")\nbazel_dep(name = \"rules_rust\", version = \"{RULES_RUST_VERSION}\")\n\nrust = use_extension(\"@rules_rust//rust:extensions.bzl\", \"rust\")\nrust.toolchain(\n    edition = \"{RUST_EDITION}\",\n    rustfmt_version = \"{RUSTFMT_VERSION}\",\n    versions = [\"{RUST_VERSION}\"],\n)\nuse_repo(rust, \"rust_toolchains\")\n\nregister_toolchains(\"@llvm//toolchain:all\")\nregister_toolchains(\"@rust_toolchains//:all\")\n",
    )
}

#[must_use]
#[inline]
pub fn preflight(root: &Path, snippet: &str) -> Preflight {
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
    let read_include = |label: &str| -> Result<String, DxError> {
        let rel = include_rel("", label).map_err(DxError::failure)?;
        fs::read_to_string(root.join(rel))
            .map_err(|err| DxError::failure(format!("cannot read included {label}: {err}")))
    };
    let loaded = match load_with_includes_labeled(&text, &read_include) {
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
    let snippet_module = ModuleFile::parse(snippet).ok();
    result.findings.extend(override_conflicts(&sources));
    result
        .findings
        .extend(toolchain_conflicts(&sources, snippet_module.as_ref()));
    match rules_dx_repo(root) {
        Ok(repo) => {
            let findings = bazelrc_conflicts(root, &repo, &mut result.notes);
            result.findings.extend(findings);
        }
        Err(error) => result.notes.push(format!("bazelrc not compared: {error}")),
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
                    hard: false,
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
                hard: false,
                hint,
                kind: Kind::OverrideConflict,
                line: call.line,
                subject: target.to_owned(),
            });
        }
    }
    out
}

fn eco_of(call: &Call) -> Option<Eco> {
    let [Value::Str(ref first), Value::Str(ref second), ..] = *call.positional.as_slice() else {
        return None;
    };
    let (label, name) = (first.value.as_str(), second.value.as_str());
    if label == "@rules_rust//rust:extensions.bzl" && name == "rust" {
        Some(Eco::Rust)
    } else if label.starts_with("@toolchains_llvm//") {
        Some(Eco::Llvm)
    } else if name == "cc_configure_extension" {
        Some(Eco::Cc)
    } else if label.starts_with("@rules_python//") && name == "python" {
        Some(Eco::Python)
    } else {
        None
    }
}

fn eco_repos(module: &ModuleFile) -> (EcoMap, EcoMap) {
    let mut repos = Vec::new();
    let mut bindings = Vec::new();
    for call in module.calls_named("use_extension") {
        let (Some(eco), Some(binding)) = (eco_of(call), call.binding.as_deref()) else {
            continue;
        };
        bindings.push((binding.to_owned(), eco));
        for (repo, _) in module.use_repos(binding) {
            repos.push((repo.to_owned(), eco));
        }
    }
    (repos, bindings)
}

fn registered_labels(module: &ModuleFile) -> Vec<(&str, usize)> {
    let mut out = Vec::new();
    for call in module.calls_named("register_toolchains") {
        for value in &call.positional {
            if let Value::Str(ref label) = *value {
                out.push((label.value.as_str(), call.line));
            }
        }
    }
    out
}

fn args_text(module: &ModuleFile, call: &Call) -> String {
    let text = module.source().get(call.span.clone()).unwrap_or_default();
    let args = text.find('(').and_then(|at| text.get(at..)).unwrap_or(text);
    args.chars().filter(|ch| !ch.is_whitespace()).collect()
}

fn rust_tags_adopted(sources: &[Source<'_>], snippet: &ModuleFile) -> bool {
    let tags = |module: &ModuleFile| -> Vec<String> {
        let (_, bindings) = eco_repos(module);
        bindings
            .iter()
            .filter(|&&(_, eco)| eco == Eco::Rust)
            .flat_map(|pair| {
                let name = format!("{}.toolchain", pair.0);
                module
                    .calls_named(&name)
                    .map(|call| args_text(module, call))
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let ours = tags(snippet);
    sources
        .iter()
        .flat_map(|source| tags(source.module))
        .all(|tag| ours.contains(&tag))
}

fn toolchain_conflicts(sources: &[Source<'_>], snippet: Option<&ModuleFile>) -> Vec<Finding> {
    let mut out = Vec::new();
    let user_labels: Vec<&str> = sources
        .iter()
        .flat_map(|source| registered_labels(source.module))
        .map(|(label, _)| label)
        .collect();
    if let Some(snippet_file) = snippet {
        let (snippet_repos, _) = eco_repos(snippet_file);
        for (label, _) in registered_labels(snippet_file) {
            let repo = repo_of(label).unwrap_or_default();
            let found_eco = snippet_repos
                .iter()
                .find(|pair| pair.0 == repo)
                .map(|&(_, kind)| kind)
                .or_else(|| (repo == "llvm").then_some(Eco::Llvm));
            let Some(eco) = found_eco else { continue };
            if user_labels.contains(&label)
                && (eco != Eco::Rust || rust_tags_adopted(sources, snippet_file))
            {
                continue;
            }
            let mut first: Option<(String, usize, String)> = None;
            for source in sources {
                let (repos, bindings) = eco_repos(source.module);
                let mut hits: Vec<(usize, String)> = Vec::new();
                if eco == Eco::Rust {
                    for &(ref binding, kind) in &bindings {
                        if kind == Eco::Rust {
                            for call in source.module.calls_named(&format!("{binding}.toolchain")) {
                                hits.push((call.line, format!("{binding}.toolchain")));
                            }
                        }
                    }
                }
                for (user_label, line) in registered_labels(source.module) {
                    let ours = repos
                        .iter()
                        .find(|pair| pair.0 == repo_of(user_label).unwrap_or_default())
                        .map(|&(_, kind)| kind);
                    let same = matches!(
                        (eco, ours),
                        (Eco::Rust, Some(Eco::Rust)) | (Eco::Llvm, Some(Eco::Llvm | Eco::Cc))
                    );
                    if same {
                        hits.push((line, format!("register_toolchains(\"{user_label}\")")));
                    }
                }
                if let Some((line, what)) = hits.into_iter().min_by_key(|&(at, _)| at) {
                    first = Some((source.file.clone(), line, what));
                    break;
                }
            }
            let Some((file, line, what)) = first else {
                continue;
            };
            let subject = if eco == Eco::Rust { "rust" } else { "llvm/cc" };
            out.push(Finding {
                after: format!("register_toolchains(\"{label}\")"),
                before: format!("{what} ({file}:{line})"),
                file,
                hard: eco == Eco::Rust,
                hint: format!(
                    "Bazel prefers the first registration in the root module, so yours wins over the line dx appends, and --extra_toolchains in .bazelrc beats both; {}",
                    if eco == Eco::Rust {
                        "keep the bazel_dep lines and drop the snippet's rust.toolchain/use_repo/register_toolchains lines"
                    } else {
                        "nothing needs to change"
                    }
                ),
                kind: Kind::ToolchainConflict,
                line,
                subject: subject.to_owned(),
            });
        }
    }
    for source in sources {
        let (_, bindings) = eco_repos(source.module);
        for (binding, eco) in bindings {
            if eco != Eco::Python {
                continue;
            }
            for call in source.module.calls_named(&format!("{binding}.toolchain")) {
                out.push(Finding {
                    after: "rules_dx python.toolchain (as a dependency)".to_owned(),
                    before: format!("{binding}.toolchain ({}:{})", source.file, call.line),
                    file: source.file.clone(),
                    hard: false,
                    hint: "rules_dx uses its own Python: name its version with python.toolchain of @rules_dx//python:extensions.bzl, or keep yours with register_toolchains(\"@pythons_hub//:all\")".to_owned(),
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
            let level = if finding.hard { "hard" } else { "advisory" };
            out = format!(
                "{out}  {} {} -> {} ({level}, {}:{})\n    {}\n",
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
    let hard = plan.hard().count();
    match apply {
        Some(apply) if hard > 0 => {
            format!("{out}next: resolve {hard} hard conflict(s), then run `{apply}`\n")
        }
        Some(apply) => format!("{out}next: run `{apply}`\n"),
        None => out,
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use dx_test_scratch::TempDir;

    use super::*;
    use crate::version::repo_text;

    const RUST_EXT: &str = "my = use_extension(\"@rules_rust//rust:extensions.bzl\", \"rust\")\n";

    fn scratch(files: &[(&str, &str)]) -> TempDir {
        let dir = dx_test_scratch::tempdir("dx-preflight-");
        for &(path, content) in files {
            let _file = dx_testing::write_at(dir.path(), path, content);
        }
        dir
    }

    fn snippet() -> String {
        full_consumer_setup()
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
        assert!(!preflight(dir.path(), &snippet()).applicable);
    }

    #[test]
    fn clean_module_has_no_findings() {
        let dir = scratch(&[("MODULE.bazel", "module(name = \"app\")\n")]);
        let plan = preflight(dir.path(), &snippet());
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
        let plan = preflight(dir.path(), &snippet());
        let finding = plan.findings.first().expect("finding");
        assert_eq!(
            (finding.file.as_str(), finding.line),
            ("tools/mine.MODULE.bazel", 2)
        );
    }

    #[test]
    fn other_override_is_advisory() {
        let dir = scratch(&[(
            "MODULE.bazel",
            "git_override(module_name = \"rules_go\", remote = \"x\", commit = \"y\")\n",
        )]);
        let plan = preflight(dir.path(), &snippet());
        assert_eq!(plan.findings.len(), 1);
        assert!(!plan.findings[0].hard);
    }

    #[test]
    fn override_at_or_above_floor_is_not_a_conflict() {
        for version in ["10.0.0", "10.0.1"] {
            let text = format!(
                "single_version_override(module_name = \"rules_java\", version = \"{version}\")\n"
            );
            let dir = scratch(&[("MODULE.bazel", &text)]);
            assert!(
                preflight(dir.path(), &snippet()).findings.is_empty(),
                "{version}"
            );
        }
    }

    #[test]
    fn override_below_floor_or_without_version_is_advisory() {
        let below = "single_version_override(module_name = \"rules_java\", version = \"9.8.0\")\n";
        let no_version =
            "git_override(module_name = \"rules_java\", remote = \"x\", commit = \"y\")\n";
        for text in [below, no_version] {
            let dir = scratch(&[("MODULE.bazel", text)]);
            let plan = preflight(dir.path(), &snippet());
            assert_eq!(plan.findings.len(), 1, "{text}");
            assert!(!plan.findings[0].hard);
        }
    }

    #[test]
    fn rules_dx_workspace_is_not_applicable() {
        let dir = scratch(&[("MODULE.bazel", "module(name = \"rules_dx\")\n")]);
        assert!(!preflight(dir.path(), &snippet()).applicable);
    }

    #[test]
    fn bazelrc_repeat_is_advisory_with_line() {
        let dir = scratch(&[
            ("MODULE.bazel", "module(name = \"app\")\n"),
            (
                ".bazelrc",
                "# c\ntry-import %workspace%/extra.bazelrc\nbuild --jobs=2\n",
            ),
            ("extra.bazelrc", "\nbuild --verbose_failures\n"),
        ]);
        let plan = preflight(dir.path(), &snippet());
        let found: Vec<_> = plan
            .findings
            .iter()
            .filter(|finding| finding.kind == Kind::BazelrcConflict)
            .collect();
        assert_eq!(found.len(), 1, "{plan:?}");
        assert_eq!(
            (found[0].file.as_str(), found[0].line, found[0].hard),
            ("extra.bazelrc", 2, false)
        );
    }

    #[test]
    fn rc_files_that_import_each_other_are_compared_once() {
        let dir = scratch(&[
            ("MODULE.bazel", "module(name = \"app\")\n"),
            (
                ".bazelrc",
                "# build --verbose_failures\nimport %workspace%/z.bazelrc\nimport %workspace%/a.bazelrc\nbuild --verbose_failures\n",
            ),
            (
                "a.bazelrc",
                "import %workspace%/.bazelrc\nbuild --verbose_failures\n",
            ),
            (
                "z.bazelrc",
                "import %workspace%/a.bazelrc\nimport %workspace%/z.bazelrc\n",
            ),
        ]);
        let plan = preflight(dir.path(), &snippet());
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
            b"# caf\xe9\nbuild --verbose_failures\n",
        )
        .expect("bazelrc");
        let plan = preflight(dir.path(), &snippet());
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
        let plan = preflight(dir.path(), &snippet());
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
        let plan = preflight(dir.path(), &snippet());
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
        let plan = preflight(dir.path(), &snippet());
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
            (".bazelrc", "build --verbose_failures\n"),
            ("sub/x.txt", "x"),
        ]);
        let before = snapshot(dir.path());
        let _report = preflight(dir.path(), &snippet());
        assert_eq!(before, snapshot(dir.path()));
    }

    fn toolchain_findings(module: &str) -> Vec<Finding> {
        let dir = scratch(&[("MODULE.bazel", module)]);
        preflight(dir.path(), &snippet())
            .findings
            .into_iter()
            .filter(|finding| finding.kind == Kind::ToolchainConflict)
            .collect()
    }

    #[test]
    fn no_toolchains_no_findings() {
        assert_eq!(
            toolchain_findings("module(name = \"app\")\n"),
            Vec::<Finding>::new()
        );
    }

    #[test]
    fn user_rust_toolchain_tag_is_hard() {
        let module = format!(
            "module(name = \"app\")\n{RUST_EXT}my.toolchain(versions = [\"1.80.0\"])\nuse_repo(my, \"rust_toolchains\")\n"
        );
        let found = toolchain_findings(&module);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].hard);
        assert_eq!(found[0].subject, "rust");
        assert_eq!((found[0].file.as_str(), found[0].line), ("MODULE.bazel", 3));
    }

    #[test]
    fn registration_of_own_rust_repo_is_hard() {
        let module = format!(
            "{RUST_EXT}use_repo(my, \"my_rust\")\nregister_toolchains(\"@my_rust//:all\")\n"
        );
        let found = toolchain_findings(&module);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].hard && found[0].before.contains("@my_rust//:all"));
    }

    #[test]
    fn llvm_and_cc_configure_registrations_are_advisory() {
        for ext in [
            "x = use_extension(\"@toolchains_llvm//toolchain/extensions:llvm.bzl\", \"llvm\")\n",
            "x = use_extension(\"@bazel_tools//tools/cpp:cc_configure.bzl\", \"cc_configure_extension\")\n",
        ] {
            let module =
                format!("{ext}use_repo(x, \"cc_x\")\nregister_toolchains(\"@cc_x//:all\")\n");
            let found = toolchain_findings(&module);
            assert_eq!(found.len(), 1, "{found:?}");
            assert!(!found[0].hard && found[0].subject == "llvm/cc");
            assert!(found[0].hint.contains("first registration"));
        }
    }

    #[test]
    fn python_toolchain_is_advisory() {
        let module = "py = use_extension(\"@rules_python//python/extensions:python.bzl\", \"python\")\npy.toolchain(python_version = \"3.12\")\n";
        let found = toolchain_findings(module);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(!found[0].hard && found[0].subject == "python");
        assert!(found[0].hint.contains("@pythons_hub//:all"));
    }

    #[test]
    fn unknown_registration_is_not_flagged() {
        assert_eq!(
            toolchain_findings("register_toolchains(\"//my:cc_toolchain\")\n"),
            Vec::<Finding>::new()
        );
        assert_eq!(
            toolchain_findings("register_toolchains(\"@whatever//:all\")\n"),
            Vec::<Finding>::new()
        );
    }

    #[test]
    fn conflict_in_an_included_file_names_that_file() {
        let dir = scratch(&[
            ("MODULE.bazel", "include(\"//:tc.MODULE.bazel\")\n"),
            (
                "tc.MODULE.bazel",
                "my = use_extension(\"@rules_rust//rust:extensions.bzl\", \"rust\")\nmy.toolchain(versions = [\"1.80.0\"])\n",
            ),
        ]);
        let plan = preflight(dir.path(), &snippet());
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
    fn canonical_rust_setup_with_other_version_is_hard() {
        let module = format!(
            "module(name = \"app\")\n{RUST_EXT}my.toolchain(versions = [\"1.80.0\"])\nuse_repo(my, \"rust_toolchains\")\nregister_toolchains(\"@rust_toolchains//:all\")\n"
        );
        let found = toolchain_findings(&module);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].hard && found[0].subject == "rust");
    }

    #[test]
    fn adopted_repo_has_no_toolchain_findings() {
        let module = format!("module(name = \"app\")\n{}", snippet());
        assert_eq!(toolchain_findings(&module), Vec::<Finding>::new());
    }

    #[test]
    fn toolchain_section_renders() {
        let module = format!("{RUST_EXT}my.toolchain(versions = [\"1.80.0\"])\n");
        let dir = scratch(&[("MODULE.bazel", &module)]);
        let text = render_plan_text(
            "m",
            Some("dx init m --apply"),
            &preflight(dir.path(), &snippet()),
        );
        assert!(text.contains("toolchain conflicts:\n  rust "), "{text}");
        let clean = render_plan_text("m", Some("dx init m --apply"), &Preflight::default());
        assert!(clean.contains("toolchain conflicts:\n  none\n"), "{clean}");
    }
}
