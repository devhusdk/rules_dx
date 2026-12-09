use super::rules_dx_label;
use crate::args::Command;
use crate::reports::StandardFormat;
use alloc::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
    pub aspects: &'static [&'static str],
    pub command: Command,
    pub reports: &'static [StandardFormat],
}

impl CommandSpec {
    #[must_use]
    #[inline]
    pub fn accepts_report(&self, format: &str) -> bool {
        StandardFormat::parse(format).is_some_and(|parsed| self.reports.contains(&parsed))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Consumer<'ext> {
    pub extensions: &'ext BTreeSet<String>,
}

fn leak(label: String) -> &'static str {
    Box::leak(label.into_boxed_str())
}

fn core_labels(command: &str) -> Vec<String> {
    if command == "docs" {
        return dx_families::core_docs()
            .iter()
            .flat_map(dx_families::DocsFiles::labels)
            .collect();
    }
    dx_families::core_quality()
        .iter()
        .flat_map(|files| files.labels(command))
        .collect()
}

fn with_languages(command: &'static str) -> &'static [&'static str] {
    static ALL: OnceLock<BTreeMap<&'static str, &'static [&'static str]>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let mut all = BTreeMap::new();
        for verb in ["lint", "typecheck", "format", "docs"] {
            let mut labels: Vec<&'static str> = core_labels(verb).into_iter().map(leak).collect();
            for language in dx_families::quality_languages() {
                labels.extend(language.labels(verb).into_iter().map(leak));
            }
            if verb == "docs" {
                for language in dx_families::docs_languages() {
                    labels.extend(language.labels().into_iter().map(leak));
                }
            }
            all.extend([(verb, &*Box::leak(labels.into_boxed_slice()))]);
        }
        all
    });
    all.get(command).copied().unwrap_or_default()
}

#[must_use]
#[expect(
    clippy::match_same_arms,
    reason = "one arm per command keeps each command spec independent"
)]
#[inline]
pub fn spec(command: Command) -> CommandSpec {
    match command {
        Command::Lint => CommandSpec {
            command,
            aspects: with_languages("lint"),
            reports: &[StandardFormat::Sarif],
        },
        Command::Typecheck => CommandSpec {
            command,
            aspects: with_languages("typecheck"),
            reports: &[StandardFormat::Sarif],
        },
        Command::Format => CommandSpec {
            command,
            aspects: with_languages("format"),
            reports: &[],
        },
        Command::Generate => CommandSpec {
            command,
            aspects: &[],
            reports: &[],
        },
        Command::Build => CommandSpec {
            command,
            aspects: &[],
            reports: &[StandardFormat::Failures],
        },
        Command::Test => CommandSpec {
            command,
            aspects: &[],
            reports: &[
                StandardFormat::Junit,
                StandardFormat::Failures,
                StandardFormat::Results,
            ],
        },
        Command::Coverage => CommandSpec {
            command,
            aspects: &[],
            reports: &[
                StandardFormat::Lcov,
                StandardFormat::Sources,
                StandardFormat::Failures,
                StandardFormat::Results,
            ],
        },
        Command::Run => CommandSpec {
            command,
            aspects: &[],
            reports: &[],
        },
        Command::Deploy => CommandSpec {
            command,
            aspects: &[],
            reports: &[],
        },
        Command::Check => CommandSpec {
            command,
            aspects: &[],
            reports: &[
                StandardFormat::Sarif,
                StandardFormat::Lcov,
                StandardFormat::Sources,
            ],
        },
        Command::Clean => CommandSpec {
            command,
            aspects: &[],
            reports: &[],
        },
        Command::Sync => CommandSpec {
            command,
            aspects: &[],
            reports: &[],
        },
        Command::Bench
        | Command::Lock
        | Command::Init
        | Command::Upgrade
        | Command::Worktree
        | Command::Fuzz
        | Command::Status
        | Command::Config
        | Command::Fetch
        | Command::Watch
        | Command::Completion => CommandSpec {
            command,
            aspects: &[],
            reports: &[],
        },
        Command::Security => CommandSpec {
            command,
            aspects: &[],
            reports: &[StandardFormat::Sarif],
        },
        Command::License => CommandSpec {
            command,
            aspects: &[],
            reports: &[
                StandardFormat::Sarif,
                StandardFormat::Spdx,
                StandardFormat::Cyclonedx,
            ],
        },
        Command::Update => CommandSpec {
            command,
            aspects: &[],
            reports: &[],
        },
        Command::Docs => CommandSpec {
            command,
            aspects: with_languages("docs"),
            reports: &[],
        },
    }
}

