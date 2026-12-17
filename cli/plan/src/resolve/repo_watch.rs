use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use core::cell::RefCell;
use core::fmt::Write as _;
use dx_path::state::{self, RULE_GRAPH};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;
use std::{fs, io};

use super::QueryRunner;
use super::client_env::{ClientEnv, EnvSeen, env_digests, new_salt};
use super::extension_scope::{self, Scope};
use super::graph_cache::par_map;
use dx_tree_digest::digest_table::Table;

mod wire;

const ENTRY_LINKS: &str = "entry_links";
const RECORDED: &str = ".recorded_inputs";
const IN_MEMORY_MARKERS: &str = "remote_repo_markers";
const LOCK: &str = "MODULE.bazel.lock";
const ENV: &str = "ENV:";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum Kind {
    File,
    Type,
    List,
    Tree,
}

type Paths = BTreeSet<(String, Kind)>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchTable {
    deps: BTreeMap<String, BTreeSet<String>>,
    env: BTreeMap<String, BTreeSet<String>>,
    linked: BTreeMap<String, Paths>,
    live: BTreeSet<String>,
    opaque: BTreeSet<String>,
    partial: Option<EnvSeen>,
    recorded: BTreeMap<String, Paths>,
    salt: String,
    seen: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Lock {
    #[serde(default, rename = "moduleExtensions")]
    extensions: BTreeMap<String, BTreeMap<String, Evaluation>>,
}

#[derive(Deserialize)]
struct Evaluation {
    #[serde(default, rename = "recordedInputs")]
    inputs: Vec<String>,
    #[serde(default, rename = "generatedRepoSpecs", deserialize_with = "keys")]
    generated: Vec<String>,
}

fn keys<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    struct Keys;

    impl<'de> serde::de::Visitor<'de> for Keys {
        type Value = Vec<String>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a map")
        }

        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> Result<Vec<String>, A::Error> {
            let mut keys = Vec::new();
            while let Some(key) = map.next_key::<String>()? {
                let serde::de::IgnoredAny = map.next_value()?;
                keys.push(key);
            }
            Ok(keys)
        }
    }

    deserializer.deserialize_map(Keys)
}

type Stamp = (SystemTime, Option<SystemTime>);

#[derive(Debug, Default)]
pub(crate) struct Watches {
    stamp: Option<Stamp>,
    table: WatchTable,
    unknown: bool,
    written: BTreeMap<String, SystemTime>,
}

#[derive(Debug, Default)]
pub struct WatchMemo {
    read: RefCell<Option<Memoized>>,
}

#[derive(Debug)]
struct Memoized {
    output_base: PathBuf,
    workspace: PathBuf,
    stamp: Stamp,
    watches: Rc<Watches>,
}

impl WatchMemo {
    pub(crate) fn read(&self, output_base: &Path, workspace: &Path) -> Rc<Watches> {
        let stamp = stamp_of(output_base);
        if let Some(memo) = self.read.borrow().as_ref()
            && memo.output_base == output_base
            && memo.workspace == workspace
            && Some(memo.stamp) == stamp
        {
            return Rc::clone(&memo.watches);
        }
        let watches = Rc::new(Watches::read(output_base, workspace));
        if let Some(read_at) = watches.stamp {
            *self.read.borrow_mut() = Some(Memoized {
                output_base: output_base.to_path_buf(),
                workspace: workspace.to_path_buf(),
                stamp: read_at,
                watches: Rc::clone(&watches),
            });
        }
        watches
    }
}

pub(crate) fn read_watches(
    runner: &dyn QueryRunner,
    output_base: &Path,
    workspace: &Path,
) -> Rc<Watches> {
    runner.watch_memo().map_or_else(
        || Rc::new(Watches::read(output_base, workspace)),
        |memo| memo.read(output_base, workspace),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileLinks {
    Symlinked,
    MaybeCopied,
}

impl FileLinks {
    const HOST: Self = if cfg!(windows) {
        Self::MaybeCopied
    } else {
        Self::Symlinked
    };
}

impl Watches {
    pub(crate) fn read(output_base: &Path, workspace: &Path) -> Self {
        Self::read_on(output_base, workspace, FileLinks::HOST)
    }

    fn read_on(output_base: &Path, workspace: &Path, links: FileLinks) -> Self {
        let external = output_base.join("external");
        let stamp = stamp_of(output_base);
        if links == FileLinks::MaybeCopied && !server_links_files(output_base) {
            return Self {
                stamp,
                unknown: true,
                ..Self::default()
            };
        }
        let entries = match fs::read_dir(&external) {
            Ok(entries) => entries,
            Err(error) => {
                return Self {
                    unknown: error.kind() != io::ErrorKind::NotFound,
                    ..Self::default()
                };
            }
        };
        let roots: Vec<PathBuf> = [
            Some(workspace.to_path_buf()),
            fs::canonicalize(workspace).ok(),
        ]
        .into_iter()
        .flatten()
        .collect();
        let in_memory = output_base.join(IN_MEMORY_MARKERS);
        let copies = fs::read_dir(&in_memory).into_iter().flatten();
        let names: BTreeSet<String> = entries
            .chain(copies)
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .map(|name| match name.strip_prefix('@') {
                Some(marker) => marker
                    .strip_suffix(".marker")
                    .unwrap_or_default()
                    .to_owned(),
                None => name,
            })
            .filter(|name| !name.is_empty())
            .collect();
        let mut watches = Self {
            stamp,
            ..Self::default()
        };
        let mut homes: BTreeMap<String, String> = BTreeMap::new();
        let mut texts: Vec<(String, String)> = Vec::new();
        let mut entry_links = EntryLinks::read(workspace);
        for name in names {
            let dir = external.join(&name);
            let mut found = Paths::new();
            let mut marker_file = external.join(format!("@{name}.marker"));
            let mut marker = fs::read_to_string(&marker_file).ok();
            let linked = fs::read_link(&dir);
            if marker.is_none() && linked.is_err() {
                marker_file = in_memory.join(&name);
                marker = fs::read_to_string(&marker_file).ok();
            }
            let written = fs::symlink_metadata(if marker.is_some() { &marker_file } else { &dir })
                .and_then(|meta| meta.modified())
                .ok();
            let mut live = marker.is_some();
            let mut text = marker.unwrap_or_default();
            if let Ok(target) = linked {
                let target = lexical(&external.join(target));
                let home = inside(&target, &roots);
                if home.as_deref() == Some("") && !live {
                    continue;
                }
                if let Some(home) = home {
                    live |= target.exists();
                    let _inserted = found.insert((home.clone(), kind_of(&dir)));
                    let _home = homes.insert(name.clone(), home);
                } else {
                    let cached = if target.exists() {
                        recorded_inputs(&target).map(|recorded| vec![(target, recorded)])
                    } else {
                        Some(siblings(&target))
                    };
                    for (entry, recorded) in cached.into_iter().flatten() {
                        live = true;
                        text.push('\n');
                        text.push_str(&recorded);
                        let key = entry.to_str().map(str::to_owned);
                        for link in entry_links.of(&entry, key) {
                            if let Some(inside) = inside(&link, &roots) {
                                let _inserted = found.insert((inside, kind_of(&link)));
                            }
                        }
                    }
                }
            } else if live {
                let key = modified(&marker_file)
                    .and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok())
                    .zip(dir.to_str())
                    .map(|(at, dir)| {
                        let digest = dx_digest::sha256_hex(text.as_bytes());
                        format!("{dir}\t{}\t{digest}", at.as_nanos())
                    });
                for link in entry_links.of(&dir, key) {
                    if let Some(inside) = inside(&link, &roots) {
                        let _inserted = found.insert((inside, kind_of(&link)));
                    }
                }
            }
            if !live {
                let _opaque = watches.table.opaque.insert(name);
                continue;
            }
            let _live = watches.table.live.insert(name.clone());
            if let Some(written) = written {
                let _written = watches.written.insert(name.clone(), written);
            }
            if !found.is_empty() {
                let _linked = watches.table.linked.insert(name.clone(), found);
            }
            texts.push((name, text));
        }
        entry_links.keep();
        let (mut extension_env, unread) = extension_env(workspace);
        for (name, text) in texts {
            let mut found = Paths::new();
            let mut deps = BTreeSet::new();
            let mut env = extension_env.remove(&name).unwrap_or_default();
            let mut opaque = unread.contains(&name);
            for line in text.lines() {
                if line.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    continue;
                }
                let Some(((kind, spec), value)) = line
                    .split_once(' ')
                    .and_then(|(key, value)| Some((key.split_once(':')?, value)))
                    .filter(|((_, spec), _)| !spec.is_empty())
                else {
                    opaque = true;
                    continue;
                };
                let spec = unescaped(spec);
                let kind = match kind {
                    "REPO" => {
                        let _dep = deps.insert(spec);
                        continue;
                    }
                    "ENV" => {
                        let _name = env.insert(spec);
                        continue;
                    }
                    "FILE" if matches!(value, "DIR" | "ENOENT") => Kind::Type,
                    "FILE" => Kind::File,
                    "DIRENTS" => Kind::List,
                    "DIRTREE" => Kind::Tree,
                    "REPO_MAPPING" => continue,
                    _ => {
                        opaque = true;
                        continue;
                    }
                };
                if let Some(path) = workspace_path(&spec, &homes, &roots) {
                    let _inserted = found.insert((path, kind));
                }
            }
            if opaque {
                let _live = watches.table.live.remove(&name);
                let _linked = watches.table.linked.remove(&name);
                let _opaque = watches.table.opaque.insert(name.clone());
                if !env.is_empty() {
                    let _env = watches.table.env.insert(name, env);
                }
                continue;
            }
            if !found.is_empty() {
                let _recorded = watches.table.recorded.insert(name.clone(), found);
            }
            if !env.is_empty() {
                let _env = watches.table.env.insert(name.clone(), env);
            }
            if !deps.is_empty() {
                let _deps = watches.table.deps.insert(name, deps);
            }
        }
        let mut aliases = Aliases::new(workspace, &roots);
        for paths in watches
            .table
            .recorded
            .values_mut()
            .chain(watches.table.linked.values_mut())
        {
            let real: Vec<(String, Kind)> = paths
                .iter()
                .filter_map(|(path, kind)| Some((aliases.real(path)?, *kind)))
                .collect();
            paths.extend(real);
        }
        watches
    }

    #[cfg(test)]
    pub(crate) fn holds_any(&self) -> bool {
        !self.table.live.is_empty()
    }

    pub(crate) fn holds(&self, canonical: &str) -> bool {
        self.table.live.contains(canonical)
    }

    pub(crate) fn fetched(&self) -> Option<WatchTable> {
        (!self.unknown).then(|| self.table.clone())
    }

    pub(crate) fn table(&self) -> &WatchTable {
        &self.table
    }

    pub(crate) fn watchers<'path>(
        &self,
        changes: impl IntoIterator<Item = (&'path str, bool)>,
    ) -> BTreeSet<String> {
        self.table.watchers(changes)
    }

    pub(crate) fn merged_into(
        &self,
        mut kept: WatchTable,
        since: SystemTime,
        checked: &BTreeSet<String>,
    ) -> Result<WatchTable, Box<WatchTable>> {
        if self.unknown {
            return Err(Box::new(kept));
        }
        for repo in &self.table.live {
            let fresh = checked.contains(repo)
                || self
                    .written
                    .get(repo)
                    .is_some_and(|written| *written >= since);
            if kept.opaque.contains(repo) && !fresh {
                continue;
            }
            if kept.opaque.remove(repo) {
                kept.forget(repo);
            }
            let _live = kept.live.insert(repo.clone());
            for (from, into) in [
                (&self.table.recorded, &mut kept.recorded),
                (&self.table.linked, &mut kept.linked),
            ] {
                if let Some(paths) = from.get(repo) {
                    into.entry(repo.clone())
                        .or_default()
                        .extend(paths.iter().cloned());
                }
            }
            for (from, into) in [
                (&self.table.deps, &mut kept.deps),
                (&self.table.env, &mut kept.env),
            ] {
                if let Some(names) = from.get(repo) {
                    into.entry(repo.clone())
                        .or_default()
                        .extend(names.iter().cloned());
                }
            }
        }
        for repo in &self.table.opaque {
            if !kept.live.contains(repo) {
                let _opaque = kept.opaque.insert(repo.clone());
            }
            if let Some(names) = self.table.env.get(repo) {
                kept.env
                    .entry(repo.clone())
                    .or_default()
                    .extend(names.iter().cloned());
            }
        }
        Ok(kept)
    }
}

