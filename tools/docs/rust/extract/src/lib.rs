//! Converts nightly rustdoc JSON into one validated `DocIr` shard.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::fmt::Write as _;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;

use documentation_ir::proto::{DocIr, Relations, SourceRef, Symbol, SymbolKind, Visibility};
use documentation_ir::tool;
use rustdoc_types::{
    Crate, FORMAT_VERSION, GenericArg, GenericArgs, GenericBound, GenericParamDef,
    GenericParamDefKind, Generics, Id, Item, ItemEnum, MacroKind, Path, StructKind, Term,
    TraitBoundModifier, Type, VariantKind, WherePredicate,
};
use std::collections::btree_map;

/// The inputs of one conversion.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Json.
    pub json: String,
    /// Package.
    pub package: String,
    /// Krate.
    pub krate: String,
    /// Srcs file.
    pub srcs_file: String,
    /// Generated.
    pub generated: Vec<String>,
    /// Out.
    pub out: String,
}

/// One crate source as the build sees it and as the docs show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// Exec path.
    pub exec_path: String,
    /// File.
    pub file: String,
    /// Generated.
    pub generated: bool,
}

/// Runs `rust_extract` with the arguments after its name and returns the exit code.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process(
        "rust_extract",
        usage(),
        parse,
        |options| match run(options) {
            error if error.is_empty() => Ok(()),
            error => Err(error),
        },
        args,
    )
}

/// The usage line shown for a rejected invocation.
#[must_use]
#[inline]
pub fn usage() -> &'static str {
    "usage: rust_extract --json FILE --package NAME --crate NAME --srcs-file FILE [--generated PATH]... --out FILE"
}

/// Parses argv into inputs, or returns the rejection text.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse(args: &[String]) -> Result<Options, String> {
    let mut flags = tool::flags(
        args,
        &[
            "--json",
            "--package",
            "--crate",
            "--srcs-file",
            "--generated",
            "--out",
        ],
    )?;
    Ok(Options {
        json: flags.one("--json")?,
        package: flags.one("--package")?,
        krate: flags.one("--crate")?,
        srcs_file: flags.one("--srcs-file")?,
        generated: flags.many("--generated"),
        out: flags.one("--out")?,
    })
}

/// Parses the tab-separated srcs file into crate sources.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse_sources(text: &str) -> Result<Vec<Source>, String> {
    let mut sources = Vec::new();
    for line in text.lines().filter(|line| !line.is_empty()) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [exec_path, file, generated] = fields.as_slice() else {
            return Err(format!("srcs line needs three fields: {line}"));
        };
        let generated = match *generated {
            "1" => true,
            "0" => false,
            other => return Err(format!("srcs line has a bad generated flag '{other}'")),
        };
        sources.push(Source {
            exec_path: exec_path.to_string(),
            file: file.to_string(),
            generated,
        });
    }
    Ok(sources)
}

/// Flags every source whose docs path is in `generated`; `rules_rust` symlinks plain srcs next to generated ones, so the file alone cannot tell them apart.
#[must_use]
#[inline]
pub fn mark_generated(sources: Vec<Source>, generated: &[String]) -> Vec<Source> {
    sources
        .into_iter()
        .map(|source| Source {
            generated: source.generated || generated.contains(&source.file),
            ..source
        })
        .collect()
}

/// Maps one rustdoc span file to its docs path, or None when the crate does not own it.
#[must_use]
#[inline]
pub fn map_source(sources: &[Source], span_file: &str) -> Option<(String, bool)> {
    let file = span_file.replace('\\', "/");
    let file = file.strip_prefix("./").unwrap_or(&file);
    for source in sources {
        if let Some(dir) = source.exec_path.strip_suffix('/') {
            let dir = format!("{dir}/");
            let at = if file.starts_with(&dir) {
                Some(0)
            } else {
                file.find(&format!("/{dir}")).map(|at| at + 1)
            };
            if let Some(at) = at
                && let Some(rest) = file.get(at + dir.len()..)
                && !rest.is_empty()
            {
                return Some((format!("{}{rest}", source.file), source.generated));
            }
        } else if file == source.exec_path || file.ends_with(&format!("/{}", source.exec_path)) {
            return Some((source.file.clone(), source.generated));
        }
    }
    None
}

/// Reads, converts and writes one shard, returning "" on success.
#[must_use]
#[inline]
pub fn run(options: &Options) -> String {
    let json = match fs::read_to_string(&options.json) {
        Ok(json) => json,
        Err(error) => return format!("cannot read rustdoc JSON '{}': {error}", options.json),
    };
    let srcs = match fs::read_to_string(&options.srcs_file) {
        Ok(srcs) => srcs,
        Err(error) => return format!("cannot read srcs file '{}': {error}", options.srcs_file),
    };
    let sources = match parse_sources(&srcs) {
        Ok(sources) => mark_generated(sources, &options.generated),
        Err(error) => return error,
    };
    let shard = match extract(&json, &options.package, &options.krate, &sources) {
        Ok(shard) => shard,
        Err(error) => return error,
    };
    tool::write_shard(&options.out, &shard)
        .err()
        .map(String::from)
        .unwrap_or_default()
}

/// Converts one rustdoc JSON text into a sorted shard.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn extract(
    json: &str,
    package: &str,
    krate: &str,
    sources: &[Source],
) -> Result<DocIr, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|error| format!("malformed rustdoc JSON: {error}"))?;
    let found = value
        .get("format_version")
        .and_then(serde_json::Value::as_u64);
    if found != Some(u64::from(FORMAT_VERSION)) {
        let found = found.map_or_else(|| "none".to_owned(), |v| v.to_string());
        return Err(format!(
            "rustdoc JSON format_version {found} is not the supported {FORMAT_VERSION}"
        ));
    }
    let parsed: Crate = serde_json::from_value(value)
        .map_err(|error| format!("malformed rustdoc JSON: {error}"))?;
    let root = parsed
        .index
        .get(&parsed.root)
        .ok_or_else(|| "rustdoc JSON has no root module".to_owned())?;
    if root.name.as_deref() != Some(krate) {
        return Err(format!(
            "rustdoc JSON documents '{}', not crate '{krate}'",
            root.name.as_deref().unwrap_or("")
        ));
    }
    let mut walker = Walker {
        krate: &parsed,
        prefix: format!("rust:{package}:"),
        sources,
        canonical: BTreeMap::new(),
        entries: Vec::new(),
        uses: VecDeque::new(),
        globs: VecDeque::new(),
        seen: BTreeSet::new(),
        aliases: Vec::new(),
    };
    walker.module(parsed.root, &[])?;
    walker.resolve_uses()?;
    let symbols = walker.finish()?;
    if symbols.is_empty() {
        return Err(format!("crate '{krate}' has no public API"));
    }
    Ok(DocIr {
        language: "rust".to_owned(),
        package: package.to_owned(),
        symbols,
    })
}