#[must_use]
#[inline]
pub fn aspects_for(command: Command, consumer: Consumer<'_>) -> Vec<&'static str> {
    spec(command)
        .aspects
        .iter()
        .copied()
        .filter(|aspect| wanted(aspect, consumer))
        .collect()
}

fn wanted(label: &str, consumer: Consumer<'_>) -> bool {
    aspect_requirements(label)
        .iter()
        .all(|any| any.iter().any(|mark| consumer.extensions.contains(mark)))
}

#[must_use]
#[inline]
pub fn aspect_requirements(label: &str) -> Vec<Vec<String>> {
    let (file, name) = label.split_once('%').unwrap_or((label, ""));
    if let Some(row) = dx_families::core_scoped_quality()
        .iter()
        .find(|row| row.bzl == file && row.aspects.values().flatten().any(|aspect| aspect == name))
    {
        return row.requirements();
    }
    if let Some(language) = quality_owner(file) {
        return language.requirements();
    }
    dx_families::docs_languages()
        .iter()
        .find(|language| language.bzl == file)
        .map(|language| vec![language.file_extensions.clone()])
        .unwrap_or_default()
}

#[must_use]
#[inline]
pub fn runs_on(label: &str, platform: &str) -> bool {
    let file = label.split_once('%').map_or(label, |(file, _)| file);
    quality_owner(file).is_none_or(|language| language.runs_on(platform))
}

fn quality_owner(file: &str) -> Option<&'static dx_families::QualityFiles> {
    dx_families::quality_languages()
        .iter()
        .find(|language| language.bzl == file && !language.aspects.is_empty())
}

#[must_use]
#[inline]
pub fn aspect_marks(label: &str) -> Option<Vec<String>> {
    let repo = format!("@{}//", super::rules_dx_repo());
    let (file, name) = label.strip_prefix(&repo)?.split_once('%')?;
    let quality = dx_families::core_scoped_quality()
        .iter()
        .find(|row| row.bzl == file && row.aspects.values().flatten().any(|aspect| aspect == name))
        .or_else(|| quality_owner(file));
    let marks = match quality {
        Some(files) => [
            files.file_extensions.as_slice(),
            files.file_names.as_slice(),
        ]
        .concat(),
        None => dx_families::docs_languages()
            .iter()
            .find(|language| {
                language.bzl == file && language.aspects.iter().any(|aspect| aspect == name)
            })?
            .file_extensions
            .clone(),
    };
    (!marks.is_empty()).then_some(marks)
}

#[must_use]
#[inline]
pub fn all_aspect_labels() -> Vec<String> {
    use clap::ValueEnum as _;
    let labels: BTreeSet<String> = Command::value_variants()
        .iter()
        .flat_map(|command| command_aspect_labels(*command))
        .collect();
    labels.into_iter().collect()
}

fn extra_aspect_labels(command: Command) -> Vec<String> {
    let mut labels = Vec::new();
    if command.is_managed() {
        labels.extend(super::managed::managed_aspects());
    }
    if command == Command::Coverage {
        labels.push(rules_dx_label(dx_lcov::SOURCES_ASPECT));
    }
    labels
}