impl WatchTable {
    pub(crate) fn watchers<'path>(
        &self,
        changes: impl IntoIterator<Item = (&'path str, bool)>,
    ) -> BTreeSet<String> {
        let changes: Vec<(&str, bool)> = changes.into_iter().collect();
        let reads = |paths: &Paths| {
            paths.iter().any(|(path, kind)| {
                changes.iter().any(|&(changed, lists)| match kind {
                    Kind::File => changed == path,
                    Kind::Type | Kind::List => lists && under(changed, path),
                    Kind::Tree => under(changed, path),
                })
            })
        };
        let mut direct: BTreeSet<String> = self
            .recorded
            .iter()
            .chain(&self.linked)
            .filter(|(_, paths)| reads(paths))
            .map(|(repo, _)| repo.clone())
            .collect();
        if !changes.is_empty() {
            direct.extend(self.opaque.iter().cloned());
        }
        self.with_dependents(direct)
    }

    pub(crate) fn opaque_repos(&self) -> &BTreeSet<String> {
        &self.opaque
    }

    #[inline]
    #[must_use]
    pub fn recorded_env_names(&self) -> BTreeSet<&str> {
        self.env.values().flatten().map(String::as_str).collect()
    }

    #[inline]
    #[must_use]
    pub fn with_env(mut self, get: &dyn Fn(&str) -> Option<String>) -> Self {
        if self.env.is_empty() {
            self.seen.clear();
            if self.partial.is_none() {
                self.salt.clear();
            }
            return self;
        }
        let mut table = self.salted();
        table.seen = env_digests(&table.salt, table.recorded_env_names(), get)
            .into_iter()
            .map(|(name, digest)| (name.to_owned(), digest))
            .collect();
        table
    }

    #[inline]
    #[must_use]
    pub fn partial(self, env: &ClientEnv) -> Self {
        let mut table = self.salted();
        table.partial = Some(env.seen(Some(&table.salt)));
        table
    }

    #[inline]
    #[must_use]
    pub fn is_partial(&self) -> bool {
        self.partial.is_some()
    }

    pub(crate) fn unseen_env(&self, env: &ClientEnv) -> bool {
        self.partial.as_ref().is_some_and(|seen| !seen.matches(env))
    }

    pub(crate) fn env_readers(&self) -> impl Iterator<Item = &String> {
        self.env.keys()
    }

    pub(crate) fn knows(&self, repo: &str) -> bool {
        self.live.contains(repo) || self.opaque.contains(repo)
    }

    pub(crate) fn unsalted(&self) -> bool {
        self.salt.is_empty()
    }

    #[inline]
    #[must_use]
    pub fn salted(mut self) -> Self {
        if self.salt.is_empty() {
            self.salt = new_salt();
        }
        self
    }

    #[inline]
    #[must_use]
    pub fn env_changed(&self, get: &dyn Fn(&str) -> Option<String>) -> BTreeSet<String> {
        let now = env_digests(&self.salt, self.recorded_env_names(), get);
        let mut changed: BTreeSet<String> = self
            .env
            .iter()
            .filter(|(_, names)| {
                names
                    .iter()
                    .any(|name| self.seen.get(name) != now.get(name.as_str()))
            })
            .map(|(repo, _)| repo.clone())
            .collect();
        if !changed.is_empty() {
            changed.extend(self.opaque.iter().cloned());
        }
        self.with_dependents(changed)
    }

    pub(crate) fn edited_since(&self, workspace: &Path, since: SystemTime) -> BTreeSet<String> {
        let after = |path: &Path| {
            fs::symlink_metadata(path)
                .and_then(|meta| meta.modified())
                .is_ok_and(|at| at >= since)
        };
        let edited = |path: &str, kind: Kind| {
            let full = workspace.join(path);
            match kind {
                Kind::File if !full.exists() => full.parent().is_some_and(after),
                Kind::File | Kind::Type | Kind::List => after(&full),
                Kind::Tree => {
                    let mut files = Vec::new();
                    tree(&full, "", &mut files);
                    after(&full)
                        || files.iter().any(|rel| {
                            let file = full.join(rel);
                            after(&file) || file.parent().is_some_and(after)
                        })
                }
            }
        };
        let direct = self
            .recorded
            .iter()
            .chain(&self.linked)
            .filter(|(_, paths)| paths.iter().any(|(path, kind)| edited(path, *kind)))
            .map(|(repo, _)| repo.clone())
            .collect();
        self.with_dependents(direct)
    }

    pub(crate) fn touched(mut self, repos: &BTreeSet<String>) -> Self {
        for repo in repos {
            if self.live.remove(repo) {
                self.forget_reads(repo);
                let _opaque = self.opaque.insert(repo.clone());
            }
        }
        self
    }

