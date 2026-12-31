use crate::docs_url;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cause {
    Analysis,
    Application,
    Bazel,
    Collection,
    Host,
    Input,
    Operational,
    Query,
    QueryLaunch,
    Report,
    Test,
    ToolUnavailable,
    Unknown,
}

impl Cause {
    #[inline]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Analysis => "analysis",
            Self::Application => "application",
            Self::Bazel => "bazel",
            Self::Collection => "collection",
            Self::Host => "host",
            Self::Input => "input",
            Self::Operational => "operational",
            Self::Query => "query",
            Self::QueryLaunch => "query_launch",
            Self::Report => "report",
            Self::Test => "test",
            Self::ToolUnavailable => "tool_unavailable",
            Self::Unknown => "unknown",
        }
    }
}

struct Entry {
    cause: Cause,
    explanation: &'static str,
    name: &'static str,
    next: &'static str,
    step: &'static str,
    summary: &'static str,
}

macro_rules! error_codes {
    ($($code:ident = $name:literal {
        cause: $cause:ident,
        summary: $summary:literal,
        explanation: $explanation:expr,
        next: $next:literal,
    })+) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum ErrorCode {
            $($code,)+
        }

        impl ErrorCode {
            pub const ALL: &'static [Self] = &[$(Self::$code,)+];

            const fn entry(self) -> Entry {
                match self {
                    $(Self::$code => Entry {
                        cause: Cause::$cause,
                        explanation: $explanation,
                        name: $name,
                        next: concat!("next: ", $next),
                        step: $next,
                        summary: $summary,
                    },)+
                }
            }
        }
    };
}

