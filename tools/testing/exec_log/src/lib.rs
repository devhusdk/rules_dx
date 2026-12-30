extern crate alloc;

mod wire;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use core::cmp::Reverse;
use prost::Message as _;
use ruzstd::decoding::StreamingDecoder;
use std::collections::{HashMap, HashSet};
use std::io::Read as _;

const INPUT_LINES: usize = 20;

const ORIGIN_LINES: usize = 5;

#[derive(Debug)]
enum Node {
    Directory {
        path: String,
        files: Vec<(String, String)>,
    },
    File {
        path: String,
        hash: String,
    },
    Runfiles {
        path: String,
        set: u64,
        repo_mapping: Option<String>,
    },
    Set {
        direct: Vec<u64>,
        transitive: Vec<u64>,
    },
    Symlink {
        path: String,
        target: String,
    },
}

#[derive(Clone)]
enum Why {
    ArgsOrEnv,
    Inputs(Rc<[String]>),
    NotInFirst,
    SameInputs,
}

#[derive(Debug, Default)]
pub struct ExecLog {
    nodes: BTreeMap<u64, Node>,
    spawns: Vec<Spawn>,
}

#[derive(Debug, Default)]
pub struct Spawn {
    args: Vec<String>,
    cache_hit: bool,
    digest: String,
    env: BTreeMap<String, String>,
    input_set: u64,
    label: String,
    mnemonic: String,
    outputs: Vec<u64>,
    remote_cacheable: bool,
    runner: String,
    tool_set: u64,
    total_millis: u64,
}

struct Tracer<'a> {
    earlier: BTreeMap<String, &'a Spawn>,
    first: &'a ExecLog,
    memo: HashMap<usize, Why>,
    producers: BTreeMap<String, usize>,
    second: &'a ExecLog,
}

impl Node {
    fn files(&self) -> Vec<(String, String)> {
        match *self {
            Self::File { ref path, ref hash } => vec![(path.clone(), hash.clone())],
            Self::Directory {
                ref files,
                ref path,
            } if files.is_empty() => {
                vec![(path.clone(), String::new())]
            }
            Self::Directory {
                ref files,
                ref path,
            } => files
                .iter()
                .map(|entry| (child_path(path, &entry.0), entry.1.clone()))
                .collect(),
            Self::Symlink {
                ref path,
                ref target,
            } => {
                vec![(path.clone(), format!("-> {target}"))]
            }
            Self::Set { .. } | Self::Runfiles { .. } => Vec::new(),
        }
    }

    fn output(&self) -> Option<(&str, String)> {
        match *self {
            Self::File { ref path, ref hash } => Some((path.as_str(), hash.clone())),
            Self::Directory {
                ref files,
                ref path,
            } => {
                let mut hashes: Vec<&str> = files.iter().map(|entry| entry.1.as_str()).collect();
                hashes.sort_unstable();
                Some((path.as_str(), hashes.join(" ")))
            }
            Self::Symlink {
                ref path,
                ref target,
            } => Some((path.as_str(), target.clone())),
            Self::Set { .. } | Self::Runfiles { .. } => None,
        }
    }
}