    pub(crate) fn only(self, repos: &BTreeSet<String>) -> Self {
        let others: BTreeSet<String> = self
            .live
            .iter()
            .chain(&self.opaque)
            .filter(|repo| !repos.contains(*repo))
            .cloned()
            .collect();
        self.without(&others)
    }

    #[inline]
    #[must_use]
    pub fn defined_in(self, repos: &BTreeMap<String, String>) -> Self {
        let undefined: BTreeSet<String> = self
            .opaque
            .iter()
            .filter(|repo| !repos.contains_key(*repo))
            .cloned()
            .collect();
        self.without(&undefined)
    }

    pub(crate) fn without(mut self, repos: &BTreeSet<String>) -> Self {
        let mut needed: BTreeSet<&String> = self
            .live
            .iter()
            .chain(&self.opaque)
            .filter(|repo| !repos.contains(*repo))
            .collect();
        let mut queue: Vec<&String> = needed.iter().copied().collect();
        while let Some(repo) = queue.pop() {
            for dep in self.deps.get(repo).into_iter().flatten() {
                if needed.insert(dep) {
                    queue.push(dep);
                }
            }
        }
        let unneeded: Vec<String> = repos
            .iter()
            .filter(|repo| !needed.contains(repo))
            .cloned()
            .collect();
        for repo in &unneeded {
            let _live = self.live.remove(repo);
            let _opaque = self.opaque.remove(repo);
            self.forget(repo);
        }
        self
    }

    fn forget(&mut self, repo: &str) {
        self.forget_reads(repo);
        let _env = self.env.remove(repo);
    }

    fn forget_reads(&mut self, repo: &str) {
        let _recorded = self.recorded.remove(repo);
        let _linked = self.linked.remove(repo);
        let _deps = self.deps.remove(repo);
    }

    pub(crate) fn state_lines(
        &self,
        workspace: &Path,
        tracked: Option<&Table>,
        content: &(dyn Fn(&Path) -> Option<String> + Sync),
        env: &dyn Fn(&str) -> Option<String>,
    ) -> String {
        let files = Files { tracked, content };
        let read: Vec<&(String, Kind)> = self
            .recorded
            .values()
            .flatten()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let states = par_map(&read, |(path, kind)| state(workspace, path, *kind, &files));
        let known: BTreeMap<&(String, Kind), String> = read.into_iter().zip(states).collect();
        let mut own: BTreeMap<&str, String> = self
            .recorded
            .iter()
            .map(|(repo, paths)| {
                let text = paths
                    .iter()
                    .filter_map(|entry| known.get(entry).map(String::as_str))
                    .collect();
                (repo.as_str(), text)
            })
            .collect();
        let digests = env_digests(&self.salt, self.recorded_env_names(), env);
        for (repo, names) in &self.env {
            let text = own.entry(repo.as_str()).or_default();
            for name in names {
                if let Some(digest) = digests.get(name.as_str()) {
                    let _written = writeln!(text, "env {name} {digest}");
                }
            }
        }
        let repos: BTreeSet<&String> = self
            .recorded
            .keys()
            .chain(self.deps.keys())
            .chain(self.env.keys())
            .chain(&self.opaque)
            .collect();
        let mut folded: BTreeMap<&str, Option<String>> = BTreeMap::new();
        let mut lines = String::new();
        for repo in repos {
            if let Some(digest) = self.fold(repo, &own, &mut folded) {
                let _written = writeln!(lines, "watch {repo} {digest}");
            }
        }
        lines
    }

    fn fold<'a>(
        &'a self,
        repo: &'a str,
        own: &BTreeMap<&str, String>,
        folded: &mut BTreeMap<&'a str, Option<String>>,
    ) -> Option<String> {
        if let Some(known) = folded.get(repo) {
            return known.clone();
        }
        let _visiting = folded.insert(repo, None);
        let mut text = own.get(repo).cloned().unwrap_or_default();
        let mut opaque = self.opaque.contains(repo);
        for dep in self.deps.get(repo).into_iter().flatten() {
            if let Some(digest) = self.fold(dep, own, folded) {
                opaque |= digest == OPAQUE;
                let _written = writeln!(text, "repo {dep} {digest}");
            }
        }
        let digest = if opaque {
            Some(OPAQUE.to_owned())
        } else {
            (!text.is_empty()).then(|| dx_digest::sha256_hex(text.as_bytes()))
        };
        let _done = folded.insert(repo, digest.clone());
        digest
    }

    pub(crate) fn with_dependents(&self, mut repos: BTreeSet<String>) -> BTreeSet<String> {
        loop {
            let reached: Vec<String> = self
                .deps
                .iter()
                .filter(|(repo, deps)| !repos.contains(*repo) && !deps.is_disjoint(&repos))
                .map(|(repo, _)| repo.clone())
                .collect();
            if reached.is_empty() {
                return repos;
            }
            repos.extend(reached);
        }
    }
}

pub(crate) const OPAQUE: &str = "?";

fn extension_env(workspace: &Path) -> (BTreeMap<String, BTreeSet<String>>, BTreeSet<String>) {
    let mut repos: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut unread = BTreeSet::new();
    let Some(lock) = fs::read_to_string(workspace.join(LOCK))
        .ok()
        .filter(|text| text.contains(ENV))
        .and_then(|text| serde_json::from_str::<Lock>(&text).ok())
    else {
        return (repos, unread);
    };
    for (key, evaluations) in lock.extensions {
        let Some(Scope::Extension { base, name }) = extension_scope::from_lock_key(&key) else {
            continue;
        };
        for evaluation in evaluations.into_values() {
            let mut names = BTreeSet::new();
            let mut opaque = false;
            for input in evaluation
                .inputs
                .iter()
                .filter_map(|input| input.strip_prefix(ENV))
            {
                match input.split_once(' ') {
                    Some((var, _)) if !var.is_empty() => {
                        let _name = names.insert(unescaped(var));
                    }
                    _ => opaque = true,
                }
            }
            for repo in &evaluation.generated {
                let repo = format!("{base}+{name}+{repo}");
                if opaque {
                    let _unread = unread.insert(repo.clone());
                }
                if !names.is_empty() {
                    repos.entry(repo).or_default().extend(names.iter().cloned());
                }
            }
        }
    }
    (repos, unread)
}

fn siblings(entry: &Path) -> Vec<(PathBuf, String)> {
    let Some(Ok(listed)) = entry.parent().map(fs::read_dir) else {
        return Vec::new();
    };
    listed
        .flatten()
        .filter_map(|sibling| {
            let name = sibling.file_name().into_string().ok()?;
            let stem = name.strip_suffix(RECORDED)?;
            let recorded = fs::read_to_string(sibling.path()).ok()?;
            Some((sibling.path().with_file_name(stem), recorded))
        })
        .collect()
}

fn recorded_inputs(entry: &Path) -> Option<String> {
    let mut file = entry.as_os_str().to_owned();
    file.push(RECORDED);
    fs::read_to_string(file).ok()
}

struct Files<'a> {
    tracked: Option<&'a Table>,
    content: &'a (dyn Fn(&Path) -> Option<String> + Sync),
}

impl Files<'_> {
    fn state(&self, rel: &str, full: &Path) -> String {
        if let Some(digest) = self.tracked.and_then(|table| table.file_digest(rel)) {
            return digest;
        }
        match type_of(full) {
            "file" => (self.content)(full).unwrap_or_else(|| "?".to_owned()),
            kind => kind.to_owned(),
        }
    }
}

fn state(workspace: &Path, path: &str, kind: Kind, files: &Files<'_>) -> String {
    let mut text = String::new();
    let full = workspace.join(path);
    let _written = match kind {
        Kind::File => writeln!(text, "file {path} {}", files.state(path, &full)),
        Kind::Type => writeln!(text, "type {path} {}", type_of(&full)),
        Kind::List => writeln!(text, "list {path} {}", listing(&full).join("/")),
        Kind::Tree => {
            let mut found = Vec::new();
            tree(&full, "", &mut found);
            let mut out = Ok(());
            for rel in found {
                let inner = if path.is_empty() {
                    rel.clone()
                } else {
                    format!("{}/{rel}", path.trim_end_matches('/'))
                };
                out = out.and_then(|()| {
                    writeln!(
                        text,
                        "tree {path} {rel} {}",
                        files.state(&inner, &full.join(&rel))
                    )
                });
            }
            out
        }
    };
    text
}

fn type_of(path: &Path) -> &'static str {
    match fs::metadata(path) {
        Ok(meta) if meta.is_dir() => "dir",
        Ok(_) => "file",
        Err(_) => "missing",
    }
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| {
            let kind = entry.file_type().map_or("?", |kind| {
                if kind.is_dir() {
                    "d"
                } else if kind.is_symlink() {
                    "l"
                } else {
                    "f"
                }
            });
            format!("{}:{kind}", entry.file_name().to_string_lossy())
        })
        .collect();
    names.sort();
    names
}

