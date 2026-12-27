#[cfg(test)]
#[path = "rendered_tests.rs"]
mod rendered_tests;
use alloc::collections::BTreeMap;
use core::fmt::{self, Write as _};

use std::path::{Path, PathBuf};

use documentation_ir::tool::{PathIoError, path_io};

use crate::html;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rendered {
    pub landing: bool,
    pub root: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub assets: Vec<String>,
    pub base: Option<String>,
    pub code_blocks: usize,
    pub has_nav: bool,
    pub headings: Vec<String>,
    pub highlighted: usize,
    pub ids: Vec<String>,
    pub lang: Option<String>,
    pub links: Vec<String>,
    pub list_items: usize,
    pub route: String,
    pub tables: usize,
    pub title: String,
    pub viewport: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum AssetError {
    #[error("rendered site has no {logical}: {source}")]
    List {
        logical: String,
        source: PathIoError,
    },
    #[error("rendered site has no {logical}")]
    Missing { logical: String },
    #[error("rendered site has several {logical} files")]
    Several { logical: String },
}

#[derive(Debug)]
pub enum RenderedFinding {
    Asset(AssetError),
    EmptyLink { route: String },
    MalformedAnchor { link: String, route: String },
    MissingAnchor { link: String, route: String },
    MissingAsset { asset: String, route: String },
    MissingLink { link: String, route: String },
    NoCodeBlock,
    NoHeading { route: String },
    NoHighlightedCode,
    NoIndex,
    NoList,
    NoNavigation { route: String },
    NoPages,
    NoSearchObject,
    NoSearchToggle,
    NoSidebarToggle,
    NoTitle { route: String },
    NoViewport { route: String },
    Publishes { needle: String, route: String },
    Read(PathIoError),
    RepeatedRoute { route: String },
}

impl fmt::Display for RenderedFinding {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Asset(ref error) => fmt::Display::fmt(error, f),
            Self::EmptyLink { ref route } => write!(f, "{route} links to an empty target"),
            Self::MalformedAnchor {
                ref link,
                ref route,
            } => {
                write!(f, "{route} links to malformed anchor encoding '{link}'")
            }
            Self::MissingAnchor {
                ref link,
                ref route,
            } => {
                write!(f, "{route} links to missing anchor '{link}'")
            }
            Self::MissingAsset {
                ref asset,
                ref route,
            } => {
                write!(f, "{route} references missing asset '{asset}'")
            }
            Self::MissingLink {
                ref link,
                ref route,
            } => write!(f, "{route} links to missing '{link}'"),
            Self::NoCodeBlock => f.write_str("index.html renders no code block"),
            Self::NoHeading { ref route } => write!(f, "{route} has no heading"),
            Self::NoHighlightedCode => f.write_str("index.html renders no highlighted code block"),
            Self::NoIndex => f.write_str("rendered site has no index.html at its root"),
            Self::NoList => f.write_str("index.html renders no list"),
            Self::NoNavigation { ref route } => write!(f, "{route} has no navigation element"),
            Self::NoPages => f.write_str("rendered site has no HTML page"),
            Self::NoSearchObject => f.write_str("the search index holds no search object"),
            Self::NoSearchToggle => f.write_str("index.html has no search toggle"),
            Self::NoSidebarToggle => f.write_str("index.html has no sidebar toggle"),
            Self::NoTitle { ref route } => write!(f, "{route} has no <title>"),
            Self::NoViewport { ref route } => write!(f, "{route} has no viewport meta tag"),
            Self::Publishes {
                ref needle,
                ref route,
            } => write!(f, "{route} publishes {needle:?}"),
            Self::Read(ref error) => fmt::Display::fmt(error, f),
            Self::RepeatedRoute { ref route } => write!(f, "{route} repeats a route"),
        }
    }
}

#[must_use]
#[inline]
pub fn usage() -> String {
    let mut line = String::from("usage: site_check --rendered DIR [--landing] [--forbid TEXT]");
    line.push_str("...");
    line
}

#[inline]
pub fn pages(root: &Path) -> Result<Vec<Page>, PathIoError> {
    let files = dx_tool_sys::tree::files(root).map_err(|source| PathIoError::List {
        path: root.to_path_buf(),
        source,
    })?;
    let mut out = files
        .into_iter()
        .filter(|(_, path)| path.extension().is_some_and(|ext| ext == "html"))
        .map(|(route, path)| page(route, &path))
        .collect::<Result<Vec<_>, _>>()?;
    out.sort_by_key(|page| page.route.clone());
    Ok(out)
}

