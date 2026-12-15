extern crate alloc;

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
mod relativize;
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use core::fmt::{self, Write as _};

use alloc::collections::btree_map;
use documentation_ir::proto::{DocIr, Relations, SourceRef, Symbol, SymbolKind, Visibility};
use documentation_ir::tool::{self, FlagError, PathIoError, SourcesError, WriteShardError, path_io};

use rustdoc_types::{
    Crate, FORMAT_VERSION, GenericArg, GenericArgs, GenericBound, GenericParamDef,
    GenericParamDefKind, Generics, Id, Item, ItemEnum, MacroKind, Path, StructKind, Term,
    TraitBoundModifier, Type, VariantKind, WherePredicate,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub generated: Vec<String>,
    pub json: String,
    pub krate: String,
    pub out: String,
    pub package: String,
    pub srcs_file: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub exec_path: String,
    pub file: String,
    pub generated: bool,
}

#[derive(Debug)]
pub enum RustExtractError {
    Collision { base: String, other: String },
    EntryOutOfRange { index: usize },
    EntryWithoutId { index: usize },
    ForeignCrate { found: String, krate: String },
    FormatVersion { found: Option<u64> },
    Malformed(serde_json::Error),
    NoPublicApi { krate: String },
    NoRoot,
    NotCrateSource { file: String, item: String },
    Read(PathIoError),
    Sources(SourcesError),
    Write(WriteShardError),
}

impl fmt::Display for RustExtractError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Collision {
                ref base,
                ref other,
            } => write!(
                f,
                "re-export name '{base}' collides with '{other}' in the same namespace"
            ),
            Self::EntryOutOfRange { index } => write!(f, "entry index {index} out of range"),
            Self::EntryWithoutId { index } => write!(f, "entry {index} has no final id"),
            Self::ForeignCrate {
                ref found,
                ref krate,
            } => write!(f, "rustdoc JSON documents '{found}', not crate '{krate}'"),
            Self::FormatVersion { found: Some(found) } => write!(
                f,
                "rustdoc JSON format_version {found} is not the supported {FORMAT_VERSION}"
            ),
            Self::FormatVersion { found: None } => write!(
                f,
                "rustdoc JSON format_version none is not the supported {FORMAT_VERSION}"
            ),
            Self::Malformed(ref error) => write!(f, "malformed rustdoc JSON: {error}"),
            Self::NoPublicApi { ref krate } => write!(f, "crate '{krate}' has no public API"),
            Self::NoRoot => f.write_str("rustdoc JSON has no root module"),
            Self::NotCrateSource { ref file, ref item } => {
                write!(f, "source '{file}' of '{item}' is not a crate source")
            }
            Self::Read(ref error) => error.fmt(f),
            Self::Sources(ref error) => error.fmt(f),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl core::error::Error for RustExtractError {
    #[inline]
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match *self {
            Self::Malformed(ref error) => Some(error),
            Self::Read(ref error) => Some(error),
            Self::Sources(ref error) => Some(error),
            Self::Write(ref error) => Some(error),
            Self::Collision { .. }
            | Self::EntryOutOfRange { .. }
            | Self::EntryWithoutId { .. }
            | Self::ForeignCrate { .. }
            | Self::FormatVersion { .. }
            | Self::NoPublicApi { .. }
            | Self::NoRoot
            | Self::NotCrateSource { .. } => None,
        }
    }
}

type Pos = (String, u64, u64);

struct Ref {
    fallback: String,
    id: Id,
}

struct Entry {
    base: String,
    forced: bool,
    implements: Vec<Ref>,
    owner: Option<Id>,
    pos: Pos,
    rank: u8,
    relations: bool,
    symbol: Symbol,
    tag: &'static str,
}

struct AliasCand {
    base: String,
    glob: bool,
    pos: Pos,
    rank: u8,
    tag: &'static str,
    target: Id,
}

#[derive(Clone, Copy)]
enum Cand<'x> {
    Alias(usize, &'x AliasCand),
    Entry(usize, &'x Entry),
}

type FinalIds = (BTreeMap<usize, String>, BTreeMap<usize, String>);

struct Walker<'a> {
    aliases: Vec<AliasCand>,
    canonical: BTreeMap<Id, usize>,
    entries: Vec<Entry>,
    globs: VecDeque<(Id, Vec<String>, bool)>,
    krate: &'a Crate,
    prefix: String,
    seen: BTreeSet<(Id, Vec<String>)>,
    sources: &'a [Source],
    uses: VecDeque<(Id, Vec<String>, bool)>,
}

