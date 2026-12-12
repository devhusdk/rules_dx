mod bytestream;
mod events;
mod file_outputs;

use dx_path::host::Os;
use std::io::{BufRead, Cursor};
use std::path::PathBuf;

use crate::test_outputs::collect_test_events;
use crate::{BepError, OutputLocations, fixture};

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Output {
    pub(super) attempt: u32,
    pub(super) exec_path: PathBuf,
    pub(super) label: String,
    pub(super) name: String,
    pub(super) run: u32,
    pub(super) shard: u32,
}

pub(super) fn bep(json: &str) -> Cursor<Vec<u8>> {
    fixture::stream(json)
}

pub(super) fn after_undecodable(json: &str) -> Cursor<Vec<u8>> {
    let mut bytes = vec![0x02, 0xff, 0xfe];
    bytes.extend(bep(json).into_inner());
    Cursor::new(bytes)
}

pub(super) fn outputs<R, L>(reader: R, locations: L) -> Result<Vec<Output>, BepError>
where
    R: BufRead,
    L: FnOnce() -> Option<OutputLocations>,
{
    let events = collect_test_events(reader, locations)?;
    assert_eq!(events.problem, None);
    Ok(events
        .results
        .iter()
        .flat_map(|result| {
            result.files.iter().map(|file| Output {
                attempt: result.attempt,
                exec_path: file.exec_path.clone(),
                label: result.label.clone(),
                name: file.name.clone(),
                run: result.run,
                shard: result.shard,
            })
        })
        .collect())
}

pub(super) fn test_result(label: &str, outputs: &[(&str, &str)]) -> String {
    let entries = outputs
        .iter()
        .map(|&(name, uri)| format!(r#"{{"name":{name:?},"uri":{uri:?}}}"#))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{"id":{{"testResult":{{"label":{label:?},"run":1,"shard":1,"attempt":1}}}},"testResult":{{"status":"PASSED","testActionOutput":[{entries}]}}}}"#
    )
}

pub(super) fn out_uri(rel: &str) -> String {
    let root = if Os::host() == Os::Windows {
        "C:/out"
    } else {
        "out"
    };
    format!("file:///{root}/{rel}")
}

pub(super) fn want_path(root: &str, parts: &[&str]) -> PathBuf {
    let mut path = PathBuf::from(root);
    for part in parts {
        path.push(part);
    }
    path
}

pub(super) fn out_path(rel: &str) -> PathBuf {
    let root = if Os::host() == Os::Windows {
        r"C:\out"
    } else {
        "/out"
    };
    want_path(root, &rel.split('/').collect::<Vec<_>>())
}

pub(super) fn test_result_with_identity(
    label: &str,
    run: u32,
    shard: u32,
    attempt: u32,
    outputs: &[(&str, &str)],
) -> String {
    let entries = outputs
        .iter()
        .map(|&(name, uri)| format!(r#"{{"name":{name:?},"uri":{uri:?}}}"#))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{"id":{{"testResult":{{"label":{label:?},"run":{run},"shard":{shard},"attempt":{attempt}}}}},"testResult":{{"status":"PASSED","testActionOutput":[{entries}]}}}}"#
    )
}

pub(super) fn test_summary(label: &str, shard_count: Option<u32>) -> String {
    let count = shard_count
        .map(|count| format!(r#","shardCount":{count}"#))
        .unwrap_or_default();
    format!(
        r#"{{"id":{{"testSummary":{{"label":{label:?}}}}},"testSummary":{{"overallStatus":"PASSED"{count}}}}}"#
    )
}
