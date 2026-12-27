use crate::args::Command;
use crate::reports::StandardFormat;
use alloc::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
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

#[must_use]
#[inline]
pub fn spec(command: Command) -> CommandSpec {
    match command {
        Command::Lint | Command::Typecheck | Command::Security => CommandSpec {
            command,
            reports: &[StandardFormat::Sarif],
        },
        Command::Build => CommandSpec {
            command,
            reports: &[StandardFormat::Failures],
        },
        Command::Test => CommandSpec {
            command,
            reports: &[
                StandardFormat::Junit,
                StandardFormat::Failures,
                StandardFormat::Results,
            ],
        },
        Command::Coverage => CommandSpec {
            command,
            reports: &[
                StandardFormat::Lcov,
                StandardFormat::Sources,
                StandardFormat::Failures,
                StandardFormat::Results,
            ],
        },
        Command::Check => CommandSpec {
            command,
            reports: &[
                StandardFormat::Sarif,
                StandardFormat::Lcov,
                StandardFormat::Sources,
                StandardFormat::Results,
            ],
        },
        Command::Format
        | Command::Generate
        | Command::Run
        | Command::Deploy
        | Command::Clean
        | Command::Docs
        | Command::Sync
        | Command::Update
        | Command::Add
        | Command::Remove
        | Command::Bench
        | Command::Lock
        | Command::Init
        | Command::Upgrade
        | Command::Worktree
        | Command::Fuzz
        | Command::Status
        | Command::Config
        | Command::Fetch
        | Command::Watch
        | Command::Completion
        | Command::Explain => CommandSpec {
            command,
            reports: &[],
        },
        Command::License => CommandSpec {
            command,
            reports: &[
                StandardFormat::Sarif,
                StandardFormat::Spdx,
                StandardFormat::Cyclonedx,
            ],
        },
    }
}

#[must_use]
#[inline]
pub fn docs_aspects(languages: &BTreeSet<&str>) -> Vec<String> {
    let used = dx_families::docs_languages().iter().filter(|files| {
        files
            .languages
            .iter()
            .any(|language| languages.contains(language.as_str()))
    });
    dx_families::core_docs()
        .iter()
        .chain(used)
        .flat_map(dx_families::DocsFiles::labels)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docs_run_the_core_aspect_and_the_aspects_of_the_languages_in_scope() {
        let go = "tools/docs/go:aspect.bzl%real_go_docs_aspect";
        let jvm = "tools/docs/jvm:aspect.bzl%real_jvm_docs_aspect";
        let kotlin = "tools/docs/kotlin:aspect.bzl%real_kotlin_docs_aspect";
        let scala = "tools/docs/scala:aspect.bzl%real_scala_docs_aspect";
        for (languages, want) in [
            (&[][..], &[][..]),
            (&["sql"], &[]),
            (&["go"], &[go]),
            (&["java"], &[jvm]),
            (&["kotlin", "scala"], &[kotlin, scala]),
        ] {
            let labels = docs_aspects(&languages.iter().copied().collect());
            let (core, own) = labels.split_first().expect("the core aspect");
            assert_eq!(core, "tools/docs:aspect.bzl%real_docs_aspect");
            assert_eq!(own, want, "{languages:?}");
        }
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
