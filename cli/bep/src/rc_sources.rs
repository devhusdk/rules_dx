use std::io::BufRead;
use std::path::PathBuf;

use super::proto::build_event::Payload;
use super::proto::build_event_id::{Id, UnstructuredCommandLineId};
use super::{BepError, visit_kinds};

const RC_SOURCE: &str = "--rc_source=";

#[inline]
pub fn rc_sources<R>(reader: R) -> Result<Option<Vec<PathBuf>>, BepError>
where
    R: BufRead,
{
    let mut found = None;
    visit_kinds(
        reader,
        &[Id::UnstructuredCommandLine(UnstructuredCommandLineId {})],
        |event| {
            if let Some(Payload::UnstructuredCommandLine(line)) = event.payload {
                found = Some(
                    line.args
                        .iter()
                        .filter_map(|arg| arg.strip_prefix(RC_SOURCE))
                        .filter(|source| *source != "client")
                        .map(PathBuf::from)
                        .collect(),
                );
                return true;
            }
            false
        },
    )?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::stream;

    #[test]
    fn rc_sources_lists_only_the_files_the_client_loaded() {
        let line = r#"{"id":{"unstructuredCommandLine":{}},"unstructuredCommandLine":{"args":["bazel","--rc_source=client","--default_override=0:common=--secret=x","--rc_source=/w/.bazelrc","--client_env=TOKEN=y","--rc_source=/w/ci.rc","query","//..."]}}"#;
        let started = r#"{"id":{"started":{}},"started":{"uuid":"u"}}"#;
        assert_eq!(
            rc_sources(stream(&[started, line].join("\n"))).expect("parses"),
            Some(vec![
                PathBuf::from("/w/.bazelrc"),
                PathBuf::from("/w/ci.rc")
            ])
        );
    }

    #[test]
    fn rc_sources_is_none_without_a_command_line() {
        let started = r#"{"id":{"started":{}},"started":{"uuid":"u"}}"#;
        assert_eq!(rc_sources(stream(started)).expect("parses"), None);
    }
}