#[must_use]
#[inline]
pub fn command_aspect_labels(command: Command) -> BTreeSet<String> {
    let commands = if command == Command::Check {
        vec![Command::Format, Command::Lint, Command::Typecheck]
    } else {
        vec![command]
    };
    commands
        .into_iter()
        .flat_map(|each| {
            let shipped = spec(each)
                .aspects
                .iter()
                .copied()
                .chain(super::quality::bundle_aspect(each))
                .map(rules_dx_label);
            shipped.chain(extra_aspect_labels(each))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_applies_the_format_lint_and_typecheck_aspects_only() {
        let check = command_aspect_labels(Command::Check);
        for command in [Command::Format, Command::Lint, Command::Typecheck] {
            let labels = command_aspect_labels(command);
            assert!(!labels.is_empty(), "{command:?}");
            assert!(labels.is_subset(&check), "{command:?}");
        }
        for label in super::super::managed::managed_aspects()
            .into_iter()
            .chain(command_aspect_labels(Command::Docs))
        {
            assert!(!check.contains(&label), "{label}");
        }
        assert!(
            command_aspect_labels(Command::Test).is_empty(),
            "test applies no dx aspect"
        );
    }

    fn applied_flags(argv: &[String]) -> BTreeSet<String> {
        argv.iter()
            .filter_map(|arg| arg.strip_prefix("--aspects="))
            .flat_map(|labels| labels.split(','))
            .map(ToOwned::to_owned)
            .collect()
    }

    #[test]
    fn aspects_in_the_coverage_and_sync_argv_are_the_registered_ones() {
        let registered = all_aspect_labels();
        let coverage = applied_flags(&super::super::workflow::workflow_options(
            super::super::workflow::WorkflowVerb::Coverage,
            &[],
            None,
        ));
        assert!(!coverage.is_empty());
        assert_eq!(coverage, command_aspect_labels(Command::Coverage));
        let roots = ["//...".to_owned()];
        let sync = super::super::managed::plan_managed_with_roots(
            Command::Sync,
            &roots,
            &[],
            "/tmp/bep.json",
            &[],
        )
        .expect("sync plan");
        let applied = applied_flags(&sync.argv);
        assert!(!applied.is_empty());
        assert_eq!(applied, command_aspect_labels(Command::Sync));
        for label in coverage.iter().chain(&applied) {
            assert!(registered.contains(label), "{label}");
        }
    }

    #[test]
    fn every_licensed_core_row_returns_its_own_marks() {
        for row in dx_families::core_scoped_quality()
            .iter()
            .filter(|row| !row.licenses.is_empty())
        {
            let marks = [row.file_extensions.as_slice(), row.file_names.as_slice()].concat();
            for name in row.aspects.values().flatten() {
                let label = rules_dx_label(&format!("{}%{name}", row.bzl));
                assert_eq!(
                    aspect_marks(&label),
                    (!marks.is_empty()).then(|| marks.clone()),
                    "{label}"
                );
            }
        }
    }

    #[test]
    fn all_aspect_labels_cover_registry_and_managed_aspects() {
        let labels = all_aspect_labels();
        assert!(
            labels
                .contains(&"@rules_dx//core/quality:families/core.bzl%real_lint_aspect".to_owned())
        );
        assert!(labels.contains(
            &"@rules_dx//core/quality:families/core.bzl%real_typecheck_aspect".to_owned()
        ));
        assert!(labels.contains(&dx_codegen::aspect_label(super::super::rules_dx_repo())));
        assert!(labels.contains(&dx_env_plan::aspect_label(super::super::rules_dx_repo())));
        let mut sorted = labels.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(labels, sorted);
    }

    #[test]
    fn labels_point_at_the_file_that_defines_the_aspect() {
        use clap::ValueEnum as _;
        for command in Command::value_variants() {
            let entry = spec(*command);
            for label in entry.aspects {
                let (file, _) = label.rsplit_once('%').expect("label has a name");
                if file.starts_with("tools/docs") {
                    continue;
                }
                assert!(
                    file.starts_with("core/quality:families/")
                        || file.contains("/private/quality:"),
                    "{label}"
                );
            }
        }
    }

    fn extensions(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn consumer(extensions: &BTreeSet<String>) -> Consumer<'_> {
        Consumer { extensions }
    }

    #[test]
    fn go_only_consumer_docs_selects_the_core_aspect_and_go() {
        let extensions = extensions(&[".go", ".json", ".md"]);
        let labels = aspects_for(Command::Docs, consumer(&extensions));
        assert_eq!(
            labels,
            [
                "tools/docs:aspect.bzl%real_docs_aspect",
                "tools/docs/go:aspect.bzl%real_go_docs_aspect"
            ]
        );
    }

    #[test]
    fn java_only_consumer_docs_select_only_the_java_aspect() {
        let extensions = extensions(&[".java"]);
        let labels = aspects_for(Command::Docs, consumer(&extensions));
        assert_eq!(
            labels,
            [
                "tools/docs:aspect.bzl%real_docs_aspect",
                "tools/docs/jvm:aspect.bzl%real_jvm_docs_aspect"
            ]
        );
    }

    #[test]
    fn scala_and_kotlin_consumer_docs_select_their_own_aspects() {
        let scala = extensions(&[".scala"]);
        let labels = aspects_for(Command::Docs, consumer(&scala));
        assert!(labels.contains(&"tools/docs/scala:aspect.bzl%real_scala_docs_aspect"));
        assert!(!labels.contains(&"tools/docs/jvm:aspect.bzl%real_jvm_docs_aspect"));
        let kotlin = extensions(&[".kt"]);
        let labels_second = aspects_for(Command::Docs, consumer(&kotlin));
        assert!(labels_second.contains(&"tools/docs/kotlin:aspect.bzl%real_kotlin_docs_aspect"));
        assert!(!labels_second.contains(&"tools/docs/jvm:aspect.bzl%real_jvm_docs_aspect"));
    }

    #[test]
    fn a_language_sharing_the_core_file_does_not_gate_it() {
        let extensions = extensions(&[".go"]);
        let lint = aspects_for(Command::Lint, consumer(&extensions));
        assert!(lint.contains(&"core/quality:families/core.bzl%real_lint_aspect"));
        assert!(quality_owner("core/quality:families/core.bzl").is_none());
    }

    #[test]
    fn core_tool_shards_run_only_with_their_files() {
        let biome = "core/quality:families/core.bzl%real_biome_lint_aspect";
        let vale = "core/quality:families/core.bzl%real_vale_lint_aspect";
        let core = "core/quality:families/core.bzl%real_lint_aspect";
        let rust = extensions(&[".bazel", ".rs"]);
        let lint = aspects_for(Command::Lint, consumer(&rust));
        assert!(lint.contains(&core), "{lint:?}");
        assert!(!lint.contains(&biome), "{lint:?}");
        assert!(!lint.contains(&vale), "{lint:?}");
        let format = aspects_for(Command::Format, consumer(&rust));
        assert!(
            format
                .iter()
                .all(|label| !label.contains("biome") && !label.contains("docstrfmt")),
            "{format:?}"
        );
        let biome_on = dx_families::tool_mark("biome");
        let vale_on = dx_families::tool_mark("vale");
        let defaults = extensions(&[".json", ".md", &biome_on]);
        let lint_second = aspects_for(Command::Lint, consumer(&defaults));
        assert!(
            lint_second.contains(&biome) && !lint_second.contains(&vale),
            "{lint_second:?}"
        );
        let prose = extensions(&[".json", ".md", &biome_on, &vale_on]);
        let lint_third = aspects_for(Command::Lint, consumer(&prose));
        assert!(
            lint_third.contains(&biome) && lint_third.contains(&vale),
            "{lint_third:?}"
        );
        let selected_only = extensions(&[".rs", &biome_on, &vale_on]);
        let lint_fourth = aspects_for(Command::Lint, consumer(&selected_only));
        assert!(
            !lint_fourth.contains(&biome) && !lint_fourth.contains(&vale),
            "{lint_fourth:?}"
        );
        let docstrfmt = "core/quality:families/core.bzl%real_docstrfmt_format_aspect";
        let docs_only = extensions(&[".rst"]);
        assert!(!aspects_for(Command::Format, consumer(&docs_only)).contains(&docstrfmt));
        let rst_second = extensions(&[".rst", &dx_families::tool_mark("docstrfmt")]);
        let format_second = aspects_for(Command::Format, consumer(&rst_second));
        assert!(format_second.contains(&docstrfmt), "{format_second:?}");
    }

    #[test]
    fn core_family_aspects_skip_a_consumer_without_their_files() {
        let java = extensions(&[".bazel", ".java", ".md", ".yml", "BUILD"]);
        let mut labels = Vec::new();
        for command in [Command::Format, Command::Lint, Command::Typecheck] {
            labels.extend(aspects_for(command, consumer(&java)));
        }
        for family in [
            "cue",
            "html_template",
            "jsonnet",
            "latex",
            "nix",
            "pkl",
            "shell",
            "typst",
            "xml",
        ] {
            let file = format!("core/quality:families/{family}.bzl%");
            assert!(
                labels.iter().all(|label| !label.starts_with(&file)),
                "{family}: {labels:?}"
            );
        }
        for kept in [
            "core/quality:families/core.bzl%real_lint_aspect",
            "core/quality:families/text.bzl%real_text_lint_aspect",
            "core/quality:families/yaml.bzl%real_yaml_lint_aspect",
            "core/quality:families/oci_image.bzl%real_oci_image_lint_aspect",
        ] {
            assert!(labels.contains(&kept), "{kept}: {labels:?}");
        }
    }

    #[test]
    fn core_family_aspects_run_with_their_files() {
        let present = extensions(&[".cue", ".java", ".sh"]);
        let format = aspects_for(Command::Format, consumer(&present));
        let lint = aspects_for(Command::Lint, consumer(&present));
        let typecheck = aspects_for(Command::Typecheck, consumer(&present));
        assert!(format.contains(&"core/quality:families/cue.bzl%real_cue_format_aspect"));
        assert!(typecheck.contains(&"core/quality:families/cue.bzl%real_cue_typecheck_aspect"));
        assert!(format.contains(&"core/quality:families/shell.bzl%real_shell_format_aspect"));
        assert!(lint.contains(&"core/quality:families/shell.bzl%real_shell_lint_aspect"));
        assert!(!lint.contains(&"core/quality:families/nix.bzl%real_nix_lint_aspect"));
        let kubernetes_json = extensions(&[".json"]);
        let format_second = aspects_for(Command::Format, consumer(&kubernetes_json));
        assert!(format_second.contains(&"core/quality:families/yaml.bzl%real_yaml_format_aspect"));
        for row in dx_families::core_scoped_quality()
            .iter()
            .filter(|row| row.tools.is_empty())
        {
            for extension in &row.file_extensions {
                let marks = extensions(&[extension]);
                for (command, name) in [
                    (Command::Format, "format"),
                    (Command::Lint, "lint"),
                    (Command::Typecheck, "typecheck"),
                ] {
                    let wanted = aspects_for(command, consumer(&marks));
                    for label in row.labels(name) {
                        assert!(
                            wanted.contains(&label.as_str()),
                            "{extension} selects {label}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn go_only_consumer_selects_core_and_go() {
        let extensions = extensions(&[".go", ".json", ".md"]);
        for command in [Command::Lint, Command::Typecheck, Command::Format] {
            let entry = spec(command);
            let labels = aspects_for(command, consumer(&extensions));
            for label in &labels {
                let file = label.split_once('%').expect("label has a name").0;
                let language = quality_owner(file);
                assert!(
                    language.is_none_or(|owner| owner.bzl == "go/private/quality:go.bzl"
                        || owner.file_extensions.iter().any(|ext| ext == ".json")),
                    "{command:?}: {label}"
                );
            }
            assert!(
                labels
                    .iter()
                    .any(|label| label.contains("go/private/quality:go.bzl"))
            );
            assert!(
                labels
                    .iter()
                    .any(|label| label.contains("families/core.bzl"))
            );
            assert!(labels.len() < entry.aspects.len());
        }
    }

    #[test]
    fn every_non_core_aspect_label_maps_to_one_language_file() {
        use clap::ValueEnum as _;
        for command in Command::value_variants() {
            let entry = spec(*command);
            for label in entry.aspects {
                let file = label.split_once('%').expect("label has a name").0;
                let owners = dx_families::quality_languages()
                    .iter()
                    .filter(|language| language.bzl == file)
                    .count();
                assert!(owners <= 1, "{label}");
            }
            let mut sorted: Vec<&str> = entry.aspects.to_vec();
            sorted.sort_unstable();
            let before = sorted.len();
            sorted.dedup();
            assert_eq!(before, sorted.len(), "{command:?} lists a label twice");
        }
    }

    #[test]
    fn core_table_lists_only_core_files() {
        let labels: Vec<String> = ["lint", "typecheck", "format", "docs"]
            .into_iter()
            .flat_map(core_labels)
            .collect();
        assert!(labels.len() > 20, "{labels:?}");
        for label in &labels {
            assert!(
                label.starts_with("core/quality:families/") || label.starts_with("tools/docs:"),
                "{label} belongs in its lang.json quality entry"
            );
        }
    }

    #[test]
    fn languages_without_their_files_are_not_selected() {
        let extensions = extensions(&[".go"]);
        let lint = aspects_for(Command::Lint, consumer(&extensions));
        assert!(
            !lint
                .contains(&"kubernetes/private/quality:kubernetes.bzl%real_kubernetes_lint_aspect")
        );
        assert!(
            !lint
                .contains(&"dockerfile/private/quality:dockerfile.bzl%real_dockerfile_lint_aspect")
        );
        assert!(!lint.contains(&"make/private/quality:make.bzl%real_make_lint_aspect"));
        assert!(!lint.contains(&"sql/private/quality:sql.bzl%real_sql_lint_aspect"));
    }

    const KUBERNETES_LINT: &str =
        "kubernetes/private/quality:kubernetes.bzl%real_kubernetes_lint_aspect";

    fn manifest_mark() -> String {
        dx_families::yaml_keys_mark(&["apiVersion".to_owned(), "kind".to_owned()])
    }

    #[test]
    fn a_plain_yaml_file_selects_the_yaml_languages_but_not_kubernetes() {
        let yaml = extensions(&[".json", ".yaml", ".yml"]);
        let lint = aspects_for(Command::Lint, consumer(&yaml));
        for label in [
            "ansible/private/quality:ansible.bzl%real_ansible_lint_aspect",
            "cloudformation/private/quality:cloudformation.bzl%real_cloudformation_lint_aspect",
            "core/quality:families/yaml.bzl%real_yaml_lint_aspect",
        ] {
            assert!(lint.contains(&label), "{label}");
        }
        assert!(!lint.contains(&KUBERNETES_LINT), "{lint:?}");
    }

    #[test]
    fn a_kubernetes_manifest_selects_the_kubernetes_lint() {
        let manifest = extensions(&[".yaml", &manifest_mark()]);
        let lint = aspects_for(Command::Lint, consumer(&manifest));
        assert!(lint.contains(&KUBERNETES_LINT), "{lint:?}");
        assert!(lint.contains(&"core/quality:families/yaml.bzl%real_yaml_lint_aspect"));
    }

    #[test]
    fn a_helm_chart_selects_the_kubernetes_lint() {
        let chart = extensions(&[".yaml", "Chart.yaml"]);
        let lint = aspects_for(Command::Lint, consumer(&chart));
        assert!(lint.contains(&KUBERNETES_LINT), "{lint:?}");
    }

    #[test]
    fn a_file_name_selects_its_language() {
        let make = extensions(&["Makefile"]);
        let lint = aspects_for(Command::Lint, consumer(&make));
        assert!(lint.contains(&"make/private/quality:make.bzl%real_make_lint_aspect"));
        let cmake = extensions(&["CMakeLists.txt"]);
        let format = aspects_for(Command::Format, consumer(&cmake));
        assert!(format.contains(&"cmake/private/quality:cmake.bzl%real_cmake_format_aspect"));
        for mark in ["Dockerfile", "Containerfile", ".dockerfile"] {
            let docker = extensions(&[mark]);
            let lint_second = aspects_for(Command::Lint, consumer(&docker));
            assert!(lint_second.contains(
                &"dockerfile/private/quality:dockerfile.bzl%real_dockerfile_lint_aspect"
            ));
        }
    }

    #[test]
    fn a_language_outside_the_core_table_is_selected_by_its_files() {
        for (extension, label) in [
            (
                ".bicep",
                "bicep/private/quality:bicep.bzl%real_bicep_lint_aspect",
            ),
            (
                ".rego",
                "rego/private/quality:rego.bzl%real_rego_lint_aspect",
            ),
            (".sql", "sql/private/quality:sql.bzl%real_sql_lint_aspect"),
            (
                ".tf",
                "terraform/private/quality:terraform.bzl%real_terraform_lint_aspect",
            ),
        ] {
            let extensions = extensions(&[extension]);
            let lint = aspects_for(Command::Lint, consumer(&extensions));
            assert!(lint.contains(&label), "{label}");
        }
    }

    #[test]
    fn every_language_file_has_aspects() {
        use clap::ValueEnum as _;
        for language in dx_families::quality_languages() {
            let used = Command::value_variants().iter().any(|command| {
                let entry = spec(*command);
                entry.aspects.iter().any(|label| {
                    label.split_once('%').map(|(file, _)| file) == Some(language.bzl.as_str())
                })
            });
            assert!(used, "{} names no aspect", language.bzl);
        }
    }

    #[test]
    fn aspects_of_a_language_run_only_on_its_platforms() {
        let php = "core/quality:families/php.bzl%real_php_lint_aspect";
        assert!(spec(Command::Lint).aspects.contains(&php));
        assert!(runs_on(php, "linux_x86_64"));
        assert!(!runs_on(php, "windows_arm64"));
        let core = "core/quality:families/core.bzl%real_lint_aspect";
        assert!(runs_on(core, "windows_arm64"));
    }

    #[test]
    fn registry_aspects_are_relative_to_rules_dx() {
        use clap::ValueEnum as _;
        for command in Command::value_variants() {
            let entry = spec(*command);
            for aspect in entry.aspects {
                assert!(!aspect.starts_with('@'), "{command:?}: {aspect}");
            }
        }
    }

    fn assert_core_then_languages(entry: &CommandSpec) {
        let command = match entry.command {
            Command::Lint => "lint",
            Command::Typecheck => "typecheck",
            Command::Security
            | Command::License
            | Command::Format
            | Command::Generate
            | Command::Build
            | Command::Test
            | Command::Coverage
            | Command::Bench
            | Command::Run
            | Command::Deploy
            | Command::Check
            | Command::Clean
            | Command::Lock
            | Command::Update
            | Command::Sync
            | Command::Init
            | Command::Upgrade
            | Command::Status
            | Command::Watch
            | Command::Completion
            | Command::Docs
            | Command::Worktree
            | Command::Fuzz
            | Command::Config
            | Command::Fetch => "format",
        };
        let core = core_labels(command);
        assert_eq!(&entry.aspects[..core.len()], core);
        let language_aspects: Vec<&str> = entry.aspects[core.len()..].to_vec();
        assert_ne!(language_aspects.len(), 0);
        for label in &language_aspects {
            let file = label.split_once('%').expect("label has a name").0;
            assert!(
                dx_families::quality_languages()
                    .iter()
                    .any(|language| language.bzl == file),
                "{label} is in no lang.json quality entry"
            );
        }
    }

    #[test]
    fn registry_entries_match_command_contract() {
        let lint = spec(Command::Lint);
        assert_core_then_languages(&lint);
        assert_eq!(lint.reports, &[StandardFormat::Sarif]);
        let typecheck = spec(Command::Typecheck);
        assert_core_then_languages(&typecheck);
        assert_eq!(typecheck.reports, &[StandardFormat::Sarif]);
        let format = spec(Command::Format);
        assert_core_then_languages(&format);
        assert_eq!(format.reports, []);
        let build = spec(Command::Build);
        assert_eq!(build.aspects, Vec::<String>::new());
        assert_eq!(build.reports, &[StandardFormat::Failures]);
        let test = spec(Command::Test);
        assert_eq!(
            test.reports,
            &[
                StandardFormat::Junit,
                StandardFormat::Failures,
                StandardFormat::Results
            ]
        );
        let coverage = spec(Command::Coverage);
        assert_eq!(
            coverage.reports,
            &[
                StandardFormat::Lcov,
                StandardFormat::Sources,
                StandardFormat::Failures,
                StandardFormat::Results
            ]
        );
        let docs = spec(Command::Docs);
        assert_eq!(docs.aspects[0], "tools/docs:aspect.bzl%real_docs_aspect");
        assert!(
            docs.aspects
                .contains(&"tools/docs/go:aspect.bzl%real_go_docs_aspect")
        );
        assert_eq!(docs.reports, []);
        let run = spec(Command::Run);
        assert_eq!(run.aspects, Vec::<String>::new());
        assert_eq!(run.reports, []);
        let generate = spec(Command::Generate);
        assert_eq!(generate.aspects, Vec::<String>::new());
        assert_eq!(generate.reports, []);
        let clean = spec(Command::Clean);
        assert_eq!(clean.aspects, Vec::<String>::new());
        assert_eq!(clean.reports, []);
        let env = spec(Command::Sync);
        assert_eq!(env.aspects, Vec::<String>::new());
        assert_eq!(env.reports, []);
        assert!(Command::Sync.is_managed());
        for command in [Command::Security, Command::License] {
            let entry = spec(command);
            assert_eq!(entry.aspects, Vec::<String>::new());
        }
        assert_eq!(spec(Command::Security).reports, &[StandardFormat::Sarif]);
        assert_eq!(
            spec(Command::License).reports,
            &[
                StandardFormat::Sarif,
                StandardFormat::Spdx,
                StandardFormat::Cyclonedx
            ]
        );
        let update = spec(Command::Update);
        assert_eq!(update.aspects, Vec::<String>::new());
        assert_eq!(update.reports, []);
    }

    #[test]
    fn standard_format_names_and_parsing_are_inverses() {
        for format in [
            StandardFormat::Sarif,
            StandardFormat::Junit,
            StandardFormat::Lcov,
            StandardFormat::Sources,
            StandardFormat::Failures,
            StandardFormat::Results,
            StandardFormat::Spdx,
            StandardFormat::Cyclonedx,
        ] {
            assert_eq!(StandardFormat::parse(format.name()), Some(format));
        }
        for text in ["sraif", "SARIF", "Junit", "", "sarif "] {
            assert_eq!(StandardFormat::parse(text), None, "{text:?} must not parse");
        }
    }

    #[test]
    fn every_standard_format_reaches_at_least_one_command() {
        use clap::ValueEnum as _;
        for format in [
            StandardFormat::Sarif,
            StandardFormat::Junit,
            StandardFormat::Lcov,
            StandardFormat::Sources,
            StandardFormat::Failures,
            StandardFormat::Results,
            StandardFormat::Spdx,
            StandardFormat::Cyclonedx,
        ] {
            assert!(
                Command::value_variants()
                    .iter()
                    .any(|command| spec(*command).accepts_report(format.name())),
                "no command accepts the {format:?} format"
            );
        }
    }
}