type Pos = (String, u64, u64);

struct Ref {
    id: Id,
    fallback: String,
}

struct Entry {
    base: String,
    rank: u8,
    tag: &'static str,
    forced: bool,
    pos: Pos,
    symbol: Symbol,
    owner: Option<Id>,
    implements: Vec<Ref>,
    relations: bool,
}

struct AliasCand {
    base: String,
    rank: u8,
    tag: &'static str,
    pos: Pos,
    target: Id,
    glob: bool,
}

#[derive(Clone, Copy)]
enum Cand<'x> {
    Entry(usize, &'x Entry),
    Alias(usize, &'x AliasCand),
}

fn kept_aliases(aliases: &[AliasCand]) -> BTreeMap<(&str, Id), (usize, &AliasCand)> {
    let mut kept: BTreeMap<(&str, Id), (usize, &AliasCand)> = BTreeMap::new();
    for (index, alias) in aliases.iter().enumerate() {
        match kept.entry((alias.base.as_str(), alias.target)) {
            btree_map::Entry::Vacant(slot) => {
                slot.insert((index, alias));
            }
            btree_map::Entry::Occupied(mut slot) => {
                if slot.get().1.glob && !alias.glob {
                    slot.insert((index, alias));
                }
            }
        }
    }
    kept
}

fn rank_of(cand: &Cand<'_>) -> u8 {
    match cand {
        Cand::Entry(_, e) => e.rank,
        Cand::Alias(_, a) => a.rank,
    }
}

fn surviving<'x>(base: &str, live: &[Cand<'x>]) -> Result<Vec<Cand<'x>>, String> {
    let mut survivors = Vec::new();
    for cand in live {
        if let Cand::Alias(_, alias) = cand {
            let rivals: Vec<&Cand<'_>> = live
                .iter()
                .filter(|other| {
                    !matches!((cand, other), (Cand::Alias(a, _), Cand::Alias(b, _)) if a == b)
                        && rank_of(other) == rank_of(cand)
                })
                .collect();
            if alias.glob {
                if !rivals.is_empty() {
                    continue;
                }
            } else if let Some(rival) = rivals
                .iter()
                .find(|r| !matches!(r, Cand::Alias(_, a) if a.glob))
            {
                let other = match rival {
                    Cand::Entry(_, e) => e.symbol.signature_text.clone(),
                    Cand::Alias(_, a) => format!("a re-export of {}", a.base),
                };
                return Err(format!(
                    "re-export name '{base}' collides with '{other}' in the same namespace"
                ));
            }
        }
        survivors.push(*cand);
    }
    Ok(survivors)
}

type FinalIds = (BTreeMap<usize, String>, BTreeMap<usize, String>);

fn assign_ids(entries: &[Entry], aliases: &[AliasCand]) -> Result<FinalIds, String> {
    let kept = kept_aliases(aliases);
    let mut groups: BTreeMap<&str, Vec<Cand<'_>>> = BTreeMap::new();
    for (index, entry) in entries.iter().enumerate() {
        groups
            .entry(entry.base.as_str())
            .or_default()
            .push(Cand::Entry(index, entry));
    }
    for (index, alias) in kept.into_values() {
        groups
            .entry(alias.base.as_str())
            .or_default()
            .push(Cand::Alias(index, alias));
    }
    let key_of = |cand: &Cand<'_>| match cand {
        Cand::Entry(_, e) => (e.rank, e.pos.clone(), e.tag),
        Cand::Alias(_, a) => (a.rank, a.pos.clone(), a.tag),
    };
    let mut final_entry: BTreeMap<usize, String> = BTreeMap::new();
    let mut final_alias: BTreeMap<usize, String> = BTreeMap::new();
    for (base, cands) in groups {
        let mut forced = Vec::new();
        let mut live = Vec::new();
        for cand in &cands {
            match cand {
                Cand::Entry(_, e) if e.forced => forced.push(*cand),
                Cand::Entry(..) | Cand::Alias(..) => live.push(*cand),
            }
        }
        let mut survivors = surviving(base, &live)?;
        survivors.sort_by_key(key_of);
        forced.sort_by_key(key_of);
        for (group, plain_first) in [(&survivors, true), (&forced, false)] {
            let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
            for (n, cand) in group.iter().enumerate() {
                let tag = key_of(cand).2;
                let id = if plain_first && n == 0 {
                    base.to_owned()
                } else {
                    let count = counts.entry(tag).or_insert(0);
                    *count += 1;
                    if *count == 1 {
                        format!("{base}@{tag}")
                    } else {
                        format!("{base}@{tag}-{count}")
                    }
                };
                match cand {
                    Cand::Entry(i, _) => {
                        final_entry.insert(*i, id);
                    }
                    Cand::Alias(i, _) => {
                        final_alias.insert(*i, id);
                    }
                }
            }
        }
    }
    Ok((final_entry, final_alias))
}

struct Walker<'a> {
    krate: &'a Crate,
    prefix: String,
    sources: &'a [Source],
    canonical: BTreeMap<Id, usize>,
    entries: Vec<Entry>,
    uses: VecDeque<(Id, Vec<String>, bool)>,
    globs: VecDeque<(Id, Vec<String>, bool)>,
    seen: BTreeSet<(Id, Vec<String>)>,
    aliases: Vec<AliasCand>,
}

