use alloc::collections::{BTreeMap, BTreeSet};
use core::mem;
use dx_exec_core::common::{
    FileChange, REASON_CONFLICTING_CANDIDATES, REASON_CONFLICTING_DIGESTS, SourceRead,
    apply_to_bytes, read_verified,
};
use dx_output::{DiagnosticEvent, Snapshot};
use std::path::Path;

pub(crate) struct Producer {
    pub changes: Vec<FileChange>,
    pub digests: Vec<(String, [u8; 32])>,
    pub formatted: BTreeSet<(String, String)>,
    pub found: Vec<DiagnosticEvent>,
    pub label: String,
    pub originals: Vec<(String, [u8; 32])>,
    pub terminal: Vec<DiagnosticEvent>,
    pub tools: Vec<String>,
}

pub(crate) struct Conflict {
    pub path: String,
    pub producers: Vec<String>,
    pub reason: &'static str,
}

pub(crate) struct Reconciled {
    pub changes: Vec<FileChange>,
    pub conflicts: Vec<Conflict>,
    pub deferred: BTreeSet<String>,
    pub digests: BTreeMap<String, [u8; 32]>,
    pub terminal: Vec<DiagnosticEvent>,
}

struct Composed {
    change: FileChange,
    digest: [u8; 32],
}

fn identity(producer: &Producer) -> String {
    let mut tools: Vec<&str> = producer.tools.iter().map(String::as_str).collect();
    tools.sort_unstable();
    tools.dedup();
    format!("{} [{}]", producer.label, tools.join(", "))
}

fn candidate_key(source: &SourceRead, change: &FileChange) -> Result<Option<Vec<u8>>, ()> {
    match source {
        SourceRead::Bytes(original) => Ok(apply_to_bytes(original, &change.edits)),
        SourceRead::Unreadable | SourceRead::Stale => Err(()),
    }
}

fn candidates_agree(workspace: &Path, path: &str, changes: &[(usize, &FileChange)]) -> bool {
    let Some(&(_, first)) = changes.first() else {
        return true;
    };
    let source = read_verified(&workspace.join(path), &first.original_digest);
    let first_key = candidate_key(&source, first);
    changes.iter().all(|(_, change)| match &first_key {
        Ok(Some(bytes)) => {
            matches!(candidate_key(&source, change), Ok(Some(other)) if &other == bytes)
        }
        _ => change.edits == first.edits,
    })
}

type Edits = Vec<(u64, u64, String)>;

fn union(original: &[u8], mut edits: Edits) -> Option<(Edits, Vec<u8>)> {
    edits.sort();
    edits.dedup();
    let insertion_touches_edit = edits.windows(2).any(|pair| {
        matches!(pair, [first, second] if first.1 == second.0 && (first.0 == first.1 || second.0 == second.1))
    });
    if insertion_touches_edit {
        return None;
    }
    let candidate = apply_to_bytes(original, &edits)?;
    Some((edits, candidate))
}

fn compose(workspace: &Path, path: &str, changes: &[(usize, &FileChange)]) -> Option<Composed> {
    let first = changes.first()?.1;
    let SourceRead::Bytes(original) = read_verified(&workspace.join(path), &first.original_digest)
    else {
        return None;
    };
    let (edits, candidate) = union(
        &original,
        changes
            .iter()
            .flat_map(|(_, change)| change.edits.iter().cloned())
            .collect(),
    )
    .or_else(|| {
        let text = str::from_utf8(&original).ok()?;
        let mut by_line = Vec::new();
        for (_, change) in changes {
            let candidate = String::from_utf8(apply_to_bytes(&original, &change.edits)?).ok()?;
            by_line.extend(dx_diff::line_edits(text, &candidate));
        }
        union(&original, by_line)
    })?;
    Some(Composed {
        change: FileChange {
            path: path.to_owned(),
            original_digest: first.original_digest,
            edits,
        },
        digest: dx_digest::blake3(&candidate),
    })
}

