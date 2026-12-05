//! Renders `DocIr` shards into API pages, an index, a SUMMARY fragment and search records.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::fmt::{self, Write as _};
use core::error::Error;
use core::iter;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use documentation_ir::decode_shard;
use documentation_ir::proto::{DocIr, Symbol, SymbolKind};
use documentation_ir::tool::{PathIoError, path_io};

/// The inputs and outputs of one aggregation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Path of the API index output.
    pub api: String,
    /// Directory the API pages are written under.
    pub api_tree: String,
    /// Path of the search records output.
    pub records: String,
    /// Paths of the input shards.
    pub shards: Vec<String>,
    /// Base URL of the source browser, or empty for none.
    pub source_url: String,
    /// Path of the SUMMARY fragment output.
    pub summary: String,
}

/// One rendered output: a path relative to its output root and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Rendered {
    /// The API index page.
    pub api: String,
    /// The API pages by path relative to the API tree.
    pub pages: BTreeMap<String, String>,
    /// The search records as JSON.
    pub records: String,
    /// The SUMMARY fragment.
    pub summary: String,
}

/// A rejected command line.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ArgsError {
    MissingValue { flag: String },
    Required { flag: String },
    Unknown { flag: String },
}

impl fmt::Display for ArgsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::MissingValue { ref flag } => write!(f, "{flag} needs a value"),
            Self::Required { ref flag } => write!(f, "{flag} is required"),
            Self::Unknown { ref flag } => write!(f, "unknown argument '{flag}'"),
        }
    }
}

/// Why the docs site pages cannot be written.
#[derive(Debug)]
#[non_exhaustive]
pub enum AggregateError {
    /// Two pages differ only in case.
    CaseCollision {
        /// The first page ID.
        first: String,
        /// The second page ID.
        second: String,
    },
    /// An output directory could not be created.
    CreateDir {
        /// The directory.
        path: PathBuf,
        /// The underlying error.
        source: io::Error,
    },
    /// Two shards define the same page.
    DuplicatePage {
        /// The duplicated symbol ID.
        id: String,
    },
    /// The search records could not be encoded.
    EncodeRecords(serde_json::Error),
    /// A shard does not decode.
    InvalidShard {
        /// The underlying error.
        error: documentation_ir::Error,
        /// The shard path.
        path: String,
    },
    /// The shards name no symbols.
    NoSymbols,
    /// A shard could not be read.
    Read(PathIoError),
    /// An output could not be written.
    Write(PathIoError),
}

impl fmt::Display for AggregateError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::CaseCollision {
                ref first,
                ref second,
            } => write!(
                f,
                "API pages for '{first}' and '{second}' differ only in case and would collide on case-insensitive file systems"
            ),
            Self::CreateDir {
                ref path,
                ref source,
            } => {
                write!(f, "cannot create '{}': {source}", path.display())
            }
            Self::DuplicatePage { ref id } => {
                write!(f, "two shards define the API page for '{id}'")
            }
            Self::EncodeRecords(ref error) => write!(f, "cannot encode search records: {error}"),
            Self::InvalidShard {
                ref error,
                ref path,
            } => {
                write!(f, "shard '{path}' is not a valid DocIr shard: ")?;
                fmt::Debug::fmt(error, f)
            }
            Self::NoSymbols => f.write_str("the shards name no symbols"),
            Self::Read(ref error) | Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl Error for AggregateError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    #[inline]
    fn description(&self) -> &str {
        "description() is deprecated; use Display"
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::CreateDir { ref source, .. } => Some(source),
            Self::EncodeRecords(ref error) => Some(error),
            Self::Read(ref error) | Self::Write(ref error) => Some(error),
            Self::CaseCollision { .. }
            | Self::DuplicatePage { .. }
            | Self::InvalidShard { .. }
            | Self::NoSymbols => None,
        }
    }
}

struct Titles<'titles> {
    kinds: BTreeMap<&'titles str, i32>,
    names: BTreeMap<&'titles str, &'titles str>,
}

impl Titles<'_> {
    fn of(&self, id: &str) -> String {
        self.names
            .get(id)
            .map_or_else(|| title(id), |name| (*name).to_owned())
    }
}

struct Page<'page> {
    canonical: Option<String>,
    id: String,
    symbol: &'page Symbol,
}

type PageGroups<'page> = (BTreeMap<String, Page<'page>>, BTreeMap<String, Vec<String>>);