impl ExecLog {
    #[inline]
    pub fn inputs(&self, spawn: &Spawn) -> Result<BTreeMap<String, String>, String> {
        let mut found = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let mut pending: Vec<u64> = [spawn.input_set, spawn.tool_set]
            .into_iter()
            .filter(|id| *id != 0)
            .collect();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            match self.nodes.get(&id) {
                Some(Node::Set { direct, transitive }) => {
                    pending.extend(direct.iter().chain(transitive));
                }
                Some(
                    node @ &(Node::File { .. } | Node::Directory { .. } | Node::Symlink { .. }),
                ) => found.extend(node.files()),
                Some(&Node::Runfiles {
                    ref path,
                    set,
                    ref repo_mapping,
                }) => {
                    pending.push(set);
                    if let Some(hash) = repo_mapping.as_ref() {
                        let _unused = found.insert(format!("{path}/_repo_mapping"), hash.clone());
                    }
                }
                None => return Err(format!("spawn input {id} has no entry")),
            }
        }
        Ok(found)
    }

    #[must_use]
    #[inline]
    pub fn key(&self, spawn: &Spawn) -> String {
        let path = spawn
            .outputs
            .first()
            .and_then(|id| self.nodes.get(id))
            .and_then(Node::output)
            .map_or("", |(path, _)| path);
        format!("{} {} {path}", spawn.label, spawn.mnemonic)
    }

    fn action(&self, spawn: &Spawn) -> String {
        spawn
            .outputs
            .first()
            .and_then(|id| self.nodes.get(id))
            .and_then(Node::output)
            .map_or_else(
                || self.key(spawn),
                |(path, _)| format!("{} {path}", spawn.mnemonic),
            )
    }

    #[inline]
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let mut decoder = StreamingDecoder::new(bytes).map_err(|err| err.to_string())?;
        let mut raw = Vec::new();
        let _unused = decoder
            .read_to_end(&mut raw)
            .map_err(|err| err.to_string())?;

        let mut log = Self::default();
        let mut rest = raw.as_slice();
        while !rest.is_empty() {
            let entry =
                wire::Entry::decode_length_delimited(&mut rest).map_err(|err| err.to_string())?;
            let node = match entry.kind {
                Some(wire::Kind::Directory(found)) => directory(found),
                Some(wire::Kind::File(found)) => {
                    let (path, hash) = file(found);
                    Node::File { path, hash }
                }
                Some(wire::Kind::InputSet(wire::InputSet { direct, transitive })) => {
                    Node::Set { direct, transitive }
                }
                Some(wire::Kind::Runfiles(found)) => runfiles(found),
                Some(wire::Kind::Spawn(found)) => {
                    log.spawns.push(spawn(found));
                    continue;
                }
                Some(wire::Kind::Symlink(wire::Symlink { path, target })) => {
                    Node::Symlink { path, target }
                }
                None => continue,
            };
            let _replaced = log.nodes.insert(entry.id, node);
        }
        Ok(log)
    }

    #[must_use]
    #[inline]
    pub const fn spawn_count(&self) -> usize {
        self.spawns.len()
    }

    #[must_use]
    #[inline]
    pub fn producers(&self) -> BTreeMap<String, usize> {
        let mut found = BTreeMap::new();
        for (at, spawn) in self.spawns.iter().enumerate() {
            for node in spawn.outputs.iter().filter_map(|id| self.nodes.get(id)) {
                for (path, _) in node.files() {
                    let _unused = found.entry(path).or_insert(at);
                }
            }
        }
        found
    }
}

impl<'a> Tracer<'a> {
    fn new(first: &'a ExecLog, second: &'a ExecLog) -> Self {
        let mut earlier = BTreeMap::new();
        for spawn in &first.spawns {
            let _unused = earlier.entry(first.key(spawn)).or_insert(spawn);
        }
        Self {
            earlier,
            first,
            memo: HashMap::new(),
            producers: second.producers(),
            second,
        }
    }

    fn origins(
        &mut self,
        old: &BTreeMap<String, String>,
        new: &BTreeMap<String, String>,
    ) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for (path, before, after) in differing(old, new) {
            let found = match self.producers.get(path).copied() {
                None => vec![match (before, after) {
                    (Some(before), Some(after)) => format!("origin: {path}: {before} -> {after}"),
                    (Some(_), None) => format!("origin: {path}: only in the first log"),
                    (None, _) => format!("origin: {path}: only in the second log"),
                }],
                Some(at) => {
                    let made_by = format!(
                        "origin: {path} made by {}",
                        self.second.key(self.spawn(at)?)
                    );
                    match self.why(at)? {
                        Why::NotInFirst => {
                            vec![format!("{made_by}, which the first log does not have")]
                        }
                        Why::ArgsOrEnv => vec![format!("{made_by}, whose args or env differ")],
                        Why::SameInputs => vec![format!(
                            "{made_by}, which gave a different output from the same inputs"
                        )],
                        Why::Inputs(lines) => lines.to_vec(),
                    }
                }
            };
            for line in found {
                if seen.insert(line.clone()) {
                    out.push(line);
                }
            }
        }
        Ok(out)
    }

    fn spawn(&self, at: usize) -> Result<&'a Spawn, String> {
        self.second
            .spawns
            .get(at)
            .ok_or_else(|| format!("no spawn {at} in the second log"))
    }

    fn why(&mut self, at: usize) -> Result<Why, String> {
        if let Some(why) = self.memo.get(&at) {
            return Ok(why.clone());
        }
        let _unused = self.memo.insert(at, Why::Inputs(Rc::default()));
        let new = self.spawn(at)?;
        let why = match self.earlier.get(&self.second.key(new)).copied() {
            None => Why::NotInFirst,
            Some(old) if old.args != new.args || old.env != new.env => Why::ArgsOrEnv,
            Some(old) if !old.digest.is_empty() && old.digest == new.digest => Why::SameInputs,
            Some(old) => {
                let (old_inputs, new_inputs) = (self.first.inputs(old)?, self.second.inputs(new)?);
                if differing(&old_inputs, &new_inputs).is_empty() {
                    Why::SameInputs
                } else {
                    Why::Inputs(Rc::from(self.origins(&old_inputs, &new_inputs)?))
                }
            }
        };
        let _previous = self.memo.insert(at, why.clone());
        Ok(why)
    }
}