impl<'a> Walker<'a> {
    fn item(&self, id: Id) -> Option<&'a Item> {
        self.krate.index.get(&id)
    }

    fn queue_use(&mut self, id: Id, path: Vec<String>, via_glob: bool) {
        let Some(ItemEnum::Use(import)) = self.item(id).map(|item| &item.inner) else {
            return;
        };
        if !self.seen.insert((id, path.clone())) {
            return;
        }
        if import.is_glob {
            self.globs.push_back((id, path, via_glob));
        } else {
            self.uses.push_back((id, path, via_glob));
        }
    }

    fn module(&mut self, id: Id, path: &[String]) -> Result<(), String> {
        let Some(ItemEnum::Module(module)) = self.item(id).map(|item| &item.inner) else {
            return Ok(());
        };
        for child in &module.items {
            let Some(item) = self.item(*child) else {
                continue;
            };
            if !is_public(item) {
                continue;
            }
            if matches!(item.inner, ItemEnum::Use(_)) {
                self.queue_use(*child, path.to_vec(), false);
            } else if let Some(name) = item.name.clone() {
                self.define(item, path, &name)?;
            }
        }
        Ok(())
    }

    fn define(&mut self, item: &'a Item, path: &[String], name: &str) -> Result<(), String> {
        if self.canonical.contains_key(&item.id) {
            return Ok(());
        }
        let Some(kind) = kind_of(&item.inner) else {
            return Ok(());
        };
        let segment = match &item.inner {
            ItemEnum::Macro(_) => format!("{name}!"),
            ItemEnum::ProcMacro(proc_macro) if proc_macro.kind == MacroKind::Bang => {
                format!("{name}!")
            }
            ItemEnum::Module(_)
            | ItemEnum::ExternCrate { name: _, rename: _ }
            | ItemEnum::Use(_)
            | ItemEnum::Union(_)
            | ItemEnum::Struct(_)
            | ItemEnum::StructField(_)
            | ItemEnum::Enum(_)
            | ItemEnum::Variant(_)
            | ItemEnum::Function(_)
            | ItemEnum::Trait(_)
            | ItemEnum::TraitAlias(_)
            | ItemEnum::Impl(_)
            | ItemEnum::TypeAlias(_)
            | ItemEnum::Constant {
                type_: _,
                const_: _,
            }
            | ItemEnum::Static(_)
            | ItemEnum::ExternType
            | ItemEnum::ProcMacro(_)
            | ItemEnum::Primitive(_)
            | ItemEnum::AssocConst {
                type_: _,
                value: _,
                default_unstable: _,
            }
            | ItemEnum::AssocType {
                generics: _,
                bounds: _,
                type_: _,
                default_unstable: _,
            } => name.to_owned(),
        };
        let mut qualified = path.to_vec();
        qualified.push(segment);
        let (rank, tag) = item_namespace(&item.inner);
        let base = self.id(&qualified);
        let signature = signature(item, name);
        let idx = self.push(item, base, (rank, tag), kind, signature, None)?;
        self.canonical.insert(item.id, idx);
        match &item.inner {
            ItemEnum::Module(_) => self.module(item.id, &qualified)?,
            ItemEnum::Struct(data) => {
                if let StructKind::Plain {
                    fields,
                    has_stripped_fields: _,
                } = &data.kind
                {
                    self.fields(fields, &qualified, item.id)?;
                }
                self.impls(&data.impls, &qualified, item.id)?;
            }
            ItemEnum::Union(data) => {
                self.fields(&data.fields, &qualified, item.id)?;
                self.impls(&data.impls, &qualified, item.id)?;
            }
            ItemEnum::Enum(data) => {
                for variant in &data.variants {
                    if let Some(variant) = self.item(*variant) {
                        self.member(variant, &qualified, Some(item.id), SymbolKind::EnumVariant)?;
                    }
                }
                self.impls(&data.impls, &qualified, item.id)?;
            }
            ItemEnum::Trait(data) => {
                for child in &data.items {
                    if let Some(child) = self.item(*child)
                        && let Some(kind) = member_kind(&child.inner)
                    {
                        self.member(child, &qualified, Some(item.id), kind)?;
                    }
                }
            }
            ItemEnum::ExternCrate { name: _, rename: _ }
            | ItemEnum::Use(_)
            | ItemEnum::StructField(_)
            | ItemEnum::Variant(_)
            | ItemEnum::Function(_)
            | ItemEnum::TraitAlias(_)
            | ItemEnum::Impl(_)
            | ItemEnum::TypeAlias(_)
            | ItemEnum::Constant {
                type_: _,
                const_: _,
            }
            | ItemEnum::Static(_)
            | ItemEnum::ExternType
            | ItemEnum::Macro(_)
            | ItemEnum::ProcMacro(_)
            | ItemEnum::Primitive(_)
            | ItemEnum::AssocConst {
                type_: _,
                value: _,
                default_unstable: _,
            }
            | ItemEnum::AssocType {
                generics: _,
                bounds: _,
                type_: _,
                default_unstable: _,
            } => {}
        }
        Ok(())
    }

    fn fields(&mut self, fields: &[Id], path: &[String], owner: Id) -> Result<(), String> {
        for field in fields {
            if let Some(field) = self.item(*field).filter(|field| is_public(field)) {
                self.member(field, path, Some(owner), SymbolKind::Field)?;
            }
        }
        Ok(())
    }

    fn impls(&mut self, impls: &[Id], path: &[String], owner: Id) -> Result<(), String> {
        let mut implements = Vec::new();
        for id in impls {
            let Some(ItemEnum::Impl(block)) = self.item(*id).map(|item| &item.inner) else {
                continue;
            };
            if block.is_synthetic || block.blanket_impl.is_some() || block.is_negative {
                continue;
            }
            if let Some(trait_) = &block.trait_ {
                implements.push(self.path_ref(trait_));
                continue;
            }
            for child in &block.items {
                let Some(child) = self.item(*child).filter(|child| is_public(child)) else {
                    continue;
                };
                if let Some(kind) = member_kind(&child.inner) {
                    self.member(child, path, Some(owner), kind)?;
                }
            }
        }
        if let Some(&idx) = self.canonical.get(&owner) {
            let entry = self
                .entries
                .get_mut(idx)
                .ok_or_else(|| format!("entry index {idx} out of range"))?;
            entry.implements = implements;
            entry.relations = true;
        }
        Ok(())
    }

    fn member(
        &mut self,
        item: &'a Item,
        path: &[String],
        owner: Option<Id>,
        kind: SymbolKind,
    ) -> Result<(), String> {
        let Some(name) = item.name.as_deref() else {
            return Ok(());
        };
        if self.canonical.contains_key(&item.id) {
            return Ok(());
        }
        let mut qualified = path.to_vec();
        qualified.push(name.to_owned());
        let base = self.id(&qualified);
        let namespace = member_namespace(kind);
        let idx = self.push(item, base, namespace, kind, signature(item, name), owner)?;
        self.canonical.insert(item.id, idx);
        Ok(())
    }

    fn push(
        &mut self,
        item: &Item,
        base: String,
        (rank, tag): (u8, &'static str),
        kind: SymbolKind,
        signature_text: String,
        owner: Option<Id>,
    ) -> Result<usize, String> {
        let source = self.source(item)?;
        let symbol = Symbol {
            kind: kind as i32,
            signature_text,
            doc_markdown: item.docs.clone().unwrap_or_default(),
            source,
            visibility: Visibility::Public as i32,
            ..Symbol::default()
        };
        self.entries.push(Entry {
            base,
            rank,
            tag,
            forced: false,
            pos: self.pos(item),
            symbol,
            owner,
            implements: Vec::new(),
            relations: false,
        });
        Ok(self.entries.len() - 1)
    }

    fn pos(&self, item: &Item) -> Pos {
        match item.span.as_ref() {
            Some(span) => {
                let file = span.filename.to_string_lossy();
                let file = map_source(self.sources, &file)
                    .map_or_else(|| file.to_string(), |(mapped, _)| mapped);
                (file, span.begin.0 as u64, span.begin.1 as u64)
            }
            None => (String::new(), 0, 0),
        }
    }

    fn source(&self, item: &Item) -> Result<Option<SourceRef>, String> {
        if item.crate_id != 0 {
            return Ok(None);
        }
        let Some(span) = item.span.as_ref() else {
            return Ok(None);
        };
        let span_file = span.filename.to_string_lossy();
        let (file, generated) = map_source(self.sources, &span_file).ok_or_else(|| {
            format!(
                "source '{span_file}' of '{}' is not a crate source",
                item_label(item)
            )
        })?;
        Ok(Some(SourceRef {
            file,
            line: span.begin.0 as u64,
            generated,
        }))
    }

    fn resolve_uses(&mut self) -> Result<(), String> {
        while let Some((use_id, path, via_glob)) =
            self.uses.pop_front().or_else(|| self.globs.pop_front())
        {
            let Some(item) = self.item(use_id) else {
                continue;
            };
            let ItemEnum::Use(import) = &item.inner else {
                continue;
            };
            let target = import.id.and_then(|id| self.item(id));
            if import.is_glob {
                let local = target.filter(|target| target.crate_id == 0);
                match local.map(|target| &target.inner) {
                    Some(ItemEnum::Module(module)) => {
                        for child in &module.items {
                            let Some(child) = self.item(*child).filter(|child| is_public(child))
                            else {
                                continue;
                            };
                            if matches!(child.inner, ItemEnum::Use(_)) {
                                self.queue_use(child.id, path.clone(), true);
                            } else if let Some(name) = child.name.clone() {
                                self.alias_or_define(child, &path, &name, item, true)?;
                            }
                        }
                    }
                    Some(ItemEnum::Enum(data)) => {
                        for variant in &data.variants {
                            let Some(variant) = self.item(*variant) else {
                                continue;
                            };
                            if let Some(name) = variant.name.clone() {
                                self.alias_or_define(variant, &path, &name, item, true)?;
                            }
                        }
                    }
                    _ => self.glob_symbol(item, import, &path)?,
                }
                continue;
            }
            match target {
                Some(target) if target.crate_id == 0 => {
                    self.alias_or_define(target, &path, &import.name, item, via_glob)?;
                }
                _ => {
                    let mut qualified = path.clone();
                    qualified.push(import.name.clone());
                    let base = self.id(&qualified);
                    let last = import.source.rsplit("::").next().unwrap_or("");
                    let signature = if last == import.name {
                        format!("pub use {};", import.source)
                    } else {
                        format!("pub use {} as {};", import.source, import.name)
                    };
                    let summary = import.id.and_then(|id| self.krate.paths.get(&id));
                    let kind = summary.map_or(SymbolKind::Unspecified, |summary| {
                        summary_kind(summary.kind)
                    });
                    let namespace =
                        summary.map_or((3, "item"), |summary| summary_namespace(summary.kind));
                    self.push(item, base, namespace, kind, signature, None)?;
                }
            }
        }
        Ok(())
    }

    fn glob_symbol(
        &mut self,
        item: &'a Item,
        import: &rustdoc_types::Use,
        path: &[String],
    ) -> Result<(), String> {
        let source = import.source.trim_end_matches("::*");
        let last = source.rsplit("::").next().unwrap_or("");
        let last = if last.is_empty() { "glob" } else { last };
        let mut qualified = path.to_vec();
        qualified.push(last.to_owned());
        let base = self.id(&qualified);
        let idx = self.push(
            item,
            base,
            (3, "glob"),
            SymbolKind::Unspecified,
            format!("pub use {source}::*;"),
            None,
        )?;
        self.entries
            .get_mut(idx)
            .ok_or_else(|| format!("entry index {idx} out of range"))?
            .forced = true;
        Ok(())
    }

    fn alias_or_define(
        &mut self,
        target: &'a Item,
        path: &[String],
        name: &str,
        use_item: &Item,
        glob: bool,
    ) -> Result<(), String> {
        if let Some(&idx) = self.canonical.get(&target.id) {
            let canonical = self
                .entries
                .get(idx)
                .ok_or_else(|| format!("entry index {idx} out of range"))?;
            let bang = if canonical.base.ends_with('!') {
                "!"
            } else {
                ""
            };
            let mut qualified = path.to_vec();
            qualified.push(format!("{name}{bang}"));
            let base = self.id(&qualified);
            if base != canonical.base {
                let alias = AliasCand {
                    base,
                    rank: canonical.rank,
                    tag: canonical.tag,
                    pos: self.pos(use_item),
                    target: target.id,
                    glob,
                };
                self.aliases.push(alias);
            }
            return Ok(());
        }
        if matches!(target.inner, ItemEnum::Variant(_)) {
            return self.member(target, path, None, SymbolKind::EnumVariant);
        }
        self.define(target, path, name)
    }

    fn id(&self, qualified: &[String]) -> String {
        format!("{}{}", self.prefix, qualified.join("."))
    }

    fn path_ref(&self, path: &Path) -> Ref {
        let split = self.krate.paths.get(&path.id).and_then(|summary| {
            summary
                .path
                .split_first()
                .filter(|(_, rest)| !rest.is_empty())
                .map(|(first, rest)| (summary.crate_id, first, rest))
        });
        let fallback = match split {
            Some((0, _, rest)) => format!("{}{}", self.prefix, rest.join(".")),
            Some((_, first, rest)) => format!("rust:{first}:{}", rest.join(".")),
            None => format!("rust::{}", path.path.replace("::", ".")),
        };
        Ref {
            id: path.id,
            fallback,
        }
    }

    fn finish(self) -> Result<Vec<Symbol>, String> {
        let Walker {
            entries,
            aliases,
            canonical,
            krate: _,
            prefix: _,
            sources: _,
            uses: _,
            globs: _,
            seen: _,
        } = self;
        let (final_entry, final_alias) = assign_ids(&entries, &aliases)?;
        if final_entry.len() != entries.len() {
            return Err("an entry was left without a final id".to_owned());
        }
        let resolve = |id: &Id| {
            let index = canonical.get(id)?;
            final_entry.get(index).cloned()
        };
        let mut reexported: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
        for (index, alias) in aliases.iter().enumerate() {
            if let (Some(id), Some(&target)) =
                (final_alias.get(&index), canonical.get(&alias.target))
            {
                reexported.entry(target).or_default().insert(id.clone());
            }
        }
        let mut symbols = Vec::with_capacity(entries.len());
        for (index, entry) in entries.into_iter().enumerate() {
            let mut symbol = entry.symbol;
            symbol.id = final_entry
                .get(&index)
                .cloned()
                .ok_or_else(|| format!("entry {index} has no final id"))?;
            let member_of: Vec<String> = entry.owner.iter().filter_map(&resolve).collect();
            let implements: BTreeSet<String> = entry
                .implements
                .iter()
                .map(|r| resolve(&r.id).unwrap_or_else(|| r.fallback.clone()))
                .collect();
            let reexported_as: Vec<String> = reexported
                .remove(&index)
                .map(|set| set.into_iter().collect())
                .unwrap_or_default();
            if entry.relations
                || !member_of.is_empty()
                || !implements.is_empty()
                || !reexported_as.is_empty()
            {
                symbol.relations = Some(Relations {
                    member_of,
                    implements: implements.into_iter().collect(),
                    reexported_as,
                });
            }
            symbols.push(symbol);
        }
        symbols.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(symbols)
    }
}