/// Runs `site_aggregate` with the arguments after its name and returns the exit code.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        let _ignored: io::Result<()> = writeln!(io::stdout(), "{}", usage());
        return 0;
    }
    let options = match parse(args) {
        Ok(options) => options,
        Err(detail) => {
            let _ignored: io::Result<()> =
                writeln!(io::stderr(), "site_aggregate: {detail}\n{}", usage());
            return 2;
        }
    };
    match run(&options) {
        Ok(()) => 0,
        Err(error) => {
            let _ignored: io::Result<()> = writeln!(io::stderr(), "docs_site: {error}");
            1
        }
    }
}

const fn usage() -> &'static str {
    "usage: site_aggregate --shard FILE [--shard FILE] [--source-url URL] --summary FILE --api FILE --api-tree DIR --records FILE"
}

fn parse(args: &[String]) -> Result<Options, ArgsError> {
    let mut options = Options::default();
    let mut index = 0usize;
    while let Some(flag) = args.get(index).map(String::as_str) {
        let Some(value) = args.get(index.saturating_add(1)) else {
            return Err(ArgsError::MissingValue {
                flag: flag.to_owned(),
            });
        };
        match flag {
            "--shard" => options.shards.push(value.clone()),
            "--source-url" => options.source_url.clone_from(value),
            "--summary" => options.summary.clone_from(value),
            "--api" => options.api.clone_from(value),
            "--api-tree" => options.api_tree.clone_from(value),
            "--records" => options.records.clone_from(value),
            _ => {
                return Err(ArgsError::Unknown {
                    flag: flag.to_owned(),
                });
            }
        }
        index = index.saturating_add(2);
    }
    if options.shards.is_empty() {
        return Err(ArgsError::Required {
            flag: "--shard".to_owned(),
        });
    }
    for (flag, value) in [
        ("--summary", &options.summary),
        ("--api", &options.api),
        ("--api-tree", &options.api_tree),
        ("--records", &options.records),
    ] {
        if value.is_empty() {
            return Err(ArgsError::Required {
                flag: flag.to_owned(),
            });
        }
    }
    Ok(options)
}

fn api_path(id: &str) -> String {
    format!("api/{}.md", id.replace(':', "/"))
}

fn title(id: &str) -> String {
    let mut parts = id.splitn(3, ':');
    let language = parts.next().unwrap_or_default();
    let package = parts.next().unwrap_or_default();
    let qualified = parts.next().unwrap_or_default();
    if language == "rust" {
        let (name, note) = match qualified.rsplit_once('@') {
            Some((name, tag)) => {
                let note = match tag.rsplit_once('-') {
                    Some((base, number)) if number.bytes().all(|byte| byte.is_ascii_digit()) => {
                        format!(" ({base} {number})")
                    }
                    _ => format!(" ({tag})"),
                };
                (name, note)
            }
            None => (qualified, String::new()),
        };
        let mut path = vec![package.to_owned()];
        path.extend(name.split('.').map(str::to_owned));
        return format!("{}{note}", path.join("::"));
    }
    format!("{package}.{qualified}")
}

fn code(text: &str) -> String {
    let mut longest = 0usize;
    let mut run = 0usize;
    for ch in text.chars() {
        run = if ch == '`' { run.saturating_add(1) } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat(longest.saturating_add(1));
    if longest > 0 && (text.starts_with('`') || text.ends_with('`')) {
        format!("{fence} {text} {fence}")
    } else {
        format!("{fence}{text}{fence}")
    }
}

fn link_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '\\' | '[' | ']' | '<' | '>' | '`') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Reads, renders and writes every output.
///
/// # Errors
///
/// Returns an error when a shard cannot be read or decoded, the shards do not render or an output cannot be written.
#[inline]
pub fn run(options: &Options) -> Result<(), AggregateError> {
    let mut shards = Vec::new();
    for path in &options.shards {
        let bytes = path_io::read(Path::new(path)).map_err(AggregateError::Read)?;
        let shard = decode_shard(&bytes).map_err(|error| AggregateError::InvalidShard {
            error,
            path: path.clone(),
        })?;
        shards.push(shard);
    }
    let rendered = render(&shards, &options.source_url)?;
    let tree = Path::new(&options.api_tree);
    for (rel, text) in &rendered.pages {
        let path = tree.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| AggregateError::CreateDir {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        path_io::write_scratch(&path, text.as_bytes()).map_err(AggregateError::Write)?;
    }
    for (path, text) in [
        (&options.summary, &rendered.summary),
        (&options.api, &rendered.api),
        (&options.records, &rendered.records),
    ] {
        path_io::write_scratch(Path::new(path), text.as_bytes()).map_err(AggregateError::Write)?;
    }
    Ok(())
}

fn collect_pages(shards: &[DocIr]) -> Result<PageGroups<'_>, AggregateError> {
    let mut pages: BTreeMap<String, Page<'_>> = BTreeMap::new();
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for shard in shards {
        let group = format!("{}:{}", shard.language, shard.package);
        for symbol in &shard.symbols {
            let aliases = symbol
                .relations
                .as_ref()
                .map(|relations| relations.reexported_as.clone())
                .unwrap_or_default();
            let entries = iter::once((symbol.id.clone(), None)).chain(
                aliases
                    .into_iter()
                    .map(|alias| (alias, Some(symbol.id.clone()))),
            );
            for (id, canonical) in entries {
                let page = Page {
                    canonical,
                    id: id.clone(),
                    symbol,
                };
                if pages.insert(id.clone(), page).is_some() {
                    return Err(AggregateError::DuplicatePage { id });
                }
                groups.entry(group.clone()).or_default().push(id);
            }
        }
    }
    Ok((pages, groups))
}