fn args(spawn: &Spawn) -> BTreeMap<String, &str> {
    spawn
        .args
        .iter()
        .enumerate()
        .map(|(at, arg)| (format!("{at:03}"), arg.as_str()))
        .collect()
}

fn changed(
    out: &mut Vec<String>,
    what: &str,
    first: &BTreeMap<String, &str>,
    second: &BTreeMap<String, &str>,
) {
    for (name, value) in second {
        match first.get(name) {
            Some(old) if old == value => {}
            Some(old) => out.push(format!("{what} {name}: {old} -> {value}")),
            None => out.push(format!("{what} {name}: only in the second log")),
        }
    }
    for name in first.keys().filter(|name| !second.contains_key(*name)) {
        out.push(format!("{what} {name}: only in the first log"));
    }
}

fn child_path(dir: &str, child: &str) -> String {
    if child.starts_with(&format!("{dir}/")) {
        child.to_owned()
    } else {
        format!("{dir}/{child}")
    }
}

#[inline]
pub fn diff(first: &ExecLog, second: &ExecLog, top: usize) -> Result<Vec<String>, String> {
    let mut tracer = Tracer::new(first, second);
    let mut slow: Vec<&Spawn> = second
        .spawns
        .iter()
        .filter(|text| ran_here(text) && text.remote_cacheable)
        .collect();
    slow.sort_by_key(|spawn| Reverse(spawn.total_millis));
    let mut out = Vec::new();
    for spawn in slow.into_iter().take(top) {
        let key = second.key(spawn);
        out.push(format!(
            "{} {key} ({})",
            seconds(spawn.total_millis),
            spawn.runner
        ));
        let reasons = if let Some(old) = tracer.earlier.get(&key).copied() {
            let digested = !old.digest.is_empty() && !spawn.digest.is_empty();
            let found = if digested && old.digest == spawn.digest {
                Vec::new()
            } else {
                spawn_changes(&mut tracer, old, spawn)?
            };
            if found.is_empty() && digested && old.digest != spawn.digest {
                vec!["digest differs, but inputs, args and env match".to_owned()]
            } else if found.is_empty() {
                vec![format!(
                    "same action as in the first log ({}): its result never reached the cache",
                    old.runner
                )]
            } else {
                found
            }
        } else {
            vec!["no spawn with this key in the first log".to_owned()]
        };
        out.extend(reasons.into_iter().map(|reason| format!("  {reason}")));
    }
    let mut uncacheable: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
    for spawn in second
        .spawns
        .iter()
        .filter(|text| ran_here(text) && !text.remote_cacheable)
    {
        let sum = uncacheable.entry(&spawn.mnemonic).or_default();
        sum.0 += 1;
        sum.1 += spawn.total_millis;
    }
    if !uncacheable.is_empty() {
        let mut sums: Vec<_> = uncacheable.into_iter().collect();
        sums.sort_by_key(|&(mnemonic, (_, millis))| (Reverse(millis), mnemonic));
        out.push("not remote cacheable, ran every time:".to_owned());
        for (mnemonic, (count, millis)) in sums {
            out.push(format!("  {mnemonic}: {count}, {} total", seconds(millis)));
        }
    }
    Ok(out)
}

fn differing<'m>(
    old: &'m BTreeMap<String, String>,
    new: &'m BTreeMap<String, String>,
) -> Vec<(&'m str, Option<&'m str>, Option<&'m str>)> {
    let paths: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    paths
        .into_iter()
        .map(|path| {
            (
                path.as_str(),
                old.get(path).map(String::as_str),
                new.get(path).map(String::as_str),
            )
        })
        .filter(|&(_, old, new)| old != new)
        .collect()
}

fn digests(log: &ExecLog) -> BTreeMap<String, (String, &str)> {
    let mut found = BTreeMap::new();
    for spawn in &log.spawns {
        let _unused = found
            .entry(log.action(spawn))
            .or_insert_with(|| (log.key(spawn), spawn.digest.as_str()));
    }
    found
}

fn directory(found: wire::Directory) -> Node {
    Node::Directory {
        path: found.path,
        files: found.files.into_iter().map(file).collect(),
    }
}

fn file(found: wire::File) -> (String, String) {
    (found.path, found.digest.unwrap_or_default().hash)
}