fn is_public(item: &Item) -> bool {
    item.visibility == rustdoc_types::Visibility::Public
}

fn item_label(item: &Item) -> String {
    item.name
        .clone()
        .unwrap_or_else(|| format!("item {}", item.id.0))
}

fn kind_of(inner: &ItemEnum) -> Option<SymbolKind> {
    Some(match inner {
        ItemEnum::Module(module) if module.is_stripped => return None,
        ItemEnum::Module(_) => SymbolKind::Module,
        ItemEnum::Struct(_) | ItemEnum::Union(_) | ItemEnum::ExternType => SymbolKind::Class,
        ItemEnum::Enum(_) => SymbolKind::Enum,
        ItemEnum::Function(_) => SymbolKind::Function,
        ItemEnum::Trait(_) | ItemEnum::TraitAlias(_) => SymbolKind::Interface,
        ItemEnum::TypeAlias(_) => SymbolKind::TypeAlias,
        ItemEnum::Constant {
            type_: _,
            const_: _,
        }
        | ItemEnum::Static(_) => SymbolKind::Constant,
        ItemEnum::Macro(_) | ItemEnum::ProcMacro(_) => SymbolKind::Macro,
        ItemEnum::ExternCrate { name: _, rename: _ }
        | ItemEnum::Use(_)
        | ItemEnum::StructField(_)
        | ItemEnum::Variant(_)
        | ItemEnum::Impl(_)
        | ItemEnum::Primitive(_)
        | ItemEnum::AssocConst {
            type_: _,
            value: _,
            default_unstable: _,
        }
        | ItemEnum::AssocType {
            generics: _,
            bounds: _,
            type_: _,
            default_unstable: _,
        } => return None,
    })
}

