use alloc::collections::{BTreeMap, BTreeSet};

use super::envelope::{Envelope, FileOperation};

/// Consensus error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConsensusError {
    /// Content mismatch.
    #[error("envelope content differs: {path}")]
    ContentMismatch {
        /// Path concerned.
        path: String,
    },
    /// Duplicate path.
    #[error("envelope repeats path: {path}")]
    DuplicatePath {
        /// Path concerned.
        path: String,
    },
    /// Path set mismatch.
    #[error("envelope path sets differ")]
    PathSetMismatch {
        /// Only left.
        only_left: Vec<String>,
        /// Only right.
        only_right: Vec<String>,
    },
    /// Version mismatch.
    #[error("envelope versions differ: {left} and {right}")]
    VersionMismatch {
        /// Version on the left side.
        left: u32,
        /// Version on the right side.
        right: u32,
    },
}

fn unique_paths(operations: &[FileOperation]) -> Result<BTreeSet<&str>, ConsensusError> {
    let mut paths = BTreeSet::new();
    for op in operations {
        if !paths.insert(op.path.as_str()) {
            return Err(ConsensusError::DuplicatePath {
                path: op.path.clone(),
            });
        }
    }
    Ok(paths)
}

/// Merge.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn merge(left: &Envelope, right: &Envelope) -> Result<Envelope, ConsensusError> {
    if left.version != right.version {
        return Err(ConsensusError::VersionMismatch {
            left: left.version,
            right: right.version,
        });
    }
    let paths_a = unique_paths(&left.operations)?;
    let paths_b = unique_paths(&right.operations)?;
    if paths_a != paths_b {
        let only_left = paths_a
            .difference(&paths_b)
            .map(ToString::to_string)
            .collect();
        let only_right = paths_b
            .difference(&paths_a)
            .map(ToString::to_string)
            .collect();
        return Err(ConsensusError::PathSetMismatch {
            only_left,
            only_right,
        });
    }
    let by_path_b: BTreeMap<&str, &str> = right
        .operations
        .iter()
        .map(|op| (op.path.as_str(), op.content.as_str()))
        .collect();
    let digest_b: BTreeMap<&str, Option<&str>> = right
        .operations
        .iter()
        .map(|op| (op.path.as_str(), op.original_sha256.as_deref()))
        .collect();
    for op in &left.operations {
        let same_content = by_path_b.get(op.path.as_str()) == Some(&op.content.as_str());
        let same_digest = digest_b.get(op.path.as_str()) == Some(&op.original_sha256.as_deref());
        if !same_content || !same_digest {
            return Err(ConsensusError::ContentMismatch {
                path: op.path.clone(),
            });
        }
    }
    Ok(Envelope {
        operations: left.operations.clone(),
        version: left.version,
    })
}

#[cfg(test)]
mod tests {
    use super::super::envelope::{ENVELOPE_VERSION, FileOperation};
    use super::*;

    fn op(path: &str, content: &str) -> FileOperation {
        FileOperation {
            content: content.to_owned(),
            original_sha256: None,
            path: path.to_owned(),
        }
    }

    fn envelope(ops: Vec<FileOperation>) -> Envelope {
        Envelope {
            operations: ops,
            version: ENVELOPE_VERSION,
        }
    }

    #[test]
    fn identical_envelopes_merge() {
        let left = envelope(vec![op("a.txt", "x\n"), op("b.txt", "y\n")]);
        let right = envelope(vec![op("b.txt", "y\n"), op("a.txt", "x\n")]);
        let merged = merge(&left, &right).expect("agree");
        assert_eq!(merged.operations, left.operations);
    }

    #[test]
    fn content_disagreement_conflicts() {
        let left = envelope(vec![op("a.txt", "x\n")]);
        let right = envelope(vec![op("a.txt", "y\n")]);
        assert_eq!(
            merge(&left, &right),
            Err(ConsensusError::ContentMismatch {
                path: "a.txt".to_owned()
            })
        );
    }

    #[test]
    fn digest_disagreement_conflicts() {
        let mut left = envelope(vec![op("a.txt", "x\n")]);
        let mut right = left.clone();
        left.operations[0].original_sha256 = Some("0".repeat(64));
        right.operations[0].original_sha256 = Some("1".repeat(64));
        assert_eq!(
            merge(&left, &right),
            Err(ConsensusError::ContentMismatch {
                path: "a.txt".to_owned()
            })
        );
    }

    #[test]
    fn path_set_mismatch_reports_both_sides() {
        let left = envelope(vec![op("a.txt", "x\n"), op("c.txt", "z\n")]);
        let right = envelope(vec![op("a.txt", "x\n"), op("b.txt", "y\n")]);
        assert_eq!(
            merge(&left, &right),
            Err(ConsensusError::PathSetMismatch {
                only_left: vec!["c.txt".to_owned()],
                only_right: vec!["b.txt".to_owned()],
            })
        );
    }

    #[test]
    fn duplicate_path_conflicts() {
        let left = envelope(vec![op("a.txt", "y\n")]);
        let right = envelope(vec![op("a.txt", "x\n"), op("a.txt", "y\n")]);
        let duplicate = Err(ConsensusError::DuplicatePath {
            path: "a.txt".to_owned(),
        });
        assert_eq!(merge(&left, &right), duplicate);
        assert_eq!(merge(&right, &left), duplicate);
    }

    #[test]
    fn version_disagreement_conflicts() {
        let left = envelope(vec![op("a.txt", "x\n")]);
        let mut right = left.clone();
        right.version = ENVELOPE_VERSION + 1;
        assert_eq!(
            merge(&left, &right),
            Err(ConsensusError::VersionMismatch {
                left: ENVELOPE_VERSION,
                right: ENVELOPE_VERSION + 1,
            })
        );
    }
}
