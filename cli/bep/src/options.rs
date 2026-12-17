use core::fmt;
use std::io::BufRead;

use prost::Message as _;

use build_event_stream_proto::command_line_proto::command_line::command_line_section::SectionType;
use build_event_stream_proto::command_line_proto::command_line::{
    CommandLine, Option as LineOption,
};

use super::proto::build_event::Payload;
use super::proto::build_event_id::{
    BuildStartedId, Id, OptionsParsedId, StructuredCommandLineId, UnstructuredCommandLineId,
};
use super::{BepError, visit_kinds};

const CLIENT_ENV: &str = "--client_env=";

const CLIENT_CWD: &str = "--client_cwd=";

const DEFAULT_OVERRIDE: &str = "--default_override=";

const CANONICAL: &str = "canonical";

const ORIGINAL: &str = "original";

const COMMAND_OPTIONS: &str = "command options";

const STARTUP_OPTIONS: &str = "startup options";

#[derive(Clone, Default, PartialEq, Eq)]
pub struct ParsedOptions {
    pub client_env: Vec<(String, String)>,
    pub command: Vec<String>,
    pub command_args: Vec<String>,
    pub explicit_startup: Vec<String>,
    pub invocation_policy: Vec<u8>,
    pub rc: Vec<String>,
    pub starlark: Vec<String>,
    pub startup: Vec<String>,
    pub version: String,
}

impl ParsedOptions {
    #[inline]
    #[must_use]
    pub fn client_var(&self, name: &str) -> Option<String> {
        self.client_env
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    }
}

impl fmt::Debug for ParsedOptions {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParsedOptions")
            .field("client_env", &self.client_env.len())
            .field("command", &self.command.len())
            .field("command_args", &self.command_args.len())
            .field("explicit_startup", &self.explicit_startup.len())
            .field("invocation_policy", &self.invocation_policy.len())
            .field("rc", &self.rc.len())
            .field("starlark", &self.starlark.len())
            .field("startup", &self.startup.len())
            .field("version", &self.version.len())
            .finish()
    }
}

#[inline]
pub fn parsed_options<R>(reader: R) -> Result<Option<ParsedOptions>, BepError>
where
    R: BufRead,
{
    let mut client_env = Vec::new();
    let mut command_args = None;
    let mut rc = Vec::new();
    let mut version = String::new();
    let mut starlark = None;
    let mut original = None;
    let mut found = None;
    visit_kinds(
        reader,
        &[
            Id::Started(BuildStartedId {}),
            Id::UnstructuredCommandLine(UnstructuredCommandLineId {}),
            Id::OptionsParsed(OptionsParsedId {}),
            Id::StructuredCommandLine(StructuredCommandLineId::default()),
        ],
        |event| {
            match event.payload {
                Some(Payload::Started(started)) => version = started.build_tool_version,
                Some(Payload::UnstructuredCommandLine(line)) => {
                    client_env = line
                        .args
                        .iter()
                        .filter_map(|arg| arg.strip_prefix(CLIENT_ENV)?.split_once('='))
                        .map(|(name, value)| (name.to_owned(), value.to_owned()))
                        .collect();
                    rc = line
                        .args
                        .iter()
                        .filter_map(|arg| arg.strip_prefix(DEFAULT_OVERRIDE))
                        .map(str::to_owned)
                        .collect();
                    command_args = line
                        .args
                        .iter()
                        .position(|arg| arg.starts_with(CLIENT_CWD))
                        .and_then(|at| line.args.get(at.checked_add(1)?..))
                        .map(<[String]>::to_vec);
                }
                Some(Payload::OptionsParsed(options)) => {
                    found = Some(ParsedOptions {
                        command: options.cmd_line,
                        invocation_policy: options
                            .invocation_policy
                            .map(|policy| policy.encode_to_vec())
                            .unwrap_or_default(),
                        startup: options.startup_options,
                        ..ParsedOptions::default()
                    });
                }
                Some(Payload::StructuredCommandLine(line)) => {
                    match line.command_line_label.as_str() {
                        CANONICAL => starlark = Some(starlark_options(&line)),
                        ORIGINAL => {
                            original = Some(
                                section(&line, STARTUP_OPTIONS)
                                    .map(|option| option.combined_form.clone())
                                    .filter(|form| !form.is_empty())
                                    .collect(),
                            );
                        }
                        _ => {}
                    }
                }
                Some(_) | None => {}
            }
            found.is_some() && starlark.is_some() && original.is_some()
        },
    )?;
    Ok(found.zip(starlark.zip(original)).zip(command_args).map(
        |((options, (starlark, explicit_startup)), command_args)| ParsedOptions {
            client_env,
            command_args,
            explicit_startup,
            rc,
            starlark,
            version,
            ..options
        },
    ))
}

fn section<'line>(
    line: &'line CommandLine,
    label: &str,
) -> impl Iterator<Item = &'line LineOption> {
    line.sections
        .iter()
        .filter(move |section| section.section_label == label)
        .filter_map(|section| match &section.section_type {
            Some(SectionType::OptionList(list)) => Some(&list.option),
            Some(SectionType::ChunkList(_)) | None => None,
        })
        .flatten()
}