fn member_kind(inner: &ItemEnum) -> Option<SymbolKind> {
    Some(match inner {
        ItemEnum::Function(_) => SymbolKind::Method,
        ItemEnum::AssocConst {
            type_: _,
            value: _,
            default_unstable: _,
        } => SymbolKind::Constant,
        ItemEnum::AssocType {
            generics: _,
            bounds: _,
            type_: _,
            default_unstable: _,
        } => SymbolKind::TypeAlias,
        ItemEnum::Module(_)
        | ItemEnum::ExternCrate { name: _, rename: _ }
        | ItemEnum::Use(_)
        | ItemEnum::Union(_)
        | ItemEnum::Struct(_)
        | ItemEnum::StructField(_)
        | ItemEnum::Enum(_)
        | ItemEnum::Variant(_)
        | ItemEnum::Trait(_)
        | ItemEnum::TraitAlias(_)
        | ItemEnum::Impl(_)
        | ItemEnum::TypeAlias(_)
        | ItemEnum::Constant {
            type_: _,
            const_: _,
        }
        | ItemEnum::Static(_)
        | ItemEnum::ExternType
        | ItemEnum::Macro(_)
        | ItemEnum::ProcMacro(_)
        | ItemEnum::Primitive(_) => return None,
    })
}

fn item_namespace(inner: &ItemEnum) -> (u8, &'static str) {
    match inner {
        ItemEnum::Module(_) => (0, "mod"),
        ItemEnum::Struct(_) => (0, "struct"),
        ItemEnum::Union(_) => (0, "union"),
        ItemEnum::Enum(_) => (0, "enum"),
        ItemEnum::Trait(_) | ItemEnum::TraitAlias(_) => (0, "trait"),
        ItemEnum::TypeAlias(_) | ItemEnum::ExternType => (0, "type"),
        ItemEnum::Function(_) => (1, "fn"),
        ItemEnum::Constant {
            type_: _,
            const_: _,
        } => (1, "const"),
        ItemEnum::Static(_) => (1, "static"),
        ItemEnum::Macro(_) => (2, "macro"),
        ItemEnum::ProcMacro(proc_macro) => match proc_macro.kind {
            MacroKind::Bang => (2, "macro"),
            MacroKind::Attr => (2, "attr"),
            MacroKind::Derive => (2, "derive"),
        },
        ItemEnum::ExternCrate { name: _, rename: _ }
        | ItemEnum::Use(_)
        | ItemEnum::StructField(_)
        | ItemEnum::Variant(_)
        | ItemEnum::Impl(_)
        | ItemEnum::Primitive(_)
        | ItemEnum::AssocConst {
            type_: _,
            value: _,
            default_unstable: _,
        }
        | ItemEnum::AssocType {
            generics: _,
            bounds: _,
            type_: _,
            default_unstable: _,
        } => (3, "item"),
    }
}

