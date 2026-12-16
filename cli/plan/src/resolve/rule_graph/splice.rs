use super::Record;
use super::records::{compact_records, encode, json_records};
use alloc::collections::BTreeSet;
use std::collections::{HashMap, HashSet};

fn package_of(name: &str) -> Option<&str> {
    name.split_once(':').map(|(package, _)| package)
}

pub(crate) fn record_names(seed: &[u8]) -> Option<Vec<String>> {
    Some(
        compact_records(seed)?
            .into_iter()
            .map(|record| record.name)
            .collect(),
    )
}

pub(crate) fn unresolved(
    seed: &[u8],
    fresh: &str,
    listed: &BTreeSet<String>,
) -> Option<BTreeSet<String>> {
    let seed = compact_records(seed)?;
    let fresh = json_records(fresh)?;
    let in_listed = |label: &str| package_of(label).is_some_and(|package| listed.contains(package));
    let nodes: HashSet<&str> = seed
        .iter()
        .filter(|record| !in_listed(&record.name))
        .chain(&fresh)
        .flat_map(|record| core::iter::once(&record.name).chain(&record.produced))
        .map(String::as_str)
        .collect();
    Some(
        fresh
            .iter()
            .flat_map(|record| &record.inputs)
            .filter(|input| !nodes.contains(&***input) && !in_listed(input))
            .map(|input| input.to_string())
            .collect(),
    )
}

fn is_local(record: &Record) -> bool {
    record.name.starts_with("//")
}

fn reached(records: &[Record], is_root: impl Fn(usize, &Record) -> bool) -> Vec<bool> {
    let mut nodes: HashMap<&str, usize> = HashMap::new();
    for (index, record) in records.iter().enumerate() {
        for node in core::iter::once(&record.name).chain(&record.produced) {
            let _unused = nodes.insert(node.as_str(), index);
        }
    }
    let mut seen = vec![false; records.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (index, record) in records.iter().enumerate() {
        if is_root(index, record)
            && let Some(slot) = seen.get_mut(index)
        {
            *slot = true;
            stack.push(index);
        }
    }
    while let Some(index) = stack.pop() {
        let Some(record) = records.get(index) else {
            continue;
        };
        for input in &record.inputs {
            if let Some(&next) = nodes.get(input.as_ref())
                && let Some(slot) = seen.get_mut(next)
                && !*slot
            {
                *slot = true;
                stack.push(next);
            }
        }
    }
    seen
}

pub(crate) fn splice(seed: &[u8], fresh: &str, stale: &BTreeSet<String>) -> Option<Vec<u8>> {
    let seed = compact_records(seed)?;
    let fresh = json_records(fresh)?;
    let hidden: HashSet<String> = seed
        .iter()
        .zip(reached(&seed, |_, record| is_local(record)))
        .filter(|(_, seen)| !*seen)
        .map(|(record, _)| record.name.clone())
        .collect();
    let known: HashSet<String> = seed.iter().map(|record| record.name.clone()).collect();
    let refreshed: HashSet<&str> = fresh.iter().map(|record| record.name.as_str()).collect();
    let mut merged: Vec<Record> = seed
        .into_iter()
        .filter(|record| {
            !refreshed.contains(record.name.as_str())
                && !package_of(&record.name).is_some_and(|package| stale.contains(package))
        })
        .collect();
    let kept = merged.len();
    merged.extend(fresh);
    let live = reached(&merged, |index, record| {
        is_local(record)
            || hidden.contains(&record.name)
            || index >= kept && !known.contains(record.name.as_str())
    });
    let records: Vec<Record> = merged
        .into_iter()
        .zip(live)
        .filter_map(|(record, seen)| seen.then_some(record))
        .collect();
    Some(encode(&records))
}