#[must_use]
#[inline]
pub fn relocation(first: &ExecLog, second: &ExecLog) -> (usize, Vec<String>) {
    let (old, new) = (digests(first), digests(second));
    let mut out = Vec::new();
    let mut hits = 0;
    let mut missed = BTreeSet::new();
    for spawn in &second.spawns {
        if spawn.cache_hit {
            hits += 1;
        } else {
            out.push(format!(
                "`{}` was not a cache hit in the second build ({})",
                second.key(spawn),
                spawn.runner
            ));
            let _unused = missed.insert(second.action(spawn));
        }
    }
    for (action, (key, digest)) in &new {
        match old.get(action) {
            None if missed.contains(action) => {
                out.push(format!("`{key}` is only in the second build"));
            }
            Some((_, before)) if before != digest => out.push(format!(
                "`{key}` has a different action key: {before} then {digest}"
            )),
            None | Some(_) => {}
        }
    }
    for (_, (key, _)) in old.iter().filter(|(action, _)| !new.contains_key(*action)) {
        out.push(format!("`{key}` is only in the first build"));
    }
    if hits == 0 && !second.spawns.is_empty() {
        out.push(
            "the second build had no cache hit; check that both builds use the same cache"
                .to_owned(),
        );
    }
    if !new.keys().any(|action| old.contains_key(action)) {
        out.push("the builds have no spawn in common, so nothing was compared".to_owned());
    }
    (hits, out)
}

fn ran_here(spawn: &Spawn) -> bool {
    !spawn.cache_hit && spawn.runner != "remote"
}

fn runfiles(found: wire::Runfiles) -> Node {
    Node::Runfiles {
        path: found.path,
        set: found.set,
        repo_mapping: found.repo_mapping.map(|mapping| file(mapping).1),
    }
}

fn seconds(millis: u64) -> String {
    format!("{}.{}s", millis / 1000, millis % 1000 / 100)
}

fn spawn(found: wire::Spawn) -> Spawn {
    Spawn {
        args: found.args,
        cache_hit: found.cache_hit,
        digest: found.digest.unwrap_or_default().hash,
        env: found
            .env
            .into_iter()
            .map(|variable| (variable.name, variable.value))
            .collect(),
        input_set: found.input_set,
        label: found.label,
        mnemonic: found.mnemonic,
        outputs: found
            .outputs
            .into_iter()
            .filter_map(|output| output.id)
            .collect(),
        remote_cacheable: found.remote_cacheable,
        runner: found.runner,
        tool_set: found.tool_set,
        total_millis: total_millis(&found.metrics.unwrap_or_default()),
    }
}

fn spawn_changes(tracer: &mut Tracer<'_>, old: &Spawn, new: &Spawn) -> Result<Vec<String>, String> {
    let (old_inputs, new_inputs) = (tracer.first.inputs(old)?, tracer.second.inputs(new)?);
    let origins = tracer.origins(&old_inputs, &new_inputs)?;
    let mut lines: Vec<String> = origins.iter().take(ORIGIN_LINES).cloned().collect();
    if origins.len() > ORIGIN_LINES {
        lines.push(format!("{} more origins", origins.len() - ORIGIN_LINES));
    }
    let mut inputs = Vec::new();
    changed(&mut inputs, "input", &view(&old_inputs), &view(&new_inputs));
    lines.extend(inputs.iter().take(INPUT_LINES).cloned());
    if inputs.len() > INPUT_LINES {
        lines.push(format!("{} more inputs differ", inputs.len() - INPUT_LINES));
    }
    changed(&mut lines, "arg", &args(old), &args(new));
    changed(&mut lines, "env", &view(&old.env), &view(&new.env));
    Ok(lines)
}

fn total_millis(metrics: &wire::Metrics) -> u64 {
    metrics.total_time.as_ref().map_or(0, |time| {
        time.seconds
            .saturating_mul(1000)
            .saturating_add(time.nanos / 1_000_000)
    })
}

