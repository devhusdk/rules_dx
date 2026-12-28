use dx_error::docs_url;

#[cfg(test)]
pub(crate) mod owners {
    use super::Command::{self, *};

    pub(crate) const APPLY_COMMANDS: [Command; 14] = [
        Add, Remove, Lint, Typecheck, Format, Generate, Deploy, Check, Lock, Update, Init, Upgrade,
        Watch, Clean,
    ];
    pub(crate) const BUILD_MODE_OWNERS: [Command; 7] =
        [Build, Test, Bench, Run, Deploy, Watch, Fetch];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_holds_each_command_under_its_own_name() {
        use clap::ValueEnum as _;
        for command in Command::value_variants() {
            let entries: Vec<_> = COMMANDS
                .iter()
                .filter(|entry| entry.command == *command)
                .collect();
            assert_eq!(entries.len(), 1, "{command:?}");
            assert_eq!(entries[0].name, command.name(), "{command:?}");
            assert_eq!(Command::parse(entries[0].name), Some(*command));
        }
        for unknown in ["", "Lint", "type-check", "dx"] {
            assert_eq!(Command::parse(unknown), None, "{unknown:?}");
        }
    }

    #[test]
    fn the_missing_command_error_and_the_usage_name_every_command() {
        use clap::ValueEnum as _;
        let error = super::super::ArgsError::MissingCommand.to_string();
        let banner = super::super::help::usage_banner();
        for text in [&error, &banner] {
            let named: Vec<&str> = text.split(|ch: char| !ch.is_ascii_lowercase()).collect();
            for command in Command::value_variants() {
                assert!(named.contains(&command.name()), "{command:?}: {text}");
            }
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
}

pub static COMMANDS: [&CommandMeta; 30] = [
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
    &EXPLAIN,
    &ADD,
    &REMOVE,
];

static SECURITY: CommandMeta = CommandMeta {
    command: Command::Security,
    name: "security",
    scope_policy: "default-//...",
    describe: "run security audit over resolved scopes (non-mutating; live Gitleaks plus advisory/vuln backends)",
    usage: "Usage: dx security [--accept <advisory>[:<package>]|package:<set>:<package>:<source>[:<revision>] --reason <text> --expires <YYYY-MM-DD>] [--offline] [--here] [scope ...] [-- bazel-options ...]\n       dx security --verify <file> --repo <owner/name> [--bundle <file>.sigstore.json]",
    scopes: "Scopes: dependency-set names, lock files, paths and targets; a path or target selects the lock files its targets use. With no scope, this command runs //.... It audits secrets plus vulnerabilities. Pass --here for the current directory tree instead; --here cannot be combined with explicit scopes.",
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
    usage: "Usage: dx license [--accept <package> --reason <text> --expires <YYYY-MM-DD>] [--offline] [--here] [scope ...]",
    scopes: "Scopes: dependency-set names, lock files, paths and targets; a path or target selects the lock files its targets use. With no scope, this command runs //.... Pass --here for the current directory tree instead; --here cannot be combined with explicit scopes.",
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
    usage: "Usage: dx lint [--offline] [--apply] [--diff] [--unsafe] [--online] [--hosts <host,...>] [--breaking-against[=REF]] [--here] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //.... Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes. Pick the tools in MODULE.bazel: dx.tools(language = ...) sets lint, format and typecheck (a list starting with + or - edits the defaults, [] runs none), and dx.settings(skip_tools = ...) drops a tool everywhere. Each tool reads its own config file at the repo root.",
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
    usage: "Usage: dx typecheck [--offline] [--apply] [--diff] [--here] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //.... Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes. Pick the tools in MODULE.bazel: dx.tools(language = ...) sets lint, format and typecheck (a list starting with + or - edits the defaults, [] runs none), and dx.settings(skip_tools = ...) drops a tool everywhere. Each tool reads its own config file at the repo root.",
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
    usage: "Usage: dx format [--offline] [--apply] [--diff] [--here] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //.... Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes. Pick the tools in MODULE.bazel: dx.tools(language = ...) sets lint, format and typecheck (a list starting with + or - edits the defaults, [] runs none), and dx.settings(skip_tools = ...) drops a tool everywhere. Each tool reads its own config file at the repo root.",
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
    usage: "Usage: dx generate [--apply] [--here] [--diff] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target; main-repository labels only), or workspace-relative files/dirs resolved via Bazel query. Graph-scope commands select //... when no scope is supplied. Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes and never changes the no-flag default. A file maps to its own package directory and a directory to the tree under it, so a new file or a directory without a BUILD file works.",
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
    usage: "Usage: dx build [--offline] [--here] [--plan-only] [--platform <name>|--all-platforms] [--debug|--release] [--timings] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //.... Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes.",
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
    usage: "Usage: dx test [--offline] [--here] [--plan-only] [--platform <name>] [--debug|--release] [--timings] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //.... Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes.",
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
    describe: "collect LCOV coverage and check the coverage minimums of MODULE.bazel",
    usage: "Usage: dx coverage [--offline] [--here] [--plan-only] [--platform <name>] [--timings] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //.... Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes.",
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
    usage: "Usage: dx bench [--offline] [--platform <name>] [--debug|--release] [--compare <path|ref>] [--max-regression <pct>] [--here] [scope ...] [-- bazel-options ...]",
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
    scope_policy: "default-only-runnable",
    describe: "build and run runnable targets sequentially (labels/patterns; file/dir scopes need exactly one runnable)",
    usage: "Usage: dx run [--offline] [--platform <name>] [--debug|--release] [--timings] [--bazel-option <token>]... [scope ...] [-- app-args ...]",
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
    scope_policy: "require-label|pattern",
    describe: "dry run one deploy target or every release deployment in a pattern; --apply publishes one",
    usage: "Usage: dx deploy [--apply] [--debug|--release] <label> [-- app-args ...]\n       dx deploy [--debug|--release] <pattern> [-- app-args ...]",
    scopes: "Scopes: exactly one main-workspace label (//pkg:target), or one pattern (//...) without --apply to dry run every deployment tagged release in it, skipping folders marked `# dx:exclude`; multiple scopes, a pattern with --apply, and file/path scopes are usage failures.",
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
    describe: "run generate+format+lint+typecheck in order, plus every test for //... (check by default; --apply writes fixes, then verifies with a read-only check and runs no tests; --accept-existing writes ignores for the findings there are now and runs no tests)",
    usage: "Usage: dx check [--offline] [--apply] [--diff] [--unsafe] [--here] [--coverage] [--no-coverage-min] [--accept-existing] [--reason <text>] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //.... Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes. The format, lint and typecheck phases leave out filegroup, genquery, genrule, starlark_doc_extract and test_suite targets, which report no findings. The generate phase writes only the BUILD files of packages in scope: a file or //pkg:target is its own package, //pkg/... or a directory the tree under it. Without --apply, a //... check also runs every test in a test phase. With --coverage, which needs //..., it runs them in a coverage phase instead; a test tagged no-coverage then runs without coverage. A phase with no tests is skipped.",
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
    describe: "reset the rebuildable state in .cache/dx now; --bazel also runs `bazel clean`, --expunge `bazel clean --expunge` (no scopes); --disk lists old slots, output bases and downloads instead, --apply deletes them",
    usage: "Usage: dx clean [--bazel | --expunge | --disk [--apply] [--bases] [--download-age=<days>]]",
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
    describe: "update dependencies per set, or widen one package to a version (check by default; --apply writes)",
    usage: "Usage: dx update [--apply [--prune]] [--outdated] [--pr [--automerge=none|patch|minor|all] [--min-age=<days>] [--allow-major] [--max-prs=<n>] [--export=<dir>]] [--offline] [selector ...] | <set:package> <version>",
    scopes: "Scopes: dependency set names, set:package, lock files, files, folders or labels; a file, folder or label selects the whole sets its targets use; bare run takes every set. `<set:package> <version>` widens that one package; `dx add` adds a new one.",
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
    scopes: concat!(
        "Scopes: none for repository-wide canonical selection, or exactly one exact // or @ label; patterns, paths, relative labels, empty values, and multiple labels are usage failures (see ",
        docs_url!("cli/commands/sync"),
        ")."
    ),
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
    describe: "start or adopt a dx workspace in this or a new directory (asks at a terminal and checks elsewhere; --apply scaffolds without questions and is safe to re-run)",
    usage: "Usage: dx init [--apply] [--agents <list>] [--ci <provider>] [--no-generate] [--accept-license <id>] [dir]",
    scopes: "Scopes: optional single directory, created when missing (defaults to the current directory); the module name is the directory name, or my_project for the current directory; Bazel labels/patterns are not scopes; extra positionals are usage failures.",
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
    describe: "report what is wrong in the workspace; --all adds the checks that pass",
    usage: "Usage: dx status [--all] [--capabilities] [--files]",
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
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. Bare scope selects the whole repository (//...). A book.toml in the repository or directory in scope, or in its docs folder, adds your own pages. Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes and never changes the no-flag default.",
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
    describe: "lease warm checkout slots (add, release, list, path)",
    usage: "Usage: dx worktree add <branch> [--create <ref>] [--force] [--path-only] | release [<path>|<slot-number>] [--force] | list [--disk] | path <branch> | hook create|remove|stop|guard|bazel [-- <bazel-args>]",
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
    describe: "run dx-fuzz targets for a time budget and store crashes under .cache/dx/fuzz",
    usage: "Usage: dx fuzz [--offline] [--here] [--budget <duration>] [--jobs <n>] [scope ...]",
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
    describe: "download what resolved targets need so build, test, bench, run and fuzz can run with --offline; --vendor also copies it into a directory",
    usage: "Usage: dx fetch [--vendor[=DIR]] [--here] [--debug|--release] [scope ...] [-- bazel-options ...]",
    scopes: "Scopes: explicit Bazel labels/patterns (//..., //pkg:target), or workspace-relative files/dirs resolved via Bazel query. With no scope, this command runs //.... Pass --here for the current directory tree instead (//path/...; //... at the root); --here cannot be combined with explicit scopes.",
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
    describe: "check that MODULE.bazel.lock matches MODULE.bazel; --apply updates it",
    usage: "Usage: dx lock [--apply]",
    scopes: "Scopes: none (lock takes no scopes).",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::None,
    labels: LabelsPolicy::Never,
};

static EXPLAIN: CommandMeta = CommandMeta {
    command: Command::Explain,
    name: "explain",
    scope_policy: "reject",
    describe: "say what an error code means and what to run next; without a code it lists every code",
    usage: "Usage: dx explain [<code>]",
    scopes: "Scopes: none (explain takes an error code, not scopes). Unknown codes fail with unknown error code.",
    is_managed: false,
    is_adoption: true,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::ErrorCodes,
    labels: LabelsPolicy::Never,
};

static ADD: CommandMeta = CommandMeta {
    command: Command::Add,
    name: "add",
    scope_policy: "require",
    describe: "add one package to a dependency set and refresh its lock (check by default; --apply writes)",
    usage: "Usage: dx add [--apply] [--group=<name>] [--offline] <set:package> [version]",
    scopes: "Scopes: exactly one `set:package`, then an optional version. Without a version, dx takes the latest stable one. The package goes in the manifest nearest the current directory.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::UpdateSets,
    labels: LabelsPolicy::Never,
};

static REMOVE: CommandMeta = CommandMeta {
    command: Command::Remove,
    name: "remove",
    scope_policy: "require",
    describe: "remove one package from a dependency set and refresh its lock (check by default; --apply writes)",
    usage: "Usage: dx remove [--apply] [--offline] <set:package>",
    scopes: "Scopes: exactly one `set:package`. dx removes it from every group of every manifest in the set.",
    is_managed: false,
    is_adoption: false,
    default_release: false,
    workflow_verb: None,
    first_slot: FirstSlot::UpdateSets,
    labels: LabelsPolicy::Never,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Command {
    Add,
    Bench,
    Build,
    Check,
    Clean,
    Completion,
    Config,
    Coverage,
    Deploy,
    Docs,
    Explain,
    Fetch,
    Format,
    Fuzz,
    Generate,
    Init,
    License,
    Lint,
    Lock,
    Remove,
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
    ErrorCodes,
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
            Self::Explain => &EXPLAIN,
            Self::Add => &ADD,
            Self::Remove => &REMOVE,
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
            Add, Bench, Build, Check, Clean, Completion, Config, Coverage, Deploy, Docs, Explain,
            Fetch, Format, Fuzz, Generate, Init, License, Lint, Lock, Remove, Run, Security,
            Status, Sync, Test, Typecheck, Update, Upgrade, Watch, Worktree,
        };
        let (json, streamed) = match self {
            Completion | Explain => (false, false),
            Lint | Typecheck | Format | Generate | Build | Test | Coverage | Bench | Run
            | Check | Update | Add | Remove | Sync | Watch | Docs | Fuzz | Fetch | Deploy => {
                (true, true)
            }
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
