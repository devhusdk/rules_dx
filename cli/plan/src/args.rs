/// The build mode module.
pub mod build_mode;
/// The command module.
pub mod command;
/// The completion module.
pub mod completion;
/// The grammar module.
pub mod grammar;
/// The help module.
pub mod help;
/// The invocation module.
pub mod invocation;
/// The pages module.
pub mod pages;
/// The parser module.
pub mod parser;
/// The test tags module.
pub mod test_tags;
/// The tokenizer module.
pub mod tokenizer;

pub(crate) use build_mode::filter_build_mode_configs;
pub use build_mode::{BuildMode, DX_BUILD_MODE_ENV, resolve_build_mode};
pub use command::{Command, WorkflowVerb};
pub use completion::{
    COMPLETE_VAR, COMPLETION_SHELLS, registers_callback, render_completion, try_complete,
};
pub use grammar::{Agent, Ci, cli_command, man_page};
pub use invocation::{
    AGENT_QUIET_FLAGS, AffectedHandoff, CommonOptions, GenerateRequest, HintScope, Invocation,
    OperationMode, QualityRequest, ReportRequest, UmbrellaOrigin, UmbrellaRequest, apply_here,
    bare_scope_note, here_scope,
};
pub use pages::{
    HelpEnv, HelpFlag, HelpPositional, HelpSurface, ROOT_PAGE, exit_codes_in, help_environment,
    help_surface,
};
pub use parser::{
    BREAKING_AGAINST_OPTION, ci_ignores_env, early_output_flag, is_discovery_exempt,
    json_output_intent, parse, parse_with, parse_with_ci,
};
pub use test_tags::{
    COVERAGE_EXCLUDED_TAGS, TagFilter, exclude_tags, require_tags, takes_coverage,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
/// The args error enum.
pub enum ArgsError {
    #[error("option \"--affected\" cannot be combined with \"--here\"")]
    /// The affected with here variant.
    AffectedWithHere,
    #[error("unknown --build-slots {value:?} from {origin}: want auto|<n>|off (n from 1 to 1024)")]
    /// The bad build slots variant.
    BadBuildSlots {
        /// The origin.
        origin: &'static str,
        /// The value.
        value: String,
    },
    #[error(
        "unknown --build-slots-wait {value:?} from {origin}: want seconds, or a number ending in s, m or h"
    )]
    /// The bad build slots wait variant.
    BadBuildSlotsWait {
        /// The origin.
        origin: &'static str,
        /// The value.
        value: String,
    },
    #[error("unknown --color {value:?}: want auto|always|never")]
    /// The bad color variant.
    BadColor {
        /// The value.
        value: String,
    },
    #[error("unknown --fail-on {value:?}: want info|warning|error")]
    /// The bad fail on variant.
    BadFailOn {
        /// The value.
        value: String,
    },
    #[error("unknown --output {value:?}: want text|json")]
    /// The bad output variant.
    BadOutput {
        /// The value.
        value: String,
    },
    #[error(
        "unknown --bazel-startup-option {value:?}: want --output_base=<path>|--output_user_root=<path>"
    )]
    /// The bad startup option variant.
    BadStartupOption {
        /// The value.
        value: String,
    },
    #[error("option \"--base\" requires \"--affected\"")]
    /// The base needs affected variant.
    BaseNeedsAffected,
    #[error("option \"--affected\" cannot be combined with explicit scopes")]
    /// The conflicting affected variant.
    ConflictingAffected,
    #[error("option \"--here\" cannot be combined with explicit scopes")]
    /// The conflicting here variant.
    ConflictingHere,
    #[error("option \"--coverage\" requires \"--affected\" or the whole-repository scope")]
    /// The coverage needs affected variant.
    CoverageNeedsAffected,
    #[error("option \"--coverage\" cannot be combined with \"--apply\"")]
    /// The coverage with apply variant.
    CoverageWithApply,
    #[error(
        "empty scope: pass no scope for repository-wide //... or a //, @, file, or directory scope"
    )]
    /// The empty scope variant.
    EmptyScope,
    #[error("{text}")]
    /// The help variant.
    Help {
        /// The text.
        text: String,
    },
    #[error(
        "unsupported scope {scope:?}: want // or @ labels, or workspace-relative file and directory paths"
    )]
    /// The invalid scope variant.
    InvalidScope {
        /// The scope.
        scope: String,
    },
    #[error("option \"--lint-scope\" requires \"--affected\"")]
    /// The lint scope needs affected variant.
    LintScopeNeedsAffected,
    #[error(
        "missing command: want security|license|lint|typecheck|format|generate|build|test|coverage|bench|run|deploy|check|clean|update|sync|init|upgrade|status|watch|completion|docs|worktree|fuzz|config|fetch|lock"
    )]
    /// The missing command variant.
    MissingCommand,
    #[error("missing value for {option:?}")]
    /// The missing value variant.
    MissingValue {
        /// The option.
        option: String,
    },
    #[error("option {option:?} requires --output=json")]
    /// The needs json variant.
    NeedsJson {
        /// The option.
        option: &'static str,
    },
    #[error("option \"--plan-only\" requires \"--affected\"")]
    /// The plan only needs affected variant.
    PlanOnlyNeedsAffected,
    #[error("option \"--platforms\" lints only; it cannot be combined with --apply or --diff")]
    /// The platforms need check variant.
    PlatformsNeedCheck,
    #[error(
        "unsupported scope {scope:?}: package-relative labels resolve against the current directory; spell the workspace label starting with //"
    )]
    /// The relative label variant.
    RelativeLabel {
        /// The scope.
        scope: String,
    },
    #[error("option \"--report={format}\" requires \"--coverage\"")]
    /// The report needs coverage variant.
    ReportNeedsCoverage {
        /// The format.
        format: String,
    },
    #[error("option \"--since\" requires \"--affected\"")]
    /// The since needs affected variant.
    SinceNeedsAffected,
    #[error("unknown option {option:?}")]
    /// The unknown option variant.
    UnknownOption {
        /// The option.
        option: String,
    },
    #[error("unknown shell {shell:?}: want {}", COMPLETION_SHELLS.join("|"))]
    /// The unknown shell variant.
    UnknownShell {
        /// The shell.
        shell: String,
    },
    #[error("option \"--unsafe\" requires --apply or --diff")]
    /// The unsafe needs fixes variant.
    UnsafeNeedsFixes,
    #[error("option {option:?} is not supported by dx {command}: {}", unsupported_hint(.command, .option))]
    /// The unsupported option variant.
    UnsupportedOption {
        /// The command.
        command: &'static str,
        /// The option.
        option: String,
    },
    #[error("{text}")]
    /// The usage variant.
    Usage {
        /// The text.
        text: String,
    },
}