fn page(route: String, path: &Path) -> Result<Page, PathIoError> {
    let document = html::parse(&path_io::read_to_string(path)?);
    let elements = document.elements();
    let named = |name: &'static str| elements.iter().filter(move |element| element.name == name);
    let values = |attribute: &'static str| {
        elements
            .iter()
            .filter_map(move |element| element.attribute(attribute))
            .map(str::to_owned)
    };
    let hrefs = |on_link: bool| {
        elements
            .iter()
            .filter(move |element| (element.name == "link") == on_link)
            .filter_map(|element| element.attribute("href"))
            .map(str::to_owned)
    };
    let first = |name: &'static str, attribute: &str| {
        named(name)
            .next()
            .and_then(|element| element.attribute(attribute))
            .map(str::to_owned)
    };
    let headings = named("h1")
        .chain(named("h2"))
        .map(|heading| {
            heading
                .text()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|text| !text.is_empty())
        .collect();
    Ok(Page {
        assets: values("src").chain(hrefs(true)).collect(),
        base: first("base", "href"),
        code_blocks: named("pre")
            .filter(|pre| {
                matches!(pre.children.first(), Some(html::Node::Element(code)) if code.name == "code")
            })
            .count(),
        has_nav: named("nav").next().is_some(),
        headings,
        highlighted: elements
            .iter()
            .filter(|element| {
                element.attribute("class").is_some_and(|class| {
                    class
                        .split_ascii_whitespace()
                        .any(|name| name.starts_with("language-"))
                })
            })
            .count(),
        ids: values("id").collect(),
        lang: first("html", "lang"),
        links: hrefs(false).collect(),
        list_items: named("li").count(),
        route,
        tables: named("table").count(),
        title: named("title")
            .next()
            .map(|title| title.text().trim().to_owned())
            .unwrap_or_default(),
        viewport: named("meta")
            .find(|meta| meta.attribute("name") == Some("viewport"))
            .map(|meta| meta.attribute("content").unwrap_or_default().to_owned()),
    })
}

#[must_use]
#[inline]
pub fn split_target(target: &str) -> (String, String) {
    match target.split_once('#') {
        Some((route, anchor)) => (route.to_owned(), anchor.to_owned()),
        None => (target.to_owned(), String::new()),
    }
}

#[must_use]
#[inline]
pub fn is_internal(target: &str) -> bool {
    !target.is_empty()
        && !target.starts_with('#')
        && !target.starts_with("//")
        && !has_scheme(target)
}

fn has_scheme(target: &str) -> bool {
    target.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|item: char| item.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|item| item.is_ascii_alphanumeric() || matches!(item, '+' | '-' | '.'))
    })
}

#[must_use]
#[inline]
pub fn decode_fragment(fragment: &str) -> Option<String> {
    let bytes = fragment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0usize;
    while let Some(&byte) = bytes.get(at) {
        if byte == b'%' {
            let pair = fragment.get(at + 1..at + 3)?;
            out.push(u8::from_str_radix(pair, 16).ok()?);
            at += 3;
        } else {
            out.push(byte);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[must_use]
#[inline]
pub fn resolve(from: &str, target: &str) -> String {
    let base = from.rsplit_once('/').map_or("", |(dir, _)| dir);
    let mut segments: Vec<&str> = base.split('/').filter(|part| !part.is_empty()).collect();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                let _unused1 = segments.pop();
            }
            other => segments.push(other),
        }
    }
    let joined = segments.join("/");
    if target.ends_with('/') {
        format!("{joined}/")
    } else {
        joined
    }
}

#[must_use]
#[inline]
pub fn page_name(root: &Path, target: &str) -> String {
    if target.is_empty() || target == "./" || target == "." {
        return "index.html".to_owned();
    }
    let trimmed = target.trim_end_matches('/');
    if trimmed.is_empty() {
        return "index.html".to_owned();
    }
    if target.ends_with('/') || root.join(trimmed).is_dir() {
        return format!("{trimmed}/index.html");
    }
    trimmed.to_owned()
}