fn compose_disagreeing(
    workspace: &Path,
    path: &str,
    changes: &[(usize, &FileChange)],
) -> Option<Composed> {
    let (&(_, head), rest) = changes.split_first()?;
    let same_original = changes
        .iter()
        .all(|(_, change)| change.original_digest == head.original_digest);
    let disagree = rest.iter().any(|(_, change)| change.edits != head.edits);
    if same_original && disagree {
        compose(workspace, path, changes)
    } else {
        None
    }
}

fn formatters_disagree(producers: &[Producer], path: &str, digests: &[(usize, [u8; 32])]) -> bool {
    let mut answers: BTreeMap<Vec<&str>, [u8; 32]> = BTreeMap::new();
    digests.iter().any(|(index, digest)| {
        let tools: Vec<&str> = producers
            .get(*index)
            .into_iter()
            .flat_map(|producer| &producer.formatted)
            .filter(|(_, formatted)| formatted == path)
            .map(|(tool, _)| tool.as_str())
            .collect();
        !tools.is_empty() && answers.entry(tools).or_insert(*digest) != digest
    })
}

type Found<'a> = BTreeSet<(&'a str, Option<&'a str>, Option<(u64, u64)>, &'a str)>;

fn found_in<'a>(producer: &'a Producer, path: &str) -> Found<'a> {
    producer
        .found
        .iter()
        .filter(|finding| finding.path.as_deref() == Some(path))
        .map(|finding| {
            (
                finding.tool.as_str(),
                finding.rule.as_deref(),
                finding.range,
                finding.message.as_str(),
            )
        })
        .collect()
}

