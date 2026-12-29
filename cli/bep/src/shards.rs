use alloc::collections::{BTreeMap, BTreeSet};
use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::{BepError, TargetOutput};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidShard<E> {
    pub error: E,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BindError<'entry, T> {
    Ambiguous {
        artifacts: Vec<String>,
        entry: &'entry T,
    },
    Missing {
        entry: &'entry T,
    },
    Unreported {
        path: String,
    },
}

fn is_shard_artifact(path: &Path, suffix: &str) -> bool {
    path.as_os_str()
        .as_encoded_bytes()
        .ends_with(suffix.as_bytes())
}

#[inline]
pub fn decode_shards<S, E, F>(
    outputs: &[TargetOutput],
    suffix: &str,
    decode: F,
) -> Result<Vec<S>, InvalidShard<E>>
where
    F: Fn(&[u8]) -> Result<S, E>,
{
    outputs
        .iter()
        .flat_map(|output| &output.artifacts)
        .filter(|artifact| is_shard_artifact(&artifact.exec_path, suffix))
        .map(|artifact| {
            decode(&artifact.bytes).map_err(|error| InvalidShard {
                error,
                path: artifact.exec_path.display().to_string(),
            })
        })
        .collect()
}

#[inline]
pub fn non_shard_artifact_paths(
    outputs: &[TargetOutput],
    suffix: &str,
) -> Result<Vec<String>, BepError> {
    let mut paths = Vec::new();
    let mut seen = BTreeSet::new();
    for output in outputs {
        for artifact in &output.artifacts {
            if !is_shard_artifact(&artifact.exec_path, suffix) {
                let path =
                    artifact
                        .exec_path
                        .to_str()
                        .ok_or_else(|| BepError::NonUtf8ArtifactPath {
                            path: artifact.exec_path.display().to_string(),
                        })?;
                if seen.insert(path) {
                    paths.push(dx_path::posix_str(path));
                }
            }
        }
    }
    Ok(paths)
}

#[must_use]
#[inline]
pub fn below_output_root(path: &str) -> &str {
    path.rsplit_once("bazel-out/")
        .and_then(|(_, rest)| rest.split_once('/'))
        .and_then(|(_, rest)| rest.split_once('/'))
        .map_or(path, |(_, rest)| rest)
}

#[inline]
pub fn bind_artifacts<'entry, 'path, T, F>(
    entries: &'entry [T],
    exec_path: F,
    artifacts: &'path [String],
) -> Result<Vec<&'path str>, BindError<'entry, T>>
where
    F: Fn(&T) -> &str,
{
    let mut by_suffix: HashMap<&str, Vec<&'path str>> = HashMap::new();
    for path in artifacts {
        let mut rest = path.as_str();
        loop {
            by_suffix.entry(rest).or_default().push(path.as_str());
            match rest.split_once('/') {
                Some((_, tail)) => rest = tail,
                None => break,
            }
        }
    }
    let mut resolved: Vec<&'path str> = Vec::with_capacity(entries.len());
    for entry in entries {
        let matches = by_suffix
            .get(exec_path(entry))
            .map_or(&[][..], Vec::as_slice);
        match *matches {
            [] => return Err(BindError::Missing { entry }),
            [only] => resolved.push(only),
            _ => {
                let mut exact = matches
                    .iter()
                    .filter(|path| below_output_root(path) == exec_path(entry));
                if let (Some(only), None) = (exact.next(), exact.next()) {
                    resolved.push(only);
                    continue;
                }
                return Err(BindError::Ambiguous {
                    artifacts: matches.iter().map(|path| (*path).to_owned()).collect(),
                    entry,
                });
            }
        }
    }
    let claimed: HashSet<&str> = resolved.iter().copied().collect();
    if let Some(path) = artifacts
        .iter()
        .find(|path| !claimed.contains(path.as_str()))
    {
        return Err(BindError::Unreported { path: path.clone() });
    }
    Ok(resolved)
}