fn member_namespace(kind: SymbolKind) -> (u8, &'static str) {
    match kind {
        SymbolKind::EnumVariant => (0, "variant"),
        SymbolKind::Field => (0, "field"),
        SymbolKind::TypeAlias => (1, "type"),
        SymbolKind::Constant => (2, "const"),
        SymbolKind::Unspecified
        | SymbolKind::Module
        | SymbolKind::Class
        | SymbolKind::Interface
        | SymbolKind::Function
        | SymbolKind::Method
        | SymbolKind::Property
        | SymbolKind::Enum
        | SymbolKind::Macro
        | SymbolKind::Variable
        | SymbolKind::Component
        | SymbolKind::Event
        | SymbolKind::Slot => (2, "method"),
    }
}

fn summary_namespace(kind: rustdoc_types::ItemKind) -> (u8, &'static str) {
    use rustdoc_types::ItemKind as K;
    match kind {
        K::Module => (0, "mod"),
        K::Struct => (0, "struct"),
        K::Union => (0, "union"),
        K::Enum => (0, "enum"),
        K::Trait | K::TraitAlias => (0, "trait"),
        K::TypeAlias | K::ExternType => (0, "type"),
        K::Function => (1, "fn"),
        K::Constant => (1, "const"),
        K::Static => (1, "static"),
        K::Macro => (2, "macro"),
        K::ProcAttribute => (2, "attr"),
        K::ProcDerive => (2, "derive"),
        K::ExternCrate
        | K::Use
        | K::StructField
        | K::Variant
        | K::Impl
        | K::AssocConst
        | K::AssocType
        | K::Primitive
        | K::Keyword
        | K::Attribute => (3, "item"),
    }
}

fn summary_kind(kind: rustdoc_types::ItemKind) -> SymbolKind {
    use rustdoc_types::ItemKind as K;
    match kind {
        K::Module => SymbolKind::Module,
        K::Struct | K::Union | K::ExternType => SymbolKind::Class,
        K::Enum => SymbolKind::Enum,
        K::Variant => SymbolKind::EnumVariant,
        K::Function => SymbolKind::Function,
        K::Trait | K::TraitAlias => SymbolKind::Interface,
        K::TypeAlias | K::AssocType => SymbolKind::TypeAlias,
        K::Constant | K::Static | K::AssocConst => SymbolKind::Constant,
        K::Macro | K::ProcAttribute | K::ProcDerive => SymbolKind::Macro,
        K::ExternCrate
        | K::Use
        | K::StructField
        | K::Impl
        | K::Primitive
        | K::Keyword
        | K::Attribute => SymbolKind::Unspecified,
    }
}

/// Returns the declaration text shown for one item.
#[must_use]
#[inline]
pub fn signature(item: &Item, name: &str) -> String {
    let vis = if is_public(item) { "pub " } else { "" };
    match &item.inner {
        ItemEnum::Module(_) => format!("{vis}mod {name}"),
        ItemEnum::Function(function) => function_signature(vis, name, function),
        ItemEnum::Struct(data) => {
            let head = format!("{vis}struct {name}{}", params(&data.generics.params));
            let clause = where_clause(&data.generics);
            match &data.kind {
                StructKind::Unit => format!("{head}{clause};"),
                StructKind::Tuple(fields) => {
                    format!("{head}({}){clause};", tuple_fields(item_fields(fields)))
                }
                StructKind::Plain {
                    fields: _,
                    has_stripped_fields: _,
                } => format!("{head}{clause} {{ .. }}"),
            }
        }
        ItemEnum::Union(data) => format!(
            "{vis}union {name}{}{} {{ .. }}",
            params(&data.generics.params),
            where_clause(&data.generics)
        ),
        ItemEnum::Enum(data) => format!(
            "{vis}enum {name}{}{} {{ .. }}",
            params(&data.generics.params),
            where_clause(&data.generics)
        ),
        ItemEnum::Variant(variant) => {
            let body = match &variant.kind {
                VariantKind::Plain => String::new(),
                VariantKind::Tuple(fields) => format!("({})", tuple_fields(item_fields(fields))),
                VariantKind::Struct {
                    fields: _,
                    has_stripped_fields: _,
                } => " { .. }".to_owned(),
            };
            let discriminant = variant
                .discriminant
                .as_ref()
                .map(|d| format!(" = {}", d.expr))
                .unwrap_or_default();
            format!("{name}{body}{discriminant}")
        }
        ItemEnum::StructField(field) => format!("{vis}{name}: {}", ty(field)),
        ItemEnum::Trait(data) => trait_signature(vis, name, data),
        ItemEnum::TraitAlias(data) => format!(
            "{vis}trait {name}{} = {}{};",
            params(&data.generics.params),
            bounds(&data.params),
            where_clause(&data.generics)
        ),
        ItemEnum::TypeAlias(alias) => format!(
            "{vis}type {name}{}{} = {};",
            params(&alias.generics.params),
            where_clause(&alias.generics),
            ty(&alias.type_)
        ),
        ItemEnum::Constant { type_, const_ } => {
            format!("{vis}const {name}: {} = {};", ty(type_), const_.expr)
        }
        ItemEnum::Static(data) => format!(
            "{vis}{}static {}{name}: {};",
            if data.is_unsafe { "unsafe " } else { "" },
            if data.is_mutable { "mut " } else { "" },
            ty(&data.type_)
        ),
        ItemEnum::Macro(text) => text.clone(),
        ItemEnum::ProcMacro(proc_macro) => match proc_macro.kind {
            MacroKind::Bang => format!("#[proc_macro] {name}!"),
            MacroKind::Attr => format!("#[proc_macro_attribute] {name}"),
            MacroKind::Derive => format!("#[proc_macro_derive({name})]"),
        },
        ItemEnum::ExternType => format!("{vis}type {name};"),
        ItemEnum::AssocConst {
            type_,
            value,
            default_unstable: _,
        } => match value {
            Some(value) => format!("{vis}const {name}: {} = {value};", ty(type_)),
            None => format!("{vis}const {name}: {};", ty(type_)),
        },
        ItemEnum::AssocType {
            generics,
            bounds: list,
            type_,
            default_unstable: _,
        } => assoc_type_signature(vis, name, generics, list, type_.as_ref()),
        ItemEnum::ExternCrate { name: _, rename: _ }
        | ItemEnum::Use(_)
        | ItemEnum::Impl(_)
        | ItemEnum::Primitive(_) => name.to_owned(),
    }
}

