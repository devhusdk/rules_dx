extern crate alloc;

mod html;
mod markdown;
mod module;
mod page;
mod upstream;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::fmt::Write as _;
use alloc::string::FromUtf8Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use documentation_ir::tool::{self, FlagError, PathIoError, path_io};
use prost::Message as _;
use stardoc_output_proto::stardoc_output::ModuleInfo;

use markdown::link_text;
use module::{Kind, Symbol};
use page::Section;
use upstream::Upstream;

#[derive(Debug, PartialEq, Eq)]
struct Options {
    api: String,
    api_tree: String,
    common: String,
    groups: BTreeMap<String, Title>,
    modules: Vec<String>,
    source_url: String,
    summary: String,
    upstream: String,
    upstream_map: String,
    upstream_notes: String,
    wrapped: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Title {
    guide: bool,
    text: String,
}

#[derive(Debug, PartialEq, Eq)]
struct Rendered {
    api: String,
    pages: BTreeMap<String, String>,
    summary: String,
}

#[derive(Debug)]
struct Group<'group> {
    guide: bool,
    id: &'group str,
    symbols: Vec<Symbol>,
    title: &'group str,
}

struct Sources<'sources> {
    common: &'sources [String],
    url: &'sources str,
}

#[derive(Debug, thiserror::Error)]
enum OptionsError {
    #[error(transparent)]
    Flag(#[from] FlagError),
    #[error("{flag} needs <directory>=<title>, not '{value}'")]
    Title { flag: &'static str, value: String },
}

#[derive(Debug, thiserror::Error)]
enum ApiError {
    #[error("pages '{first}' and '{second}' have the same name on a file system that ignores case")]
    Collision { first: String, second: String },
    #[error("cannot create '{}': {source}", .path.display())]
    CreateDir { path: PathBuf, source: io::Error },
    #[error("cannot parse '{path}': {source}")]
    Json {
        path: String,
        source: serde_json::Error,
    },
    #[error("'{path}' is not a starlark_doc_extract output: {source}")]
    Decode {
        path: String,
        source: prost::DecodeError,
    },
    #[error("'{file}' is not in a directory of @rules_dx")]
    NoGroup { file: String },
    #[error(transparent)]
    Io(#[from] PathIoError),
    #[error("'{group}' has public Starlark but no title; add it to the starlark_api target")]
    NoTitle { group: String },
    #[error("the common attributes page describes '{name}', which no rule has")]
    UnusedCommon { name: String },
    #[error("'{path}' is not UTF-8: {source}")]
    NotText { path: String, source: FromUtf8Error },
    #[error("upstream attributes: '{name}' {reason}")]
    StaleUpstream { name: String, reason: &'static str },
    #[error("no public macro passes attributes on to '{name}' of '{file}'")]
    NotWrapped { file: String, name: String },
    #[error("the API reference cannot show '{name}' of '{file}'")]
    Unsupported { file: String, name: String },
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("starlark_api", usage(), parse, run, args)
}

const fn usage() -> &'static str {
    "usage: starlark_api --module FILE... [--wrapped FILE...] --guide DIR=TITLE... --group DIR=TITLE... --common FILE --source-url URL --upstream FILE --upstream-map FILE --upstream-notes FILE --summary FILE --api FILE --api-tree DIR"
}

fn parse(args: &[String]) -> Result<Options, OptionsError> {
    let mut flags = tool::flags(
        args,
        &[
            "--module",
            "--guide",
            "--group",
            "--common",
            "--source-url",
            "--summary",
            "--api",
            "--api-tree",
            "--upstream",
            "--upstream-map",
            "--upstream-notes",
            "--wrapped",
        ],
    )?;
    let modules = flags.many("--module");
    if modules.is_empty() {
        return Err(FlagError::Required {
            flag: "--module".to_owned(),
        }
        .into());
    }
    let mut groups = BTreeMap::new();
    for (flag, guide) in [("--guide", true), ("--group", false)] {
        for value in flags.many(flag) {
            let Some((id, text)) = value.split_once('=') else {
                return Err(OptionsError::Title { flag, value });
            };
            let title = Title {
                guide,
                text: text.to_owned(),
            };
            let _previous: Option<Title> = groups.insert(id.to_owned(), title);
        }
    }
    Ok(Options {
        api: flags.one("--api")?,
        api_tree: flags.one("--api-tree")?,
        common: flags.one("--common")?,
        groups,
        modules,
        source_url: flags.one("--source-url")?,
        summary: flags.one("--summary")?,
        upstream: flags.one("--upstream")?,
        upstream_map: flags.one("--upstream-map")?,
        upstream_notes: flags.one("--upstream-notes")?,
        wrapped: flags.many("--wrapped"),
    })
}

fn run(options: &Options) -> Result<(), ApiError> {
    let modules = module_infos(&options.modules)?;
    let wrapped = module_infos(&options.wrapped)?;
    let upstream = Upstream {
        mapping: json(&options.upstream_map)?,
        module: module_info(&options.upstream)?,
        notes: json(&options.upstream_notes)?,
    };
    let common =
        String::from_utf8(path_io::read(Path::new(&options.common))?).map_err(|source| {
            ApiError::NotText {
                path: options.common.clone(),
                source,
            }
        })?;
    let rendered = render(
        &modules,
        &wrapped,
        &options.groups,
        &common,
        &options.source_url,
        &upstream,
    )?;
    let tree = Path::new(&options.api_tree);
    for (route, text) in &rendered.pages {
        let path = tree.join(route);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| ApiError::CreateDir {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        path_io::write_scratch(&path, text.as_bytes())?;
    }
    path_io::write_scratch(Path::new(&options.summary), rendered.summary.as_bytes())?;
    path_io::write_scratch(Path::new(&options.api), rendered.api.as_bytes())?;
    Ok(())
}

fn module_infos(paths: &[String]) -> Result<Vec<ModuleInfo>, ApiError> {
    paths.iter().map(|path| module_info(path)).collect()
}

fn module_info(path: &str) -> Result<ModuleInfo, ApiError> {
    let bytes = path_io::read(Path::new(path))?;
    ModuleInfo::decode(bytes.as_slice()).map_err(|source| ApiError::Decode {
        path: path.to_owned(),
        source,
    })
}

fn json<T: serde::de::DeserializeOwned>(path: &str) -> Result<T, ApiError> {
    let bytes = path_io::read(Path::new(path))?;
    serde_json::from_slice(&bytes).map_err(|source| ApiError::Json {
        path: path.to_owned(),
        source,
    })
}

fn render(
    modules: &[ModuleInfo],
    wrapped: &[ModuleInfo],
    titles: &BTreeMap<String, Title>,
    common: &str,
    source_url: &str,
    upstream: &Upstream,
) -> Result<Rendered, ApiError> {
    let mut groups = groups(modules, titles)?;
    show_wrapped(&mut groups, wrapped)?;
    upstream::join(&mut groups, upstream)?;
    let common_names = common_names(common, &groups)?;
    let sources = Sources {
        common: &common_names,
        url: source_url,
    };
    let mut pages = Pages::default();
    pages.insert("common-attributes.md".to_owned(), common.to_owned())?;
    let mut summary =
        "- [API](api.md)\n    - [Common attributes](api/common-attributes.md)\n".to_owned();
    for group in &groups {
        let title = link_text(group.title);
        writeln!(summary, "    - [{title} rules](api/{}.md)", group.id).unwrap_or_default();
        pages.insert(format!("{}.md", group.id), page::group_page(group))?;
        for symbol in &group.symbols {
            let route = format!("{}/{}.md", group.id, symbol.name);
            writeln!(
                summary,
                "        - [{}](api/{route})",
                link_text(&symbol.name)
            )
            .unwrap_or_default();
            pages.insert(route, page::symbol_page(group, symbol, &sources))?;
        }
    }
    Ok(Rendered {
        api: page::overview(&groups),
        pages: pages.texts,
        summary,
    })
}

#[derive(Default)]
struct Pages {
    routes: BTreeMap<String, String>,
    texts: BTreeMap<String, String>,
}

impl Pages {
    fn insert(&mut self, route: String, text: String) -> Result<(), ApiError> {
        if let Some(first) = self.routes.insert(route.to_lowercase(), route.clone()) {
            return Err(ApiError::Collision {
                first,
                second: route,
            });
        }
        let _previous: Option<String> = self.texts.insert(route, text);
        Ok(())
    }
}

fn groups<'titles>(
    modules: &[ModuleInfo],
    titles: &'titles BTreeMap<String, Title>,
) -> Result<Vec<Group<'titles>>, ApiError> {
    let mut found: BTreeMap<&str, Group<'titles>> = BTreeMap::new();
    for module in modules {
        for symbol in module::symbols(module)? {
            let Some((id, title)) = titles.get_key_value(&symbol.group) else {
                return Err(ApiError::NoTitle {
                    group: symbol.group,
                });
            };
            found
                .entry(id)
                .or_insert_with(|| Group {
                    guide: title.guide,
                    id,
                    symbols: Vec::new(),
                    title: &title.text,
                })
                .symbols
                .push(symbol);
        }
    }
    let mut groups: Vec<Group<'titles>> = found.into_values().collect();
    for group in &mut groups {
        group
            .symbols
            .sort_by_cached_key(|symbol| (Section::of(symbol), symbol.name.clone()));
    }
    Ok(groups)
}

fn show_wrapped(groups: &mut [Group<'_>], modules: &[ModuleInfo]) -> Result<(), ApiError> {
    for module in modules {
        for rule in module::symbols(module)? {
            if rule.kind != Kind::Rule {
                continue;
            }
            let wrapper = groups
                .iter_mut()
                .filter(|group| group.id == rule.group)
                .flat_map(|group| &mut group.symbols)
                .find(|symbol| {
                    symbol.kind == Kind::Macro && symbol.name == rule.name && symbol.rest.is_some()
                });
            let Some(wrapper) = wrapper else {
                return Err(ApiError::NotWrapped {
                    file: rule.file,
                    name: rule.name,
                });
            };
            wrapper.show_attributes_of(rule);
        }
    }
    Ok(())
}

fn common_names(page: &str, groups: &[Group<'_>]) -> Result<Vec<String>, ApiError> {
    let used: BTreeSet<&str> = groups
        .iter()
        .flat_map(|group| &group.symbols)
        .filter(|symbol| symbol.makes_targets())
        .flat_map(|symbol| {
            let forwarded = symbol.forwarded.iter().flat_map(|found| &found.params);
            symbol.params.iter().chain(forwarded)
        })
        .map(|param| param.name.as_str())
        .collect();
    let names: Vec<String> = page
        .lines()
        .filter_map(|line| line.strip_prefix("## "))
        .map(|heading| heading.trim().to_owned())
        .collect();
    if let Some(name) = names.iter().find(|name| !used.contains(name.as_str())) {
        return Err(ApiError::UnusedCommon { name: name.clone() });
    }
    Ok(names)
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