error_codes! {
    AdvisoryRefreshFailed = "advisory_refresh_failed" {
        cause: Operational,
        summary: "dx could not get current security advisories.",
        explanation: "`dx security` compares your locked packages with public lists of known vulnerabilities. Without a current list it cannot say that your packages are safe, so it fails. The message names the list and what stopped the download.",
        next: "check the network and run the command again.",
    }
    AmbiguousRunnable = "ambiguous_runnable" {
        cause: Input,
        summary: "More than one executable target owns the file or directory you passed.",
        explanation: "`dx run` runs one target. The scope you passed belongs to several executable targets, and dx does not guess which one you mean. The error lists them.",
        next: "run `dx run <label>` with one of the targets listed above.",
    }
    AnalysisFailed = "analysis_failed" {
        cause: Analysis,
        summary: "Bazel could not analyze the targets, so nothing was built.",
        explanation: "Bazel loads BUILD files and runs rules before it builds. A mistake in a BUILD or .bzl file, a missing dependency or an unknown target stops it here. Bazel's own `ERROR:` line names the file and line.",
        next: "fix the Bazel analysis error above and run the command again.",
    }
    ApplicationFailed = "application_failed" {
        cause: Application,
        summary: "The program that `dx run` started exited with an error.",
        explanation: "The build worked and dx started your program. dx exits with the program's own exit code, or with 128 plus the signal number when a signal stopped it.",
        next: "fix the program error above and run the command again.",
    }
    AuditFailed = "audit_failed" {
        cause: Operational,
        summary: "The security or license audit found a problem or could not finish.",
        explanation: "The lines above name each finding and what stopped the audit. To accept a finding after a review, use `dx security --accept <advisory> --reason <text> --expires <YYYY-MM-DD>`, or `dx license` with the same flags and `--accept <package>`. dx writes the exception to `security.toml` or `license.toml`.",
        next: "fix or accept the findings above and run the command again.",
    }
    BackendUnavailable = "backend_unavailable" {
        cause: ToolUnavailable,
        summary: "dx has no lock tool for this dependency set.",
        explanation: "dx gets the tool that writes your lock, such as `uv` or `cargo`, through Bazel. It never searches PATH for one. The message names the tool and the variable that points dx at your own copy.",
        next: "fix the tool error above, or set the variable it names to the tool's absolute path, and run the command again.",
    }
    BadHookInput = "bad_hook_input" {
        cause: Input,
        summary: "The input of a `dx worktree hook` command is not the JSON it needs.",
        explanation: "Your coding agent starts `dx worktree hook` and writes one JSON object to its stdin. The input was empty, was not JSON or had no value for a field the hook reads. The message says which.",
        next: "let your agent run the hook, or write its hook JSON to stdin.",
    }
    BareRepository = "bare_repository" {
        cause: Input,
        summary: "`dx worktree` does not work in a bare repository.",
        explanation: "dx makes its worktrees from the main checkout of your repository. A bare clone has no checkout.",
        next: "clone the repository without `--bare` and run `dx worktree` in that clone.",
    }
    BazelFailed = "bazel_failed" {
        cause: Bazel,
        summary: "Bazel exited with an error.",
        explanation: "dx ran Bazel, and Bazel failed. Bazel's own `ERROR:` lines say what went wrong. dx uses this code when it knows no more specific one.",
        next: "fix the Bazel error above and run the command again.",
    }
    BazelSignalled = "bazel_signalled" {
        cause: Unknown,
        summary: "A signal stopped Bazel before it finished.",
        explanation: "Something outside dx stopped the Bazel process: another person or program, the end of a CI job, or the operating system when memory ran out.",
        next: "check that the machine has free memory and disk space and run the command again.",
    }
    BenchCompare = "bench_compare" {
        cause: Operational,
        summary: "dx could not use the baseline you want to compare with.",
        explanation: "`--compare` takes a file with saved results or a branch name. For a branch, dx downloads the newest results a workflow run on it uploaded to GitHub, which needs `GITHUB_TOKEN` or `GH_TOKEN`.",
        next: "pass `--compare <file or git ref>` with saved results and run the command again.",
    }
    BenchRegression = "bench_regression" {
        cause: Operational,
        summary: "A benchmark is slower than its baseline allows.",
        explanation: "The result is slower than the baseline by more than `--max-regression` percent and by more than two standard deviations. The error names each benchmark and how much slower it is.",
        next: "make the benchmarks listed above faster, or pass a higher `--max-regression`, and run the command again.",
    }
    BenchResults = "bench_results" {
        cause: Operational,
        summary: "A benchmark passed but left no results dx can read.",
        explanation: "Each benchmark test writes its measurements to a file named `dx-bench.json` in its test outputs. The error names each test whose file is missing or not valid.",
        next: "make the tests listed above write a valid `dx-bench.json` and run the command again.",
    }
    BranchExists = "branch_exists" {
        cause: Input,
        summary: "You asked dx to create a branch that already exists.",
        explanation: "`dx worktree add <branch> --create=<ref>` starts a new branch. dx never moves a branch that you already have.",
        next: "run the command without `--create`, or pick another branch name.",
    }
    BranchHeld = "branch_held" {
        cause: Input,
        summary: "Another checkout has this branch.",
        explanation: "git lets only one checkout have a branch at a time. The message names the checkout and, for a dx slot, who holds it.",
        next: "work in the checkout the message names, or pick another branch.",
    }
    BranchNotHeld = "branch_not_held" {
        cause: Input,
        summary: "No checkout has this branch.",
        explanation: "`dx worktree path <branch>` prints where a branch is checked out. This branch is in no dx slot and in no other worktree of the repository.",
        next: "run `dx worktree add <branch>` to check it out.",
    }
    BuildOutputGitFailed = "build_output_git_failed" {
        cause: Operational,
        summary: "Git failed while dx looked for build output in your change.",
        explanation: "Before it starts Bazel, dx asks Git which files you changed. The message holds Git's own error.",
        next: "fix the Git error above and run the command again.",
    }
    BuildOutputInChange = "build_output_in_change" {
        cause: Operational,
        summary: "Your change adds build output or a file over 1 MiB.",
        explanation: "Build output such as `target/`, `node_modules/` or `bazel-*` does not belong in Git, and a large file stays in its history for good. The error lists each path with the reason. To keep a path on purpose, add it to `allowed_large_files` of `dx.settings` in `MODULE.bazel`.",
        next: "take the files listed above out of the change, or add them to `allowed_large_files` of `dx.settings` in MODULE.bazel, and run the command again.",
    }
    Busy = "busy" {
        cause: Operational,
        summary: "dx could not remove a worktree because something still uses it.",
        explanation: "A shell, an editor or another program works in the directory or holds a file in it open. A part of the worktree can already be gone.",
        next: "close the programs that use the worktree and run `dx worktree release` again.",
    }
    Cancelled = "cancelled" {
        cause: Operational,
        summary: "A signal, such as Ctrl-C, stopped dx.",
        explanation: "dx stopped the programs it had started and exited with 128 plus the signal number. The results are incomplete.",
        next: "run the command again.",
    }
    ChangedLineBelowMinimum = "changed_line_coverage_below_minimum" {
        cause: Operational,
        summary: "Too few of the lines you added are covered by tests.",
        explanation: "`coverage_min_changed_lines` of `dx.settings` in `MODULE.bazel` sets the minimum for lines added since the merge base with your default branch. Each `changed_line_uncovered` line names a file and line that no test ran.",
        next: "add tests for the uncovered lines listed above and run the command again.",
    }
    ChangedLineIncomplete = "changed_line_coverage_incomplete" {
        cause: Operational,
        summary: "The coverage data does not cover every source file you changed.",
        explanation: "dx cannot say how many of your added lines are covered, because a changed source file is missing from the coverage data. That happens when no test depends on the file.",
        next: "add a test that depends on the files listed above and run the command again.",
    }
    ChangedLineUnavailable = "changed_line_coverage_unavailable" {
        cause: Operational,
        summary: "dx could not work out which lines you changed.",
        explanation: "`coverage_min_changed_lines` compares your work with the merge base of `HEAD` and your default branch. A shallow clone or a missing default branch hides the merge base.",
        next: "fetch the full Git history (`git fetch --unshallow` in a shallow clone) and run the command again.",
    }
    CheckWrote = "check_wrote" {
        cause: Operational,
        summary: "A check changed files it should only read.",
        explanation: "`dx update` without `--apply` must not change your files. The lock tool changed a manifest or a lock anyway, so dx put the old content back and failed the set. That often means the lock is out of date.",
        next: "run `dx update --apply <set>` with the set named above.",
    }
    CleanFailed = "clean_failed" {
        cause: Operational,
        summary: "dx could not remove its files from the workspace.",
        explanation: "`dx clean` removes the state dx can rebuild, which it keeps in `.cache/dx`. A file it may not delete, or one another program holds open, stops it.",
        next: "check that the workspace and .cache/dx are readable and writable and run the command again.",
    }
    CollectionFailed = "collection_failed" {
        cause: Collection,
        summary: "dx could not collect the results of the build.",
        explanation: "Bazel ran, but dx could not read all the files the build made. The results it shows can be missing entries.",
        next: "results are incomplete; run the command again.",
    }
    CommitsUnavailable = "commits_unavailable" {
        cause: Operational,
        summary: "dx could not read the commits it has to check.",
        explanation: "With `commits = \"conventional\"` in `dx.settings` in `MODULE.bazel`, `dx check` reads every commit since the merge base with your default branch. A shallow clone hides them.",
        next: "fetch the full Git history (`git fetch --unshallow` in a shallow clone) and run the command again.",
    }
    CompletionFailed = "completion_failed" {
        cause: Input,
        summary: "The shell asked dx for completions in a way dx does not know.",
        explanation: "The completion script in your shell calls dx to list commands, flags and targets. A script for another shell or from another dx version can send a request this dx cannot read.",
        next: "install the script again with `dx completion <shell>` and open a new shell.",
    }
    ConfigFailed = "config_failed" {
        cause: Operational,
        summary: "dx could not show, compare or override a tool's config.",
        explanation: "`dx config` works with the config files that dx writes for each tool, and with the root files that override them. The message says what is in the way: dx has no config for that tool, the root file already exists, or a file cannot be read or written. `dx sync` writes the files dx owns.",
        next: "fix the problem above and run the command again.",
    }
    CoverageBelowMinimum = "coverage_below_minimum" {
        cause: Operational,
        summary: "The tests cover fewer lines than the workspace asks for.",
        explanation: "`coverage_min` of `dx.settings` in `MODULE.bazel` is the lowest line coverage the run accepts, in percent.",
        next: "add tests for the uncovered lines and run the command again.",
    }
    CoverageSourcesIncomplete = "coverage_sources_incomplete" {
        cause: Operational,
        summary: "A production source file is missing from the coverage data.",
        explanation: "Every production source counts towards `coverage_min` of `dx.settings` in `MODULE.bazel`. A source that no test depends on has no coverage data, so dx cannot judge the total.",
        next: "add a test that depends on the files listed above and run the command again.",
    }
    DiffFailed = "diff_failed" {
        cause: Operational,
        summary: "dx could not show the difference between a file and its new content.",
        explanation: "dx compares each file on disk with the content a tool wants. A file that changed, disappeared or cannot be read during the run stops the comparison.",
        next: "check that the file named above is readable and run the command again.",
    }
    DirtySlot = "dirty_slot" {
        cause: Input,
        summary: "The worktree has changes that are not committed.",
        explanation: "`dx worktree release` deletes or reuses the files of a worktree, so it stops when that would lose work. A file marked `--assume-unchanged` or `--skip-worktree` counts as changed, because git hides its changes. With `--force` it throws the changes away.",
        next: "commit the changes and run the command again.",
    }
    DiskFull = "disk_full" {
        cause: Host,
        summary: "The disk has no space left.",
        explanation: "Bazel or dx could not write a file. Bazel keeps its outputs and caches outside the workspace, so the full disk can be the one that holds your home directory. `dx clean --disk --apply` deletes old slots, output bases and downloads.",
        next: "free disk space (try `dx clean --disk --apply`) and run the command again.",
    }
    DocsSiteFailed = "docs_site_failed" {
        cause: Operational,
        summary: "dx could not write your docs site.",
        explanation: "dx puts your own pages and the API reference of your libraries in one site. The API reference was built, but a page, a link or a setting in the book stopped the site.",
        next: "fix the error above and run the command again.",
    }
    FetchFailed = "fetch_failed" {
        cause: Bazel,
        summary: "Bazel could not download a file the build needs.",
        explanation: concat!(
            "The first build downloads toolchains and dependencies. No network, a proxy, an unknown company certificate or a dead URL stops it. ",
            docs_url!("proxy-and-ca"),
            " shows how to set up a proxy and a certificate."
        ),
        next: "check the network and proxy settings (HTTPS_PROXY) and run the command again.",
    }
    FuzzCrash = "fuzz_crash" {
        cause: Application,
        summary: "`dx fuzz` found an input that crashes your code.",
        explanation: "A fuzz target feeds random input to your code until its time is up. One input crashed the code or made a check fail. dx keeps that input in a crash file, so you can replay the same crash while you fix it.",
        next: "run `dx run <target>_run -- --repro <crash file>` to replay the crash.",
    }
    FuzzFailed = "fuzz_failed" {
        cause: Application,
        summary: "A fuzz target stopped before its time was up, and not because of a crash it found.",
        explanation: "The program that runs the fuzz target exited with its own error, or a signal stopped it, or dx could not create the directory for its crash files. This says nothing about the code under test.",
        next: "fix the error above and run the command again.",
    }
    GenerationFailed = "generation_failed" {
        cause: Operational,
        summary: "A step of `dx generate` failed.",
        explanation: "`dx generate` runs one step per kind of generated file. The error names the step that failed.",
        next: "fix the error above and run `dx generate` again.",
    }
    GitFailed = "git_failed" {
        cause: Operational,
        summary: "A git command that `dx worktree` needs failed.",
        explanation: "dx uses git to list, create and remove worktrees. The message names the git command and has what git printed.",
        next: "fix the git error above and run the command again.",
    }
    IgnoredFiles = "ignored_files" {
        cause: Input,
        summary: "The worktree has files that git ignores, and dx would delete them.",
        explanation: "Ignored files, such as a local `.env`, are in no commit, so nobody can bring them back. With `--force`, `dx worktree release` deletes them.",
        next: "move the files out of the worktree and run the command again.",
    }
    IncompleteResults = "incomplete_results" {
        cause: Collection,
        summary: "Some targets reported no result, or one dx cannot read.",
        explanation: "dx reads the result of each target from Bazel. A result is missing when its target did not build, when the result file is not valid, or when Bazel stopped early. dx does not treat a missing result as a pass.",
        next: "fix the results named above and run the command again.",
    }
    InitFailed = "init_failed" {
        cause: Operational,
        summary: "The files `dx init` writes are missing or out of date, or dx could not write them.",
        explanation: "Without `--apply`, `dx init` changes nothing. It compares your workspace with the files it would write and fails when they differ. With `--apply`, it fails when it cannot write a file. The message names the files.",
        next: "fix the problem above and run the command again.",
    }
    InternalError = "internal_error" {
        cause: Operational,
        summary: "dx hit a bug in itself and stopped.",
        explanation: "This is a fault in dx, not in your workspace. The message names the place in the dx source.",
        next: "run `dx --version` and report the bug with its output and the error above.",
    }
    InvalidArguments = "invalid_arguments" {
        cause: Input,
        summary: "dx does not accept the command line.",
        explanation: "A command, flag or value is unknown, missing, or does not go together with another one. The message names it. dx changed nothing.",
        next: "run the command with `--help` to see what it accepts.",
    }
    InvalidBep = "invalid_bep" {
        cause: Collection,
        summary: "dx could not understand the build events Bazel wrote.",
        explanation: "Bazel reports its progress to dx in a file of build events. An event dx cannot read usually means that Bazel stopped halfway through the file.",
        next: "results are incomplete; run the command again.",
    }
    InvalidBranch = "invalid_branch" {
        cause: Input,
        summary: "git does not accept the branch name you passed.",
        explanation: "A branch name can't have spaces, `..`, `~`, `^` or `:`, and can't start with `-` or end with `.lock`.",
        next: "pick a name that `git check-ref-format --branch <name>` accepts.",
    }
    InvalidConfig = "invalid_config" {
        cause: Operational,
        summary: "A configuration file has a mistake in it.",
        explanation: "dx reads `MODULE.bazel` and the manifests and lock files it names. The message names the file and the value dx cannot use.",
        next: "fix the configuration named above and run the command again.",
    }
    InvalidPath = "invalid_path" {
        cause: Input,
        summary: "A path is not valid UTF-8, so dx cannot pass it to the lock tool.",
        explanation: "dx hands the path of each manifest to the tool that writes the lock. That only works for paths in UTF-8. The message names the path.",
        next: "rename the path named above and run the command again.",
    }
    InvalidResult = "invalid_result" {
        cause: Collection,
        summary: "A result does not have the shape dx expects.",
        explanation: "dx checks each result before it shows or saves it. A tool wrote a result that is broken or cut off, so dx left it out.",
        next: "results are incomplete; run the command again.",
    }
    InvalidScope = "invalid_scope" {
        cause: Input,
        summary: "dx cannot use the target or path you passed.",
        explanation: "A scope is a label such as `//app:server`, a pattern such as `//app/...`, or a file or directory in the workspace. The message says why this one does not work.",
        next: "check the target or path scope and run the command again.",
    }
    IoFailed = "io_failed" {
        cause: Host,
        summary: "dx could not read or write a file.",
        explanation: "The operating system refused the access. Common reasons are missing permissions and a disk that is full or read-only. The message has the reason it gave.",
        next: "fix the file error above and run the command again.",
    }
    LaunchFailed = "launch_failed" {
        cause: ToolUnavailable,
        summary: "dx could not start Bazel.",
        explanation: "dx runs the program named `bazel` on your PATH. Bazelisk is a small launcher that downloads the Bazel version the workspace asks for.",
        next: "install Bazelisk as `bazel` and put it on PATH.",
    }
    LeaseChanged = "lease_changed" {
        cause: Operational,
        summary: "The slot was leased again or freed while dx was about to release it or take it over.",
        explanation: "`dx worktree release` and `dx worktree add --force` read who holds a slot, then lock the slot and read it again. The lease was not the same the second time, so dx left the slot alone.",
        next: "run `dx worktree list` to see who holds the slot now, and run the command again if you still need it.",
    }
    LockFailed = "lock_failed" {
        cause: Operational,
        summary: "Bazel could not check or update `MODULE.bazel.lock`.",
        explanation: "`dx update` and `dx update --apply` run `bazel mod deps`. A failed download, a registry out of reach or a mistake in `MODULE.bazel` stops it.",
        next: "fix the Bazel error above and run the command again.",
    }
    LockStale = "lock_stale" {
        cause: Operational,
        summary: "`MODULE.bazel.lock` does not match `MODULE.bazel`.",
        explanation: "The lock file goes stale when `MODULE.bazel` changes. `dx update` only checks. `dx update --apply` updates the file.",
        next: "run `dx update --apply` and commit MODULE.bazel.lock.",
    }
    LockfileDrift = "lockfile_drift" {
        cause: Bazel,
        summary: "The build stopped because `MODULE.bazel.lock` is out of date.",
        explanation: "The build may not change the lock file, and `MODULE.bazel` asks for something the lock file does not hold.",
        next: "run `dx update --apply` and run the command again.",
    }
    ManagedCommitFailed = "managed_commit_failed" {
        cause: Operational,
        summary: "dx could not save the environment it built.",
        explanation: "`dx sync` builds your development environment and then puts it in the `.cache/dx` directory in one step. The last step failed, so the old environment stays in place.",
        next: "run `dx sync` again; if it still fails, check that .cache/dx is writable.",
    }
    MixedDependencySets = "mixed_dependency_sets" {
        cause: Input,
        summary: "One program uses packages from two dependency sets of the same language.",
        explanation: "Each dependency set picks its own versions, so a program that links two sets can hold two copies of one package that do not work together. The message names the sets and the target that brings in each one.",
        next: "use packages from one of the two sets in every target the program links.",
    }
    ModuleNotFound = "module_not_found" {
        cause: Bazel,
        summary: "A Bazel module is not in any configured registry.",
        explanation: "`MODULE.bazel` asks for a module or version that no registry has. A typo, a version that was never released or a missing `--registry` flag is the usual reason.",
        next: "check the module's name and version in MODULE.bazel and the --registry settings, then run the command again.",
    }
    NoCacheDir = "no_cache_dir" {
        cause: Operational,
        summary: "The lock tool has no directory for its cache.",
        explanation: "Some lock tools keep their downloads in a cache in your user directory. dx finds it through `XDG_CACHE_HOME`, `HOME` or `LOCALAPPDATA`, and none of them is set.",
        next: "set HOME (LOCALAPPDATA on Windows) or XDG_CACHE_HOME and run the command again.",
    }
    NoCapability = "no_capability" {
        cause: Operational,
        summary: "The target has nothing for dx to sync.",
        explanation: "`dx sync` needs a target that provides a development environment or generated code. The scope you passed has neither.",
        next: "pick a target that has a dx environment or codegen and run the command again.",
    }
    NoCoverageCollector = "no_coverage_collector" {
        cause: Operational,
        summary: "A test uses a language that dx cannot measure coverage for.",
        explanation: "The rules for this test's language collect no coverage data. dx fails instead of leaving the test out of the total without a word.",
        next: "leave the tests named above out of the scope and run the command again.",
    }
    NoDefaultBranch = "no_default_branch" {
        cause: Input,
        summary: "dx does not know which commit the new branch starts from.",
        explanation: "A new branch starts from the default branch of `origin`. Your clone has no `origin/HEAD`, `origin/main` or `origin/master`.",
        next: "pass `--create=<ref>` with the commit or branch to start from.",
    }
    NoHome = "no_home" {
        cause: Host,
        summary: "dx found no place for its worktrees.",
        explanation: "dx keeps worktrees in your cache directory. It finds that directory through `XDG_CACHE_HOME` or `HOME`, or `LOCALAPPDATA` on Windows. None of them is set.",
        next: "set one of the variables the message names and run the command again.",
    }
    NoMainCheckout = "no_main_checkout" {
        cause: Input,
        summary: "dx could not find the main checkout of this repository.",
        explanation: "Every git worktree belongs to one main checkout, and dx makes its worktrees from there. The git directory of this one leads to no checkout.",
        next: "run `dx worktree` in the main checkout.",
    }
    NoOwner = "no_owner" {
        cause: Input,
        summary: "No Bazel target lists the file you passed.",
        explanation: "dx turns a file into the targets that have it in `srcs`. A new file has no target until you add it to one. `dx generate --apply` does that for the languages it knows.",
        next: "check the target or path scope and run the command again.",
    }
    NoRunnable = "no_runnable" {
        cause: Input,
        summary: "No executable target owns the file or directory you passed.",
        explanation: "`dx run` needs a target that makes a program, such as a binary rule. A library does not count.",
        next: "run `dx run <label>` with the label of an executable target.",
    }
    NoTests = "no_tests" {
        cause: Input,
        summary: "No test belongs to the scope you passed.",
        explanation: "For a file, dx runs the tests that depend on it. For a pattern, it runs the tests the pattern matches. There are none, so nothing ran.",
        next: "check the target or path scope and run the command again.",
    }
    NoToolchain = "no_toolchain" {
        cause: Bazel,
        summary: "Bazel has no compiler or tool for the platform you build for.",
        explanation: "Each language needs a toolchain that fits both your machine and the target platform. A target can also say that it does not work on this platform.",
        next: "run `dx status --all` to see the toolchains and platforms dx pins, then run the command again.",
    }
    NotACheckout = "not_a_checkout" {
        cause: Input,
        summary: "The worktree has no `.git` or its directory is missing, so dx can't tell what is in it.",
        explanation: "Without `.git`, dx can't check for uncommitted or unpushed work, so it keeps the files. When the directory is missing, dx keeps what git still has of it, such as staged changes. With `--force`, `dx worktree release` gives both up.",
        next: "move a missing directory back, or move what you need out of the worktree and release it with `--force`.",
    }
    NotARepository = "not_a_repository" {
        cause: Input,
        summary: "`dx worktree` ran outside a git repository.",
        explanation: "dx makes worktrees of the repository you are in. git found no repository in this directory or above it.",
        next: "run `dx worktree` in a git checkout.",
    }
    NotASlot = "not_a_slot" {
        cause: Input,
        summary: "The path or number you passed is not a worktree of this repository.",
        explanation: "`dx worktree release` takes the path of a dx slot, its number, or the path of another worktree of the same repository. Without an argument it takes the slot you are in.",
        next: "run `dx worktree list` and pass one of the paths it prints.",
    }
    NotConverged = "not_converged" {
        cause: Operational,
        summary: "A file keeps changing each time dx runs its tools on it.",
        explanation: "dx runs formatters, fixers and BUILD file generation again until nothing changes. This file never settled, often because two tools undo each other's changes, so the result is not complete.",
        next: "fix the conflicting tool configuration, or undo the last change to the BUILD file it names, and run the command again.",
    }
    NotDeployable = "not_deployable" {
        cause: Input,
        summary: "The target cannot be deployed.",
        explanation: "`dx deploy` takes one deployment target or one executable target. The target you passed is neither, or this platform cannot build it.",
        next: "run `dx deploy <label>` with a deployment target or an executable.",
    }
    OfflineRequired = "offline_required" {
        cause: Operational,
        summary: "This command needs the network, and `--offline` forbids it.",
        explanation: "With `--offline`, dx only uses what is already on disk. The message says what it would have had to download.",
        next: "run the command again without `--offline`.",
    }
    OperationInProgress = "operation_in_progress" {
        cause: Input,
        summary: "The worktree is in the middle of a git operation.",
        explanation: "A rebase, merge, cherry-pick, revert or bisect has started and has not finished. Releasing the worktree would lose it. With `--force`, dx throws it away.",
        next: "finish or abort the git operation and run the command again.",
    }
    PackageEditFailed = "package_edit_failed" {
        cause: Operational,
        summary: "dx did not add or remove the package.",
        explanation: "Without `--apply`, dx only says what it would change and exits with this code. With `--apply`, the message says which manifest dx could not change and why.",
        next: "follow the message and run the command again.",
    }
    PathTooLong = "path_too_long" {
        cause: Host,
        summary: "A file path is longer than Windows allows.",
        explanation: "Bazel puts its outputs in a deep directory tree, and many Windows programs stop at 260 characters. A short output root leaves more room.",
        next: "add `startup --output_user_root=C:/b` to .bazelrc and run the command again.",
    }
    PoolBusy = "pool_busy" {
        cause: Operational,
        summary: "Another `dx worktree` command holds the lock.",
        explanation: "Only one `dx worktree` command at a time can change the worktrees of a repository. dx waited for the other one, but it did not finish in time.",
        next: "wait for the other `dx worktree` command and run the command again.",
    }
    PoolFull = "pool_full" {
        cause: Input,
        summary: "The repository has as many slots as you allow, and none is free.",
        explanation: "`DX_WORKTREE_MAX_SLOTS` limits how many slots dx makes, because each one takes disk and memory. dx reuses a free slot when there is one, but not a slot with work that would be lost.",
        next: "release a slot with `dx worktree release`, delete the slots that `dx clean --disk` lists, or raise `DX_WORKTREE_MAX_SLOTS`.",
    }
    PoolUnavailable = "pool_unavailable" {
        cause: Host,
        summary: "dx could not find a free directory name for the worktrees of this repository.",
        explanation: "dx keeps the worktrees of each repository in a directory with the repository's name, and adds a number when another repository has that name. The message names the directory that holds them.",
        next: "delete the directories of repositories you no longer have and run the command again.",
    }
    QueryFailed = "query_failed" {
        cause: Query,
        summary: "Bazel could not look up the targets for your scope.",
        explanation: "dx asks Bazel which targets a scope means before it builds. A mistake in a BUILD file, or a target that does not exist, stops the question.",
        next: "check the scope in the query error above and run the command again.",
    }
    QueryLaunchFailed = "query_launch_failed" {
        cause: QueryLaunch,
        summary: "dx could not start Bazel to look up your targets.",
        explanation: "dx runs the program named `bazel` on your PATH to find the targets for a scope. Bazelisk is a small launcher that downloads the Bazel version the workspace asks for.",
        next: "install Bazelisk as `bazel` and put it on PATH.",
    }
    RecordUnreadable = "record_unreadable" {
        cause: Operational,
        summary: "dx cannot read who holds a slot.",
        explanation: "dx keeps a small JSON file for each slot with its branch and its holder. The message names the file that dx cannot read. dx counts that slot as in use, so it never hands the slot out or deletes it.",
        next: "repair the file named above, or save what you need from the slot and run `dx worktree release --force` with its path.",
    }
    RecordUnwritable = "record_unwritable" {
        cause: Operational,
        summary: "dx could not write down who holds the slot.",
        explanation: "dx keeps a small JSON file for each slot with its branch and its holder. The message says why dx could not write it.",
        next: "fix the error above and run the command again.",
    }
    ReportFailed = "report_failed" {
        cause: Report,
        summary: "dx could not write a report you asked for.",
        explanation: "The path after `--report` is a directory, sits in a directory that does not exist, or is not writable.",
        next: "make the report destination writable and run the command again.",
    }
    ServeFailed = "serve_failed" {
        cause: Operational,
        summary: "The docs preview could not start, or it stopped.",
        explanation: "`dx docs --serve` shows the built site on a local port. That fails when another program uses the port, or when the scope holds no site to show.",
        next: "fix the error above, or pick another port with `--port`, and run the command again.",
    }
    ServerCrashed = "server_crashed" {
        cause: Host,
        summary: "The Bazel server stopped in the middle of the build.",
        explanation: "Bazel runs a server in the background. It crashed, or something ended it. The next command starts a new one.",
        next: "the Bazel server crashed; run the command again.",
    }
    ServerOutOfMemory = "server_out_of_memory" {
        cause: Host,
        summary: "The Bazel server ran out of memory.",
        explanation: "Bazel keeps the whole build graph in memory. A large scope such as `//...` can need more than its Java heap holds.",
        next: "the Bazel server ran out of its heap; narrow the scope (one package instead of `//...`) and run the command again, or free memory.",
    }
    SetupHubs = "setup_hubs" {
        cause: Operational,
        summary: "dx could not read the files that describe a dependency set.",
        explanation: "dx knows which lock and which tool each kind of set uses from data that comes with rules_dx, and it reads some settings from the files of the set. The message names what is wrong.",
        next: "fix the file named above, or run `dx upgrade --apply` if it comes with rules_dx, and run the command again.",
    }
    SlotBusy = "slot_busy" {
        cause: Operational,
        summary: "A dx command runs in the slot.",
        explanation: "dx does not release or switch a slot while a build, test or other dx command uses its files.",
        next: "wait for the dx command in that slot and run the command again.",
    }
    SlotLeased = "slot_leased" {
        cause: Input,
        summary: "Someone else holds the slot.",
        explanation: "Only the holder can release a slot, so that nobody deletes files another person or agent works on. That changes when the holder is gone and left no work behind. The message names the holder.",
        next: "ask the holder to release the slot, or use another one.",
    }
    SlotUnclean = "slot_unclean" {
        cause: Host,
        summary: "dx could not make a slot ready for a new branch.",
        explanation: "Before dx gives a slot to a new branch, it checks out the new commit and deletes the files git does not track. Git could not check out the commit, or a file can't be deleted, often because of its permissions or because a program has it open.",
        next: "fix the problem the message names and run the command again.",
    }
    StaleGenerated = "stale_generated" {
        cause: Bazel,
        summary: "The BUILD files do not match the source files.",
        explanation: "A package has no BUILD file, or a source uses something its target does not declare. That is common after you add a file or an import.",
        next: "run `dx generate --apply` and run the command again.",
    }
    StarlarkFail = "starlark_fail" {
        cause: Analysis,
        summary: "A rule, macro or module extension stopped with its own message.",
        explanation: "Bazel rules check what you give them and call `fail()` when they cannot go on. Bazel then prints the calls that led there and a line that starts with `Error:`. That line comes from the rule. It says what is wrong and often how to fix it.",
        next: "fix what the `Error:` line above says and run the command again.",
    }
    StatusCheckFailed = "status_check_failed" {
        cause: Operational,
        summary: "At least one `dx status` check failed.",
        explanation: "`dx status` checks what dx needs to work here, such as your `MODULE.bazel`, Bazel and the tools. The message names the checks that failed. The line of each check ends with a hint that says how to fix it.",
        next: "follow the hint of each failed check and run `dx status` again.",
    }
    TestsFailed = "tests_failed" {
        cause: Test,
        summary: "One or more tests failed.",
        explanation: "The build worked and the tests ran. dx lists each failed test with the path of its log.",
        next: "fix the failed tests listed above and run the command again.",
    }
    TimingsUnavailable = "timings_unavailable" {
        cause: Operational,
        summary: "dx could not prepare the build trace that `--timings` needs.",
        explanation: "`--timings` asks Bazel to record how long each step takes. dx could not create the directory for that recording, so it stopped before the build. The message names the path and the cause.",
        next: "fix the error above, or run the command without `--timings`.",
    }
    ToolResolveFailed = "tool_resolve_failed" {
        cause: ToolUnavailable,
        summary: "dx could not get a tool from Bazel.",
        explanation: "dx runs the tools your workspace pins and asks Bazel where each one is. The message names the target of the tool and what Bazel answered.",
        next: "fix the Bazel error above and run the command again.",
    }
    UnknownRef = "unknown_ref" {
        cause: Input,
        summary: "The value of `--create` names no commit.",
        explanation: "`--create=<ref>` says where the new branch starts. git knows no commit, branch or tag with that name. For a new branch on the server, run `git fetch` first.",
        next: "pass `--create=origin/<branch>` or a commit that exists.",
    }
    UnpushedCommits = "unpushed_commits" {
        cause: Input,
        summary: "The worktree has commits that are on no remote.",
        explanation: "Those commits are only on this machine, so dx keeps the worktree. The commits and stashes of its submodules count too, because they are deleted with it, and so does a submodule commit that only a tag holds. With `--force`, `dx worktree release` frees it anyway. Commits on a branch stay on that branch, but commits on a detached `HEAD` are then hard to find.",
        next: "push the commits and run the command again.",
    }
    UnreadableBep = "unreadable_bep" {
        cause: Collection,
        summary: "dx could not read the build events Bazel wrote.",
        explanation: "Bazel reports its progress to dx in a file of build events. The file is missing or cannot be read, often because Bazel stopped before it wrote one.",
        next: "results are incomplete; run the command again.",
    }
    UnreadableWorkingDirectory = "unreadable_working_directory" {
        cause: Input,
        summary: "dx cannot read the directory you started it in.",
        explanation: "The directory was removed or replaced while your shell was in it, or you may not read it.",
        next: "change to a directory that exists and run the command again.",
    }
    UnreadableWorkspace = "unreadable_workspace" {
        cause: Input,
        summary: "dx cannot read or parse the `MODULE.bazel` of this workspace.",
        explanation: "`MODULE.bazel` marks a Bazel workspace. The one dx found, or a file it includes, is a directory, a symlink that leads nowhere, a file you may not read, or has a line that does not parse. The message has its path. dx does not go on to a workspace in a directory above it.",
        next: "fix what the message names (the line, the symlink or the file permissions) and run the command again.",
    }
    UnresolvedWorkspace = "unresolved_workspace" {
        cause: Input,
        summary: "dx found no Bazel workspace here.",
        explanation: "dx looks for `MODULE.bazel` in the current directory and the directories above it. `--workspace <dir>` names a workspace somewhere else.",
        next: "run the command inside a Bazel workspace, pass `--workspace <dir>`, or start one with `dx init`.",
    }
    UnsupportedPlatform = "unsupported_platform" {
        cause: ToolUnavailable,
        summary: "dx does not run on this machine.",
        explanation: "dx works on a fixed set of operating systems and processors. The message names yours and what dx supports.",
        next: "run dx on a supported platform.",
    }
    UnwritableProfileDir = "unwritable_profile_dir" {
        cause: Operational,
        summary: "dx cannot write to its profile directory.",
        explanation: "dx saves a timing profile of each build there. `DX_PROFILE_DIR` names the directory.",
        next: "set DX_PROFILE_DIR to a directory you can write to and run the command again.",
    }
    UnwritableTemporaryDirectory = "unwritable_temporary_directory" {
        cause: Operational,
        summary: "dx cannot write to the temporary directory.",
        explanation: "Each run keeps short-lived files in a directory of its own below the system's temporary directory. `TMPDIR` names it, or `TMP` or `TEMP` on Windows.",
        next: "set TMPDIR (TMP or TEMP on Windows) to a directory you can write to and run the command again.",
    }
    UnwritableWorkspace = "unwritable_workspace" {
        cause: Operational,
        summary: "dx cannot write to the workspace.",
        explanation: "A command that changes files first takes a lock in .cache/dx, so that two such commands never write at once.",
        next: "make .cache/dx in the workspace writable and run the command again.",
    }
    UpdateFailed = "update_failed" {
        cause: Operational,
        summary: "A dependency set could not be checked or updated.",
        explanation: "The tool that resolves the set failed, or the lock does not match the manifest. The message names the set and what went wrong. Other sets still run.",
        next: "fix the error above, or refresh an old lock with `dx update --apply <set>`, and run the command again.",
    }
    UpdateOutdatedLookupFailed = "update_outdated_lookup_failed" {
        cause: Operational,
        summary: "dx could not look up the newest version of a package.",
        explanation: "`dx update --outdated` asks each package registry for the newest version. The error names the package and what its registry answered. The other packages are still listed.",
        next: "check the network and the package names above and run the command again.",
    }
    UpdatePrFailed = "update_pr_failed" {
        cause: Operational,
        summary: "dx could not open or refresh an update pull request.",
        explanation: "`dx update --pr` updates each dependency set on a branch of its own, pushes it and opens a pull request on GitHub. The message names the branch and the step that failed.",
        next: "fix the error above and run the command again.",
    }
    UpdatePrLookupFailed = "update_pr_lookup_failed" {
        cause: Operational,
        summary: "dx could not look up a package, so its update is missing.",
        explanation: "`dx update --pr` asks each package registry for the newest version before it opens a pull request. The error names the package and what its registry answered.",
        next: "check the network and the package names above and run the command again.",
    }
    UpdateSetUnsupported = "update_set_unsupported" {
        cause: Operational,
        summary: "dx cannot check or update this dependency set the way you asked.",
        explanation: "Some sets have no way to check a lock without writing it, and some can only be updated as a whole. The message names the set and the reason.",
        next: "refresh the whole set with `dx update --apply <set>`, or change what the message above names.",
    }
    UpdateWidenFailed = "update_widen_failed" {
        cause: Operational,
        summary: "A manifest does not have the version you asked for.",
        explanation: "`dx update <set:package> <version>` changes the version in your manifests. Without `--apply` it only checks and fails when a manifest would change. With `--apply` it fails when it cannot edit the manifest safely, and then it changes nothing.",
        next: "fix the problem above, or edit the manifest by hand, and run the command again.",
    }
    UpgradeFailed = "upgrade_failed" {
        cause: Operational,
        summary: "dx could not finish the upgrade of rules_dx.",
        explanation: "`dx upgrade --apply` changes the version in `MODULE.bazel`, refreshes the lock and updates the files dx owns. The message says whether dx wrote nothing or already moved to the new version. A merge conflict in a config file you override also ends with this code.",
        next: "fix the problem above and run the command again.",
    }
    UpgradePending = "upgrade_pending" {
        cause: Operational,
        summary: "`dx upgrade` has changes that are not applied yet.",
        explanation: "Without `--apply`, `dx upgrade` changes nothing. It lists what would change and fails while there is something to change.",
        next: "run `dx upgrade --to <version> --apply`.",
    }
    VerificationFailed = "verification_failed" {
        cause: Operational,
        summary: "A phase still fails after dx applied its changes.",
        explanation: "With `--apply`, dx changes the files and then runs each phase again to check them. What it could not fix is listed above. When a target no longer builds with the lint fixes, dx puts the files back.",
        next: "fix the findings above by hand and run the command again.",
    }
    WarningsAsErrors = "warnings_as_errors" {
        cause: Bazel,
        summary: "A compiler warning stopped the build.",
        explanation: "Compiler warnings fail the build in the rules_dx targets, so that nobody misses one. Code that built with looser settings can have warnings that never stopped it before.",
        next: "fix the compiler warnings above, or turn off one with its own compiler flag in the BUILD file of its target, and run the command again.",
    }
    WatchFailed = "watch_failed" {
        cause: Operational,
        summary: "dx could not watch your files for changes.",
        explanation: "`dx watch` asks the operating system to report every change in the workspace. It stops when it cannot start watching or when the workspace directory is gone. The message has the reason.",
        next: "fix the error above and run the command again.",
    }
}