#[must_use]
#[inline]
pub fn is_fragment(route: &str) -> bool {
    matches!(route, "toc.html" | "print.html" | "404.html")
}

#[inline]
pub fn asset(root: &Path, logical: &str) -> Result<PathBuf, AssetError> {
    let (dir, name) = logical.rsplit_once('/').unwrap_or(("", logical));
    let (stem, ext) = name.split_once('.').unwrap_or((name, ""));
    let folder = root.join(dir);
    let mut found: Vec<PathBuf> = Vec::new();
    let entries = path_io::read_dir(&folder).map_err(|source| AssetError::List {
        logical: logical.to_owned(),
        source,
    })?;
    for path in entries {
        let file = path
            .file_name()
            .map(|file| file.to_string_lossy().into_owned())
            .unwrap_or_default();
        let hashed = file
            .strip_prefix(stem)
            .and_then(|rest| rest.strip_prefix('-'))
            .and_then(|rest| rest.strip_suffix(ext))
            .and_then(|rest| rest.strip_suffix('.'))
            .is_some_and(|hash| {
                !hash.is_empty() && hash.bytes().all(|item| item.is_ascii_hexdigit())
            });
        if (file == name || hashed) && path.is_file() {
            found.push(path);
        }
    }
    match found.len() {
        0 => Err(AssetError::Missing {
            logical: logical.to_owned(),
        }),
        1 => Ok(found.remove(0)),
        _ => Err(AssetError::Several {
            logical: logical.to_owned(),
        }),
    }
}

fn check_page(
    root: &Path,
    page: &Page,
    ids: &BTreeMap<String, Vec<String>>,
    errors: &mut Vec<RenderedFinding>,
) {
    let route = || page.route.clone();
    if !is_fragment(&page.route) {
        if page.title.is_empty() {
            errors.push(RenderedFinding::NoTitle { route: route() });
        }
        if page.headings.is_empty() {
            errors.push(RenderedFinding::NoHeading { route: route() });
        }
        if page.viewport.is_none() {
            errors.push(RenderedFinding::NoViewport { route: route() });
        }
        if !page.has_nav {
            errors.push(RenderedFinding::NoNavigation { route: route() });
        }
    }
    check_links(root, page, ids, errors);
}

fn check_links(
    root: &Path,
    page: &Page,
    ids: &BTreeMap<String, Vec<String>>,
    errors: &mut Vec<RenderedFinding>,
) {
    let route = || page.route.clone();
    for link in &page.links {
        if !is_internal(link) && !link.starts_with('#') && !link.starts_with('?') {
            continue;
        }
        let (raw, anchor) = split_target(link);
        let target = raw.split('?').next().unwrap_or("").to_owned();
        if target.is_empty() && !link.contains('#') && !link.starts_with('?') {
            errors.push(RenderedFinding::EmptyLink { route: route() });
            continue;
        }
        let name = if target.is_empty() {
            page.route.clone()
        } else {
            let resolved = resolve(&page.route, &target);
            let name = page_name(root, &resolved);
            if !root.join(&name).is_file() {
                errors.push(RenderedFinding::MissingLink {
                    link: link.clone(),
                    route: route(),
                });
                continue;
            }
            name
        };
        if anchor.is_empty() || anchor == "top" || anchor == "mdbook-searchbar" {
            continue;
        }
        let found = ids.get(&name);
        let has = |id: &str| found.is_some_and(|found| found.iter().any(|item| item == id));
        let decoded = decode_fragment(&anchor);
        if has(&anchor) || decoded.as_deref().is_some_and(has) {
            continue;
        }
        if decoded.is_none() {
            errors.push(RenderedFinding::MalformedAnchor {
                link: link.clone(),
                route: route(),
            });
        } else {
            errors.push(RenderedFinding::MissingAnchor {
                link: link.clone(),
                route: route(),
            });
        }
    }
    for asset in &page.assets {
        if !is_internal(asset) {
            continue;
        }
        let (raw, _) = split_target(asset);
        let target = raw.split('?').next().unwrap_or("");
        if target.is_empty() {
            continue;
        }
        let resolved = resolve(&page.route, target);
        let name = page_name(root, &resolved);
        if !root.join(&name).exists() {
            errors.push(RenderedFinding::MissingAsset {
                asset: asset.clone(),
                route: route(),
            });
        }
    }
}