/// Renders every output of one site's shards.
///
/// # Errors
///
/// Returns an error when two pages collide, no page exists or the search records do not encode.
#[inline]
pub fn render(shards: &[DocIr], source_url: &str) -> Result<Rendered, AggregateError> {
    let (pages, groups) = collect_pages(shards)?;
    if pages.is_empty() {
        return Err(AggregateError::NoSymbols);
    }
    let mut lowered: BTreeMap<String, &str> = BTreeMap::new();
    for id in pages.keys().filter(|id| {
        ["java:", "kotlin:", "scala:", "csharp:", "fsharp:"]
            .iter()
            .any(|prefix| id.starts_with(prefix))
    }) {
        if let Some(other) = lowered.insert(api_path(id).to_lowercase(), id.as_str()) {
            return Err(AggregateError::CaseCollision {
                first: other.to_owned(),
                second: id.clone(),
            });
        }
    }
    let known: BTreeSet<&str> = pages.keys().map(String::as_str).collect();
    let titles = Titles {
        kinds: shards
            .iter()
            .flat_map(|shard| &shard.symbols)
            .map(|symbol| (symbol.id.as_str(), symbol.kind))
            .collect(),
        names: shards
            .iter()
            .flat_map(|shard| &shard.symbols)
            .filter(|symbol| !symbol.display_name.is_empty())
            .map(|symbol| (symbol.id.as_str(), symbol.display_name.as_str()))
            .collect(),
    };
    let mut rendered = Rendered {
        api: "# API Reference\n".to_owned(),
        pages: BTreeMap::new(),
        records: String::new(),
        summary: "- [API](api.md)\n".to_owned(),
    };
    let mut records = Vec::new();
    for (group, ids) in &groups {
        write!(rendered.api, "\n## {}\n\n", group_title(group)).unwrap_or_default();
        let mut sorted = ids.clone();
        sorted.sort();
        for id in sorted {
            let Some(page) = pages.get(&id) else {
                continue;
            };
            let path = api_path(&id);
            let summary = first_line(&page.symbol.doc_markdown);
            let name = titles.of(&id);
            writeln!(rendered.summary, "    - [{}]({path})", link_text(&name)).unwrap_or_default();
            match summary {
                Some(line) => {
                    writeln!(rendered.api, "- [{}]({path}): {line}", code(&name))
                        .unwrap_or_default();
                }
                None => {
                    writeln!(rendered.api, "- [{}]({path})", code(&name)).unwrap_or_default();
                }
            }
            let rel = path.strip_prefix("api/").unwrap_or(&path).to_owned();
            let _previous: Option<String> = rendered
                .pages
                .insert(rel, page_text(page, &known, &titles, source_url));
            records.push(serde_json::json!({
                "body": summary.unwrap_or_default(),
                "title": name,
                "url": format!("{}.html", path.strip_suffix(".md").unwrap_or(&path)),
            }));
        }
    }
    records.sort_by_key(|record| record["url"].as_str().unwrap_or_default().to_owned());
    rendered.records =
        serde_json::to_string_pretty(&records).map_err(AggregateError::EncodeRecords)?;
    rendered.records.push('\n');
    Ok(rendered)
}