impl<'a> Walker<'a> {
    fn alias_or_define(
        &mut self,
        target: &'a Item,
        path: &[String],
        name: &str,
        use_item: &Item,
        glob: bool,
    ) -> Result<(), RustExtractError> {
        if let Some(&idx) = self.canonical.get(&target.id) {
            let canonical = self
                .entries
                .get(idx)
                .ok_or(RustExtractError::EntryOutOfRange { index: idx })?;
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

    fn define(
        &mut self,
        item: &'a Item,
        path: &[String],
        name: &str,
    ) -> Result<(), RustExtractError> {
        if self.canonical.contains_key(&item.id) {
            return Ok(());
        }
        let Some(kind) = kind_of(&item.inner) else {
            return Ok(());
        };
        let segment = match item.inner {
            ItemEnum::Macro(_) => format!("{name}!"),
            ItemEnum::ProcMacro(ref proc_macro) if proc_macro.kind == MacroKind::Bang => {
                format!("{name}!")
            }
            ItemEnum::Module(_)
            | ItemEnum::ExternCrate { .. }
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
            | ItemEnum::Constant { .. }
            | ItemEnum::Static(_)
            | ItemEnum::ExternType
            | ItemEnum::ProcMacro(_)
            | ItemEnum::Primitive(_)
            | ItemEnum::AssocConst { .. }
            | ItemEnum::AssocType { .. } => name.to_owned(),
        };
        let mut qualified = path.to_vec();
        qualified.push(segment);
        let (rank, tag) = item_namespace(&item.inner);
        let base = self.id(&qualified);
        let signature = signature(item, name);
        let idx = self.push(item, base, (rank, tag), kind, signature, None)?;
        let _unused = self.canonical.insert(item.id, idx);
        match item.inner {
            ItemEnum::Module(_) => self.module(item.id, &qualified)?,
            ItemEnum::Struct(ref data) => {
                if let StructKind::Plain { fields, .. } = &data.kind {
                    self.fields(fields, &qualified, item.id)?;
                }
                self.impls(&data.impls, &qualified, item.id)?;
            }
            ItemEnum::Union(ref data) => {
                self.fields(&data.fields, &qualified, item.id)?;
                self.impls(&data.impls, &qualified, item.id)?;
            }
            ItemEnum::Enum(ref data) => {
                for variant in &data.variants {
                    if let Some(variant) = self.item(*variant) {
                        self.member(variant, &qualified, Some(item.id), SymbolKind::EnumVariant)?;
                    }
                }
                self.impls(&data.impls, &qualified, item.id)?;
            }
            ItemEnum::Trait(ref data) => {
                for child in &data.items {
                    if let Some(child) = self.item(*child)
                        && let Some(child_kind) = member_kind(&child.inner)
                    {
                        self.member(child, &qualified, Some(item.id), child_kind)?;
                    }
                }
            }
            ItemEnum::ExternCrate { .. }
            | ItemEnum::Use(_)
            | ItemEnum::StructField(_)
            | ItemEnum::Variant(_)
            | ItemEnum::Function(_)
            | ItemEnum::TraitAlias(_)
            | ItemEnum::Impl(_)
            | ItemEnum::TypeAlias(_)
            | ItemEnum::Constant { .. }
            | ItemEnum::Static(_)
            | ItemEnum::ExternType
            | ItemEnum::Macro(_)
            | ItemEnum::ProcMacro(_)
            | ItemEnum::Primitive(_)
            | ItemEnum::AssocConst { .. }
            | ItemEnum::AssocType { .. } => {}
        }
        Ok(())
    }

    fn fields(
        &mut self,
        fields: &[Id],
        path: &[String],
        owner: Id,
    ) -> Result<(), RustExtractError> {
        for field in fields {
            if let Some(field) = self.item(*field).filter(|field| is_public(field)) {
                self.member(field, path, Some(owner), SymbolKind::Field)?;
            }
        }
        Ok(())
    }

    fn finish(self) -> Result<Vec<Symbol>, RustExtractError> {
        let Walker {
            entries,
            aliases,
            canonical,
            krate: _krate,
            prefix: _prefix,
            sources: _sources,
            uses: _uses,
            globs: _globs,
            seen: _seen,
        } = self;
        let (final_entry, final_alias) = assign_ids(&entries, &aliases)?;
        let resolve = |id: &Id| {
            let index = canonical.get(id)?;
            final_entry.get(index).cloned()
        };
        let mut reexported: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
        for (index, alias) in aliases.iter().enumerate() {
            if let (Some(id), Some(&target)) =
                (final_alias.get(&index), canonical.get(&alias.target))
            {
                let _unused = reexported.entry(target).or_default().insert(id.clone());
            }
        }
        let mut symbols = Vec::with_capacity(entries.len());
        for (index, entry) in entries.into_iter().enumerate() {
            let mut symbol = entry.symbol;
            symbol.id = final_entry
                .get(&index)
                .cloned()
                .ok_or(RustExtractError::EntryWithoutId { index })?;
            let member_of: Vec<String> = entry.owner.iter().filter_map(&resolve).collect();
            let implements: BTreeSet<String> = entry
                .implements
                .iter()
                .map(|item| resolve(&item.id).unwrap_or_else(|| item.fallback.clone()))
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
        symbols.sort_by(|item, right| item.id.cmp(&right.id));
        Ok(symbols)
    }

    fn glob_symbol(
        &mut self,
        item: &'a Item,
        import: &rustdoc_types::Use,
        path: &[String],
    ) -> Result<(), RustExtractError> {
        let source = import.source.trim_end_matches("::*");
        let tail = source.rsplit("::").next().unwrap_or("");
        let last = if tail.is_empty() { "glob" } else { tail };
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
            .ok_or(RustExtractError::EntryOutOfRange { index: idx })?
            .forced = true;
        Ok(())
    }

    fn id(&self, qualified: &[String]) -> String {
        format!("{}{}", self.prefix, qualified.join("."))
    }

    fn impls(&mut self, impls: &[Id], path: &[String], owner: Id) -> Result<(), RustExtractError> {
        let mut implements = Vec::new();
        for id in impls {
            let Some(ItemEnum::Impl(block)) = self.item(*id).map(|item| &item.inner) else {
                continue;
            };
            if block.is_synthetic || block.blanket_impl.is_some() || block.is_negative {
                continue;
            }
            if let Some(trait_) = block.trait_.as_ref() {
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
                .ok_or(RustExtractError::EntryOutOfRange { index: idx })?;
            entry.implements = implements;
            entry.relations = true;
        }
        Ok(())
    }

    fn item(&self, id: Id) -> Option<&'a Item> {
        self.krate.index.get(&id)
    }

    fn member(
        &mut self,
        item: &'a Item,
        path: &[String],
        owner: Option<Id>,
        kind: SymbolKind,
    ) -> Result<(), RustExtractError> {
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
        let _unused = self.canonical.insert(item.id, idx);
        Ok(())
    }

    fn module(&mut self, id: Id, path: &[String]) -> Result<(), RustExtractError> {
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

    fn path_ref(&self, path: &Path) -> Ref {
        let split = self.krate.paths.get(&path.id).and_then(|summary| {
            summary
                .path
                .split_first()
                .filter(|&(_, rest)| !rest.is_empty())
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

    fn pos(&self, item: &Item) -> Pos {
        match item.span.as_ref() {
            Some(span) => {
                let span_file = span.filename.to_string_lossy();
                let file = map_source(self.sources, &span_file)
                    .map_or_else(|| span_file.to_string(), |(mapped, _)| mapped);
                (
                    file,
                    u64::try_from(span.begin.0).unwrap_or(u64::MAX),
                    u64::try_from(span.begin.1).unwrap_or(u64::MAX),
                )
            }
            None => (String::new(), 0, 0),
        }
    }

    fn push(
        &mut self,
        item: &Item,
        base: String,
        (rank, tag): (u8, &'static str),
        kind: SymbolKind,
        signature_text: String,
        owner: Option<Id>,
    ) -> Result<usize, RustExtractError> {
        let source = self.source(item)?;
        let symbol = Symbol {
            kind: i32::from(kind),
            signature_text,
            doc_markdown: item.docs.clone().unwrap_or_default(),
            source,
            visibility: i32::from(Visibility::Public),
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

    fn resolve_uses(&mut self) -> Result<(), RustExtractError> {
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
                match local.map(|resolved| &resolved.inner) {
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
                    let _unused = self.push(item, base, namespace, kind, signature, None)?;
                }
            }
        }
        Ok(())
    }

    fn source(&self, item: &Item) -> Result<Option<SourceRef>, RustExtractError> {
        if item.crate_id != 0 {
            return Ok(None);
        }
        let Some(span) = item.span.as_ref() else {
            return Ok(None);
        };
        let span_file = span.filename.to_string_lossy();
        let (file, generated) = map_source(self.sources, &span_file).ok_or_else(|| {
            RustExtractError::NotCrateSource {
                file: span_file.to_string(),
                item: item_label(item),
            }
        })?;
        Ok(Some(SourceRef {
            file,
            line: u64::try_from(span.begin.0).unwrap_or(u64::MAX),
            generated,
        }))
    }
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    if let Some((first, rest)) = args.split_first()
        && first == "relativize"
    {
        return relativize::run_process(rest);
    }
    tool::run_process("rust_extract", usage(), parse, run, args)
}

#[must_use]
#[inline]
pub const fn usage() -> &'static str {
    "usage: rust_extract --json FILE --package NAME --crate NAME --srcs-file FILE [--generated PATH]... --out FILE"
}

#[inline]
pub fn parse(args: &[String]) -> Result<Options, FlagError> {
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

#[inline]
pub fn crate_sources(text: &str, generated: &[String]) -> Result<Vec<Source>, SourcesError> {
    Ok(tool::parse_sources(text)?
        .into_iter()
        .map(|source| Source {
            generated: source.generated || generated.contains(&source.rel),
            exec_path: source.exec_path,
            file: source.rel,
        })
        .collect())
}

#[must_use]
#[inline]
pub fn map_source(sources: &[Source], span_file: &str) -> Option<(String, bool)> {
    let normalized = span_file.replace('\\', "/");
    let file = normalized.strip_prefix("./").unwrap_or(&normalized);
    for source in sources {
        if let Some(dir) = source.exec_path.strip_suffix('/') {
            let prefixed = format!("{dir}/");
            let at = if file.starts_with(&prefixed) {
                Some(0)
            } else {
                file.find(&format!("/{prefixed}")).map(|at| at + 1)
            };
            if let Some(at) = at
                && let Some(rest) = file.get(at + prefixed.len()..)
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

#[inline]
pub fn run(options: &Options) -> Result<(), RustExtractError> {
    let json = path_io::read_to_string(std::path::Path::new(&options.json))
        .map_err(RustExtractError::Read)?;
    let srcs = path_io::read_to_string(std::path::Path::new(&options.srcs_file))
        .map_err(RustExtractError::Read)?;
    let sources =
        crate_sources(&srcs, &options.generated).map_err(RustExtractError::Sources)?;
    let shard = extract(&json, &options.package, &options.krate, &sources)?;
    tool::write_shard(&options.out, &shard).map_err(RustExtractError::Write)
}

#[inline]
pub fn extract(
    json: &str,
    package: &str,
    krate: &str,
    sources: &[Source],
) -> Result<DocIr, RustExtractError> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(RustExtractError::Malformed)?;
    let found = value
        .get("format_version")
        .and_then(serde_json::Value::as_u64);
    if found != Some(u64::from(FORMAT_VERSION)) {
        return Err(RustExtractError::FormatVersion { found });
    }
    let parsed: Crate = serde_json::from_value(value).map_err(RustExtractError::Malformed)?;
    let root = parsed
        .index
        .get(&parsed.root)
        .ok_or(RustExtractError::NoRoot)?;
    if root.name.as_deref() != Some(krate) {
        return Err(RustExtractError::ForeignCrate {
            found: root.name.clone().unwrap_or_default(),
            krate: krate.to_owned(),
        });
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
        return Err(RustExtractError::NoPublicApi {
            krate: krate.to_owned(),
        });
    }
    Ok(DocIr {
        language: "rust".to_owned(),
        package: package.to_owned(),
        symbols,
    })
}

fn kept_aliases(aliases: &[AliasCand]) -> BTreeMap<(&str, Id), (usize, &AliasCand)> {
    let mut kept: BTreeMap<(&str, Id), (usize, &AliasCand)> = BTreeMap::new();
    for (index, alias) in aliases.iter().enumerate() {
        match kept.entry((alias.base.as_str(), alias.target)) {
            btree_map::Entry::Vacant(slot) => {
                let _unused = slot.insert((index, alias));
            }
            btree_map::Entry::Occupied(mut slot) => {
                if slot.get().1.glob && !alias.glob {
                    let _unused = slot.insert((index, alias));
                }
            }
        }
    }
    kept
}

const fn rank_of(cand: &Cand<'_>) -> u8 {
    match *cand {
        Cand::Entry(_, entry) => entry.rank,
        Cand::Alias(_, alias) => alias.rank,
    }
}

fn surviving<'x>(base: &str, live: &[Cand<'x>]) -> Result<Vec<Cand<'x>>, RustExtractError> {
    let mut survivors = Vec::new();
    for cand in live {
        if let &Cand::Alias(_, alias) = cand {
            let rivals: Vec<&Cand<'_>> = live
                .iter()
                .filter(|other| {
                    !matches!((cand, *other), (&Cand::Alias(left, _), &Cand::Alias(right, _)) if left == right)
                        && rank_of(other) == rank_of(cand)
                })
                .collect();
            if alias.glob {
                if !rivals.is_empty() {
                    continue;
                }
            } else if let Some(rival) = rivals
                .iter()
                .find(|item| !matches!(item, &&&Cand::Alias(_, candidate) if candidate.glob))
            {
                let other = match **rival {
                    Cand::Entry(_, other_entry) => other_entry.symbol.signature_text.clone(),
                    Cand::Alias(_, other_alias) => format!("a re-export of {}", other_alias.base),
                };
                return Err(RustExtractError::Collision {
                    base: base.to_owned(),
                    other,
                });
            }
        }
        survivors.push(*cand);
    }
    Ok(survivors)
}

fn assign_ids(entries: &[Entry], aliases: &[AliasCand]) -> Result<FinalIds, RustExtractError> {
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
    let key_of = |cand: &Cand<'_>| match *cand {
        Cand::Entry(_, entry) => (entry.rank, entry.pos.clone(), entry.tag),
        Cand::Alias(_, alias) => (alias.rank, alias.pos.clone(), alias.tag),
    };
    let mut final_entry: BTreeMap<usize, String> = BTreeMap::new();
    let mut final_alias: BTreeMap<usize, String> = BTreeMap::new();
    for (base, cands) in groups {
        let mut forced = Vec::new();
        let mut live = Vec::new();
        for cand in &cands {
            match *cand {
                Cand::Entry(_, entry) if entry.forced => forced.push(*cand),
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
                match *cand {
                    Cand::Entry(i, _) => {
                        let _unused = final_entry.insert(i, id);
                    }
                    Cand::Alias(i, _) => {
                        let _unused = final_alias.insert(i, id);
                    }
                }
            }
        }
    }
    Ok((final_entry, final_alias))
}

fn is_public(item: &Item) -> bool {
    item.visibility == rustdoc_types::Visibility::Public
}

fn item_label(item: &Item) -> String {
    item.name
        .clone()
        .unwrap_or_else(|| format!("item {}", item.id.0))
}

const fn kind_of(inner: &ItemEnum) -> Option<SymbolKind> {
    Some(match *inner {
        ItemEnum::Module(ref module) if module.is_stripped => return None,
        ItemEnum::Module(_) => SymbolKind::Module,
        ItemEnum::Struct(_) | ItemEnum::Union(_) | ItemEnum::ExternType => SymbolKind::Class,
        ItemEnum::Enum(_) => SymbolKind::Enum,
        ItemEnum::Function(_) => SymbolKind::Function,
        ItemEnum::Trait(_) | ItemEnum::TraitAlias(_) => SymbolKind::Interface,
        ItemEnum::TypeAlias(_) => SymbolKind::TypeAlias,
        ItemEnum::Constant { .. } | ItemEnum::Static(_) => SymbolKind::Constant,
        ItemEnum::Macro(_) | ItemEnum::ProcMacro(_) => SymbolKind::Macro,
        ItemEnum::ExternCrate { .. }
        | ItemEnum::Use(_)
        | ItemEnum::StructField(_)
        | ItemEnum::Variant(_)
        | ItemEnum::Impl(_)
        | ItemEnum::Primitive(_)
        | ItemEnum::AssocConst { .. }
        | ItemEnum::AssocType { .. } => return None,
    })
}

const fn member_kind(inner: &ItemEnum) -> Option<SymbolKind> {
    Some(match *inner {
        ItemEnum::Function(_) => SymbolKind::Method,
        ItemEnum::AssocConst { .. } => SymbolKind::Constant,
        ItemEnum::AssocType { .. } => SymbolKind::TypeAlias,
        ItemEnum::Module(_)
        | ItemEnum::ExternCrate { .. }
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
        | ItemEnum::Constant { .. }
        | ItemEnum::Static(_)
        | ItemEnum::ExternType
        | ItemEnum::Macro(_)
        | ItemEnum::ProcMacro(_)
        | ItemEnum::Primitive(_) => return None,
    })
}

const fn item_namespace(inner: &ItemEnum) -> (u8, &'static str) {
    match *inner {
        ItemEnum::Module(_) => (0, "mod"),
        ItemEnum::Struct(_) => (0, "struct"),
        ItemEnum::Union(_) => (0, "union"),
        ItemEnum::Enum(_) => (0, "enum"),
        ItemEnum::Trait(_) | ItemEnum::TraitAlias(_) => (0, "trait"),
        ItemEnum::TypeAlias(_) | ItemEnum::ExternType => (0, "type"),
        ItemEnum::Function(_) => (1, "fn"),
        ItemEnum::Constant { .. } => (1, "const"),
        ItemEnum::Static(_) => (1, "static"),
        ItemEnum::Macro(_) => (2, "macro"),
        ItemEnum::ProcMacro(ref proc_macro) => match proc_macro.kind {
            MacroKind::Bang => (2, "macro"),
            MacroKind::Attr => (2, "attr"),
            MacroKind::Derive => (2, "derive"),
        },
        ItemEnum::ExternCrate { .. }
        | ItemEnum::Use(_)
        | ItemEnum::StructField(_)
        | ItemEnum::Variant(_)
        | ItemEnum::Impl(_)
        | ItemEnum::Primitive(_)
        | ItemEnum::AssocConst { .. }
        | ItemEnum::AssocType { .. } => (3, "item"),
    }
}

const fn member_namespace(kind: SymbolKind) -> (u8, &'static str) {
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

const fn summary_namespace(kind: rustdoc_types::ItemKind) -> (u8, &'static str) {
    use rustdoc_types::ItemKind as Kind;
    match kind {
        Kind::Module => (0, "mod"),
        Kind::Struct => (0, "struct"),
        Kind::Union => (0, "union"),
        Kind::Enum => (0, "enum"),
        Kind::Trait | Kind::TraitAlias => (0, "trait"),
        Kind::TypeAlias | Kind::ExternType => (0, "type"),
        Kind::Function => (1, "fn"),
        Kind::Constant => (1, "const"),
        Kind::Static => (1, "static"),
        Kind::Macro => (2, "macro"),
        Kind::ProcAttribute => (2, "attr"),
        Kind::ProcDerive => (2, "derive"),
        Kind::ExternCrate
        | Kind::Use
        | Kind::StructField
        | Kind::Variant
        | Kind::Impl
        | Kind::AssocConst
        | Kind::AssocType
        | Kind::Primitive
        | Kind::Keyword
        | Kind::Attribute => (3, "item"),
    }
}

const fn summary_kind(kind: rustdoc_types::ItemKind) -> SymbolKind {
    use rustdoc_types::ItemKind as Kind;
    match kind {
        Kind::Module => SymbolKind::Module,
        Kind::Struct | Kind::Union | Kind::ExternType => SymbolKind::Class,
        Kind::Enum => SymbolKind::Enum,
        Kind::Variant => SymbolKind::EnumVariant,
        Kind::Function => SymbolKind::Function,
        Kind::Trait | Kind::TraitAlias => SymbolKind::Interface,
        Kind::TypeAlias | Kind::AssocType => SymbolKind::TypeAlias,
        Kind::Constant | Kind::Static | Kind::AssocConst => SymbolKind::Constant,
        Kind::Macro | Kind::ProcAttribute | Kind::ProcDerive => SymbolKind::Macro,
        Kind::ExternCrate
        | Kind::Use
        | Kind::StructField
        | Kind::Impl
        | Kind::Primitive
        | Kind::Keyword
        | Kind::Attribute => SymbolKind::Unspecified,
    }
}

#[must_use]
#[inline]
pub fn signature(item: &Item, name: &str) -> String {
    let vis = if is_public(item) { "pub " } else { "" };
    match item.inner {
        ItemEnum::Module(_) => format!("{vis}mod {name}"),
        ItemEnum::Function(ref function) => function_signature(vis, name, function),
        ItemEnum::Struct(ref data) => {
            let head = format!("{vis}struct {name}{}", params(&data.generics.params));
            let clause = where_clause(&data.generics);
            match data.kind {
                StructKind::Unit => format!("{head}{clause};"),
                StructKind::Tuple(ref fields) => {
                    format!("{head}({}){clause};", tuple_fields(item_fields(fields)))
                }
                StructKind::Plain { .. } => format!("{head}{clause} {{ .. }}"),
            }
        }
        ItemEnum::Union(ref data) => format!(
            "{vis}union {name}{}{} {{ .. }}",
            params(&data.generics.params),
            where_clause(&data.generics)
        ),
        ItemEnum::Enum(ref data) => format!(
            "{vis}enum {name}{}{} {{ .. }}",
            params(&data.generics.params),
            where_clause(&data.generics)
        ),
        ItemEnum::Variant(ref variant) => {
            let body = match variant.kind {
                VariantKind::Plain => String::new(),
                VariantKind::Tuple(ref fields) => {
                    format!("({})", tuple_fields(item_fields(fields)))
                }
                VariantKind::Struct { .. } => " { .. }".to_owned(),
            };
            let discriminant = variant
                .discriminant
                .as_ref()
                .map(|discriminant| format!(" = {}", discriminant.expr))
                .unwrap_or_default();
            format!("{name}{body}{discriminant}")
        }
        ItemEnum::StructField(ref field) => format!("{vis}{name}: {}", ty(field)),
        ItemEnum::Trait(ref data) => trait_signature(vis, name, data),
        ItemEnum::TraitAlias(ref data) => format!(
            "{vis}trait {name}{} = {}{};",
            params(&data.generics.params),
            bounds(&data.params),
            where_clause(&data.generics)
        ),
        ItemEnum::TypeAlias(ref alias) => format!(
            "{vis}type {name}{}{} = {};",
            params(&alias.generics.params),
            where_clause(&alias.generics),
            ty(&alias.type_)
        ),
        ItemEnum::Constant {
            ref type_,
            ref const_,
        } => {
            format!("{vis}const {name}: {} = {};", ty(type_), const_.expr)
        }
        ItemEnum::Static(ref data) => format!(
            "{vis}{}static {}{name}: {};",
            if data.is_unsafe { "unsafe " } else { "" },
            if data.is_mutable { "mut " } else { "" },
            ty(&data.type_)
        ),
        ItemEnum::Macro(ref text) => text.clone(),
        ItemEnum::ProcMacro(ref proc_macro) => match proc_macro.kind {
            MacroKind::Bang => format!("#[proc_macro] {name}!"),
            MacroKind::Attr => format!("#[proc_macro_attribute] {name}"),
            MacroKind::Derive => format!("#[proc_macro_derive({name})]"),
        },
        ItemEnum::ExternType => format!("{vis}type {name};"),
        ItemEnum::AssocConst {
            ref type_,
            ref value,
            ..
        } => match *value {
            Some(ref value) => format!("{vis}const {name}: {} = {value};", ty(type_)),
            None => format!("{vis}const {name}: {};", ty(type_)),
        },
        ItemEnum::AssocType {
            ref generics,
            bounds: ref list,
            ref type_,
            ..
        } => assoc_type_signature(vis, name, generics, list, type_.as_ref()),
        ItemEnum::ExternCrate { .. }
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
        .map(|entry| {
            let (arg, arg_ty) = (&entry.0, &entry.1);
            input(arg, arg_ty)
        })
        .chain(function.sig.is_c_variadic.then(|| "...".to_owned()))
        .collect();
    write!(
        text,
        "fn {name}{}({})",
        params(&function.generics.params),
        inputs.join(", ")
    )
    .unwrap_or_default();
    if let Some(output) = function.sig.output.as_ref() {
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
    use rustdoc_types::Abi as AbiKind;
    let (name, unwind) = match *abi {
        AbiKind::Rust => return None,
        AbiKind::C { unwind } => ("C", unwind),
        AbiKind::Cdecl { unwind } => ("cdecl", unwind),
        AbiKind::Stdcall { unwind } => ("stdcall", unwind),
        AbiKind::Fastcall { unwind } => ("fastcall", unwind),
        AbiKind::Aapcs { unwind } => ("aapcs", unwind),
        AbiKind::Win64 { unwind } => ("win64", unwind),
        AbiKind::SysV64 { unwind } => ("sysv64", unwind),
        AbiKind::System { unwind } => ("system", unwind),
        AbiKind::Other(ref name) => return Some(name.clone()),
    };
    Some(if unwind {
        format!("{name}-unwind")
    } else {
        name.to_owned()
    })
}

fn input(name: &str, type_: &Type) -> String {
    if name == "self" {
        match *type_ {
            Type::Generic(ref generic) if generic == "Self" => return "self".to_owned(),
            Type::BorrowedRef {
                ref lifetime,
                ref is_mutable,
                type_: ref inner,
            } if matches!(inner.as_ref(), Type::Generic(generic) if generic == "Self") => {
                let lifetime_text = lifetime
                    .as_ref()
                    .map(|item| format!("{item} "))
                    .unwrap_or_default();
                let mutable = if *is_mutable { "mut " } else { "" };
                return format!("&{lifetime_text}{mutable}self");
            }
            Type::ResolvedPath(_)
            | Type::DynTrait(_)
            | Type::Generic(_)
            | Type::Primitive(_)
            | Type::FunctionPointer(_)
            | Type::Tuple(_)
            | Type::Slice(_)
            | Type::Array { .. }
            | Type::Pat { .. }
            | Type::ImplTrait(_)
            | Type::Infer
            | Type::RawPointer { .. }
            | Type::BorrowedRef { .. }
            | Type::QualifiedPath { .. } => {}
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
                    ..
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
    match param.kind {
        GenericParamDefKind::Lifetime { ref outlives } if outlives.is_empty() => param.name.clone(),
        GenericParamDefKind::Lifetime { ref outlives } => {
            format!("{}: {}", param.name, outlives.join(" + "))
        }
        GenericParamDefKind::Type {
            bounds: ref list,
            ref default,
            is_synthetic: _is_synthetic,
        } => {
            let mut text = param.name.clone();
            if !list.is_empty() {
                write!(text, ": {}", bounds(list)).unwrap_or_default();
            }
            if let Some(default) = default.as_ref() {
                write!(text, " = {}", ty(default)).unwrap_or_default();
            }
            text
        }
        GenericParamDefKind::Const {
            ref type_,
            ref default,
        } => {
            let mut text = format!("const {}: {}", param.name, ty(type_));
            if let Some(default) = default.as_ref() {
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
        .map(|predicate| match *predicate {
            WherePredicate::BoundPredicate {
                ref type_,
                bounds: ref list,
                ref generic_params,
            } => format!("{}{}: {}", hrtb(generic_params), ty(type_), bounds(list)),
            WherePredicate::LifetimePredicate {
                ref lifetime,
                ref outlives,
            } => {
                format!("{lifetime}: {}", outlives.join(" + "))
            }
            WherePredicate::EqPredicate { ref lhs, ref rhs } => {
                format!("{} = {}", ty(lhs), term(rhs))
            }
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
        .map(|bound| match *bound {
            GenericBound::TraitBound {
                ref trait_,
                ref generic_params,
                ref modifier,
            } => {
                let marker = match *modifier {
                    TraitBoundModifier::None => "",
                    TraitBoundModifier::Maybe => "?",
                    TraitBoundModifier::MaybeConst => "~const ",
                };
                format!("{}{marker}{}", hrtb(generic_params), path(trait_))
            }
            GenericBound::Outlives(ref lifetime) => lifetime.clone(),
            GenericBound::Use(ref args) => {
                let names: Vec<String> = args
                    .iter()
                    .map(|arg| match *arg {
                        rustdoc_types::PreciseCapturingArg::Lifetime(ref name)
                        | rustdoc_types::PreciseCapturingArg::Param(ref name) => name.clone(),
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
    match *args {
        GenericArgs::AngleBracketed {
            ref args,
            ref constraints,
        } => {
            let mut parts: Vec<String> = args
                .iter()
                .map(|arg| match *arg {
                    GenericArg::Lifetime(ref lifetime) => lifetime.clone(),
                    GenericArg::Type(ref type_) => ty(type_),
                    GenericArg::Const(ref constant) => constant.expr.clone(),
                    GenericArg::Infer => "_".to_owned(),
                })
                .collect();
            for constraint in constraints {
                let constraint_args = constraint
                    .args
                    .as_deref()
                    .map(generic_args)
                    .unwrap_or_default();
                parts.push(match constraint.binding {
                    rustdoc_types::AssocItemConstraintKind::Equality(ref value) => {
                        format!("{}{constraint_args} = {}", constraint.name, term(value))
                    }
                    rustdoc_types::AssocItemConstraintKind::Constraint(ref list) => {
                        format!("{}{constraint_args}: {}", constraint.name, bounds(list))
                    }
                });
            }
            if parts.is_empty() {
                String::new()
            } else {
                format!("<{}>", parts.join(", "))
            }
        }
        GenericArgs::Parenthesized {
            ref inputs,
            ref output,
        } => {
            let input_text: Vec<String> = inputs.iter().map(ty).collect();
            match output.as_ref() {
                Some(output) => format!("({}) -> {}", input_text.join(", "), ty(output)),
                None => format!("({})", input_text.join(", ")),
            }
        }
        GenericArgs::ReturnTypeNotation => "(..)".to_owned(),
    }
}

fn term(value: &Term) -> String {
    match *value {
        Term::Type(ref type_) => ty(type_),
        Term::Constant(ref constant) => constant.expr.clone(),
    }
}

#[inline]
pub fn ty(type_: &Type) -> String {
    match *type_ {
        Type::ResolvedPath(ref resolved) => path(resolved),
        Type::DynTrait(ref dyn_trait) => {
            let mut parts: Vec<String> = dyn_trait
                .traits
                .iter()
                .map(|poly| format!("{}{}", hrtb(&poly.generic_params), path(&poly.trait_)))
                .collect();
            if let Some(lifetime) = dyn_trait.lifetime.as_ref() {
                parts.push(lifetime.clone());
            }
            format!("dyn {}", parts.join(" + "))
        }
        Type::Generic(ref name) | Type::Primitive(ref name) => name.clone(),
        Type::FunctionPointer(ref pointer) => {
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
                .map(|entry| {
                    let (name, arg_ty) = (&entry.0, &entry.1);
                    if name.is_empty() || name == "_" {
                        ty(arg_ty)
                    } else {
                        format!("{name}: {}", ty(arg_ty))
                    }
                })
                .collect();
            write!(text, "fn({})", inputs.join(", ")).unwrap_or_default();
            if let Some(output) = pointer.sig.output.as_ref() {
                write!(text, " -> {}", ty(output)).unwrap_or_default();
            }
            text
        }
        Type::Tuple(ref items) => match items.as_slice() {
            [only] => format!("({},)", ty(only)),
            _ => format!("({})", items.iter().map(ty).collect::<Vec<_>>().join(", ")),
        },
        Type::Slice(ref inner) => format!("[{}]", ty(inner)),
        Type::Array { ref type_, ref len } => format!("[{}; {len}]", ty(type_)),
        Type::Pat { ref type_, .. } => ty(type_),
        Type::ImplTrait(ref list) => format!("impl {}", bounds(list)),
        Type::Infer => "_".to_owned(),
        Type::RawPointer {
            ref is_mutable,
            ref type_,
        } => {
            format!(
                "*{} {}",
                if *is_mutable { "mut" } else { "const" },
                ty(type_)
            )
        }
        Type::BorrowedRef {
            ref lifetime,
            ref is_mutable,
            ref type_,
        } => {
            let lifetime_text = lifetime
                .as_ref()
                .map(|item| format!("{item} "))
                .unwrap_or_default();
            let mutable = if *is_mutable { "mut " } else { "" };
            format!("&{lifetime_text}{mutable}{}", ty(type_))
        }
        Type::QualifiedPath {
            ref name,
            ref args,
            ref self_type,
            ref trait_,
        } => {
            let suffix = args.as_deref().map(generic_args).unwrap_or_default();
            match trait_.as_ref() {
                Some(trait_) => format!("<{} as {}>::{name}{suffix}", ty(self_type), path(trait_)),
                None => format!("{}::{name}{suffix}", ty(self_type)),
            }
        }
    }
}