#[cfg(test)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "callers hand over the error from a temporary"
)]
pub(crate) fn assert_usage<D>(words: D, error: ArgsError, needles: &[&str])
where
    D: core::fmt::Debug,
{
    let ArgsError::Usage { text } = error else {
        panic!("words: {words:?}: want Usage, got {error:?}");
    };
    for needle in needles {
        assert!(
            text.contains(needle),
            "words: {words:?}: {needle:?} missing from {text}"
        );
    }
}

#[must_use]
/// Scope error.
#[inline]
pub fn scope_error(scope: &str) -> ArgsError {
    if scope.is_empty() {
        ArgsError::EmptyScope
    } else if scope.starts_with(':') {
        ArgsError::RelativeLabel {
            scope: scope.to_owned(),
        }
    } else {
        ArgsError::InvalidScope {
            scope: scope.to_owned(),
        }
    }
}

fn unsupported_hint(command: &str, option: &str) -> String {
    use clap::ValueEnum as _;
    if let Some(rest) = option.strip_prefix("--") {
        let long = rest.split('=').next().unwrap_or(rest);
        let names: Vec<&str> = Command::value_variants()
            .iter()
            .filter(|cmd| cmd.name() != command && grammar::accepts_long(**cmd, long))
            .map(|cmd| cmd.name())
            .collect();
        if !names.is_empty() {
            return format!("use it with dx {}", names.join("|"));
        }
    }
    format!("run dx {command} --help")
}