fn function_signature(vis: &str, name: &str, function: &rustdoc_types::Function) -> String {
    let header = &function.header;
    let mut text = String::from(vis);
    for (on, word) in [
        (header.is_const, "const "),
        (header.is_async, "async "),
        (header.is_unsafe, "unsafe "),
    ] {
        if on {
            text.push_str(word);
        }
    }
    if let Some(abi) = abi(&header.abi) {
        write!(text, "extern \"{abi}\" ").unwrap_or_default();
    }
    let inputs: Vec<String> = function
        .sig
        .inputs
        .iter()
        .map(|(arg, ty)| input(arg, ty))
        .chain(function.sig.is_c_variadic.then(|| "...".to_owned()))
        .collect();
    write!(
        text,
        "fn {name}{}({})",
        params(&function.generics.params),
        inputs.join(", ")
    )
    .unwrap_or_default();
    if let Some(output) = &function.sig.output {
        write!(text, " -> {}", ty(output)).unwrap_or_default();
    }
    text.push_str(&where_clause(&function.generics));
    text
}

fn trait_signature(vis: &str, name: &str, data: &rustdoc_types::Trait) -> String {
    let mut text = String::from(vis);
    if data.is_unsafe {
        text.push_str("unsafe ");
    }
    if data.is_auto {
        text.push_str("auto ");
    }
    write!(text, "trait {name}{}", params(&data.generics.params)).unwrap_or_default();
    if !data.bounds.is_empty() {
        write!(text, ": {}", bounds(&data.bounds)).unwrap_or_default();
    }
    text.push_str(&where_clause(&data.generics));
    text
}

fn assoc_type_signature(
    vis: &str,
    name: &str,
    generics: &Generics,
    list: &[GenericBound],
    type_: Option<&Type>,
) -> String {
    let mut text = format!("{vis}type {name}{}", params(&generics.params));
    if !list.is_empty() {
        write!(text, ": {}", bounds(list)).unwrap_or_default();
    }
    text.push_str(&where_clause(generics));
    if let Some(type_) = type_ {
        write!(text, " = {}", ty(type_)).unwrap_or_default();
    }
    text.push(';');
    text
}

fn item_fields(fields: &[Option<Id>]) -> Vec<bool> {
    fields.iter().map(Option::is_some).collect()
}

fn tuple_fields(visible: Vec<bool>) -> String {
    visible
        .into_iter()
        .map(|shown| if shown { ".." } else { "_" })
        .collect::<Vec<_>>()
        .join(", ")
}

fn abi(abi: &rustdoc_types::Abi) -> Option<String> {
    use rustdoc_types::Abi as A;
    let (name, unwind) = match abi {
        A::Rust => return None,
        A::C { unwind } => ("C", *unwind),
        A::Cdecl { unwind } => ("cdecl", *unwind),
        A::Stdcall { unwind } => ("stdcall", *unwind),
        A::Fastcall { unwind } => ("fastcall", *unwind),
        A::Aapcs { unwind } => ("aapcs", *unwind),
        A::Win64 { unwind } => ("win64", *unwind),
        A::SysV64 { unwind } => ("sysv64", *unwind),
        A::System { unwind } => ("system", *unwind),
        A::Other(name) => return Some(name.clone()),
    };
    Some(if unwind {
        format!("{name}-unwind")
    } else {
        name.to_owned()
    })
}

fn input(name: &str, type_: &Type) -> String {
    if name == "self" {
        match type_ {
            Type::Generic(generic) if generic == "Self" => return "self".to_owned(),
            Type::BorrowedRef {
                lifetime,
                is_mutable,
                type_: inner,
            } if matches!(inner.as_ref(), Type::Generic(g) if g == "Self") => {
                let lifetime = lifetime
                    .as_ref()
                    .map(|l| format!("{l} "))
                    .unwrap_or_default();
                let mutable = if *is_mutable { "mut " } else { "" };
                return format!("&{lifetime}{mutable}self");
            }
            Type::ResolvedPath(_)
            | Type::DynTrait(_)
            | Type::Generic(_)
            | Type::Primitive(_)
            | Type::FunctionPointer(_)
            | Type::Tuple(_)
            | Type::Slice(_)
            | Type::Array { type_: _, len: _ }
            | Type::Pat {
                type_: _,
                __pat_unstable_do_not_use: _,
            }
            | Type::ImplTrait(_)
            | Type::Infer
            | Type::RawPointer {
                is_mutable: _,
                type_: _,
            }
            | Type::BorrowedRef {
                lifetime: _,
                is_mutable: _,
                type_: _,
            }
            | Type::QualifiedPath {
                name: _,
                args: _,
                self_type: _,
                trait_: _,
            } => {}
        }
    }
    format!("{name}: {}", ty(type_))
}

fn params(list: &[GenericParamDef]) -> String {
    let shown: Vec<String> = list
        .iter()
        .filter(|param| {
            !matches!(
                param.kind,
                GenericParamDefKind::Type {
                    is_synthetic: true,
                    bounds: _,
                    default: _
                }
            )
        })
        .map(param)
        .collect();
    if shown.is_empty() {
        String::new()
    } else {
        format!("<{}>", shown.join(", "))
    }
}

fn param(param: &GenericParamDef) -> String {
    match &param.kind {
        GenericParamDefKind::Lifetime { outlives } if outlives.is_empty() => param.name.clone(),
        GenericParamDefKind::Lifetime { outlives } => {
            format!("{}: {}", param.name, outlives.join(" + "))
        }
        GenericParamDefKind::Type {
            bounds: list,
            default,
            is_synthetic: _,
        } => {
            let mut text = param.name.clone();
            if !list.is_empty() {
                write!(text, ": {}", bounds(list)).unwrap_or_default();
            }
            if let Some(default) = default {
                write!(text, " = {}", ty(default)).unwrap_or_default();
            }
            text
        }
        GenericParamDefKind::Const { type_, default } => {
            let mut text = format!("const {}: {}", param.name, ty(type_));
            if let Some(default) = default {
                write!(text, " = {default}").unwrap_or_default();
            }
            text
        }
    }
}