#[inline]
pub fn broken_links(root: &Path) -> Result<Vec<RenderedFinding>, PathIoError> {
    let mut pages = pages(root)?;
    let ids = page_ids(&pages);
    let mut findings = Vec::new();
    pages.retain(|page| !is_fragment(&page.route) && !page.route.starts_with("api/"));
    for page in &mut pages {
        page.links.retain(|link| !link.starts_with('/'));
        page.assets.retain(|asset| !asset.starts_with('/'));
        check_links(root, page, &ids, &mut findings);
    }
    Ok(findings)
}

fn page_ids(pages: &[Page]) -> BTreeMap<String, Vec<String>> {
    pages
        .iter()
        .map(|page| (page.route.clone(), page.ids.clone()))
        .collect()
}

#[must_use]
#[inline]
pub fn check_rendered(rendered: &Rendered, forbid: &[String]) -> Vec<RenderedFinding> {
    let root = rendered.root.as_path();
    let pages = match pages(root) {
        Ok(pages) => pages,
        Err(error) => return vec![RenderedFinding::Read(error)],
    };
    if pages.is_empty() {
        return vec![RenderedFinding::NoPages];
    }
    let ids = page_ids(&pages);

    if !root.join("index.html").is_file() {
        return vec![RenderedFinding::NoIndex];
    }
    let search_index = match asset(root, "searchindex.js") {
        Ok(path) => path,
        Err(error) => return vec![RenderedFinding::Asset(error)],
    };
    for logical in ["css/general.css", "book.js"] {
        if let Err(error) = asset(root, logical) {
            return vec![RenderedFinding::Asset(error)];
        }
    }

    let search = match path_io::read_to_string(&search_index) {
        Ok(search) => search,
        Err(error) => return vec![RenderedFinding::Read(error)],
    };
    if !search.contains("window.search") {
        return vec![RenderedFinding::NoSearchObject];
    }

    let mut errors: Vec<RenderedFinding> = Vec::new();
    for page in &pages {
        check_page(root, page, &ids, &mut errors);
    }

    let index = pages
        .iter()
        .find(|page| page.route == "index.html")
        .cloned()
        .unwrap_or_default();
    if !index.ids.iter().any(|id| id == "mdbook-search-toggle") {
        errors.push(RenderedFinding::NoSearchToggle);
    }
    if !index.ids.iter().any(|id| id == "mdbook-sidebar-toggle") {
        errors.push(RenderedFinding::NoSidebarToggle);
    }
    if rendered.landing {
        if index.code_blocks == 0 {
            errors.push(RenderedFinding::NoCodeBlock);
        }
        if index.highlighted == 0 {
            errors.push(RenderedFinding::NoHighlightedCode);
        }
        if index.list_items == 0 {
            errors.push(RenderedFinding::NoList);
        }
    }

    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    for page in &pages {
        if seen
            .insert(page.route.as_str(), page.title.as_str())
            .is_some()
        {
            errors.push(RenderedFinding::RepeatedRoute {
                route: page.route.clone(),
            });
        }
    }

    for needle in forbid {
        if needle.is_empty() {
            continue;
        }
        match first_publisher(root, &pages, needle) {
            Ok(Some(page)) => errors.push(RenderedFinding::Publishes {
                needle: needle.clone(),
                route: page.route.clone(),
            }),
            Ok(None) => {}
            Err(error) => errors.push(RenderedFinding::Read(error)),
        }
    }

    errors
}

fn first_publisher<'a>(
    root: &Path,
    pages: &'a [Page],
    needle: &str,
) -> Result<Option<&'a Page>, PathIoError> {
    for page in pages {
        if path_io::read_to_string(&root.join(&page.route))?.contains(needle) {
            return Ok(Some(page));
        }
    }
    Ok(None)
}

#[must_use]
#[inline]
pub fn route_report(rendered: &Rendered) -> String {
    let pages = match pages(rendered.root.as_path()) {
        Ok(pages) => pages,
        Err(error) => return error.to_string(),
    };
    let mut text = String::new();
    for page in pages {
        writeln!(
            text,
            "{}: title={} headings={} code={} highlighted={} lists={} tables={}",
            page.route,
            page.title,
            page.headings.len(),
            page.code_blocks,
            page.highlighted,
            page.list_items,
            page.tables
        )
        .unwrap_or_default();
    }
    text
}
