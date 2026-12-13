#[cfg(test)]
pub(crate) mod owners {
    use super::Command::{self, *};

    pub(crate) const APPLY_COMMANDS: [Command; 11] = [
        Lint, Typecheck, Format, Generate, Deploy, Check, Update, Init, Upgrade, Watch, Worktree,
    ];
    pub(crate) const BUILD_MODE_OWNERS: [Command; 6] = [Build, Test, Run, Deploy, Watch, Fetch];
    pub(crate) const AFFECTED_OWNERS: [Command; 12] = [
        Security, License, Lint, Typecheck, Format, Generate, Build, Test, Coverage, Deploy, Check,
        Fetch,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_json_command_writes_the_common_envelope() {
        use clap::ValueEnum as _;
        for command in Command::value_variants()
            .iter()
            .copied()
            .filter(|cmd| cmd.output_caps().json)
        {
            let name = command.name();
            let started = dx_output::command_started(name, "default").expect("started");
            assert_eq!(
                started.to_string(),
                format!(
                    r#"{{"command":"{name}","event":"command_started","mode":"default","schema":{{"major":{},"minor":{}}}}}"#,
                    dx_output::SCHEMA_MAJOR,
                    dx_output::SCHEMA_MINOR
                ),
                "dx {name} command_started"
            );
            for (code, status) in [(0i32, "ok"), (1i32, "failed"), (3i32, "failed")] {
                let finished =
                    dx_output::command_finished(code, &dx_output::FinishedCounts::default());
                assert_eq!(
                    finished.to_string(),
                    format!(
                        r#"{{"event":"command_finished","exit_code":{code},"schema":{{"major":{},"minor":{}}},"status":"{status}"}}"#,
                        dx_output::SCHEMA_MAJOR,
                        dx_output::SCHEMA_MINOR
                    ),
                    "dx {name} command_finished"
                );
            }
        }
    }

    #[test]
    fn support_sets_are_pinned() {
        use clap::ValueEnum as _;
        let all = Command::value_variants();
        let set = |pred: fn(Command) -> bool| -> Vec<Command> {
            all.iter().copied().filter(|cmd| pred(*cmd)).collect()
        };
        let json: Vec<Command> = all
            .iter()
            .copied()
            .filter(|cmd| !matches!(cmd, Command::Deploy | Command::Completion))
            .collect();
        assert_eq!(set(Command::supports_json), json);
        for command in all {
            assert_eq!(
                command.output_caps().json,
                super::super::grammar::accepts_long(*command, "output"),
                "dx {} output capability",
                command.name()
            );
            assert!(
                command.output_caps().json || !command.output_caps().streamed,
                "{command:?}"
            );
        }
        let in_order = |names: &[Command]| -> Vec<Command> {
            all.iter()
                .copied()
                .filter(|cmd| names.contains(cmd))
                .collect()
        };
        assert_eq!(
            set(Command::supports_diff),
            in_order(&[
                Command::Lint,
                Command::Typecheck,
                Command::Format,
                Command::Generate,
                Command::Check,
                Command::Watch
            ])
        );
        assert_eq!(
            set(Command::supports_here),
            in_order(&[
                Command::Security,
                Command::License,
                Command::Lint,
                Command::Typecheck,
                Command::Format,
                Command::Generate,
                Command::Build,
                Command::Test,
                Command::Coverage,
                Command::Bench,
                Command::Check,
                Command::Docs,
                Command::Fuzz,
                Command::Fetch
            ])
        );
        assert_eq!(
            set(Command::supports_fail_on),
            in_order(&[
                Command::Security,
                Command::License,
                Command::Lint,
                Command::Typecheck,
                Command::Format,
                Command::Coverage,
                Command::Check,
                Command::Update
            ])
        );
    }

    #[test]
    fn apply_commands_are_exactly_the_grammar_apply_owners() {
        use super::owners::APPLY_COMMANDS;
        use clap::ValueEnum as _;
        for command in Command::value_variants() {
            assert_eq!(
                APPLY_COMMANDS.contains(command),
                command.supports_apply(),
                "{command:?}"
            );
        }
    }

    #[test]
    fn command_names_are_stable() {
        assert_eq!(Command::Security.name(), "security");
        assert_eq!(Command::License.name(), "license");
        assert_eq!(Command::Update.name(), "update");
        assert_eq!(Command::Upgrade.name(), "upgrade");
        assert!(Command::Upgrade.is_adoption());
        assert!(Command::Upgrade.supports_json());
        assert!(!Command::Upgrade.supports_diff());
        assert_eq!(Command::Lint.name(), "lint");
        assert_eq!(Command::Typecheck.name(), "typecheck");
        assert_eq!(Command::Format.name(), "format");
        assert_eq!(Command::Generate.name(), "generate");
        assert_eq!(Command::Build.name(), "build");
        assert_eq!(Command::Test.name(), "test");
        assert_eq!(Command::Coverage.name(), "coverage");
        assert_eq!(Command::Bench.name(), "bench");
        assert_eq!(Command::Run.name(), "run");
        assert_eq!(Command::Sync.name(), "sync");
        assert!(Command::Sync.is_managed());
        assert!(!Command::Sync.is_adoption());
        assert!(!Command::Clean.is_managed());
        assert_eq!(Command::Docs.name(), "docs");
        assert!(!Command::Docs.is_adoption());
        assert!(!Command::Docs.is_managed());
        assert!(Command::Docs.supports_json());
        assert!(!Command::Docs.supports_diff());
        assert!(Command::Docs.supports_here());
    }

    #[test]
    fn command_names_are_clap_value_enum() {
        use clap::ValueEnum as _;
        let commands = [
            Command::Security,
            Command::License,
            Command::Lint,
            Command::Typecheck,
            Command::Format,
            Command::Generate,
            Command::Build,
            Command::Test,
            Command::Coverage,
            Command::Bench,
            Command::Run,
            Command::Deploy,
            Command::Check,
            Command::Clean,
            Command::Update,
            Command::Sync,
            Command::Init,
            Command::Upgrade,
            Command::Status,
            Command::Watch,
            Command::Completion,
            Command::Docs,
            Command::Worktree,
            Command::Fuzz,
            Command::Config,
            Command::Fetch,
            Command::Lock,
        ];
        assert_eq!(commands.len(), Command::value_variants().len());
        for command in commands {
            assert_eq!(Command::parse(command.name()), Some(command), "{command:?}");
            assert_eq!(
                command.to_possible_value().expect("named").get_name(),
                command.name()
            );
        }
        assert_eq!(Command::parse("Lint"), None);
        assert_eq!(Command::parse("type-check"), None);
        assert_eq!(Command::parse("dx"), None);
    }

    #[test]
    fn registry_names_round_trip_and_reject_excluded_commands() {
        use clap::ValueEnum as _;
        for command in Command::value_variants() {
            assert_eq!(
                Command::parse(command.name()),
                Some(*command),
                "{command:?}"
            );
        }
        for excluded in ["doctor", "configure", "bogus"] {
            assert_eq!(
                Command::parse(excluded),
                None,
                "{excluded} must stay rejected as unknown"
            );
        }
    }

    #[test]
    fn upgrade_help_names_the_module_bazel_pin() {
        let help = [Command::Upgrade.describe(), Command::Upgrade.scopes_text()];
        for text in help {
            assert!(text.contains("MODULE.bazel"), "{text}");
            assert!(!text.contains(".dx/pins"), "{text}");
            assert!(!text.contains("launcher"), "{text}");
        }
    }

    #[test]
    fn help_names_check_default_and_apply() {
        assert!(
            Command::Check.describe().contains("check by default"),
            "check help must name its check default"
        );
        for command in [
            Command::Lint,
            Command::Typecheck,
            Command::Format,
            Command::Generate,
            Command::Check,
            Command::Update,
            Command::Init,
            Command::Upgrade,
        ] {
            assert!(
                command.describe().contains("check by default"),
                "{command:?} help must name its check default: {}",
                command.describe()
            );
            assert!(
                command.describe().contains("--apply"),
                "{command:?} help must name --apply: {}",
                command.describe()
            );
        }
        for command in [
            Command::Lint,
            Command::Typecheck,
            Command::Format,
            Command::Generate,
            Command::Check,
        ] {
            assert!(command.supports_diff(), "{command:?} must support --diff");
        }
        assert!(!Command::Update.supports_diff());
    }

    #[test]
    fn fallback_usage_registry_is_single_sourced() {
        use clap::ValueEnum as _;
        let list = Command::pipe_list();
        let missing_text = super::super::ArgsError::MissingCommand.to_string();
        let unknown_text = super::super::help::unknown_command_text("bogus");
        assert!(
            missing_text.contains(&list),
            "ArgsError::MissingCommand drifted from pipe_list: {missing_text}"
        );
        for command in Command::value_variants() {
            assert!(
                unknown_text.contains(command.name()),
                "clap must name {} when the command is unknown: {unknown_text}",
                command.name()
            );
        }
        assert_eq!(
            list,
            "security|license|lint|typecheck|format|generate|build|test|coverage|bench|run|deploy|check|clean|update|sync|init|upgrade|status|watch|completion|docs|worktree|fuzz|config|fetch|lock",
            "pipe_list order must match the command table order"
        );
    }

    #[test]
    fn scope_defaults_partition_covers_all_commands() {
        use clap::ValueEnum as _;
        for command in Command::value_variants() {
            let policy = command.scope_policy();
            assert!(
                [
                    "default-//...",
                    "default-repo",
                    "default-repo|exact-label",
                    "require",
                    "require-file+label",
                    "require-label",
                    "selector-default-all",
                    "reject",
                    "optional-name",
                ]
                .contains(&policy),
                "{command:?} has unknown scope policy {policy}"
            );
            if command.supports_here() {
                assert!(
                    policy.starts_with("default-"),
                    "{command:?} supports --here so policy must be default-*: {policy}"
                );
            }
            if command.is_managed() {
                assert_eq!(
                    policy, "default-repo|exact-label",
                    "{command:?} managed policy must stay exact-label"
                );
            }
            if command.is_adoption()
                && matches!(
                    command,
                    Command::Status | Command::Upgrade | Command::Completion | Command::Config
                )
            {
                assert!(
                    policy == "reject" || policy == "require",
                    "{command:?} adoption scope must be reject/require: {policy}"
                );
            }
        }
        assert_eq!(Command::Run.scope_policy(), "require");
        assert_eq!(Command::Deploy.scope_policy(), "require-label");
        assert_eq!(Command::Clean.scope_policy(), "reject");
        assert_eq!(Command::Update.scope_policy(), "selector-default-all");
    }

    #[test]
    fn deploy_and_status_usage_name_their_flags() {
        let deploy = Command::Deploy.meta().usage;
        assert!(deploy.contains("--affected"), "{deploy}");
        let status = Command::Status.meta().usage;
        assert!(status.contains("[--capabilities] [--files]"), "{status}");
        let worktree = Command::Worktree.meta().usage;
        assert!(
            worktree.contains("add <branch> [--create <ref>] [--force] [--path-only]"),
            "{worktree}"
        );
    }

    #[test]
    fn watch_usage_shows_app_args_after_dashes() {
        let usage = Command::Watch.meta().usage;
        assert!(!usage.contains("--app-args"), "{usage}");
        assert!(usage.contains("-- bazel-options|app-args ..."), "{usage}");
    }

    #[test]
    fn value_sets_and_man_parity_are_pinned() {
        use clap::ValueEnum as _;
        let bad_output = super::super::ArgsError::BadOutput {
            value: "yaml".to_owned(),
        }
        .to_string();
        assert!(
            bad_output.contains("text|json"),
            "output value set drifted: {bad_output}"
        );
        let bad_fail = super::super::ArgsError::BadFailOn {
            value: "never".to_owned(),
        }
        .to_string();
        assert!(
            bad_fail.contains("info|warning|error"),
            "fail-on value set drifted: {bad_fail}"
        );
        let bad_color = super::super::ArgsError::BadColor {
            value: "bright".to_owned(),
        }
        .to_string();
        assert!(
            bad_color.contains("auto|always|never"),
            "color value set drifted: {bad_color}"
        );
        assert_eq!(
            super::super::completion::COMPLETION_SHELLS,
            &["bash", "zsh", "fish", "powershell"],
            "shell value set changed; update docs plus fixtures"
        );
        let root = super::super::grammar::cli_command();
        let mut text = String::new();
        for command in Command::value_variants() {
            let sub = root
                .find_subcommand(command.name())
                .unwrap_or_else(|| panic!("dx has no {} subcommand", command.name()));
            let man = clap_mangen::Man::new(sub.clone());
            let mut buffer = Vec::new();
            man.render(&mut buffer).expect("man renders");
            text.push_str(&String::from_utf8(buffer).expect("man utf8"));
        }
        for command in Command::value_variants() {
            assert!(
                text.contains(command.name()),
                "man missing command {}",
                command.name()
            );
        }
        for stem in ["output", "fail", "here", "color", "host", "open"] {
            assert!(text.contains(stem), "man missing flag stem {stem}");
        }
    }

    #[test]
    fn dx_man_page_sections_every_command() {
        use clap::ValueEnum as _;
        let bytes = super::super::grammar::man_page().expect("man page renders");
        let page = String::from_utf8(bytes).expect("man page is utf-8");
        assert!(
            page.contains(".SH SUBCOMMANDS"),
            "man/dx.1 has no SUBCOMMANDS section:\n{page}"
        );
        let mut sections: Vec<String> = page
            .lines()
            .filter_map(|line| line.strip_prefix("dx\\-"))
            .filter_map(|rest| rest.strip_suffix("(1)"))
            .map(|name| name.replace("\\-", "-"))
            .collect();
        sections.sort_unstable();
        let mut expected: Vec<String> = Command::value_variants()
            .iter()
            .map(|command| command.name().to_owned())
            .collect();
        expected.sort_unstable();
        assert_eq!(
            sections, expected,
            "man/dx.1 must section every command exactly once"
        );
        for command in Command::value_variants() {
            let describe = command.describe().replace('-', "\\-");
            assert!(
                page.contains(&describe),
                "man/dx.1 never describes dx {}: {describe}",
                command.name()
            );
        }
    }

    #[test]
    fn required_slot_reads_whole_words_of_the_usage_tail() {
        use clap::ValueEnum as _;
        for command in Command::value_variants() {
            let Some(slot) = command.required_slot() else {
                continue;
            };
            let tail = command
                .usage()
                .strip_prefix("Usage: dx ")
                .and_then(|rest| rest.split_once(' ').map(|(_, tail)| tail))
                .unwrap_or_default();
            let width = slot.split(' ').count();
            let runs = [Some(tail), tail.strip_prefix('[')]
                .into_iter()
                .flatten()
                .any(|candidate| {
                    let words: Vec<&str> = candidate.split(' ').collect();
                    words.len() >= width
                        && (0..=words.len() - width)
                            .any(|start| words[start..start + width].join(" ") == slot)
                });
            assert!(
                runs,
                "dx {}: {slot:?} is not a whole-word run of {tail:?}",
                command.name()
            );
        }
    }

    #[test]
    fn every_command_that_needs_a_positional_spells_it_in_its_usage() {
        use clap::ValueEnum as _;
        let mut required: Vec<(&str, Option<&str>)> = Command::value_variants()
            .iter()
            .filter(|command| matches!(command, Command::Completion | Command::Watch))
            .map(|command| (command.name(), command.required_slot()))
            .collect();
        required.sort_unstable();
        assert_eq!(
            required,
            vec![
                ("completion", Some("<shell>")),
                (
                    "watch",
                    Some("<build|test|run|lint|typecheck|format|check>")
                ),
            ]
        );
    }

    #[test]
    fn table_covers_every_command_exactly_once() {
        use clap::ValueEnum as _;
        assert_eq!(COMMANDS.len(), Command::value_variants().len());
        for command in Command::value_variants() {
            assert_eq!(
                COMMANDS
                    .iter()
                    .filter(|entry| entry.command == *command)
                    .count(),
                1,
                "{command:?} must appear in the table exactly once"
            );
        }
        for entry in &COMMANDS {
            assert_eq!(entry.name, entry.command.meta().name, "{}", entry.name);
            assert_eq!(entry.describe, entry.command.describe(), "{}", entry.name);
            assert_eq!(entry.usage, entry.command.usage(), "{}", entry.name);
            assert_eq!(entry.scopes, entry.command.scopes_text(), "{}", entry.name);
            assert_eq!(
                entry.scope_policy,
                entry.command.scope_policy(),
                "{}",
                entry.name
            );
        }
        let mut seen: Vec<Command> = Vec::new();
        for entry in &COMMANDS {
            assert!(!seen.contains(&entry.command), "duplicate table entry");
            seen.push(entry.command);
            assert_ne!(entry.name, "");
            assert_ne!(entry.describe, "");
            assert_ne!(entry.usage, "");
            assert_ne!(entry.scopes, "");
        }
    }

    #[test]
    fn reject_scope_policy_help_says_no_scopes() {
        for entry in COMMANDS
            .iter()
            .filter(|entry| entry.scope_policy == "reject")
        {
            assert!(
                entry.scopes.starts_with("Scopes: none"),
                "{} rejects scopes but its help advertises them: {}",
                entry.name,
                entry.scopes
            );
        }
    }

    #[test]
    fn every_workflow_verb_is_the_command_it_runs() {
        use clap::ValueEnum as _;
        let mut verbs: Vec<&'static str> = Vec::new();
        for command in Command::value_variants() {
            let Some(verb) = command.workflow_verb() else {
                continue;
            };
            assert_eq!(
                verb.name(),
                command.name(),
                "{command:?} runs bazel {} but is spelled {}",
                verb.name(),
                command.name()
            );
            verbs.push(verb.name());
        }
        verbs.sort_unstable();
        assert_eq!(
            verbs,
            ["bench", "build", "coverage", "fetch", "run", "test"]
        );
        assert_eq!(WorkflowVerb::Vendor.bazel_command(), "vendor");
        assert!(WorkflowVerb::Test.collects_reports());
        assert!(WorkflowVerb::Coverage.collects_reports());
        assert!(!WorkflowVerb::Build.collects_reports());
        assert!(!WorkflowVerb::Run.collects_reports());
        assert!(!WorkflowVerb::Fetch.collects_reports());
        assert!(!WorkflowVerb::Vendor.collects_reports());
    }
}

pub static COMMANDS: [&CommandMeta; 27] = [
    &SECURITY,
    &LICENSE,
    &LINT,
    &TYPECHECK,
    &FORMAT,
    &GENERATE,
    &BUILD,
    &TEST,
    &COVERAGE,
    &BENCH,
    &RUN,
    &DEPLOY,
    &CHECK,
    &CLEAN,
    &UPDATE,
    &SYNC,
    &INIT,
    &UPGRADE,
    &STATUS,
    &WATCH,
    &COMPLETION,
    &DOCS,
    &WORKTREE,
    &FUZZ,
    &CONFIG,
    &FETCH,
    &LOCK,
];

static SECURITY: CommandMeta = CommandMeta {
    command: Command::Security,
    name: "security",
    scope_policy: "default-//...",
    describe: "run security audit over resolved scopes (non-mutating; live Gitleaks plus advisory/vuln backends)",
    usage: "Usage: dx security [--accept <advisory>[:<package>]|uncovered:<set> --reason <text> --expires <YYYY-MM-DD>] [--offline] [--frozen] [--here] [--affected] [scope ...] [-- bazel-options ...]\n       dx security --verify <file> --repo <owner/name> [--bundle <file>.sigstore.json]",
    scopes: "Scopes: dependency-set/package/target selectors; With no scope, this command runs //...; pass --affected to run only what your changes reach. It audits secrets plus vulnerabilities. Pass --here for the current directory tree instead; --here cannot be combined with explicit scopes. --affected selects targets changed since the last green run of the same command, compared by file digest (a first run, a changed .bazelrc, .bazelversion, dx.toml, .dx config or toolchain registration, or any error runs everything), plus their reverse dependencies; it cannot be combined with scopes or --here.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static LICENSE: CommandMeta = CommandMeta {
    command: Command::License,
    name: "license",
    scope_policy: "default-//...",
    describe: "run license audit over resolved scopes (non-mutating)",
    usage: "Usage: dx license [--accept <package> --reason <text> --expires <YYYY-MM-DD>] [--offline] [--frozen] [--here] [--affected] [scope ...]",
    scopes: "Scopes: dependency-set/package/target selectors; With no scope, this command runs //...; pass --affected to run only what your changes reach. Pass --here for the current directory tree instead; --here cannot be combined with explicit scopes. --affected selects targets changed since the last green run of the same command, compared by file digest (a first run, a changed .bazelrc, .bazelversion, dx.toml, .dx config or toolchain registration, or any error runs everything), plus their reverse dependencies; it cannot be combined with scopes or --here.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static LINT: CommandMeta = CommandMeta {
    command: Command::Lint,
    name: "lint",
    scope_policy: "default-//...",
    describe: "run lint analysis over resolved scopes (check by default; --apply writes fixes)",
    usage: "Usage: dx lint [--apply] [--diff] [--online] [--platforms <host,...>] [--breaking-against[=REF]] [--here] [--affected [--lint-scope direct|closure]] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //...; pass --affected to run only what your changes reach. Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes. --affected selects the targets that read a file changed since the last green run of the same command, compared by file digest (a first run, a changed .bazelrc, .bazelversion, dx.toml, .dx config or toolchain registration, or any error runs everything), plus their direct reverse dependencies, or all reverse dependencies with --lint-scope=closure or when a dependency version changed; scopes keep only the affected targets inside them, and it cannot be combined with --here. With --affected, --apply writes only the changed files and the BUILD file of each one's package; a fix to any other file is refused as outside_scope. Pick the tools and families in dx.toml: [families.<id>] sets lint, format and typecheck (a list starting with + or - edits the defaults) or disabled = true, and skip_tools drops a tool everywhere. Each tool reads its own config file at the repo root.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static TYPECHECK: CommandMeta = CommandMeta {
    command: Command::Typecheck,
    name: "typecheck",
    scope_policy: "default-//...",
    describe: "run typecheck analysis over resolved scopes (check by default; --apply writes fixes)",
    usage: "Usage: dx typecheck [--apply] [--diff] [--here] [--affected] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //...; pass --affected to run only what your changes reach. Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes. --affected selects targets changed since the last green run of the same command, compared by file digest (a first run, a changed .bazelrc, .bazelversion, dx.toml, .dx config or toolchain registration, or any error runs everything), plus their reverse dependencies; scopes keep only the affected targets inside them, and it cannot be combined with --here. With --affected, --apply writes only the changed files and the BUILD file of each one's package; a fix to any other file is refused as outside_scope. Pick the tools and families in dx.toml: [families.<id>] sets lint, format and typecheck (a list starting with + or - edits the defaults) or disabled = true, and skip_tools drops a tool everywhere. Each tool reads its own config file at the repo root.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static FORMAT: CommandMeta = CommandMeta {
    command: Command::Format,
    name: "format",
    scope_policy: "default-//...",
    describe: "check or rewrite formatting over resolved scopes (check by default; --apply writes fixes)",
    usage: "Usage: dx format [--apply] [--diff] [--here] [--affected] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //...; pass --affected to run only what your changes reach. Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes. --affected selects the targets that read a file changed since the last green run of the same command, compared by file digest (a first run, a changed .bazelrc, .bazelversion, dx.toml, .dx config or toolchain registration, or any error runs everything); scopes keep only the affected targets inside them, and it cannot be combined with --here. With --affected, --apply writes only the changed files and the BUILD file of each one's package; a fix to any other file is refused as outside_scope. Pick the tools and families in dx.toml: [families.<id>] sets lint, format and typecheck (a list starting with + or - edits the defaults) or disabled = true, and skip_tools drops a tool everywhere. Each tool reads its own config file at the repo root.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static GENERATE: CommandMeta = CommandMeta {
    command: Command::Generate,
    name: "generate",
    scope_policy: "default-repo",
    describe: "update BUILD declarations from source with Gazelle (check by default; --apply writes)",
    usage: "Usage: dx generate [--apply] [--here] [--affected] [--diff] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target; main-repository labels only), or workspace-relative files/dirs resolved via Bazel query. Graph-scope commands select //... when no scope is supplied. Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes and never changes the no-flag default. A file maps to its own package directory and a directory to the tree under it, so a new file or a directory without a BUILD file works. --affected generates the directories of files changed since the last green run, without the packages below them; it cannot be combined with scopes or --here.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static BUILD: CommandMeta = CommandMeta {
    command: Command::Build,
    name: "build",
    scope_policy: "default-//...",
    describe: "run Bazel build over resolved targets",
    usage: "Usage: dx build [--offline] [--here] [--affected] [--shadow] [--plan-only] [--debug|--release] [--timings] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //...; pass --affected to run only what your changes reach. Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes. --affected selects targets changed since the last green run of the same command, compared by file digest (a first run, a changed .bazelrc, .bazelversion, dx.toml, .dx config or toolchain registration, or any error runs everything), plus their reverse dependencies; scopes keep only the affected targets inside them, and it cannot be combined with --here. With --affected, dx prints why each target was selected: the changed file or external repo and the shortest dependency chain to the target (the why list in the --output=json started event). --shadow, with --affected, runs everything as without --affected and also reports the affected selection; with --output=json the finished event adds a shadow object listing targets outside the selection that failed or re-ran uncached. --shadow cannot be combined with --apply or --plan-only.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: Some(WorkflowVerb::Build),
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static TEST: CommandMeta = CommandMeta {
    command: Command::Test,
    name: "test",
    scope_policy: "default-//...",
    describe: "run Bazel test over resolved targets",
    usage: "Usage: dx test [--offline] [--here] [--affected] [--shadow] [--plan-only] [--debug|--release] [--timings] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //...; pass --affected to run only what your changes reach. Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes. --affected selects targets changed since the last green run of the same command, compared by file digest (a first run, a changed .bazelrc, .bazelversion, dx.toml, .dx config or toolchain registration, or any error runs everything), plus their reverse dependencies; scopes keep only the affected targets inside them, and it cannot be combined with --here. With --affected, dx prints why each target was selected: the changed file or external repo and the shortest dependency chain to the target (the why list in the --output=json started event). --shadow, with --affected, runs everything as without --affected and also reports the affected selection; with --output=json the finished event adds a shadow object listing targets outside the selection that failed or re-ran uncached. --shadow cannot be combined with --apply or --plan-only.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: Some(WorkflowVerb::Test),
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static COVERAGE: CommandMeta = CommandMeta {
    command: Command::Coverage,
    name: "coverage",
    scope_policy: "default-//...",
    describe: "collect LCOV coverage and check the dx.toml [coverage] minimums",
    usage: "Usage: dx coverage [--here] [--affected] [--shadow] [--plan-only] [--timings] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //...; pass --affected to run only what your changes reach. Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes. --affected selects targets changed since the last green run of the same command, compared by file digest (a first run, a changed .bazelrc, .bazelversion, dx.toml, .dx config or toolchain registration, or any error runs everything), plus their reverse dependencies; scopes keep only the affected targets inside them, and it cannot be combined with --here. With --affected, dx prints why each target was selected: the changed file or external repo and the shortest dependency chain to the target (the why list in the --output=json started event). --shadow, with --affected, runs everything as without --affected and also reports the affected selection; with --output=json the finished event adds a shadow object listing targets outside the selection that failed or re-ran uncached. --shadow cannot be combined with --apply or --plan-only.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: Some(WorkflowVerb::Coverage),
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static BENCH: CommandMeta = CommandMeta {
    command: Command::Bench,
    name: "bench",
    scope_policy: "default-//...",
    describe: "run dx-bench tagged tests and print their numbers",
    usage: "Usage: dx bench [--compare <path|ref>] [--max-regression <pct>] [--here] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //...; only tests tagged dx-bench run. Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: Some(WorkflowVerb::Bench),
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static RUN: CommandMeta = CommandMeta {
    command: Command::Run,
    name: "run",
    scope_policy: "require",
    describe: "build and run runnable targets sequentially (labels/patterns; file/dir scopes need exactly one runnable)",
    usage: "Usage: dx run [--debug|--release] [--timings] [--bazel-option <token>]... <label> ... [-- app-args ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target, @repo//...), or workspace-relative files/dirs resolved via Bazel query. With no scope, runs the only executable target in the repo or lists up to 10 to choose from; file/dir scopes need exactly one runnable. With several targets, dx skips each one incompatible with this platform and prints one line per skip; it fails when every target is incompatible.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: Some(WorkflowVerb::Run),
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static DEPLOY: CommandMeta = CommandMeta {
    command: Command::Deploy,
    name: "deploy",
    scope_policy: "require-label",
    describe: "dry run one deploy target; --apply publishes it",
    usage: "Usage: dx deploy [--apply] [--debug|--release] <label> [-- app-args ...]\n       dx deploy [--apply] [--debug|--release] --affected",
    scopes: "Scopes: exactly one main-workspace label (//pkg:target), or none with --affected; patterns (//...), multiple labels, and file/path scopes are usage failures.",
    is_managed: false,
    is_adoption: false,
    default_release: true,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::OnlyEmpty,
};

static CHECK: CommandMeta = CommandMeta {
    command: Command::Check,
    name: "check",
    scope_policy: "default-//...",
    describe: "run generate+format+lint+typecheck in order (check by default; --apply writes fixes, then verifies with a read-only check)",
    usage: "Usage: dx check [--apply] [--diff] [--here] [--coverage] [--affected [--plan-only] [--shadow] [--lint-scope direct|closure]] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //...; pass --affected to run only what your changes reach. Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes. --affected selects targets changed since the last green run of the same command, compared by file digest (a first run, a changed .bazelrc, .bazelversion, dx.toml, .dx config or toolchain registration, or any error runs everything), plus their reverse dependencies; scopes keep only the affected targets inside them, and it cannot be combined with --here. With --affected, the format phase uses only the targets that read a changed file, and the lint phase adds their direct reverse dependencies, or all reverse dependencies with --lint-scope=closure or when a dependency version changed. The format, lint and typecheck phases leave out filegroup, genquery, genrule, starlark_doc_extract and test_suite targets, which report no findings. A format, lint or typecheck phase with no affected targets prints no affected targets and runs nothing. The generate phase writes only the BUILD files of packages in scope: a file or //pkg:target is its own package, //pkg/... or a directory the tree under it, and --affected the directories of the changed files. With --affected, the other phases write only the changed files and the BUILD file of each one's package; a fix to any other file is refused as outside_scope. Without --apply, --affected also runs the affected tests in a test phase. --coverage, with --affected or //..., splits them: tests that take coverage run once under coverage in a coverage phase, and tests tagged no-coverage, dx-no-coverage-collector, manual or resources:nested_bazel:1 run in the test phase. A phase with no tests left is skipped. With --affected, dx prints why each target was selected: the changed file or external repo and the shortest dependency chain to the target (the why list in the --output=json started event). --shadow, with --affected, runs everything as without --affected and also reports the affected selection; with --output=json the finished event adds a shadow object listing targets outside the selection that failed or re-ran uncached. --shadow cannot be combined with --apply or --plan-only.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static CLEAN: CommandMeta = CommandMeta {
    command: Command::Clean,
    name: "clean",
    scope_policy: "reject",
    describe: "reset the rebuildable state in .dx/local now; --bazel also runs `bazel clean`, --expunge `bazel clean --expunge` (no scopes)",
    usage: "Usage: dx clean [--bazel | --expunge]",
    scopes: "Scopes: none (clean takes no scopes).",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Never,
};

static UPDATE: CommandMeta = CommandMeta {
    command: Command::Update,
    name: "update",
    scope_policy: "selector-default-all",
    describe: "update dependencies per set, or widen or add one package to a version (check by default; --apply writes)",
    usage: "Usage: dx update [--apply [--prune] [--add-missing]] [--outdated] [--pr [--automerge=none|patch|minor|all] [--min-age=<days>] [--allow-major] [--max-prs=<n>]] [--offline] [--frozen] [selector ...] | <set:package> <version>",
    scopes: "Scopes: dependency-set/package/target selectors (cargo|go|maven|npm|npm-adopt|npm-adopt-polyglot|npm-tools|nuget|powershell|ruby|uv|uv-adopt|uv-adopt-polyglot|uv-tools, set:package, labels/paths); bare run checks all sets. `<set:package> <version>` widens that one package, or adds it when missing (bazel|cargo|github-actions|go|maven|npm|nuget). With --apply, `set:package` alone declares a missing cargo, npm, uv or ruby package at its latest stable version.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::UpdateSets,
    labels: LabelsPolicy::Always,
};

static SYNC: CommandMeta = CommandMeta {
    command: Command::Sync,
    name: "sync",
    scope_policy: "default-repo|exact-label",
    describe: "select the managed tools and generated source and refresh the IDE files",
    usage: "Usage: dx sync [<label>] [-- bazel-options ...]",
    scopes: "Scopes: none for repository-wide canonical selection, or exactly one exact // or @ label; patterns, paths, relative labels, empty values, and multiple labels are usage failures (see docs/cli/commands/sync.md).",
    is_managed: true,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::OnlyEmpty,
};

static INIT: CommandMeta = CommandMeta {
    command: Command::Init,
    name: "init",
    scope_policy: "optional-name",
    describe: "start or adopt a dx workspace in this or a new directory (check by default; --apply scaffolds and is safe to re-run)",
    usage: "Usage: dx init [--apply] [--agents <list>] [--ci <provider>] [--no-generate] [--accept-license <id>] [dir]",
    scopes: "Scopes: optional single directory, created by --apply when missing (defaults to the current directory); the module name is the directory name, or my_project for the current directory; Bazel labels/patterns are not scopes; extra positionals are usage failures.",
    is_managed: false,
    is_adoption: true,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Never,
};

static UPGRADE: CommandMeta = CommandMeta {
    command: Command::Upgrade,
    name: "upgrade",
    scope_policy: "reject",
    describe: "move the rules_dx pin in MODULE.bazel to any version, newer or older, and refresh the AGENTS.md block (check by default; --apply moves)",
    usage: "Usage: dx upgrade [--apply] [--to <version>]",
    scopes: "Scopes: none (repository-wide: reads and writes the rules_dx bazel_dep in MODULE.bazel and MODULE.bazel.lock, refreshes existing dx files and an existing AGENTS.md block; a --to other than this binary's version hands off to that version's dx and returns its exit code; --to defaults to the newest rules_dx release in the registry; positional scopes rejected).",
    is_managed: false,
    is_adoption: true,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Never,
};

static STATUS: CommandMeta = CommandMeta {
    command: Command::Status,
    name: "status",
    scope_policy: "reject",
    describe: "report workspace status; --capabilities adds command capabilities",
    usage: "Usage: dx status [--capabilities] [--files]",
    scopes: "Scopes: none (status takes no scopes).",
    is_managed: false,
    is_adoption: true,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Never,
};

static WATCH: CommandMeta = CommandMeta {
    command: Command::Watch,
    name: "watch",
    scope_policy: "require",
    describe: "watch for changes and rebuild (local only)",
    usage: "Usage: dx watch [--apply] [--debug|--release] [flags] <build|test|run|lint|typecheck|format|check> [scope ...] [-- bazel-options|app-args ...]",
    scopes: "Scopes: wrapped command plus its scopes, re-resolved each iteration (local only, refuses CI=true; only build|test|run|lint|typecheck|format|check are watchable). Args after `--` reach the wrapped command as its own command-options.",
    is_managed: false,
    is_adoption: true,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::WatchTasks,
    labels: LabelsPolicy::OnlyNonEmpty,
};

static COMPLETION: CommandMeta = CommandMeta {
    command: Command::Completion,
    name: "completion",
    scope_policy: "require",
    describe: "emit shell completions from the CLI grammar (bash|zsh|fish|powershell)",
    usage: "Usage: dx completion <shell> bash|zsh|fish|powershell",
    scopes: "Scopes: exactly one shell (bash|zsh|fish|powershell); unknown shells fail with unknown shell.",
    is_managed: false,
    is_adoption: true,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::CompletionShells,
    labels: LabelsPolicy::Never,
};

static DOCS: CommandMeta = CommandMeta {
    command: Command::Docs,
    name: "docs",
    scope_policy: "default-repo",
    describe: "build and serve the mdBook documentation site, or an API index of the Rust libraries in scope (non-mutating)",
    usage: "Usage: dx docs [--serve [--port <n>] [--host <addr>] [--open]] [--here] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. Bare scope selects every docs site, shard and API target in the repository (//...). Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes and never changes the no-flag default.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static WORKTREE: CommandMeta = CommandMeta {
    command: Command::Worktree,
    name: "worktree",
    scope_policy: "reject",
    describe: "lease warm checkout slots (add, release, list, path, prune; prune checks by default, --apply deletes)",
    usage: "Usage: dx worktree add <branch> [--create <ref>] [--force] [--path-only] | release [<path>|<slot-number>] [--force] | list [--disk] | path <branch> | prune [--apply] [--bases] [--download-age=<days>] | hook create|remove|stop|guard|bazel [-- <bazel-args>]",
    scopes: "Scopes: none (worktree takes a subcommand and its arguments, not scopes).",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Never,
};

static FUZZ: CommandMeta = CommandMeta {
    command: Command::Fuzz,
    name: "fuzz",
    scope_policy: "default-//...",
    describe: "run dx-fuzz targets for a time budget and store crashes under .dx/local/fuzz",
    usage: "Usage: dx fuzz [--here] [--budget <duration>] [--jobs <n>] [scope ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //.... Only targets tagged dx-fuzz run.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static CONFIG: CommandMeta = CommandMeta {
    command: Command::Config,
    name: "config",
    scope_policy: "reject",
    describe: "list each tool root config file, the base it extends and whether you edited it; diff shows the change; override copies a base to the root file",
    usage: "Usage: dx config [<tool> | diff <tool> | override <tool>] [--output=json]",
    scopes: "Scopes: none (config takes a tool name, not scopes). Without a tool it lists every tool; with one it lists every file the tool reads, in order.",
    is_managed: false,
    is_adoption: true,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Never,
};

static FETCH: CommandMeta = CommandMeta {
    command: Command::Fetch,
    name: "fetch",
    scope_policy: "default-//...",
    describe: "download what resolved targets need so build and test can run with --offline; --vendor also copies it into a directory",
    usage: "Usage: dx fetch [--vendor[=DIR]] [--here] [--affected] [--debug|--release] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //...; pass --affected to run only what your changes reach. Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes. --affected selects targets changed since the last green run of the same command, compared by file digest (a first run, a changed .bazelrc, .bazelversion, dx.toml, .dx config or toolchain registration, or any error runs everything), plus their reverse dependencies; scopes keep only the affected targets inside them, and it cannot be combined with --here.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: Some(WorkflowVerb::Fetch),
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Always,
};

static LOCK: CommandMeta = CommandMeta {
    command: Command::Lock,
    name: "lock",
    scope_policy: "reject",
    describe: "update MODULE.bazel.lock now; --check only reports whether it is stale and never writes",
    usage: "Usage: dx lock [--check]",
    scopes: "Scopes: none (lock takes no scopes).",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Never,
};
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Command {
    Bench,
    Build,
    Check,
    Clean,
    Completion,
    Config,
    Coverage,
    Deploy,
    Docs,
    Fetch,
    Format,
    Fuzz,
    Generate,
    Init,
    License,
    Lint,
    Lock,
    Run,
    Security,
    Status,
    Sync,
    Test,
    Typecheck,
    Update,
    Upgrade,
    Watch,
    Worktree,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstSlot {
    CompletionShells,
    None,
    UpdateSets,
    WatchTasks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelsPolicy {
    Always,
    Never,
    OnlyEmpty,
    OnlyNonEmpty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowVerb {
    Bench,
    Build,
    Coverage,
    Fetch,
    Run,
    Test,
    Vendor,
}

impl WorkflowVerb {
    #[must_use]
    #[inline]
    pub const fn bazel_command(self) -> &'static str {
        match self {
            Self::Bench => "test",
            other @ (Self::Build
            | Self::Test
            | Self::Coverage
            | Self::Run
            | Self::Fetch
            | Self::Vendor) => other.name(),
        }
    }

    #[must_use]
    #[inline]
    pub const fn collects_reports(self) -> bool {
        matches!(self, Self::Test | Self::Coverage | Self::Bench)
    }
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Build => "build",
            Self::Test => "test",
            Self::Coverage => "coverage",
            Self::Bench => "bench",
            Self::Run => "run",
            Self::Fetch => "fetch",
            Self::Vendor => "vendor",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandMeta {
    pub command: Command,
    pub default_release: bool,
    pub describe: &'static str,
    pub first_slot: FirstSlot,
    pub is_adoption: bool,
    pub is_managed: bool,
    pub labels: LabelsPolicy,
    pub name: &'static str,
    pub scope_policy: &'static str,
    pub scopes: &'static str,
    pub usage: &'static str,
    pub workflow_verb: Option<WorkflowVerb>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputCaps {
    pub json: bool,
    pub streamed: bool,
    pub text: bool,
}

impl Command {
    pub(crate) fn allows_labels(self, prior_len: usize) -> bool {
        match self.meta().labels {
            LabelsPolicy::Always => true,
            LabelsPolicy::Never => false,
            LabelsPolicy::OnlyEmpty => prior_len == 0,
            LabelsPolicy::OnlyNonEmpty => prior_len > 0,
        }
    }

    #[must_use]
    #[inline]
    pub fn describe(self) -> &'static str {
        self.meta().describe
    }

    #[must_use]
    #[inline]
    pub fn is_adoption(self) -> bool {
        self.meta().is_adoption
    }

    #[must_use]
    #[inline]
    pub fn is_managed(self) -> bool {
        self.meta().is_managed
    }
    #[must_use]
    #[inline]
    pub fn meta(self) -> &'static CommandMeta {
        match self {
            Self::Security => &SECURITY,
            Self::License => &LICENSE,
            Self::Lint => &LINT,
            Self::Typecheck => &TYPECHECK,
            Self::Format => &FORMAT,
            Self::Generate => &GENERATE,
            Self::Build => &BUILD,
            Self::Test => &TEST,
            Self::Coverage => &COVERAGE,
            Self::Bench => &BENCH,
            Self::Run => &RUN,
            Self::Deploy => &DEPLOY,
            Self::Check => &CHECK,
            Self::Clean => &CLEAN,
            Self::Update => &UPDATE,
            Self::Sync => &SYNC,
            Self::Init => &INIT,
            Self::Upgrade => &UPGRADE,
            Self::Status => &STATUS,
            Self::Watch => &WATCH,
            Self::Completion => &COMPLETION,
            Self::Docs => &DOCS,
            Self::Worktree => &WORKTREE,
            Self::Fuzz => &FUZZ,
            Self::Config => &CONFIG,
            Self::Fetch => &FETCH,
            Self::Lock => &LOCK,
        }
    }

    #[must_use]
    #[inline]
    pub fn name(self) -> &'static str {
        self.meta().name
    }

    #[must_use]
    #[inline]
    pub const fn output_caps(self) -> OutputCaps {
        use Command::{
            Bench, Build, Check, Clean, Completion, Config, Coverage, Deploy, Docs, Fetch, Format,
            Fuzz, Generate, Init, License, Lint, Lock, Run, Security, Status, Sync, Test,
            Typecheck, Update, Upgrade, Watch, Worktree,
        };
        let (json, streamed) = match self {
            Completion | Deploy => (false, false),
            Lint | Typecheck | Format | Generate | Build | Test | Coverage | Bench | Run
            | Check | Update | Sync | Watch | Docs | Fuzz | Fetch => (true, true),
            Security | License | Clean | Lock | Init | Upgrade | Status | Worktree | Config => {
                (true, false)
            }
        };
        OutputCaps {
            text: true,
            json,
            streamed,
        }
    }

    #[must_use]
    #[inline]
    pub fn parse(text: &str) -> Option<Self> {
        use clap::ValueEnum as _;
        Self::from_str(text, false).ok()
    }

    #[must_use]
    #[inline]
    pub fn pipe_list() -> String {
        COMMANDS
            .iter()
            .map(|entry| entry.name)
            .collect::<Vec<_>>()
            .join("|")
    }

    #[must_use]
    #[inline]
    pub fn required_slot(self) -> Option<&'static str> {
        let rest = self.usage().strip_prefix("Usage: dx ")?.split_once(' ')?.1;
        let mut slot: Option<(usize, usize)> = None;
        let mut offset: usize = 0;
        for word in rest.split(' ') {
            if let Some(at) = word
                .strip_prefix("[<")
                .filter(|_| !word.contains(">]"))
                .and_then(|inner| inner.find('>'))
            {
                slot = Some((
                    offset.saturating_add(1),
                    offset.saturating_add(3).saturating_add(at),
                ));
                break;
            }
            let continues_slot = word.starts_with('<') && !word.contains(']');
            if continues_slot {
                let start = slot.map_or(offset, |(start, _)| start);
                slot = Some((start, offset.saturating_add(word.len())));
            }
            if !continues_slot && (!word.starts_with('[') || slot.is_some()) {
                break;
            }
            offset = offset.saturating_add(word.len()).saturating_add(1);
        }
        let (start, end) = slot?;
        let slot_second = rest.get(start..end)?.trim();
        (!slot_second.is_empty()).then_some(slot_second)
    }

    #[must_use]
    #[inline]
    pub fn scope_policy(self) -> &'static str {
        self.meta().scope_policy
    }

    #[must_use]
    #[inline]
    pub fn scopes_text(self) -> &'static str {
        self.meta().scopes
    }

    #[must_use]
    #[inline]
    pub fn supports_apply(self) -> bool {
        super::grammar::accepts_long(self, "apply")
    }

    #[must_use]
    #[inline]
    pub fn supports_diff(self) -> bool {
        super::grammar::accepts_long(self, "diff")
    }

    #[must_use]
    #[inline]
    pub fn supports_fail_on(self) -> bool {
        super::grammar::accepts_long(self, "fail-on") && !matches!(self, Self::Watch | Self::Bench)
    }

    #[must_use]
    #[inline]
    pub fn supports_here(self) -> bool {
        super::grammar::accepts_long(self, "here") && self != Self::Watch
    }

    #[must_use]
    #[inline]
    pub const fn supports_json(self) -> bool {
        self.output_caps().json
    }

    #[must_use]
    #[inline]
    pub fn usage(self) -> &'static str {
        self.meta().usage
    }

    #[must_use]
    #[inline]
    pub fn workflow_verb(self) -> Option<WorkflowVerb> {
        self.meta().workflow_verb
    }
}