fn where_clause(generics: &Generics) -> String {
    if generics.where_predicates.is_empty() {
        return String::new();
    }
    let predicates: Vec<String> = generics
        .where_predicates
        .iter()
        .map(|predicate| match predicate {
            WherePredicate::BoundPredicate {
                type_,
                bounds: list,
                generic_params,
            } => format!("{}{}: {}", hrtb(generic_params), ty(type_), bounds(list)),
            WherePredicate::LifetimePredicate { lifetime, outlives } => {
                format!("{lifetime}: {}", outlives.join(" + "))
            }
            WherePredicate::EqPredicate { lhs, rhs } => format!("{} = {}", ty(lhs), term(rhs)),
        })
        .collect();
    format!(" where {}", predicates.join(", "))
}

fn hrtb(list: &[GenericParamDef]) -> String {
    if list.is_empty() {
        String::new()
    } else {
        let names: Vec<String> = list.iter().map(param).collect();
        format!("for<{}> ", names.join(", "))
    }
}

fn bounds(list: &[GenericBound]) -> String {
    list.iter()
        .map(|bound| match bound {
            GenericBound::TraitBound {
                trait_,
                generic_params,
                modifier,
            } => {
                let modifier = match modifier {
                    TraitBoundModifier::None => "",
                    TraitBoundModifier::Maybe => "?",
                    TraitBoundModifier::MaybeConst => "~const ",
                };
                format!("{}{modifier}{}", hrtb(generic_params), path(trait_))
            }
            GenericBound::Outlives(lifetime) => lifetime.clone(),
            GenericBound::Use(args) => {
                let names: Vec<String> = args
                    .iter()
                    .map(|arg| match arg {
                        rustdoc_types::PreciseCapturingArg::Lifetime(name)
                        | rustdoc_types::PreciseCapturingArg::Param(name) => name.clone(),
                    })
                    .collect();
                format!("use<{}>", names.join(", "))
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

fn path(path: &Path) -> String {
    match path.args.as_deref() {
        Some(args) => format!("{}{}", path.path, generic_args(args)),
        None => path.path.clone(),
    }
}

fn generic_args(args: &GenericArgs) -> String {
    match args {
        GenericArgs::AngleBracketed { args, constraints } => {
            let mut parts: Vec<String> = args
                .iter()
                .map(|arg| match arg {
                    GenericArg::Lifetime(lifetime) => lifetime.clone(),
                    GenericArg::Type(type_) => ty(type_),
                    GenericArg::Const(constant) => constant.expr.clone(),
                    GenericArg::Infer => "_".to_owned(),
                })
                .collect();
            for constraint in constraints {
                let args = constraint
                    .args
                    .as_deref()
                    .map(generic_args)
                    .unwrap_or_default();
                parts.push(match &constraint.binding {
                    rustdoc_types::AssocItemConstraintKind::Equality(value) => {
                        format!("{}{args} = {}", constraint.name, term(value))
                    }
                    rustdoc_types::AssocItemConstraintKind::Constraint(list) => {
                        format!("{}{args}: {}", constraint.name, bounds(list))
                    }
                });
            }
            if parts.is_empty() {
                String::new()
            } else {
                format!("<{}>", parts.join(", "))
            }
        }
        GenericArgs::Parenthesized { inputs, output } => {
            let inputs: Vec<String> = inputs.iter().map(ty).collect();
            match output {
                Some(output) => format!("({}) -> {}", inputs.join(", "), ty(output)),
                None => format!("({})", inputs.join(", ")),
            }
        }
        GenericArgs::ReturnTypeNotation => "(..)".to_owned(),
    }
}

fn term(value: &Term) -> String {
    match value {
        Term::Type(type_) => ty(type_),
        Term::Constant(constant) => constant.expr.clone(),
    }
}

/// Returns the source text of one type.
#[inline]
pub fn ty(type_: &Type) -> String {
    match type_ {
        Type::ResolvedPath(resolved) => path(resolved),
        Type::DynTrait(dyn_trait) => {
            let mut parts: Vec<String> = dyn_trait
                .traits
                .iter()
                .map(|poly| format!("{}{}", hrtb(&poly.generic_params), path(&poly.trait_)))
                .collect();
            if let Some(lifetime) = &dyn_trait.lifetime {
                parts.push(lifetime.clone());
            }
            format!("dyn {}", parts.join(" + "))
        }
        Type::Generic(name) | Type::Primitive(name) => name.clone(),
        Type::FunctionPointer(pointer) => {
            let mut text = hrtb(&pointer.generic_params);
            if pointer.header.is_unsafe {
                text.push_str("unsafe ");
            }
            if let Some(abi) = abi(&pointer.header.abi) {
                write!(text, "extern \"{abi}\" ").unwrap_or_default();
            }
            let inputs: Vec<String> = pointer
                .sig
                .inputs
                .iter()
                .map(|(name, type_)| {
                    if name.is_empty() || name == "_" {
                        ty(type_)
                    } else {
                        format!("{name}: {}", ty(type_))
                    }
                })
                .collect();
            write!(text, "fn({})", inputs.join(", ")).unwrap_or_default();
            if let Some(output) = &pointer.sig.output {
                write!(text, " -> {}", ty(output)).unwrap_or_default();
            }
            text
        }
        Type::Tuple(items) => match items.as_slice() {
            [only] => format!("({},)", ty(only)),
            _ => format!("({})", items.iter().map(ty).collect::<Vec<_>>().join(", ")),
        },
        Type::Slice(inner) => format!("[{}]", ty(inner)),
        Type::Array { type_, len } => format!("[{}; {len}]", ty(type_)),
        Type::Pat {
            type_,
            __pat_unstable_do_not_use: _,
        } => ty(type_),
        Type::ImplTrait(list) => format!("impl {}", bounds(list)),
        Type::Infer => "_".to_owned(),
        Type::RawPointer { is_mutable, type_ } => {
            format!(
                "*{} {}",
                if *is_mutable { "mut" } else { "const" },
                ty(type_)
            )
        }
        Type::BorrowedRef {
            lifetime,
            is_mutable,
            type_,
        } => {
            let lifetime = lifetime
                .as_ref()
                .map(|l| format!("{l} "))
                .unwrap_or_default();
            let mutable = if *is_mutable { "mut " } else { "" };
            format!("&{lifetime}{mutable}{}", ty(type_))
        }
        Type::QualifiedPath {
            name,
            args,
            self_type,
            trait_,
        } => {
            let args = args.as_deref().map(generic_args).unwrap_or_default();
            match trait_ {
                Some(trait_) => format!("<{} as {}>::{name}{args}", ty(self_type), path(trait_)),
                None => format!("{}::{name}{args}", ty(self_type)),
            }
        }
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