fn view(map: &BTreeMap<String, String>) -> BTreeMap<String, &str> {
    map.iter()
        .map(|(key, value)| (key.clone(), value.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ruzstd::encoding;
    use ruzstd::encoding::CompressionLevel;

    const CACHE_FIRST: &[u8] = include_bytes!("../fixtures/cache_first.log.zst");

    const CACHE_SECOND: &[u8] = include_bytes!("../fixtures/cache_second.log.zst");

    const CHANGED: &str = "//:changed Genrule bazel-out/k8-fastbuild/bin/changed.out";

    const MID: &str = "//:mid Genrule mid.out";

    const NOCACHE: &str = "//:nocache Genrule bazel-out/k8-fastbuild/bin/nocache.out";

    const OLD_TEXT: &[u8] = b"old\n";

    const SAME: &str = "//:same Genrule bazel-out/k8-fastbuild/bin/same.out";

    #[test]
    fn an_input_without_an_entry_is_an_error() {
        let log = one(Spawn {
            input_set: 7,
            ..Spawn::default()
        });
        let err = log.inputs(&log.spawns[0]).unwrap_err();
        assert!(err.contains("input 7 has no entry"), "{err}");
    }

    fn by_key<'a>(log: &'a ExecLog, key: &str) -> &'a Spawn {
        log.spawns.iter().find(|text| log.key(text) == key).unwrap()
    }

    fn cache_logs() -> (ExecLog, ExecLog) {
        (
            ExecLog::parse(CACHE_FIRST).unwrap(),
            ExecLog::parse(CACHE_SECOND).unwrap(),
        )
    }

    fn chain(src: &str, mid_out: &str, mid_digest: &str) -> ExecLog {
        let nodes = [
            (1, file("src.txt", src)),
            (2, set(&[1])),
            (3, file("mid.out", mid_out)),
            (4, set(&[3])),
            (5, file("top.out", mid_out)),
        ];
        ExecLog {
            nodes: nodes.into_iter().collect(),
            spawns: vec![
                genrule("//:mid", 2, 3, mid_digest, 100),
                genrule("//:top", 4, 5, &format!("top {mid_out}"), 2000),
            ],
        }
    }

    #[test]
    fn diff_caps_the_origin_lines() {
        let log = |hash: &str| {
            let mut nodes: BTreeMap<u64, Node> = (1..=7)
                .map(|at| (at, file(&format!("src{at}.txt"), hash)))
                .collect();
            let _unused = nodes.insert(8, set(&[1, 2, 3, 4, 5, 6, 7]));
            let _previous = nodes.insert(9, file("out", hash));
            ExecLog {
                nodes,
                spawns: vec![genrule("//:all", 8, 9, hash, 100)],
            }
        };
        let lines = diff(&log("a"), &log("b"), 20).unwrap();
        assert_eq!(lines[1], "  origin: src1.txt: a -> b");
        assert_eq!(lines[5], "  origin: src5.txt: a -> b");
        assert_eq!(lines[6], "  2 more origins");
        assert_eq!(lines[7], "  input src1.txt: a -> b");
    }

    #[test]
    fn diff_explains_a_spawn_that_never_reached_the_cache() {
        let first = one(spawn_with(&["tool"], &[], "d1"));
        let second = one(spawn_with(&["tool"], &[], "d1"));
        assert_eq!(
            diff(&first, &second, 20).unwrap()[1],
            "  same action as in the first log (local): its result never reached the cache"
        );
        let other = one(spawn_with(&["tool"], &[], "d2"));
        assert_eq!(
            diff(&first, &other, 20).unwrap()[1],
            "  digest differs, but inputs, args and env match"
        );
        let undigested = one(spawn_with(&["tool"], &[], ""));
        assert_eq!(
            diff(&undigested, &undigested, 20).unwrap()[1],
            "  same action as in the first log (local): its result never reached the cache"
        );
        assert_eq!(
            diff(&undigested, &one(spawn_with(&["tool", "-v"], &[], "")), 20).unwrap()[1],
            "  arg 001: only in the second log"
        );
        assert_eq!(
            diff(&ExecLog::default(), &other, 20).unwrap()[1],
            "  no spawn with this key in the first log"
        );
    }

    #[test]
    fn diff_keeps_only_the_slowest_spawns() {
        let (first, mut second) = cache_logs();
        for spawn in &mut second.spawns {
            spawn.total_millis = if spawn.label == "//:changed" {
                2500
            } else {
                100
            };
        }
        let lines = diff(&first, &second, 1).unwrap();
        assert_eq!(lines[0], format!("2.5s {CHANGED} (linux-sandbox)"));
        assert!(lines[1].starts_with("  origin: changed.txt: "), "{lines:?}");
        assert!(lines[2].starts_with("  input changed.txt: "), "{lines:?}");
        assert_eq!(
            lines[3..],
            [
                "not remote cacheable, ran every time:",
                "  Genrule: 1, 0.1s total"
            ]
        );
    }

    #[test]
    fn diff_names_changed_args_and_env() {
        let first = one(spawn_with(
            &["tool", "-O1"],
            &[("A", "1"), ("B", "2")],
            "d1",
        ));
        let second = one(spawn_with(
            &["tool", "-O2"],
            &[("A", "9"), ("C", "3")],
            "d2",
        ));
        assert_eq!(
            diff(&first, &second, 20).unwrap(),
            [
                "0.0s //:x M  (local)",
                "  arg 001: -O1 -> -O2",
                "  env A: 1 -> 9",
                "  env C: only in the second log",
                "  env B: only in the first log",
            ]
        );
    }

    #[test]
    fn diff_names_the_changed_input_and_the_uncacheable_spawn() {
        let (first, second) = cache_logs();
        let new = second.inputs(by_key(&second, CHANGED)).unwrap();
        let old = dx_digest::sha256_hex(OLD_TEXT);
        let lines = diff(&first, &second, 20).unwrap();
        let at = |key: &str| lines.iter().position(|item| item.contains(key));
        let changed = at(CHANGED).unwrap();
        assert!(lines[changed].ends_with("(linux-sandbox)"), "{lines:?}");
        assert_eq!(
            lines[changed + 1],
            format!("  origin: changed.txt: {old} -> {}", new["changed.txt"])
        );
        assert_eq!(
            lines[changed + 2],
            format!("  input changed.txt: {old} -> {}", new["changed.txt"])
        );
        assert_eq!(at(NOCACHE), None, "{lines:?}");
        assert_eq!(at(SAME), None, "{lines:?}");
        assert_eq!(
            lines[changed + 3..],
            [
                "not remote cacheable, ran every time:",
                "  Genrule: 1, 0.0s total"
            ]
        );
    }

    #[test]
    fn diff_names_the_producer_that_does_not_reproduce() {
        let first = chain("a", "m1", "d1");
        let mut second = chain("a", "m2", "d1");
        second.spawns[0].cache_hit = true;
        let lines = diff(&first, &second, 20).unwrap();
        assert_eq!(
            lines[1],
            format!(
                "  origin: mid.out made by {MID}, which gave a different output from the same inputs"
            )
        );
        assert_eq!(lines.len(), 3, "{lines:?}");

        second.spawns[0].args = vec!["-v".to_owned()];
        assert_eq!(
            diff(&first, &second, 20).unwrap()[1],
            format!("  origin: mid.out made by {MID}, whose args or env differ")
        );
        let mut relabelled = first;
        relabelled.spawns[0].label = "//:old".to_owned();
        assert_eq!(
            diff(&relabelled, &second, 20).unwrap()[1],
            format!("  origin: mid.out made by {MID}, which the first log does not have")
        );
    }

    #[test]
    fn diff_sums_uncacheable_spawns_outside_the_ranking() {
        let first = chain("a", "m1", "d1");
        let mut second = chain("b", "m2", "d2");
        for label in ["//:t1", "//:t2"] {
            second.spawns.push(Spawn {
                label: label.to_owned(),
                mnemonic: "TestRunner".to_owned(),
                runner: "linux-sandbox".to_owned(),
                total_millis: 5000,
                ..Spawn::default()
            });
        }
        let lines = diff(&first, &second, 1).unwrap();
        assert_eq!(lines[0], "2.0s //:top Genrule top.out (linux-sandbox)");
        assert_eq!(
            lines[3..],
            [
                "not remote cacheable, ran every time:",
                "  TestRunner: 2, 10.0s total"
            ]
        );
    }

    #[test]
    fn diff_traces_a_generated_input_to_the_changed_source() {
        let lines = diff(&chain("a", "m1", "d1"), &chain("b", "m2", "d2"), 1).unwrap();
        assert_eq!(
            lines,
            [
                "2.0s //:top Genrule top.out (linux-sandbox)",
                "  origin: src.txt: a -> b",
                "  input mid.out: m1 -> m2",
            ]
        );
    }

    fn entry(id: u8, body: &[u8]) -> Vec<u8> {
        let entry = [vec![0x08, id], body.to_vec()].concat();
        [vec![u8::try_from(entry.len()).unwrap()], entry].concat()
    }

    fn field(tag: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![tag, u8::try_from(body.len()).unwrap()];
        out.extend_from_slice(body);
        out
    }

    fn file(path: &str, hash: &str) -> Node {
        Node::File {
            path: path.to_owned(),
            hash: hash.to_owned(),
        }
    }

    fn genrule(label: &str, input_set: u64, output: u64, digest: &str, millis: u64) -> Spawn {
        Spawn {
            digest: digest.to_owned(),
            input_set,
            label: label.to_owned(),
            mnemonic: "Genrule".to_owned(),
            outputs: vec![output],
            remote_cacheable: true,
            runner: "linux-sandbox".to_owned(),
            total_millis: millis,
            ..Spawn::default()
        }
    }

    #[test]
    fn input_ids_read_packed_and_unpacked() {
        let bytes = [field(0x2a, &[0x07, 0x02]), vec![0x28, 0x09, 0x20, 0x03]].concat();
        let found = wire::InputSet::decode(bytes.as_slice()).unwrap();
        assert_eq!(found.direct, [7, 2, 9]);
        assert_eq!(found.transitive, [3]);
    }

    #[test]
    fn a_log_that_cannot_be_read_is_an_error() {
        for (raw, reason) in [
            (vec![0x80], "varint"),
            (vec![0x02, 0x08, 0x80], "varint"),
            (vec![0x02, 0x0e, 0x01], "wire type"),
            (vec![0x05, 0x08, 0x01], "underflow"),
        ] {
            let zst = encoding::compress_to_vec(raw.as_slice(), CompressionLevel::Fastest);
            let error = ExecLog::parse(&zst).unwrap_err();
            assert!(error.contains(reason), "{raw:?}: {error}");
        }
    }

    #[test]
    fn input_sets_resolve_to_file_digests() {
        let (first, second) = cache_logs();
        let old = first.inputs(by_key(&first, CHANGED)).unwrap();
        let new = second.inputs(by_key(&second, CHANGED)).unwrap();
        assert_eq!(
            new.keys().map(String::as_str).collect::<Vec<_>>(),
            [
                "changed.txt",
                "external/bazel_tools/tools/genrule/genrule-setup.sh"
            ]
        );
        assert_eq!(old["changed.txt"], dx_digest::sha256_hex(OLD_TEXT));
        assert_ne!(old["changed.txt"], new["changed.txt"]);
    }

    fn one(spawn: Spawn) -> ExecLog {
        ExecLog {
            spawns: vec![spawn],
            ..ExecLog::default()
        }
    }

    #[test]
    fn relocation_names_a_miss_and_a_changed_action_key() {
        let hit = |label: &str, output: u64, digest: &str, cache_hit: bool| Spawn {
            cache_hit,
            ..genrule(label, 0, output, digest, 0)
        };
        let first = ExecLog {
            spawns: vec![hit("//:a", 1, "d1", false), hit("//:b", 2, "d2", false)],
            ..ExecLog::default()
        };
        let second = ExecLog {
            spawns: vec![hit("//:a", 1, "d1", true), hit("//:b", 2, "d3", false)],
            ..ExecLog::default()
        };
        let (hits, found) = relocation(&first, &second);
        assert_eq!(hits, 1);
        assert_eq!(
            found,
            [
                "`//:b Genrule ` was not a cache hit in the second build (linux-sandbox)",
                "`//:b Genrule ` has a different action key: d2 then d3",
            ]
        );
        let (all, none) = relocation(&second, &second);
        assert_eq!((all, none.len()), (1, 1), "{none:?}");
    }

    fn relocated(spawns: Vec<Spawn>) -> ExecLog {
        ExecLog {
            spawns,
            ..ExecLog::default()
        }
    }

    fn cached(label: &str, output: u64, digest: &str, cache_hit: bool) -> Spawn {
        Spawn {
            cache_hit,
            ..genrule(label, 0, output, digest, 0)
        }
    }

    #[test]
    fn relocation_accepts_a_second_only_cache_hit() {
        let first = relocated(vec![cached("//:a", 1, "d1", false)]);
        let second = relocated(vec![
            cached("//:a", 1, "d1", true),
            cached("//:c", 3, "d4", true),
        ]);
        assert_eq!(relocation(&first, &second), (2, Vec::new()));
    }

    #[test]
    fn relocation_fails_a_second_only_miss() {
        let first = relocated(vec![cached("//:a", 1, "d1", false)]);
        let second = relocated(vec![
            cached("//:a", 1, "d1", true),
            cached("//:c", 3, "d4", false),
        ]);
        let (hits, found) = relocation(&first, &second);
        assert_eq!(hits, 1);
        assert_eq!(
            found,
            [
                "`//:c Genrule ` was not a cache hit in the second build (linux-sandbox)",
                "`//:c Genrule ` is only in the second build",
            ]
        );
    }

    #[test]
    fn relocation_fails_when_nothing_was_compared() {
        let none = || relocated(Vec::new());
        let hit = || relocated(vec![cached("//:a", 1, "d1", true)]);
        for (first, second) in [(none(), none()), (none(), hit()), (hit(), none())] {
            let (_, found) = relocation(&first, &second);
            assert_eq!(
                found.last().map(String::as_str),
                Some("the builds have no spawn in common, so nothing was compared"),
                "{first:?} then {second:?}"
            );
        }
    }

    #[test]
    fn relocation_says_when_the_builds_seem_to_share_no_cache() {
        let first = relocated(vec![cached("//:a", 1, "d1", false)]);
        let (hits, found) = relocation(&first, &first);
        assert_eq!(hits, 0);
        assert_eq!(
            found,
            [
                "`//:a Genrule ` was not a cache hit in the second build (linux-sandbox)",
                "the second build had no cache hit; check that both builds use the same cache",
            ]
        );
    }

    #[test]
    fn relocation_matches_a_shared_action_that_another_target_ran() {
        let log = |label: &str, digest: &str, cache_hit: bool| ExecLog {
            nodes: BTreeMap::from([(
                1,
                Node::File {
                    path: "bin/shared.txt".to_owned(),
                    hash: String::new(),
                },
            )]),
            spawns: vec![Spawn {
                outputs: vec![1],
                ..cached(label, 1, digest, cache_hit)
            }],
        };
        let first = log("//:a", "d1", false);
        assert_eq!(
            relocation(&first, &log("//:b", "d1", true)),
            (1, Vec::new())
        );
        let (_, found) = relocation(&first, &log("//:b", "d2", true));
        assert_eq!(
            found,
            ["`//:b Genrule bin/shared.txt` has a different action key: d1 then d2"]
        );
    }

    #[test]
    fn relocation_fails_a_digest_mismatch_even_on_a_cache_hit() {
        let first = relocated(vec![cached("//:a", 1, "d1", false)]);
        let second = relocated(vec![cached("//:a", 1, "d2", true)]);
        let (hits, found) = relocation(&first, &second);
        assert_eq!(hits, 1);
        assert_eq!(
            found,
            ["`//:a Genrule ` has a different action key: d1 then d2"]
        );
    }

    #[test]
    fn runfiles_trees_resolve_to_their_files_and_repo_mapping() {
        let digest = |hash: &str| field(0x12, &field(0x0a, hash.as_bytes()));
        let file = [field(0x0a, b"tool.sh"), digest("aa")].concat();
        let tree = [
            field(0x0a, b"bin/t.runfiles"),
            vec![0x10, 0x02],
            field(0x32, &digest("bb")),
        ]
        .concat();
        let spawn = [
            vec![0x20, 0x04],
            field(0x3a, b"//:t"),
            field(0x42, b"TestRunner"),
        ]
        .concat();
        let raw = [
            entry(1, &field(0x1a, &file)),
            entry(2, &field(0x32, &field(0x2a, &[0x01]))),
            entry(3, &field(0x52, &tree)),
            entry(4, &field(0x32, &field(0x2a, &[0x03]))),
            entry(0, &field(0x3a, &spawn)),
        ]
        .concat();
        let zst = encoding::compress_to_vec(raw.as_slice(), CompressionLevel::Fastest);
        let log = ExecLog::parse(&zst).unwrap();
        let inputs = log.inputs(&log.spawns[0]).unwrap();
        assert_eq!(inputs["tool.sh"], "aa");
        assert_eq!(inputs["bin/t.runfiles/_repo_mapping"], "bb");
        assert_eq!(inputs.len(), 2, "{inputs:?}");
    }

    fn set(direct: &[u64]) -> Node {
        Node::Set {
            direct: direct.to_vec(),
            transitive: Vec::new(),
        }
    }

    fn spawn_with(args: &[&str], env: &[(&str, &str)], digest: &str) -> Spawn {
        Spawn {
            args: args.iter().map(|left| (*left).to_owned()).collect(),
            digest: digest.to_owned(),
            env: env
                .iter()
                .map(|&(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
            label: "//:x".to_owned(),
            mnemonic: "M".to_owned(),
            remote_cacheable: true,
            runner: "local".to_owned(),
            ..Spawn::default()
        }
    }

    #[test]
    fn spawns_carry_their_cache_fields() {
        let (_, second) = cache_logs();
        let same = by_key(&second, SAME);
        assert!(same.cache_hit && same.remote_cacheable, "{same:?}");
        assert_eq!(same.runner, "disk cache hit");
        assert_eq!(same.digest.len(), 64);
        let changed = by_key(&second, CHANGED);
        assert!(
            !changed.cache_hit && changed.remote_cacheable,
            "{changed:?}"
        );
        assert_eq!(changed.runner, "linux-sandbox");
        assert!(changed.total_millis > 0);
        assert_eq!(changed.args[0], "/bin/bash");
        assert!(changed.env.contains_key("PATH"));
        let nocache = by_key(&second, NOCACHE);
        assert!(
            !nocache.remote_cacheable && nocache.digest.is_empty(),
            "{nocache:?}"
        );
    }
}