impl ErrorCode {
    #[inline]
    #[must_use]
    pub const fn cause(self) -> Cause {
        self.entry().cause
    }

    #[inline]
    #[must_use]
    pub const fn explanation(self) -> &'static str {
        self.entry().explanation
    }

    #[inline]
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.entry().name
    }

    #[inline]
    #[must_use]
    pub const fn next(self) -> &'static str {
        self.entry().next
    }

    #[inline]
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|code| code.name() == name)
    }

    #[inline]
    #[must_use]
    pub const fn step(self) -> &'static str {
        self.entry().step
    }

    #[inline]
    #[must_use]
    pub const fn summary(self) -> &'static str {
        self.entry().summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_leads_back_to_its_own_code() {
        for &code in ErrorCode::ALL {
            assert_eq!(ErrorCode::parse(code.name()), Some(code));
        }
        assert_eq!(ErrorCode::parse("no_such_code"), None);
    }

    #[test]
    fn an_explanation_names_no_page_that_only_rules_dx_has() {
        for &code in ErrorCode::ALL {
            let local = code
                .explanation()
                .split(|ch: char| ch.is_whitespace() || matches!(ch, '(' | '`'))
                .find(|word| word.starts_with("docs/"));
            assert_eq!(local, None, "{}", code.name());
        }
    }

    #[test]
    fn a_next_step_never_sends_the_reader_to_a_command_that_loses_work() {
        for &code in ErrorCode::ALL {
            let next = code.next().replace("dx clean --disk", "");
            for banned in [
                "dry-run",
                "dx bazel",
                "dx verify",
                "rerun",
                "hooks",
                "setup",
                "clean",
                "reset",
            ] {
                assert!(!next.contains(banned), "{next}");
            }
        }
    }
}