fn starlark_options(line: &CommandLine) -> Vec<String> {
    section(line, COMMAND_OPTIONS)
        .filter(|option| {
            option.option_name.starts_with("//") || option.option_name.starts_with('@')
        })
        .map(|option| option.combined_form.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::stream;

    const STARTED: &str =
        r#"{"id":{"started":{}},"started":{"uuid":"u","buildToolVersion":"9.4.0"}}"#;

    fn structured(label: &str, startup: &str, options: &str) -> String {
        format!(
            r#"{{"id":{{"structuredCommandLine":{{"commandLineLabel":"{label}"}}}},"structuredCommandLine":{{"commandLineLabel":"{label}","sections":[{{"sectionLabel":"startup options","optionList":{{"option":[{startup}]}}}},{{"sectionLabel":"command options","optionList":{{"option":[{options}]}}}},{{"sectionLabel":"residual","chunkList":{{"chunk":["//:a"]}}}}]}}}}"#
        )
    }

    #[test]
    fn parsed_options_reads_every_option_bazel_reports_and_the_client_env() {
        let line = r#"{"id":{"unstructuredCommandLine":{}},"unstructuredCommandLine":{"args":["build","--client_env=CI=1","--client_env=EMPTY=","--rc_source=/w/.bazelrc","--default_override=0:build=--//:rc=1","--default_override=1:build:ci=--define","--default_override=1:build:ci=x=1","--client_cwd=/w","--//:a=true","--config=ci","--no@r//:c","--@r//:b=x","//:a","--","--//:arg=1"]}}"#;
        let parsed = r#"{"id":{"optionsParsed":{}},"optionsParsed":{"startupOptions":["--output_base=/o","--max_idle_secs=1"],"explicitStartupOptions":["--max_idle_secs=1"],"cmdLine":["--define=c=1","--nobuild","--config=ci","--define=ci=1"],"explicitCmdLine":["--nobuild","--config=ci"],"invocationPolicy":{"flagPolicies":[{"flagName":"jobs","useDefault":{}}]}}}"#;
        let flag = |form: &str, name: &str| {
            format!(r#"{{"combinedForm":"{form}","optionName":"{name}"}}"#)
        };
        let original = structured(
            "original",
            &[
                "{}",
                &flag("--bazelrc=/w/ci.rc", ""),
                "{}",
                &flag("--host_jvm_args -Da=1", ""),
            ]
            .join(","),
            &[
                flag("--client_env=CI=1", "client_env"),
                flag("--//:a=true", "//:a"),
            ]
            .join(","),
        );
        let canonical = structured(
            "canonical",
            &flag("--max_idle_secs=1", "max_idle_secs"),
            &[
                flag("--define=c=1", "define"),
                flag("--//:a=true", "//:a"),
                flag("--@@r+//:b=x", "@@r+//:b"),
            ]
            .join(","),
        );
        let tool = structured("tool", "", &flag("--//:t=1", "//:t"));
        let events = [STARTED, line, parsed, &original, &canonical, &tool].join("\n");
        let options = parsed_options(stream(&events))
            .expect("parses")
            .expect("options");
        assert_eq!(
            options.command,
            ["--define=c=1", "--nobuild", "--config=ci", "--define=ci=1"]
        );
        assert_eq!(options.startup, ["--output_base=/o", "--max_idle_secs=1"]);
        assert_eq!(
            options.explicit_startup,
            ["--bazelrc=/w/ci.rc", "--host_jvm_args -Da=1"]
        );
        assert_eq!(options.starlark, ["--//:a=true", "--@@r+//:b=x"]);
        assert_eq!(
            options.command_args,
            [
                "--//:a=true",
                "--config=ci",
                "--no@r//:c",
                "--@r//:b=x",
                "//:a",
                "--",
                "--//:arg=1"
            ]
        );
        assert_eq!(
            options.rc,
            ["0:build=--//:rc=1", "1:build:ci=--define", "1:build:ci=x=1"]
        );
        assert_eq!(options.invocation_policy, b"\n\x08\n\x04jobs\"\x00");
        assert_eq!(options.version, "9.4.0");
        assert_eq!(options.client_var("CI").as_deref(), Some("1"));
        assert_eq!(options.client_var("EMPTY").as_deref(), Some(""));
        assert_eq!(options.client_var("HOME"), None);
        let shown = format!("{options:?}");
        for hidden in ["define", "CI", "bazelrc", "//:a", "9.4", "jobs"] {
            assert!(!shown.contains(hidden), "{hidden}");
        }
        let unstructured = [STARTED, line, parsed].join("\n");
        assert_eq!(
            parsed_options(stream(&unstructured)).expect("parses"),
            None,
            "without the Starlark flags the options are incomplete"
        );
        let redacted = r#"{"id":{"unstructuredCommandLine":{}},"unstructuredCommandLine":{"args":["REDACTED"]}}"#;
        for incomplete in [
            [STARTED, redacted, parsed, &original, &canonical].join("\n"),
            [STARTED, parsed, &original, &canonical].join("\n"),
        ] {
            assert_eq!(
                parsed_options(stream(&incomplete)).expect("parses"),
                None,
                "without the command line as given the options are incomplete"
            );
        }
    }

    #[test]
    fn parsed_options_is_none_without_parsed_options() {
        assert_eq!(parsed_options(stream(STARTED)).expect("parses"), None);
    }
}