fn group_title(group: &str) -> String {
    match group.split_once(':') {
        Some(("rust", package)) => format!("Rust crate `{package}`"),
        Some(("go", package)) => format!("Go package `{package}`"),
        Some(("ruby", package)) => format!("Ruby library `{package}`"),
        Some(("ocaml", package)) => format!("OCaml module `{package}`"),
        Some(("python", package)) => format!("Python package `{package}`"),
        Some(("java", package)) => format!("Java library `{package}`"),
        Some(("kotlin", package)) => format!("Kotlin library `{package}`"),
        Some(("scala", package)) => format!("Scala library `{package}`"),
        Some(("vue", package)) => format!("Vue components `{package}`"),
        Some((language, package)) => format!("{language} package `{package}`"),
        None => group.to_owned(),
    }
}

fn first_line(doc: &str) -> Option<&str> {
    doc.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .filter(|line| !line.starts_with('#') && !line.starts_with("```"))
}

fn fence_of(id: &str) -> &'static str {
    match id.split_once(':') {
        Some(("rust", _)) => "rust,noplayground",
        Some(("go", _)) => "go",
        Some(("ruby", _)) => "ruby",
        Some(("ocaml", _)) => "ocaml",
        Some(("python", _)) => "python",
        Some(("java", _)) => "java",
        Some(("kotlin", _)) => "kotlin",
        Some(("scala", _)) => "scala",
        Some(("vue", _)) => "ts",
        Some(("d", _)) => "d",
        Some(("haskell", _)) => "haskell",
        Some(("swift", _)) => "swift",
        Some(("zig", _)) => "zig",
        _ => "text",
    }
}

fn page_text(
    page: &Page<'_>,
    known: &BTreeSet<&str>,
    titles: &Titles<'_>,
    source_url: &str,
) -> String {
    let symbol = page.symbol;
    let from = api_path(&page.id);
    let mut text = format!("# {}\n\n", code(&titles.of(&page.id)));
    if let Some(canonical) = page.canonical.as_ref() {
        writeln!(
            text,
            "Re-export of {}.\n",
            link(&from, canonical, known, titles)
        )
        .unwrap_or_default();
    }
    if !symbol.signature_text.is_empty() {
        let fence = fence_of(&page.id);
        writeln!(text, "```{fence}\n{}\n```\n", symbol.signature_text).unwrap_or_default();
    }
    if symbol.doc_markdown.trim().is_empty() {
        text.push_str("Undocumented.\n\n");
    } else {
        let doc = demote_headings(symbol.doc_markdown.trim_end());
        text.push_str(&rewrite_dx_links(&doc, &from, known, titles));
        text.push_str("\n\n");
    }
    push_source_line(&mut text, symbol, source_url);
    push_relation_lines(&mut text, page, &from, known, titles);
    push_member_lines(&mut text, page, &from, known, titles);
    let mut out = text.trim_end().to_owned();
    out.push('\n');
    out
}

fn push_source_line(text: &mut String, symbol: &Symbol, source_url: &str) {
    let Some(source) = symbol.source.as_ref() else {
        return;
    };
    let place = format!("{}:{}", source.file, source.line);
    if source.generated || source_url.is_empty() {
        let note = if source.generated { " (generated)" } else { "" };
        writeln!(text, "Source: `{place}`{note}\n").unwrap_or_default();
    } else {
        writeln!(
            text,
            "Source: [{place}]({}{}#L{})\n",
            source_url, source.file, source.line
        )
        .unwrap_or_default();
    }
}

fn push_relation_lines(
    text: &mut String,
    page: &Page<'_>,
    from: &str,
    known: &BTreeSet<&str>,
    titles: &Titles<'_>,
) {
    let Some(relations) = page.symbol.relations.as_ref() else {
        return;
    };
    for (label, ids) in [
        ("Member of", &relations.member_of),
        ("Implements", &relations.implements),
        ("Also exported as", &relations.reexported_as),
    ] {
        if page.canonical.is_some() && label == "Also exported as" {
            continue;
        }
        if !ids.is_empty() {
            let links: Vec<String> = ids
                .iter()
                .map(|id| link(from, id, known, titles))
                .collect();
            writeln!(text, "{label}: {}\n", links.join(", ")).unwrap_or_default();
        }
    }
}