fn widest_of_one_tool<'a>(
    producers: &[Producer],
    path: &str,
    changes: &[(usize, &'a FileChange)],
    digests: &[(usize, [u8; 32])],
) -> Option<(&'a FileChange, [u8; 32])> {
    let held: Vec<(&Producer, [u8; 32])> = digests
        .iter()
        .map(|(index, digest)| Some((producers.get(*index)?, *digest)))
        .collect::<Option<_>>()?;
    let (first, _) = held.first()?;
    let one_tool = held.iter().all(|(producer, _)| {
        producer.tools == first.tools && producer.formatted.iter().all(|(_, file)| file != path)
    });
    changes
        .iter()
        .filter(|_| one_tool)
        .find_map(|&(index, change)| {
            let found = found_in(producers.get(index)?, path);
            let &(_, digest) = digests.iter().find(|(holder, _)| *holder == index)?;
            let mut narrower = held
                .iter()
                .filter(|(_, other)| *other != digest)
                .map(|(producer, _)| found_in(producer, path))
                .peekable();
            (narrower.peek().is_some()
                && narrower.all(|other| found.is_superset(&other) && found.len() > other.len()))
            .then_some((change, digest))
        })
}

fn defer(producers: &mut [Producer], path: &str, applied: [u8; 32], digests: &[(usize, [u8; 32])]) {
    for (index, held) in digests {
        if *held != applied
            && let Some(producer) = producers.get_mut(*index)
        {
            producer
                .terminal
                .retain(|finding| finding.path.as_deref() != Some(path));
        }
    }
}

fn retag_terminals(
    producers: &mut [Producer],
    retag: &BTreeSet<(usize, String)>,
    out: &mut Reconciled,
) {
    for (index, producer) in producers.iter_mut().enumerate() {
        for mut finding in mem::take(&mut producer.terminal) {
            if let Some(path) = &finding.path
                && retag.contains(&(index, path.clone()))
            {
                finding.snapshot = Snapshot::Initial;
            }
            out.terminal.push(finding);
        }
    }
}

pub(crate) fn reconcile(workspace: &Path, mut producers: Vec<Producer>) -> Reconciled {
    let mut changes: BTreeMap<String, Vec<(usize, &FileChange)>> = BTreeMap::new();
    let mut digests: BTreeMap<String, Vec<(usize, [u8; 32])>> = BTreeMap::new();
    for (index, producer) in producers.iter().enumerate() {
        for change in &producer.changes {
            changes
                .entry(change.path.clone())
                .or_default()
                .push((index, change));
        }
        for (path, digest) in &producer.digests {
            digests
                .entry(path.clone())
                .or_default()
                .push((index, *digest));
        }
    }
    let paths: BTreeSet<String> = changes.keys().chain(digests.keys()).cloned().collect();
    let held_originals: Vec<BTreeSet<(&str, [u8; 32])>> = producers
        .iter()
        .map(|producer| {
            producer
                .originals
                .iter()
                .map(|(path, digest)| (path.as_str(), *digest))
                .collect()
        })
        .collect();
    let mut out = Reconciled {
        changes: Vec::new(),
        digests: BTreeMap::new(),
        conflicts: Vec::new(),
        deferred: BTreeSet::new(),
        terminal: Vec::new(),
    };
    let mut held_back: Vec<(String, [u8; 32])> = Vec::new();
    let mut retag: BTreeSet<(usize, String)> = BTreeSet::new();
    for path in paths {
        let path_changes = changes.get(&path).map_or(&[][..], Vec::as_slice);
        let path_digests = digests.get(&path).map_or(&[][..], Vec::as_slice);
        let originals: BTreeSet<[u8; 32]> = path_changes
            .iter()
            .map(|(_, change)| change.original_digest)
            .collect();
        let editors: BTreeSet<usize> = path_changes.iter().map(|(index, _)| *index).collect();
        let observer = |index: usize, digest: &[u8; 32]| {
            !path_changes.is_empty()
                && !editors.contains(&index)
                && originals.contains(digest)
                && held_originals
                    .get(index)
                    .is_some_and(|held| held.contains(&(path.as_str(), *digest)))
        };
        let observers: BTreeSet<usize> = path_digests
            .iter()
            .filter(|(index, digest)| observer(*index, digest))
            .map(|(index, _)| *index)
            .collect();
        let composed = compose_disagreeing(workspace, &path, path_changes);
        let mut terminals: BTreeSet<[u8; 32]> = path_digests
            .iter()
            .filter(|(index, _)| !observers.contains(index))
            .filter(|(index, _)| composed.is_none() || !editors.contains(index))
            .map(|(_, dir)| *dir)
            .chain(composed.as_ref().map(|merged| merged.digest))
            .collect();
        if terminals.is_empty() {
            terminals = path_digests.iter().map(|(_, dir)| *dir).collect();
        }
        let reason = if originals.len() > 1 || terminals.len() > 1 {
            Some(REASON_CONFLICTING_DIGESTS)
        } else if formatters_disagree(&producers, &path, path_digests)
            || (composed.is_none()
                && !path_changes.is_empty()
                && !candidates_agree(workspace, &path, path_changes))
        {
            Some(REASON_CONFLICTING_CANDIDATES)
        } else {
            None
        };
        if let Some(reason) = reason {
            let editing: Vec<(usize, [u8; 32])> = path_digests
                .iter()
                .filter(|(index, _)| !observers.contains(index))
                .copied()
                .collect();
            if originals.len() == 1
                && editing.iter().all(|(index, _)| editors.contains(index))
                && let Some((change, digest)) =
                    widest_of_one_tool(&producers, &path, path_changes, &editing)
            {
                out.changes.push(change.clone());
                let _unused3 = out.digests.insert(path.clone(), digest);
                held_back.push((path, digest));
                continue;
            }
            let involved: BTreeSet<usize> = path_changes
                .iter()
                .map(|(index, _)| *index)
                .chain(path_digests.iter().map(|(index, _)| *index))
                .collect();
            let names: BTreeSet<String> = involved
                .into_iter()
                .filter_map(|index| producers.get(index))
                .map(identity)
                .collect();
            out.conflicts.push(Conflict {
                path,
                reason,
                producers: names.into_iter().collect(),
            });
            continue;
        }
        if let Some(merged) = composed {
            out.changes.push(merged.change);
        } else if let Some(chosen) = path_changes
            .iter()
            .map(|(_, change)| *change)
            .min_by(|left_value, second| left_value.edits.cmp(&second.edits))
        {
            out.changes.push(chosen.clone());
        }
        if let Some(digest) = terminals.into_iter().next() {
            for (index, held) in path_digests {
                if observers.contains(index) && *held != digest {
                    let _unused1 = retag.insert((*index, path.clone()));
                }
            }
            let _unused2 = out.digests.insert(path, digest);
        }
    }
    for (path, applied) in held_back {
        let digests = digests.get(&path).map_or(&[][..], Vec::as_slice);
        defer(&mut producers, &path, applied, digests);
        let _unused4 = out.deferred.insert(path);
    }
    retag_terminals(&mut producers, &retag, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::TempDir;

    const ORIGINAL: [u8; 32] = [1; 32];
    const FIXED: [u8; 32] = [2; 32];

    fn change() -> FileChange {
        FileChange {
            path: "a.py".to_owned(),
            original_digest: ORIGINAL,
            edits: vec![(0, 1, "x".to_owned())],
        }
    }

    fn finding(snapshot: Snapshot) -> DiagnosticEvent {
        DiagnosticEvent {
            path: Some("a.py".to_owned()),
            snapshot,
            ..DiagnosticEvent::new(dx_output::Severity::Warning, "t".to_owned(), "m".to_owned())
        }
    }

    fn editor() -> Producer {
        Producer {
            label: "//core".to_owned(),
            tools: vec!["ruff".to_owned()],
            changes: vec![change()],
            digests: vec![("a.py".to_owned(), FIXED)],
            formatted: BTreeSet::new(),
            found: Vec::new(),
            originals: vec![("a.py".to_owned(), ORIGINAL)],
            terminal: vec![finding(Snapshot::Terminal)],
        }
    }

    fn observer(original: [u8; 32], terminal: [u8; 32]) -> Producer {
        Producer {
            label: "//py".to_owned(),
            tools: vec!["pydoclint".to_owned()],
            changes: vec![],
            digests: vec![("a.py".to_owned(), terminal)],
            formatted: BTreeSet::new(),
            found: Vec::new(),
            originals: vec![("a.py".to_owned(), original)],
            terminal: vec![finding(Snapshot::Terminal)],
        }
    }

    #[test]
    fn observer_does_not_conflict_in_either_order() {
        for editor_first in [true, false] {
            let mut producers = vec![editor(), observer(ORIGINAL, ORIGINAL)];
            if !editor_first {
                producers.reverse();
            }
            let out = reconcile(Path::new("."), producers);
            assert!(out.conflicts.is_empty());
            assert_eq!(out.changes.len(), 1);
            assert_eq!(out.digests["a.py"], FIXED);
            let initial = out
                .terminal
                .iter()
                .filter(|file| file.snapshot == Snapshot::Initial)
                .count();
            assert_eq!((initial, out.terminal.len()), (1, 2));
        }
    }

    #[test]
    fn stale_observer_conflicts() {
        let out = reconcile(Path::new("."), vec![editor(), observer([9; 32], [9; 32])]);
        assert_eq!(out.conflicts.len(), 1);
        assert_eq!(out.conflicts[0].reason, REASON_CONFLICTING_DIGESTS);
    }

    #[test]
    fn producer_without_original_conflicts() {
        let mut other = observer(ORIGINAL, ORIGINAL);
        other.originals.clear();
        let out = reconcile(Path::new("."), vec![editor(), other]);
        assert_eq!(out.conflicts.len(), 1);
    }

    #[test]
    fn two_observers_and_one_editor() {
        let producers = vec![
            observer(ORIGINAL, ORIGINAL),
            editor(),
            observer(ORIGINAL, ORIGINAL),
        ];
        let out = reconcile(Path::new("."), producers);
        assert!(out.conflicts.is_empty());
        assert_eq!(out.digests["a.py"], FIXED);
    }

    #[test]
    fn editors_with_different_terminals_conflict() {
        let mut other = editor();
        other.digests = vec![("a.py".to_owned(), [3; 32])];
        let out = reconcile(Path::new("."), vec![editor(), other]);
        assert_eq!(out.conflicts.len(), 1);
    }

    fn workspace_with(content: &str) -> TempDir {
        let dir = dx_test_scratch::tempdir("dx-reconcile-");
        std::fs::write(dir.path().join("a.py"), content).expect("write");
        dir
    }

    fn editor_of(source: &str, edits: Vec<(u64, u64, String)>, tool: &str) -> Producer {
        let original = dx_digest::blake3(source.as_bytes());
        let fixed = apply_to_bytes(source.as_bytes(), &edits).expect("edits apply");
        Producer {
            label: format!("//{tool}"),
            tools: vec![tool.to_owned()],
            changes: vec![FileChange {
                path: "a.py".to_owned(),
                original_digest: original,
                edits,
            }],
            digests: vec![("a.py".to_owned(), dx_digest::blake3(&fixed))],
            formatted: BTreeSet::new(),
            found: Vec::new(),
            originals: vec![("a.py".to_owned(), original)],
            terminal: vec![finding(Snapshot::Terminal)],
        }
    }

    #[test]
    fn editors_with_disjoint_edits_on_one_file_compose_in_either_order() {
        let source = "aa bb cc\n";
        let expected = dx_digest::blake3(b"AA bb CC\n");
        for first_is_scalafix in [true, false] {
            let scalafix = editor_of(source, vec![(0, 2, "AA".to_owned())], "scalafix");
            let typos = editor_of(source, vec![(6, 8, "CC".to_owned())], "typos");
            let producers = if first_is_scalafix {
                vec![scalafix, typos]
            } else {
                vec![typos, scalafix]
            };
            let dir = workspace_with(source);
            let out = reconcile(dir.path(), producers);
            assert!(out.conflicts.is_empty(), "{}", out.conflicts[0].reason);
            assert_eq!(out.changes.len(), 1);
            let composed = apply_to_bytes(source.as_bytes(), &out.changes[0].edits);
            assert_eq!(composed.as_deref(), Some(&b"AA bb CC\n"[..]));
            assert_eq!(out.digests["a.py"], expected);
        }
    }

    fn rewrite_of(source: &str, fixed: &str, tool: &str) -> Producer {
        editor_of(
            source,
            vec![(0, source.len() as u64, fixed.to_owned())],
            tool,
        )
    }

    #[test]
    fn whole_file_fixes_of_two_targets_join_unless_they_change_a_line_differently() {
        let source = "one\ntwo\nthree\nfour\n";
        for (left, right, joined) in [
            (
                "ONE\ntwo\nthree\nfour\n",
                "one\ntwo\nthree\nFOUR\n",
                Some("ONE\ntwo\nthree\nFOUR\n"),
            ),
            (
                "ONE\nTWO\nthree\nfour\n",
                "ONE\ntwo\nthree\nFOUR\n",
                Some("ONE\nTWO\nthree\nFOUR\n"),
            ),
            (
                "two\nthree\nfour\n",
                "one\ntwo\nthree\nnew\nfour\n",
                Some("two\nthree\nnew\nfour\n"),
            ),
            ("ONE\ntwo\nthree\nFOUR\n", "Uno\ntwo\nthree\nFOUR\n", None),
            (
                "one\nleft\ntwo\nthree\nfour\n",
                "one\nright\ntwo\nthree\nfour\n",
                None,
            ),
            (
                "one\nnew\ntwo\nthree\nfour\n",
                "one\nnew\nTWO\nthree\nfour\n",
                None,
            ),
            (
                "one\ntwo\nnew\nthree\nfour\n",
                "one\nTWO\nnew\nthree\nfour\n",
                None,
            ),
        ] {
            for swap in [false, true] {
                let mut producers = vec![
                    rewrite_of(source, left, "bin"),
                    rewrite_of(source, right, "test"),
                ];
                if swap {
                    producers.reverse();
                }
                let dir = workspace_with(source);
                let out = reconcile(dir.path(), producers);
                let applied = out
                    .changes
                    .first()
                    .and_then(|change| apply_to_bytes(source.as_bytes(), &change.edits));
                assert_eq!(
                    applied.as_deref(),
                    joined.map(str::as_bytes),
                    "{left:?} {right:?}"
                );
                assert_eq!(out.conflicts.len(), usize::from(joined.is_none()));
            }
        }
    }

    #[test]
    fn editors_with_overlapping_edits_on_one_file_conflict() {
        let source = "aa bb cc\n";
        let first = editor_of(source, vec![(0, 4, "X".to_owned())], "scalafix");
        let second = editor_of(source, vec![(2, 6, "Y".to_owned())], "typos");
        let dir = workspace_with(source);
        let out = reconcile(dir.path(), vec![first, second]);
        assert_eq!(out.conflicts.len(), 1);
        assert!(out.changes.is_empty());
    }

    #[test]
    fn of_two_targets_of_one_tool_the_one_that_found_more_applies_its_fix_first() {
        let source = "one\ntwo\n";
        for (extra, deferred) in [(true, true), (false, false)] {
            for swap in [false, true] {
                let narrow = rewrite_of(source, "ONE\ntwo\n", "clippy");
                let mut wide = rewrite_of(source, "Uno\ntwo\n", "clippy");
                if extra {
                    wide.found.push(finding(Snapshot::Initial));
                }
                let mut producers = vec![narrow, wide];
                if swap {
                    producers.reverse();
                }
                let dir = workspace_with(source);
                let out = reconcile(dir.path(), producers);
                assert_eq!(out.conflicts.is_empty(), deferred);
                assert_eq!(out.deferred.contains("a.py"), deferred);
                if deferred {
                    let applied = out
                        .changes
                        .iter()
                        .find_map(|change| apply_to_bytes(source.as_bytes(), &change.edits));
                    assert_eq!(applied.as_deref(), Some(&b"Uno\ntwo\n"[..]));
                    assert_eq!(
                        out.digests.get("a.py").copied(),
                        Some(dx_digest::blake3(b"Uno\ntwo\n"))
                    );
                    assert_eq!(out.terminal.len(), 1);
                }
            }
        }
    }

    fn formatted(producer: Producer, tools: &[&str]) -> Producer {
        Producer {
            formatted: tools
                .iter()
                .map(|&tool| (tool.to_owned(), "a.py".to_owned()))
                .collect(),
            ..producer
        }
    }

    #[test]
    fn a_formatter_that_finds_a_file_clean_conflicts_with_one_that_changes_it() {
        for editor_first in [true, false] {
            let mut producers = vec![
                formatted(editor(), &["scalafmt"]),
                formatted(observer(ORIGINAL, ORIGINAL), &["scalafmt"]),
            ];
            if !editor_first {
                producers.reverse();
            }
            let out = reconcile(Path::new("."), producers);
            assert!(out.changes.is_empty());
            assert_eq!(out.conflicts[0].reason, REASON_CONFLICTING_CANDIDATES);
            assert_eq!(out.conflicts[0].producers.len(), 2);
        }
    }

    #[test]
    fn two_answers_of_one_formatter_are_never_merged() {
        let source = "aa bb cc\n";
        let dir = workspace_with(source);
        let producers = [(0, 2, "AA"), (6, 8, "CC")].map(|(start, end, text)| {
            formatted(
                editor_of(source, vec![(start, end, text.to_owned())], "scalafmt"),
                &["scalafmt"],
            )
        });
        let out = reconcile(dir.path(), producers.into());
        assert!(out.changes.is_empty());
        assert_eq!(out.conflicts[0].reason, REASON_CONFLICTING_CANDIDATES);
    }

    #[test]
    fn formatters_that_agree_or_are_not_the_same_do_not_conflict() {
        let source = "aa bb cc\n";
        let dir = workspace_with(source);
        let digest = dx_digest::blake3(source.as_bytes());
        let edit = || editor_of(source, vec![(0, 2, "AA".to_owned())], "scalafmt");
        for other in [
            formatted(edit(), &["scalafmt"]),
            formatted(observer(digest, digest), &["other"]),
            observer(digest, digest),
        ] {
            let out = reconcile(dir.path(), vec![formatted(edit(), &["scalafmt"]), other]);
            assert!(out.conflicts.is_empty(), "{}", out.conflicts[0].reason);
            assert_eq!(out.changes.len(), 1);
        }
    }
}