fn tree(dir: &Path, prefix: &str, files: &mut Vec<String>) {
    for entry in listing(dir) {
        let Some((name, kind)) = entry.rsplit_once(':') else {
            continue;
        };
        let rel = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}/{name}")
        };
        if kind == "d" {
            tree(&dir.join(name), &rel, files);
        } else {
            files.push(rel);
        }
    }
}

struct Aliases<'a> {
    dirs: BTreeMap<String, Option<String>>,
    roots: &'a [PathBuf],
    workspace: &'a Path,
}

impl<'a> Aliases<'a> {
    fn new(workspace: &'a Path, roots: &'a [PathBuf]) -> Self {
        Self {
            dirs: BTreeMap::new(),
            roots,
            workspace,
        }
    }

    fn real(&mut self, path: &str) -> Option<String> {
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        let dir = if let Some(known) = self.dirs.get(parent) {
            known.clone()
        } else {
            let found = resolved(&self.workspace.join(parent))
                .and_then(|target| relative(&target, self.roots));
            let _known = self.dirs.insert(parent.to_owned(), found.clone());
            found
        }?;
        let mut target = joined(&dir, name);
        let full = self.workspace.join(&target);
        if fs::symlink_metadata(&full).is_ok_and(|meta| meta.file_type().is_symlink()) {
            target = relative(&resolved(&full)?, self.roots)?;
        }
        (target != path).then_some(target)
    }
}

fn stamp_of(output_base: &Path) -> Option<Stamp> {
    let external = modified(&output_base.join("external"))?;
    Some((external, modified(&output_base.join(IN_MEMORY_MARKERS))))
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

fn kind_of(path: &Path) -> Kind {
    if path.is_file() {
        Kind::File
    } else {
        Kind::Tree
    }
}

fn server_links_files(output_base: &Path) -> bool {
    let Ok(cmdline) = fs::read(output_base.join("server").join("cmdline")) else {
        return false;
    };
    cmdline
        .rsplit(|byte| *byte == 0)
        .find_map(|arg| match arg {
            b"--windows_enable_symlinks" | b"--windows_enable_symlinks=true" => Some(true),
            b"--nowindows_enable_symlinks" | b"--windows_enable_symlinks=false" => Some(false),
            _ => None,
        })
        .unwrap_or(false)
}

fn link_targets(path: &Path, targets: &mut Vec<PathBuf>) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_symlink() {
        if let Ok(target) = fs::read_link(path) {
            let target = path
                .parent()
                .map_or_else(|| target.clone(), |dir| dir.join(&target));
            targets.push(lexical(&target));
        }
    } else if meta.is_dir()
        && let Ok(entries) = fs::read_dir(path)
    {
        for entry in entries.flatten() {
            link_targets(&entry.path(), targets);
        }
    }
}

struct EntryLinks {
    added: bool,
    file: PathBuf,
    known: BTreeMap<String, Vec<PathBuf>>,
    used: BTreeMap<String, Vec<PathBuf>>,
}

impl EntryLinks {
    fn read(workspace: &Path) -> Self {
        let file = state::local_dir(workspace)
            .join(RULE_GRAPH)
            .join(ENTRY_LINKS);
        let known = fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            added: false,
            file,
            known,
            used: BTreeMap::new(),
        }
    }

    fn of(&mut self, entry: &Path, key: Option<String>) -> Vec<PathBuf> {
        if let Some(key) = &key
            && let Some(targets) = self
                .known
                .remove(key)
                .or_else(|| self.used.get(key).cloned())
        {
            let _used = self.used.insert(key.clone(), targets.clone());
            return targets;
        }
        let mut targets = Vec::new();
        link_targets(entry, &mut targets);
        targets.retain(|target| !target.starts_with(entry));
        if let Some(key) = key
            && targets.iter().all(|target| target.to_str().is_some())
        {
            self.added = true;
            let _used = self.used.insert(key, targets.clone());
        }
        targets
    }

    fn keep(self) {
        if !self.added && self.known.is_empty() {
            return;
        }
        let written = self.file.parent().map_or(Ok(()), fs::create_dir_all);
        drop(written.and_then(|()| {
            let text = serde_json::to_vec(&self.used).map_err(io::Error::other)?;
            dx_atomic_fs::write_atomic(&self.file, &text)
        }));
    }
}

fn workspace_path(
    spec: &str,
    homes: &BTreeMap<String, String>,
    roots: &[PathBuf],
) -> Option<String> {
    if let Some(label) = spec.strip_prefix("@@") {
        let (repo, path) = label.split_once("//")?;
        let home = if repo.is_empty() {
            ""
        } else {
            homes.get(repo)?.as_str()
        };
        return Some(joined(home, path));
    }
    let path = Path::new(spec);
    path.is_absolute()
        .then(|| inside(&lexical(path), roots))
        .flatten()
}

fn joined(dir: &str, path: &str) -> String {
    match (dir.is_empty(), path.is_empty()) {
        (true, _) => path.to_owned(),
        (false, true) => dir.to_owned(),
        (false, false) => format!("{dir}/{path}"),
    }
}

fn inside(target: &Path, roots: &[PathBuf]) -> Option<String> {
    relative(target, roots).or_else(|| relative(&resolved(target)?, roots))
}

fn resolved(path: &Path) -> Option<PathBuf> {
    let mut missing = Vec::new();
    let mut at = path;
    loop {
        if let Ok(real) = fs::canonicalize(at) {
            return Some(
                missing
                    .iter()
                    .rev()
                    .fold(real, |joined, part| joined.join(part)),
            );
        }
        missing.push(at.file_name()?);
        at = at.parent()?;
    }
}

fn relative(target: &Path, roots: &[PathBuf]) -> Option<String> {
    let rest = roots
        .iter()
        .find_map(|root| target.strip_prefix(root).ok())?;
    let parts: Vec<String> = rest
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(parts.join("/"))
}

fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                let _popped = out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