fn push_member_lines(
    text: &mut String,
    page: &Page<'_>,
    from: &str,
    known: &BTreeSet<&str>,
    titles: &Titles<'_>,
) {
    let symbol = page.symbol;
    let members: Vec<&str> = known
        .iter()
        .copied()
        .filter(|id| {
            id.strip_prefix(symbol.id.as_str())
                .and_then(|rest| rest.strip_prefix('.'))
                .is_some_and(|rest| !rest.contains('.'))
        })
        .collect();
    if page.canonical.is_none() && !members.is_empty() {
        let links = |ids: &[&str]| {
            ids.iter()
                .map(|id| link(from, id, known, titles))
                .collect::<Vec<_>>()
                .join(", ")
        };
        if symbol.kind == i32::from(SymbolKind::Component) {
            let groups: [(&str, &[SymbolKind]); 4] = [
                ("Props", &[SymbolKind::Property]),
                ("Events", &[SymbolKind::Event]),
                ("Slots", &[SymbolKind::Slot]),
                ("Exposed", &[SymbolKind::Method, SymbolKind::Field]),
            ];
            for (label, kinds) in groups {
                let ids: Vec<&str> = members
                    .iter()
                    .copied()
                    .filter(|id| {
                        titles.kinds.get(id).is_some_and(|kind| {
                            kinds.iter().any(|candidate| i32::from(*candidate) == *kind)
                        })
                    })
                    .collect();
                if !ids.is_empty() {
                    writeln!(text, "{label}: {}\n", links(&ids)).unwrap_or_default();
                }
            }
        } else {
            writeln!(text, "Members: {}\n", links(&members)).unwrap_or_default();
        }
    }
}

fn link(from: &str, id: &str, known: &BTreeSet<&str>, titles: &Titles<'_>) -> String {
    let name = code(&titles.of(id));
    if !known.contains(id) {
        return name;
    }
    format!("[{name}]({})", relative(from, &api_path(id)))
}

fn relative(from: &str, to: &str) -> String {
    let mut from_dirs: Vec<&str> = from.split('/').collect();
    let _popped: Option<&str> = from_dirs.pop();
    let to_parts: Vec<&str> = to.split('/').collect();
    let common = from_dirs
        .iter()
        .zip(&to_parts)
        .take_while(|pair| pair.0 == pair.1)
        .count()
        .min(to_parts.len().saturating_sub(1));
    let mut parts: Vec<&str> = vec![".."; from_dirs.len().saturating_sub(common)];
    parts.extend(to_parts.iter().skip(common));
    parts.join("/")
}

fn rewrite_dx_links(doc: &str, from: &str, known: &BTreeSet<&str>, titles: &Titles<'_>) -> String {
    let mut fenced = false;
    let lines: Vec<String> = doc
        .lines()
        .map(|line| {
            if line.trim_start().starts_with("```") {
                fenced = !fenced;
                return line.to_owned();
            }
            if fenced || !line.contains("](dx:") {
                return line.to_owned();
            }
            rewrite_dx_line(line, from, known, titles)
        })
        .collect();
    lines.join("\n")
}

fn rewrite_dx_line(line: &str, from: &str, known: &BTreeSet<&str>, titles: &Titles<'_>) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while !rest.is_empty() {
        if rest.starts_with('`') {
            let ticks = rest.bytes().take_while(|byte| *byte == b'`').count();
            let Some((marker, after)) = rest.split_at_checked(ticks) else {
                out.push_str(rest);
                break;
            };
            let total = after
                .find(marker)
                .map(|end| ticks.saturating_add(end).saturating_add(ticks));
            let Some((kept, tail)) = rest.split_at_checked(total.unwrap_or(ticks)) else {
                out.push_str(rest);
                break;
            };
            out.push_str(kept);
            rest = tail;
            continue;
        }
        if let Some(bracketed) = rest.strip_prefix('[')
            && let Some((label, target)) = bracketed.split_once("](dx:")
            && !label.contains('[')
            && !label.contains('`')
            && let Some((id, tail)) = target.split_once(')')
        {
            if known.contains(id) {
                write!(out, "[{label}]({})", relative(from, &api_path(id))).unwrap_or_default();
            } else {
                out.push_str(&code(&titles.of(id)));
            }
            rest = tail;
            continue;
        }
        let mut chars = rest.chars();
        let Some(ch) = chars.next() else {
            break;
        };
        out.push(ch);
        rest = chars.as_str();
    }
    out
}

fn demote_headings(doc: &str) -> String {
    let mut fenced = false;
    doc.lines()
        .map(|line| {
            if line.trim_start().starts_with("```") {
                fenced = !fenced;
                return line.to_owned();
            }
            if !fenced && line.starts_with('#') {
                return format!("##{line}");
            }
            line.to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
