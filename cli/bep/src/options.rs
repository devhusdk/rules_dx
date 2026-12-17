use core::fmt;
use std::io::BufRead;

use super::proto::build_event::Payload;
use super::proto::build_event_id::{Id, OptionsParsedId, UnstructuredCommandLineId};
use super::{BepError, visit_kinds};

const CLIENT_ENV: &str = "--client_env=";

#[derive(Clone, Default, PartialEq, Eq)]
pub struct ParsedOptions {
    pub client_env: Vec<(String, String)>,
    pub command: Vec<String>,
    pub explicit_command: Vec<String>,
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
            .finish()
    }
}

#[inline]
pub fn parsed_options<R>(reader: R) -> Result<Option<ParsedOptions>, BepError>
where
    R: BufRead,
{
    let mut client_env = Vec::new();
    let mut found = None;
    visit_kinds(
        reader,
        &[
            Id::UnstructuredCommandLine(UnstructuredCommandLineId {}),
            Id::OptionsParsed(OptionsParsedId {}),
        ],
        |event| {
            match event.payload {
                Some(Payload::UnstructuredCommandLine(line)) => {
                    client_env = line
                        .args
                        .iter()
                        .filter_map(|arg| arg.strip_prefix(CLIENT_ENV)?.split_once('='))
                        .map(|(name, value)| (name.to_owned(), value.to_owned()))
                        .collect();
                }
                Some(Payload::OptionsParsed(options)) => {
                    found = Some(ParsedOptions {
                        client_env: Vec::new(),
                        command: options.cmd_line,
                        explicit_command: options.explicit_cmd_line,
                    });
                    return true;
                }
                Some(_) | None => {}
            }
            false
        },
    )?;
    Ok(found.map(|options| ParsedOptions {
        client_env,
        ..options
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::stream;

    const STARTED: &str = r#"{"id":{"started":{}},"started":{"uuid":"u"}}"#;

    #[test]
    fn parsed_options_reads_the_effective_and_explicit_options_and_the_client_env() {
        let line = r#"{"id":{"unstructuredCommandLine":{}},"unstructuredCommandLine":{"args":["bazel","--client_env=CI=1","--client_env=EMPTY=","--rc_source=/w/.bazelrc","build"]}}"#;
        let parsed = r#"{"id":{"optionsParsed":{}},"optionsParsed":{"startupOptions":["--output_base=/o"],"explicitStartupOptions":["--bazelrc=/w/ci.rc"],"cmdLine":["--define=c=1","--nobuild","--config=ci","--define=ci=1"],"explicitCmdLine":["--nobuild","--config=ci"]}}"#;
        let options = parsed_options(stream(&[STARTED, line, parsed].join("\n")))
            .expect("parses")
            .expect("options");
        assert_eq!(
            options.command,
            ["--define=c=1", "--nobuild", "--config=ci", "--define=ci=1"]
        );
        assert_eq!(options.explicit_command, ["--nobuild", "--config=ci"]);
        assert_eq!(options.client_var("CI").as_deref(), Some("1"));
        assert_eq!(options.client_var("EMPTY").as_deref(), Some(""));
        assert_eq!(options.client_var("HOME"), None);
        assert!(!format!("{options:?}").contains("define"));
        assert!(!format!("{options:?}").contains("CI"));
    }

    #[test]
    fn parsed_options_is_none_without_parsed_options() {
        assert_eq!(parsed_options(stream(STARTED)).expect("parses"), None);
    }
}