fn under(path: &str, dir: &str) -> bool {
    dir.is_empty()
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(next) = chars.next() {
        if next != '\\' {
            out.push(next);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicUsize, Ordering};
    use dx_os_sys_core::fs::{link_dir, symlink_file};
    use dx_test_scratch::write;

    const MAVEN: &str = "rules_jvm_external++maven+maven";
    const SNAPSHOT: &str = "+test_tags_sources+dx_test_tags_sources";
    const LOCAL: &str = "+local_repository+consumer_cc";
    const CACHED: &str = "+gen+stamp";
    const HUB: &str = "+hub+hub";
    const VENDORED: &str = "+vendor+headers";

    fn output_base(workspace: &Path) -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("dx-repo-watch-");
        let external = scratch.path().join("external");
        for (rel, text) in [
            ("third_party/jvm/maven_install.json", "{}\n"),
            ("docs/BUILD.bazel", ""),
            ("cc/consumer/BUILD.bazel", ""),
            ("tools/tree/deep/x.txt", "x\n"),
            ("abs/with space.txt", "a\n"),
            ("vendored/a.h", "int a;\n"),
            ("VERSION", "1\n"),
            ("stamped.txt", "1\n"),
        ] {
            write(workspace, rel, text).unwrap();
        }
        write(
            &external,
            &format!("@{MAVEN}.marker"),
            "abc\nFILE:@@//third_party/jvm/maven_install.json 0123\nENV:JAVA_HOME \nFILE:@@rules_jvm_external+//private:coursier.bzl 4567\n",
        )
        .unwrap();
        write(
            &external,
            &format!("@{SNAPSHOT}.marker"),
            "abc\nFILE:@@//docs DIR\nDIRENTS:@@//docs cdef\n",
        )
        .unwrap();
        write(&external.join(SNAPSHOT), "BUILD.bazel", "").unwrap();
        fs::create_dir_all(external.join(SNAPSHOT).join("snap/docs")).unwrap();
        symlink_file(
            &workspace.join("docs/BUILD.bazel"),
            &external.join(SNAPSHOT).join("snap/docs/BUILD.bazel.snap"),
        )
        .unwrap();
        link_dir(&workspace.join("cc/consumer"), &external.join(LOCAL)).unwrap();
        link_dir(workspace, &external.join("_main")).unwrap();
        let contents = scratch.path().join("cache/repos/v1/contents/ab");
        write(&contents, "1234/BUILD.bazel", "").unwrap();
        write(
            &contents,
            "1234.recorded_inputs",
            &format!(
                "0123\nREPO_MAPPING:{LOCAL},consumer {LOCAL}\nDIRTREE:@@//tools/tree 0123\nFILE:@@{LOCAL}//BUILD.bazel 4567\nFILE:{}/abs/with\\sspace.txt 89ab\nFILE:@@//VERSION 0123\n",
                workspace.display().to_string().replace('\\', "\\\\")
            ),
        )
        .unwrap();
        symlink_file(
            &workspace.join("stamped.txt"),
            &contents.join("1234/stamped.txt"),
        )
        .unwrap();
        link_dir(&contents.join("1234"), &external.join(CACHED)).unwrap();
        write(
            &external,
            &format!("@{HUB}.marker"),
            &format!("abc\nREPO:{CACHED} \n"),
        )
        .unwrap();
        write(&external, &format!("@{VENDORED}.marker"), "abc\nENV:CC \n").unwrap();
        write(&external.join(VENDORED), "BUILD.bazel", "").unwrap();
        symlink_file(
            &workspace.join("vendored/a.h"),
            &external.join(VENDORED).join("a.h"),
        )
        .unwrap();
        scratch
    }

    #[test]
    fn every_read_a_repo_records_or_links_names_the_repos_a_change_reaches() {
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-workspace-");
        let scratch = output_base(workspace.path());
        let watches = Watches::read(scratch.path(), workspace.path());
        for (path, adds, expected) in [
            ("third_party/jvm/maven_install.json", false, &[MAVEN][..]),
            ("docs/guide.md", false, &[]),
            ("docs/guide.md", true, &[SNAPSHOT]),
            ("docs/BUILD.bazel", false, &[SNAPSHOT]),
            ("tools/tree/deep/x.txt", false, &[CACHED, HUB]),
            ("cc/consumer/BUILD.bazel", false, &[CACHED, HUB, LOCAL]),
            ("cc/consumer/lib.cc", false, &[LOCAL]),
            ("abs/with space.txt", false, &[CACHED, HUB]),
            ("vendored/a.h", false, &[VENDORED]),
            ("VERSION", false, &[CACHED, HUB]),
            ("stamped.txt", false, &[CACHED, HUB]),
            ("src/main.rs", true, &[]),
        ] {
            let expected: BTreeSet<String> =
                expected.iter().map(|repo| (*repo).to_owned()).collect();
            assert_eq!(watches.watchers([(path, adds)]), expected, "{path} {adds}");
        }
        assert!(watches.holds(CACHED) && watches.holds(MAVEN) && watches.holds(LOCAL));
        assert!(!watches.holds("_main"));
    }

    #[test]
    fn a_linked_workspace_dir_that_was_deleted_or_moved_still_names_its_repo() {
        const INCLUDED: &str = "+inc+inc";
        for moved in [false, true] {
            let workspace = dx_test_scratch::tempdir("dx-repo-watch-gone-");
            let scratch = output_base(workspace.path());
            let external = scratch.path().join("external");
            write(&external, &format!("@{INCLUDED}.marker"), "abc\n").unwrap();
            fs::create_dir_all(external.join(INCLUDED)).unwrap();
            link_dir(
                &workspace.path().join("tools/tree"),
                &external.join(INCLUDED).join("tree"),
            )
            .unwrap();
            for dir in ["cc/consumer", "tools/tree"] {
                let from = workspace.path().join(dir);
                if moved {
                    fs::rename(&from, workspace.path().join(format!("{dir}_moved"))).unwrap();
                } else {
                    fs::remove_dir_all(&from).unwrap();
                }
            }
            let watches = Watches::read(scratch.path(), workspace.path());
            for (path, repo) in [
                ("cc/consumer/BUILD.bazel", LOCAL),
                ("tools/tree/deep/x.txt", INCLUDED),
            ] {
                assert!(
                    watches.watchers([(path, false)]).contains(repo),
                    "{path} moved={moved}"
                );
            }
        }
    }

    #[test]
    fn an_output_base_whose_file_links_may_be_copies_holds_no_repo_unless_bazel_links() {
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-copied-");
        write(workspace.path(), "VERSION", "1\n").unwrap();
        for (cmdline, links, held) in [
            (None, FileLinks::MaybeCopied, false),
            (
                Some("--nowindows_enable_symlinks"),
                FileLinks::MaybeCopied,
                false,
            ),
            (
                Some("--windows_enable_symlinks"),
                FileLinks::MaybeCopied,
                true,
            ),
            (
                Some("--windows_enable_symlinks\0--nowindows_enable_symlinks"),
                FileLinks::MaybeCopied,
                false,
            ),
            (None, FileLinks::Symlinked, true),
        ] {
            let scratch = dx_test_scratch::tempdir("dx-repo-watch-copied-base-");
            let external = scratch.path().join("external");
            write(&external, "@+gen+copy.marker", "abc\n").unwrap();
            write(&external, "+gen+copy/VERSION", "1\n").unwrap();
            if let Some(cmdline) = cmdline {
                write(
                    scratch.path(),
                    "server/cmdline",
                    &format!("bazel\0--max_idle_secs=1800\0{cmdline}"),
                )
                .unwrap();
            }
            let watches = Watches::read_on(scratch.path(), workspace.path(), links);
            assert_eq!(watches.holds("+gen+copy"), held, "{cmdline:?} {links:?}");
            assert_eq!(watches.holds_any(), held, "{cmdline:?} {links:?}");
            assert_eq!(
                watches.fetched().map(|table| table.live),
                held.then(|| BTreeSet::from(["+gen+copy".to_owned()])),
                "{cmdline:?} {links:?}"
            );
        }
    }

    #[test]
    fn only_a_listed_external_dir_says_which_repos_were_fetched() {
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-listed-");
        let cold = dx_test_scratch::tempdir("dx-repo-watch-listed-cold-");
        assert_eq!(
            Watches::read(cold.path(), workspace.path()).fetched(),
            Some(WatchTable::default())
        );
        let broken = dx_test_scratch::tempdir("dx-repo-watch-listed-broken-");
        write(broken.path(), "external", "").unwrap();
        assert_eq!(
            Watches::read(broken.path(), workspace.path()).fetched(),
            None
        );
    }

    #[test]
    fn a_remote_hit_kept_in_memory_watches_what_its_marker_copy_records() {
        const REMOTE: &str = "+remote+hit";
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-in-memory-");
        let scratch = output_base(workspace.path());
        fs::create_dir_all(scratch.path().join("external").join(REMOTE)).unwrap();
        write(
            &scratch.path().join(IN_MEMORY_MARKERS),
            REMOTE,
            "abc\nFILE:@@//VERSION 0123\nREPO:+gen+stamp \n",
        )
        .unwrap();
        let watches = Watches::read(scratch.path(), workspace.path());
        assert!(watches.holds(REMOTE));
        assert!(watches.watchers([("VERSION", false)]).contains(REMOTE));
        assert!(watches.watchers([("stamped.txt", false)]).contains(REMOTE));
        assert!(!watches.watchers([("docs/guide.md", true)]).contains(REMOTE));
        assert!(!watches.table().opaque.contains(REMOTE));
    }

    #[test]
    fn a_remote_hit_with_only_its_marker_copy_is_held() {
        const REMOTE: &str = "+remote+unlisted";
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-copy-only-");
        let scratch = output_base(workspace.path());
        write(
            &scratch.path().join(IN_MEMORY_MARKERS),
            REMOTE,
            "abc\nFILE:@@//VERSION 0123\n",
        )
        .unwrap();
        let watches = Watches::read(scratch.path(), workspace.path());
        assert!(watches.holds(REMOTE));
        assert!(watches.watchers([("VERSION", false)]).contains(REMOTE));
        assert!(!watches.watchers([("docs/guide.md", true)]).contains(REMOTE));
    }

    #[test]
    fn a_repo_dir_without_a_marker_or_a_marker_copy_reads_every_path() {
        const BARE: &str = "+remote+bare";
        const USER: &str = "+hub+user";
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-bare-");
        let scratch = output_base(workspace.path());
        let external = scratch.path().join("external");
        fs::create_dir_all(external.join(BARE)).unwrap();
        write(
            &external,
            &format!("@{USER}.marker"),
            &format!("abc\nREPO:{BARE} \n"),
        )
        .unwrap();
        let watches = Watches::read(scratch.path(), workspace.path());
        assert!(!watches.holds(BARE));
        let reached = watches.watchers([("docs/guide.md", false)]);
        assert!(
            reached.contains(BARE) && reached.contains(USER),
            "{reached:?}"
        );
        assert!(!reached.contains(MAVEN));
        assert!(watches.watchers([]).is_empty());
        let table = watches.fetched().unwrap();
        assert!(table.opaque.contains(BARE) && !table.live.contains(BARE));
        let content = |path: &Path| fs::read_to_string(path).ok();
        let lines = watches
            .table()
            .state_lines(workspace.path(), None, &content, &|_| None);
        for repo in [BARE, USER] {
            assert!(
                lines.contains(&format!("watch {repo} {OPAQUE}\n")),
                "{lines}"
            );
        }
        assert!(!lines.contains(&format!("watch {MAVEN} {OPAQUE}")));
    }

    #[test]
    fn a_cache_entry_without_recorded_inputs_reads_every_path() {
        const UNRECORDED: &str = "+remote+unrecorded";
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-unrecorded-");
        let scratch = output_base(workspace.path());
        let entry = scratch.path().join("cache/repos/v1/contents/cd/9999");
        write(&entry, "BUILD.bazel", "").unwrap();
        link_dir(&entry, &scratch.path().join("external").join(UNRECORDED)).unwrap();
        let watches = Watches::read(scratch.path(), workspace.path());
        assert!(!watches.holds(UNRECORDED));
        assert!(
            watches
                .watchers([("docs/guide.md", false)])
                .contains(UNRECORDED)
        );
        let table = watches.fetched().unwrap();
        assert!(table.opaque.contains(UNRECORDED) && !table.live.contains(UNRECORDED));
    }

    #[test]
    fn a_kept_table_takes_the_union_and_a_touched_repo_stays_opaque_until_written_again() {
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-merge-");
        let scratch = output_base(workspace.path());
        let now = Watches::read(scratch.path(), workspace.path());
        let mut kept = WatchTable::default();
        let _live = kept.live.insert(MAVEN.to_owned());
        let _recorded = kept.recorded.insert(
            MAVEN.to_owned(),
            Paths::from([("old/pom.xml".to_owned(), Kind::File)]),
        );
        let _cached = kept.live.insert(CACHED.to_owned());
        let _opaque = kept.opaque.insert(VENDORED.to_owned());
        let touched = kept.touched(&BTreeSet::from([CACHED.to_owned()]));
        assert!(touched.opaque.contains(CACHED) && !touched.live.contains(CACHED));
        let future = SystemTime::now() + core::time::Duration::from_secs(3600);
        let none = BTreeSet::new();
        let stale = now.merged_into(touched.clone(), future, &none).unwrap();
        for path in ["old/pom.xml", "third_party/jvm/maven_install.json"] {
            assert!(stale.watchers([(path, false)]).contains(MAVEN), "{path}");
        }
        assert!(stale.opaque.contains(CACHED) && stale.opaque.contains(VENDORED));
        assert!(stale.live.contains(LOCAL));
        let checked = now
            .merged_into(
                touched.clone(),
                future,
                &BTreeSet::from([CACHED.to_owned()]),
            )
            .unwrap();
        assert!(checked.live.contains(CACHED) && !checked.opaque.contains(CACHED));
        assert!(checked.opaque.contains(VENDORED));
        let fresh = now
            .merged_into(touched, SystemTime::UNIX_EPOCH, &none)
            .unwrap();
        assert!(fresh.live.contains(CACHED) && !fresh.opaque.contains(CACHED));
        assert!(fresh.live.contains(VENDORED) && !fresh.opaque.contains(VENDORED));
        assert!(fresh.watchers([("VERSION", false)]).contains(CACHED));
        let bare = dx_test_scratch::tempdir("dx-repo-watch-merge-bare-");
        fs::create_dir_all(bare.path().join("external").join(MAVEN)).unwrap();
        let kept_known = Watches::read(bare.path(), workspace.path())
            .merged_into(stale, SystemTime::UNIX_EPOCH, &none)
            .unwrap();
        assert!(kept_known.live.contains(MAVEN) && !kept_known.opaque.contains(MAVEN));
        let unseen = Watches::read(bare.path(), workspace.path())
            .merged_into(WatchTable::default(), SystemTime::UNIX_EPOCH, &none)
            .unwrap();
        assert!(unseen.opaque.contains(MAVEN));
    }

    #[test]
    fn a_workspace_reached_through_a_symlink_names_the_repos_that_link_into_it() {
        let real = dx_test_scratch::tempdir("dx-repo-watch-real-");
        let aliases = dx_test_scratch::tempdir("dx-repo-watch-alias-");
        let alias = aliases.path().join("workspace");
        link_dir(real.path(), &alias).unwrap();
        for (given, linked) in [(&alias, real.path()), (&real.path().to_path_buf(), &*alias)] {
            let scratch = output_base(linked);
            let watches = Watches::read(scratch.path(), given);
            for (path, expected) in [
                ("cc/consumer/lib.cc", &[LOCAL][..]),
                ("vendored/a.h", &[VENDORED]),
                ("abs/with space.txt", &[CACHED, HUB]),
                ("stamped.txt", &[CACHED, HUB]),
            ] {
                let expected: BTreeSet<String> =
                    expected.iter().map(|repo| (*repo).to_owned()).collect();
                assert_eq!(
                    watches.watchers([(path, false)]),
                    expected,
                    "{path} given {}",
                    given.display()
                );
            }
        }
    }

    #[test]
    fn a_cache_entry_is_walked_for_links_once() {
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-walk-");
        let scratch = output_base(workspace.path());
        let stamped = [("stamped.txt", false)];
        let reached = BTreeSet::from([CACHED.to_owned(), HUB.to_owned()]);
        assert_eq!(
            Watches::read(scratch.path(), workspace.path()).watchers(stamped),
            reached
        );
        fs::remove_file(
            scratch
                .path()
                .join("cache/repos/v1/contents/ab/1234/stamped.txt"),
        )
        .unwrap();
        assert_eq!(
            Watches::read(scratch.path(), workspace.path()).watchers(stamped),
            reached
        );
    }

    #[test]
    fn a_fetched_repo_is_walked_for_links_again_once_its_marker_changes() {
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-refetch-");
        let scratch = output_base(workspace.path());
        let external = scratch.path().join("external");
        let vendored = [("vendored/a.h", false)];
        let reads = || Watches::read(scratch.path(), workspace.path()).watchers(vendored);
        assert_eq!(reads(), BTreeSet::from([VENDORED.to_owned()]));
        fs::remove_file(external.join(VENDORED).join("a.h")).unwrap();
        assert_eq!(reads(), BTreeSet::from([VENDORED.to_owned()]));
        let marker = external.join(format!("@{VENDORED}.marker"));
        let fetched = fs::metadata(&marker).unwrap().modified().unwrap();
        let refetch = |text: &str, at: SystemTime| {
            write(&external, &format!("@{VENDORED}.marker"), text).unwrap();
            fs::File::options()
                .write(true)
                .open(&marker)
                .unwrap()
                .set_modified(at)
                .unwrap();
        };
        refetch(
            "abc\nENV:CC \n",
            fetched + core::time::Duration::from_secs(1),
        );
        assert!(reads().is_empty());
        symlink_file(
            &workspace.path().join("vendored/a.h"),
            &external.join(VENDORED).join("a.h"),
        )
        .unwrap();
        refetch(
            "abc\nENV:CXX \n",
            fetched + core::time::Duration::from_secs(1),
        );
        assert_eq!(reads(), BTreeSet::from([VENDORED.to_owned()]));
    }

    #[test]
    fn a_repo_whose_link_dangles_reads_what_the_other_entries_of_its_cache_dir_read() {
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-dangling-");
        let scratch = output_base(workspace.path());
        let external = scratch.path().join("external");
        let contents = scratch.path().join("cache/repos/v1/contents");
        link_dir(&contents.join("ab/gone"), &external.join("+gone+gone")).unwrap();
        link_dir(&contents.join("cd/gone"), &external.join("+lost+lost")).unwrap();
        write(
            &contents,
            "ab/5678.recorded_inputs",
            "0123\nFILE:@@//stamped.txt 0123\n",
        )
        .unwrap();
        let watches = Watches::read(scratch.path(), workspace.path());
        assert!(watches.holds("+gone+gone"));
        assert!(!watches.holds("+lost+lost"));
        for (path, gone) in [
            ("VERSION", true),
            ("stamped.txt", true),
            ("docs/guide.md", false),
        ] {
            let reached = watches.watchers([(path, false)]);
            assert_eq!(reached.contains("+gone+gone"), gone, "{path}");
            assert!(reached.contains("+lost+lost"), "{path}");
        }
    }

    #[test]
    fn a_local_repository_at_the_workspace_root_reads_every_path() {
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-root-");
        let scratch = dx_test_scratch::tempdir("dx-repo-watch-root-base-");
        let external = scratch.path().join("external");
        write(&external, "@+local_repository+self.marker", "abc\n").unwrap();
        link_dir(workspace.path(), &external.join("+local_repository+self")).unwrap();
        link_dir(workspace.path(), &external.join("_main")).unwrap();
        let watches = Watches::read(scratch.path(), workspace.path());
        assert_eq!(
            watches.watchers([("lib/x.cc", false)]),
            BTreeSet::from(["+local_repository+self".to_owned()])
        );
        assert!(watches.holds("+local_repository+self"));
    }

    #[test]
    fn state_lines_follow_recorded_reads_and_the_repos_each_repo_depends_on() {
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-state-");
        let scratch = output_base(workspace.path());
        let content = |path: &Path| fs::read_to_string(path).ok();
        let state = || {
            Watches::read(scratch.path(), workspace.path())
                .table()
                .state_lines(workspace.path(), None, &content, &|_| None)
        };
        let repos = |lines: &str| -> Vec<String> {
            lines
                .lines()
                .filter_map(|line| Some(line.strip_prefix("watch ")?.split_once(' ')?.0.to_owned()))
                .collect()
        };
        let before = state();
        assert_eq!(repos(&before), [CACHED, HUB, SNAPSHOT, VENDORED, MAVEN]);
        write(workspace.path(), "src/main.rs", "fn main() {}\n").unwrap();
        write(workspace.path(), "cc/consumer/lib.cc", "int b;\n").unwrap();
        assert_eq!(state(), before);
        write(workspace.path(), "VERSION", "2\n").unwrap();
        let after = state();
        let moved: Vec<&str> = after
            .lines()
            .filter(|line| !before.lines().any(|old| old == *line))
            .collect();
        assert_eq!(repos(&moved.join("\n")), [CACHED, HUB]);
    }

    #[test]
    fn a_record_line_dx_cannot_read_makes_its_repo_count_as_changed_by_any_edit() {
        let read = "abc\nFILE:@@//VERSION 0123\nENV:DX_VENDOR_MODE \n";
        for (marker, recorded, opaque) in [
            (read, "ENV:DX_VENDOR_MODE \\0", false),
            (
                "abc\nFILE:@@//VERSION 0123\nNEVER_UP_TO_DATE:x 1\n",
                "ENV:DX_VENDOR_MODE \\0",
                true,
            ),
            ("abc\nFILE:@@//VERSION\n", "ENV:DX_VENDOR_MODE \\0", true),
            ("abc\nnot a record line\n", "ENV:DX_VENDOR_MODE \\0", true),
            (read, "ENV:DX_VENDOR_MODE", true),
            (read, "ENV: \\0", true),
        ] {
            let workspace = dx_test_scratch::tempdir("dx-repo-watch-unread-");
            let scratch = output_base(workspace.path());
            write(
                &scratch.path().join("external"),
                &format!("@{VENDORED}.marker"),
                marker,
            )
            .unwrap();
            write(
                workspace.path(),
                LOCK,
                &serde_json::json!({"moduleExtensions": {"//:vendor.bzl%vendor": {"general": {
                    "recordedInputs": [recorded],
                    "generatedRepoSpecs": {"headers": {}},
                }}}})
                .to_string(),
            )
            .unwrap();
            let table = Watches::read(scratch.path(), workspace.path())
                .table()
                .clone();
            let row = format!("{marker:?} {recorded:?}");
            assert_eq!(table.opaque_repos().contains(VENDORED), opaque, "{row}");
            assert_eq!(
                table
                    .watchers([("docs/BUILD.bazel", false)])
                    .contains(VENDORED),
                opaque,
                "{row}"
            );
            assert!(
                table.watchers([("VERSION", false)]).contains(VENDORED),
                "{row}"
            );
            assert!(
                table.recorded_env_names().contains("DX_VENDOR_MODE"),
                "{row}"
            );
        }
    }

    #[test]
    fn a_repo_whose_recorded_env_var_changes_value_is_changed_with_its_dependents() {
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-env-");
        let scratch = output_base(workspace.path());
        let recorded = scratch
            .path()
            .join("cache/repos/v1/contents/ab/1234.recorded_inputs");
        let mut cached = fs::read_to_string(&recorded).unwrap();
        cached.push_str("ENV:DX_CACHE_FLAVOR \\0\n");
        write(recorded.parent().unwrap(), "1234.recorded_inputs", &cached).unwrap();
        write(
            workspace.path(),
            LOCK,
            &serde_json::json!({"moduleExtensions": {"//:vendor.bzl%vendor": {"general": {
                "recordedInputs": ["ENV:DX_VENDOR_MODE \\0", "FILE:@@//vendored/a.h 0"],
                "generatedRepoSpecs": {"headers": {}},
            }}}})
            .to_string(),
        )
        .unwrap();
        let table = Watches::read(scratch.path(), workspace.path())
            .table()
            .clone();
        assert_eq!(
            table.recorded_env_names(),
            BTreeSet::from(["CC", "DX_CACHE_FLAVOR", "DX_VENDOR_MODE", "JAVA_HOME"])
        );
        let build = |name: &str| (name == "CC").then(|| "gcc".to_owned());
        let saved = table.clone().with_env(&build);
        assert!(saved.env_changed(&build).is_empty());
        for (name, value, reached) in [
            ("CC", "clang", &[VENDORED][..]),
            ("DX_VENDOR_MODE", "fast", &[VENDORED][..]),
            ("DX_CACHE_FLAVOR", "dev", &[CACHED, HUB][..]),
            ("JAVA_HOME", "/jdk", &[MAVEN][..]),
        ] {
            let now = |asked: &str| {
                if asked == name {
                    Some(value.to_owned())
                } else {
                    build(asked)
                }
            };
            let changed = saved.env_changed(&now);
            let named: BTreeSet<&str> = changed
                .iter()
                .map(String::as_str)
                .filter(|repo| !saved.opaque_repos().contains(*repo))
                .collect();
            assert_eq!(named, reached.iter().copied().collect(), "{name}");
        }
        let unrelated = |asked: &str| {
            (asked == "DX_UNRELATED")
                .then(|| "1".to_owned())
                .or_else(|| build(asked))
        };
        assert!(saved.env_changed(&unrelated).is_empty());
        assert!(table.env_changed(&build).contains(VENDORED));
        let content = |path: &Path| fs::read_to_string(path).ok();
        let lines = |get: &dyn Fn(&str) -> Option<String>| {
            table.state_lines(workspace.path(), None, &content, get)
        };
        let clang = |asked: &str| (asked == "CC").then(|| "clang".to_owned());
        let (before, after) = (lines(&build), lines(&clang));
        let moved: Vec<&str> = after
            .lines()
            .filter(|line| !before.lines().any(|old| old == *line))
            .collect();
        assert_eq!(moved.len(), 1, "{moved:?}");
        assert!(
            moved[0].starts_with(&format!("watch {VENDORED} ")),
            "{moved:?}"
        );
    }

    #[test]
    fn a_touched_repo_still_answers_for_the_env_it_read() {
        let table: WatchTable = serde_json::from_value(serde_json::json!({
            "deps": {"+dep+user": ["+cc+repo"]},
            "env": {"+cc+repo": ["DX_TEST_CC"]},
            "live": ["+cc+repo", "+dep+user"],
        }))
        .unwrap();
        let gcc = |name: &str| (name == "DX_TEST_CC").then(|| "gcc".to_owned());
        let clang = |name: &str| (name == "DX_TEST_CC").then(|| "clang".to_owned());
        let touched = table
            .with_env(&gcc)
            .touched(&BTreeSet::from(["+cc+repo".to_owned()]));
        assert!(touched.opaque_repos().contains("+cc+repo"));
        assert!(touched.env_changed(&gcc).is_empty());
        assert!(touched.env_changed(&clang).contains("+cc+repo"));
        let saved = touched.with_env(&gcc);
        assert!(saved.env_changed(&clang).contains("+cc+repo"));
    }

    #[test]
    fn each_saved_table_salts_the_env_values_it_keeps() {
        let table: WatchTable = serde_json::from_value(serde_json::json!({
            "env": {"+cc+repo": ["DX_TEST_CC"]},
            "live": ["+cc+repo"],
        }))
        .unwrap();
        let gcc = |name: &str| (name == "DX_TEST_CC").then(|| "gcc".to_owned());
        let saved = |fresh: WatchTable| serde_json::to_value(fresh.with_env(&gcc)).unwrap();
        let (one, two) = (saved(table.clone()), saved(table));
        assert_ne!(one["salt"], two["salt"]);
        assert_ne!(one["seen"], two["seen"]);
        let digest = one["seen"]["DX_TEST_CC"].as_str().unwrap();
        assert_ne!(digest, dx_digest::sha256_hex(b"dx-repo-env\0gcc"));
        let kept: WatchTable = serde_json::from_value(one).unwrap();
        assert!(kept.env_changed(&gcc).is_empty());
        assert_eq!(
            serde_json::to_value(kept.clone().with_env(&gcc)).unwrap()["salt"],
            serde_json::to_value(&kept).unwrap()["salt"]
        );
    }

    #[test]
    fn a_tracked_read_takes_its_state_from_the_head_scan_and_untracked_reads_from_disk() {
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-tracked-");
        let root = workspace.path();
        write(root, "src/a.txt", "one\n").unwrap();
        write(root, "gen/b.txt", "one\n").unwrap();
        let table: WatchTable = serde_json::from_value(serde_json::json!({
            "live": ["+r+repo"],
            "recorded": {"+r+repo": [["src/a.txt", "File"], ["gen", "Tree"]]},
        }))
        .unwrap();
        let reads = AtomicUsize::new(0);
        let content = |path: &Path| {
            let _counted = reads.fetch_add(1, Ordering::Relaxed);
            fs::read_to_string(path).ok()
        };
        let state = |scan: &Table| table.state_lines(root, Some(scan), &content, &|_| None);
        let first = dx_tree_digest::digest_table::scan(root).unwrap();
        let before = state(&first);
        assert_eq!(reads.load(Ordering::Relaxed), 0);
        assert_eq!(before, state(&first));
        write(root, "src/a.txt", "two\n").unwrap();
        assert_eq!(state(&first), before);
        let edited = state(&dx_tree_digest::digest_table::scan(root).unwrap());
        assert_ne!(edited, before);
        fs::remove_file(root.join("gen/b.txt")).unwrap();
        let untracked = state(&Table::default());
        assert_eq!(reads.load(Ordering::Relaxed), 1);
        assert_ne!(untracked, edited);
        assert_eq!(
            table.state_lines(root, None, &content, &|_| None),
            untracked
        );
    }

    #[test]
    fn a_saved_table_names_each_repo_and_path_once_and_reads_back_whole() {
        let plain = serde_json::json!({
            "deps": {"+a+one": ["+b+two"], "+b+two": []},
            "env": {"+b+two": ["DX_TEST_CC"]},
            "linked": {"+b+two": [["src/gen", "Tree"]]},
            "live": ["+a+one", "+b+two"],
            "opaque": ["+b+two"],
            "recorded": {"+a+one": [["src/gen", "Type"], ["src/a.txt", "File"]]},
        });
        let table: WatchTable = serde_json::from_value(plain).unwrap();
        let saved = serde_json::to_string(&table).unwrap();
        for name in ["+a+one", "+b+two", "src/gen", "src/a.txt"] {
            assert_eq!(
                saved.matches(&format!("\"{name}\"")).count(),
                1,
                "{name} in {saved}"
            );
        }
        let read: WatchTable = serde_json::from_str(&saved).unwrap();
        assert_eq!(read, table);
        assert_eq!(serde_json::to_string(&read).unwrap(), saved);
        drop(
            serde_json::from_str::<WatchTable>(r#"{"live": [3], "names": ["+a+one"]}"#)
                .expect_err("an index past the names"),
        );
    }

    #[test]
    fn an_output_base_without_repos_watches_nothing() {
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-empty-");
        let watches = Watches::read(&workspace.path().join("missing"), workspace.path());
        assert!(watches.watchers([("docs/guide.md", true)]).is_empty());
        assert_eq!(
            watches
                .table()
                .state_lines(workspace.path(), None, &|_| None, &|_| None),
            ""
        );
        assert!(!watches.holds_any());
        let scratch = dx_test_scratch::tempdir("dx-repo-watch-main-only-");
        fs::create_dir_all(scratch.path().join("external")).unwrap();
        link_dir(workspace.path(), &scratch.path().join("external/_main")).unwrap();
        assert!(!Watches::read(scratch.path(), workspace.path()).holds_any());
    }

    #[test]
    fn the_memo_reads_an_output_base_again_once_a_repo_is_fetched_into_it() {
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-stale-");
        let output_base = dx_test_scratch::tempdir("dx-repo-watch-stale-base-");
        let external = output_base.path().join("external");
        write(&external, "@+a+one.marker", "abc\n").unwrap();
        let mtime = |time| {
            fs::File::open(&external)
                .unwrap()
                .set_modified(time)
                .unwrap();
        };
        mtime(SystemTime::UNIX_EPOCH);
        let memo = WatchMemo::default();
        let first = memo.read(output_base.path(), workspace.path());
        assert!(Rc::ptr_eq(
            &first,
            &memo.read(output_base.path(), workspace.path())
        ));
        write(&external, "@+a+two.marker", "abc\n").unwrap();
        mtime(SystemTime::UNIX_EPOCH + core::time::Duration::from_secs(1));
        let second = memo.read(output_base.path(), workspace.path());
        assert!(!first.holds("+a+two") && second.holds("+a+two"));
        let other = dx_test_scratch::tempdir("dx-repo-watch-stale-other-");
        assert!(!memo.read(other.path(), workspace.path()).holds_any());
    }

    #[test]
    fn the_memo_reads_an_output_base_again_once_a_remote_hit_writes_its_marker_copy() {
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-copy-stale-");
        let output_base = dx_test_scratch::tempdir("dx-repo-watch-copy-stale-base-");
        let external = output_base.path().join("external");
        write(&external, "@+a+one.marker", "abc\n").unwrap();
        let epoch = |dir: &Path| {
            fs::File::open(dir)
                .unwrap()
                .set_modified(SystemTime::UNIX_EPOCH)
                .unwrap();
        };
        epoch(&external);
        let memo = WatchMemo::default();
        let first = memo.read(output_base.path(), workspace.path());
        let copies = output_base.path().join(IN_MEMORY_MARKERS);
        write(&copies, "+a+two", "abc\nFILE:@@//VERSION 0123\n").unwrap();
        epoch(&external);
        let second = memo.read(output_base.path(), workspace.path());
        assert!(!first.holds("+a+two") && second.holds("+a+two"));
        epoch(&copies);
        assert!(Rc::ptr_eq(
            &memo.read(output_base.path(), workspace.path()),
            &memo.read(output_base.path(), workspace.path())
        ));
        write(&copies, "+a+three", "abc\n").unwrap();
        epoch(&external);
        assert!(
            memo.read(output_base.path(), workspace.path())
                .holds("+a+three")
        );
    }

    #[test]
    fn a_read_through_a_workspace_symlink_also_watches_what_the_link_points_at() {
        const READER: &str = "+reader+repo";
        let workspace = dx_test_scratch::tempdir("dx-repo-watch-symlink-");
        let root = workspace.path();
        write(root, "real/data.txt", "1\n").unwrap();
        symlink_file(&root.join("real/data.txt"), &root.join("link.txt")).unwrap();
        link_dir(&root.join("real"), &root.join("aliased")).unwrap();
        let output_base = dx_test_scratch::tempdir("dx-repo-watch-symlink-base-");
        write(
            &output_base.path().join("external"),
            &format!("@{READER}.marker"),
            "abc\nFILE:@@//link.txt 0123\nDIRTREE:@@//aliased 4567\n",
        )
        .unwrap();
        let watches = Watches::read(output_base.path(), root);
        for changed in [
            "link.txt",
            "real/data.txt",
            "aliased/data.txt",
            "real/new.txt",
        ] {
            assert!(
                watches.watchers([(changed, true)]).contains(READER),
                "{changed}"
            );
        }
        assert!(!watches.watchers([("other.txt", true)]).contains(READER));
    }

    #[test]
    fn a_repo_dropped_from_the_table_stays_while_a_kept_repo_reads_through_it() {
        let mut table = WatchTable::default();
        for repo in [CACHED, VENDORED, MAVEN, LOCAL] {
            let _live = table.live.insert(repo.to_owned());
            let _recorded = table.recorded.insert(
                repo.to_owned(),
                Paths::from([(format!("{repo}.txt"), Kind::File)]),
            );
        }
        for (repo, dep) in [(CACHED, VENDORED), (VENDORED, MAVEN)] {
            let _deps = table
                .deps
                .insert(repo.to_owned(), BTreeSet::from([dep.to_owned()]));
        }
        let dropped = BTreeSet::from([VENDORED.to_owned(), MAVEN.to_owned(), LOCAL.to_owned()]);
        let left = table.without(&dropped);
        assert!(!left.live.contains(LOCAL) && !left.recorded.contains_key(LOCAL));
        for repo in [CACHED, VENDORED, MAVEN] {
            assert!(left.live.contains(repo), "{repo}");
        }
        assert!(
            left.watchers([(&*format!("{MAVEN}.txt"), false)])
                .contains(CACHED)
        );
    }
}
