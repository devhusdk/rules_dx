use super::records::package_group_digest;
use crate::resolve::graph_cache::GraphCache;
use crate::resolve::{QueryFailure, QueryRunner, ResolveError};
use alloc::collections::BTreeMap;
use dx_path::state::SCOPED_SOURCES;
use dx_process::SettinglessVerb;
use serde_json::Value;
use std::path::Path;

const EXPRESSION: &str = "kind('package group', //...:*)";

#[inline]
pub fn package_group_digests(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<BTreeMap<String, String>, ResolveError> {
    let mut argv = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
    argv.extend(["--output=streamed_jsonproto", "--", EXPRESSION].map(str::to_owned));
    let cache = GraphCache::new(workspace, SCOPED_SOURCES, &argv);
    let cached = cache.read();
    let fresh = cached.is_none();
    let stdout = match cached {
        Some(stdout) => stdout,
        None => ResolveError::run(runner, &argv, workspace, EXPRESSION)?.stdout,
    };
    let malformed = |detail: &str| {
        ResolveError::query(
            EXPRESSION,
            QueryFailure::Output {
                detail: detail.to_owned(),
            },
        )
    };
    let text =
        core::str::from_utf8(&stdout).map_err(|_utf8| malformed("query output is not UTF-8"))?;
    let mut digests = BTreeMap::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let value: Value =
            serde_json::from_str(line).map_err(|_json| malformed("query output is not JSON"))?;
        let group = value
            .get("packageGroup")
            .ok_or_else(|| malformed("query output is not a package group"))?;
        let (name, digest) =
            package_group_digest(group).ok_or_else(|| malformed("package group has no name"))?;
        let _previous = digests.insert(name, digest);
    }
    if fresh {
        cache.write(&stdout);
    }
    Ok(digests)
}