#[must_use]
#[inline]
pub fn claim_conflicts<'src, C, I>(subject: &str, claims: I) -> Option<String>
where
    C: Ord,
    I: IntoIterator<Item = (&'src str, &'src str, C)>,
{
    let mut by_key: BTreeMap<&str, BTreeSet<(&str, C)>> = BTreeMap::new();
    for (key, producer, detail) in claims {
        let _new = by_key.entry(key).or_default().insert((producer, detail));
    }
    let conflicts: Vec<String> = by_key
        .iter()
        .filter(|claim| claim.1.len() > 1)
        .map(|(key, claimants)| {
            let producers: Vec<&str> = claimants.iter().map(|claimant| claimant.0).collect();
            format!("{subject} '{key}' claimed by {}", producers.join(", "))
        })
        .collect();
    (!conflicts.is_empty()).then(|| conflicts.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn bind<'entry, 'path>(
        entries: &'entry [&'static str],
        artifacts: &'path [String],
    ) -> Result<Vec<&'path str>, BindError<'entry, &'static str>> {
        bind_artifacts(entries, |entry| *entry, artifacts)
    }

    #[test]
    fn shard_files_are_told_apart_by_their_whole_suffix() {
        assert!(is_shard_artifact(Path::new("/out/a.dxenv.pb"), ".dxenv.pb"));
        assert!(!is_shard_artifact(Path::new("/out/a.pb"), ".dxenv.pb"));
        assert!(!is_shard_artifact(
            Path::new("/out/a.dxenv.pb.txt"),
            ".dxenv.pb"
        ));
    }

    #[test]
    fn an_exec_path_binds_only_at_a_component_boundary() {
        let whole = paths(&["bin/rustc"]);
        assert_eq!(bind(&["bin/rustc"], &whole), Ok(vec!["bin/rustc"]));
        let nested = paths(&["/bazel-out/bin/rustc"]);
        assert_eq!(
            bind(&["bin/rustc"], &nested),
            Ok(vec!["/bazel-out/bin/rustc"])
        );
        assert_eq!(bind(&["rustc"], &nested), Ok(vec!["/bazel-out/bin/rustc"]));
        let other = paths(&["bazel-out/xbin/rustc"]);
        assert_eq!(
            bind(&["bin/rustc"], &other),
            Err(BindError::Missing {
                entry: &"bin/rustc"
            })
        );
    }

    #[test]
    fn binding_reports_ambiguous_and_unreported_artifacts() {
        let two = paths(&["a/rustc", "b/rustc"]);
        assert_eq!(
            bind(&["rustc"], &two),
            Err(BindError::Ambiguous {
                artifacts: two.clone(),
                entry: &"rustc",
            })
        );
        assert_eq!(
            bind(&["a/rustc"], &two),
            Err(BindError::Unreported {
                path: "b/rustc".to_owned()
            })
        );
    }

    #[test]
    fn a_path_below_the_output_root_wins_over_a_longer_one() {
        let both = paths(&[
            "/r/bazel-out/k8/bin/proto/a.rs",
            "/r/bazel-out/k8/bin/x/proto/a.rs",
        ]);
        assert_eq!(
            bind(&["proto/a.rs", "x/proto/a.rs"], &both),
            Ok(vec![both[0].as_str(), both[1].as_str()])
        );
    }

    #[test]
    fn entries_may_share_one_artifact() {
        let shared = paths(&["out/rustc"]);
        assert_eq!(
            bind(&["rustc", "out/rustc"], &shared),
            Ok(vec!["out/rustc", "out/rustc"])
        );
    }

    #[test]
    fn conflicts_list_each_distinct_claim_on_a_key() {
        assert_eq!(
            claim_conflicts("key", [("k", "//a:a", 1), ("k", "//a:a", 1)]),
            None
        );
        assert_eq!(
            claim_conflicts(
                "key",
                [
                    ("z", "//b:b", 1),
                    ("k", "//b:b", 1),
                    ("k", "//a:a", 1),
                    ("k", "//a:a", 2),
                    ("z", "//a:a", 1),
                    ("one", "//a:a", 1),
                ]
            )
            .as_deref(),
            Some("key 'k' claimed by //a:a, //a:a, //b:b; key 'z' claimed by //a:a, //b:b")
        );
    }
}
