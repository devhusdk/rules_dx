use core::fmt;
use std::io::BufRead;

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

const CANONICAL: &str = "canonical";

const ORIGINAL: &str = "original";

const COMMAND_OPTIONS: &str = "command options";

const STARTUP_OPTIONS: &str = "startup options";

#[derive(Clone, Default, PartialEq, Eq)]
pub struct ParsedOptions {
    pub client_env: Vec<(String, String)>,
    pub command: Vec<String>,
    pub explicit_command: Vec<String>,
    pub explicit_startup: Vec<String>,
    pub starlark: Vec<String>,
    pub starlark_args: Vec<String>,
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
            .field("explicit_command", &self.explicit_command.len())
            .field("explicit_startup", &self.explicit_startup.len())
            .field("starlark", &self.starlark.len())
            .field("starlark_args", &self.starlark_args.len())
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
    let mut starlark_args = Vec::new();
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
                    starlark_args = line
                        .args
                        .iter()
                        .take_while(|arg| *arg != "--")
                        .filter(|arg| is_starlark_flag(arg))
                        .cloned()
                        .collect();
                }
                Some(Payload::OptionsParsed(options)) => {
                    found = Some(ParsedOptions {
                        command: options.cmd_line,
                        explicit_command: options.explicit_cmd_line,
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
    Ok(found
        .zip(starlark.zip(original))
        .map(|(options, (starlark, explicit_startup))| ParsedOptions {
            client_env,
            explicit_startup,
            starlark,
            starlark_args,
            version,
            ..options
        }))
}

#[inline]
#[must_use]
pub fn is_starlark_flag(token: &str) -> bool {
    token
        .strip_prefix("--")
        .map(|flag| flag.strip_prefix("no").unwrap_or(flag))
        .is_some_and(|label| label.starts_with("//") || label.starts_with('@'))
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
        let line = r#"{"id":{"unstructuredCommandLine":{}},"unstructuredCommandLine":{"args":["build","--client_env=CI=1","--client_env=EMPTY=","--rc_source=/w/.bazelrc","--default_override=0:build=--//:rc=1","--client_cwd=/w","--//:a=true","--config=ci","--no@r//:c","--@r//:b=x","//:a","--","--//:arg=1"]}}"#;
        let parsed = r#"{"id":{"optionsParsed":{}},"optionsParsed":{"startupOptions":["--output_base=/o","--max_idle_secs=1"],"explicitStartupOptions":["--max_idle_secs=1"],"cmdLine":["--define=c=1","--nobuild","--config=ci","--define=ci=1"],"explicitCmdLine":["--nobuild","--config=ci"]}}"#;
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
        assert_eq!(options.explicit_command, ["--nobuild", "--config=ci"]);
        assert_eq!(options.startup, ["--output_base=/o", "--max_idle_secs=1"]);
        assert_eq!(
            options.explicit_startup,
            ["--bazelrc=/w/ci.rc", "--host_jvm_args -Da=1"]
        );
        assert_eq!(options.starlark, ["--//:a=true", "--@@r+//:b=x"]);
        assert_eq!(
            options.starlark_args,
            ["--//:a=true", "--no@r//:c", "--@r//:b=x"]
        );
        assert_eq!(options.version, "9.4.0");
        assert_eq!(options.client_var("CI").as_deref(), Some("1"));
        assert_eq!(options.client_var("EMPTY").as_deref(), Some(""));
        assert_eq!(options.client_var("HOME"), None);
        let shown = format!("{options:?}");
        for hidden in ["define", "CI", "bazelrc", "//:a", "9.4"] {
            assert!(!shown.contains(hidden), "{hidden}");
        }
        let unstructured = [STARTED, line, parsed].join("\n");
        assert_eq!(
            parsed_options(stream(&unstructured)).expect("parses"),
            None,
            "without the Starlark flags the options are incomplete"
        );
    }

    #[test]
    fn parsed_options_is_none_without_parsed_options() {
        assert_eq!(parsed_options(stream(STARTED)).expect("parses"), None);
    }
}
