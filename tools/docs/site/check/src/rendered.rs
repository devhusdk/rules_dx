#[cfg(test)]
#[path = "rendered_tests.rs"]
mod rendered_tests;
use alloc::collections::BTreeMap;
use core::error::Error;
use core::fmt::{self, Write as _};

use std::path::{Path, PathBuf};

use documentation_ir::tool::{PathIoError, path_io};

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

#[derive(Debug)]
pub enum AssetError {
    List {
        logical: String,
        source: PathIoError,
    },
    Missing {
        logical: String,
    },
    Several {
        logical: String,
    },
}

impl fmt::Display for AssetError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::List {
                ref logical,
                ref source,
            } => {
                write!(f, "rendered site has no {logical}: {source}")
            }
            Self::Missing { ref logical } => write!(f, "rendered site has no {logical}"),
            Self::Several { ref logical } => {
                write!(f, "rendered site has several {logical} files")
            }
        }
    }
}

impl Error for AssetError {
    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::List { ref source, .. } => Some(source),
            Self::Missing { .. } | Self::Several { .. } => None,
        }
    }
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
    NoPrint,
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
            Self::NoPrint => f.write_str("rendered site has no print.html"),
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
    let mut out = Vec::new();
    walk(root, root, &mut out)?;
    out.sort_by_key(|page| page.route.clone());
    Ok(out)
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<Page>) -> Result<(), PathIoError> {
    for path in path_io::read_dir(dir)? {
        if path.is_dir() {
            walk(root, &path, out)?;
            continue;
        }
        if path.extension().is_some_and(|ext| ext == "html") {
            out.push(page(root, &path)?);
        }
    }
    Ok(())
}

fn page(root: &Path, path: &Path) -> Result<Page, PathIoError> {
    let route = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let html = path_io::read_to_string(path)?;
    Ok(Page {
        assets: srcs(&html).into_iter().chain(hrefs(&html)).collect(),
        base: first_attribute(&html, "base", "href"),
        code_blocks: html.matches("<pre><code").count(),
        has_nav: html.contains("<nav"),
        headings: headings(&html),
        highlighted: html.matches("class=\"language-").count(),
        ids: attributes(&html, "id"),
        lang: first_attribute(&html, "html", "lang"),
        links: hrefs(&html),
        list_items: html.matches("<li>").count(),
        route,
        tables: html.matches("<table").count(),
        title: first_between(&html, "<title>", "</title>"),
        viewport: start_tags(&html, "meta")
            .into_iter()
            .find(|attributes| {
                attributes
                    .get("name")
                    .is_some_and(|name| name == "viewport")
            })
            .map(|mut attributes| attributes.remove("content").unwrap_or_default()),
    })
}

fn first_attribute(html: &str, tag: &str, name: &str) -> Option<String> {
    start_tags(html, tag).into_iter().next()?.remove(name)
}

#[must_use]
#[inline]
pub fn start_tags(html: &str, tag: &str) -> Vec<BTreeMap<String, String>> {
    let open = format!("<{tag}");
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find(open.as_str()) {
        let after = rest
            .get(at.saturating_add(open.len())..)
            .unwrap_or_default();
        rest = after;
        if !after.starts_with(|ch: char| ch.is_ascii_whitespace() || ch == '>' || ch == '/') {
            continue;
        }
        let (attributes, tail) = tag_attributes(after);
        out.push(attributes);
        rest = tail;
    }
    out
}

fn tag_attributes(mut rest: &str) -> (BTreeMap<String, String>, &str) {
    let mut attributes = BTreeMap::new();
    loop {
        rest = rest.trim_start_matches(|ch: char| ch.is_ascii_whitespace() || ch == '/');
        if rest.is_empty() {
            return (attributes, rest);
        }
        if let Some(tail) = rest.strip_prefix('>') {
            return (attributes, tail);
        }
        let name_end = rest
            .find(|ch: char| ch.is_ascii_whitespace() || matches!(ch, '=' | '>' | '/'))
            .unwrap_or(rest.len());
        let (name, after_name) = rest.split_at(name_end);
        let after_name = after_name.trim_start();
        let (value, tail) = match after_name.strip_prefix('=') {
            Some(assigned) => attribute_value(assigned.trim_start()),
            None => ("", after_name),
        };
        let _previous = attributes
            .entry(name.to_ascii_lowercase())
            .or_insert_with(|| value.to_owned());
        rest = tail;
    }
}

fn attribute_value(text: &str) -> (&str, &str) {
    for quote in ['"', '\''] {
        if let Some(quoted) = text.strip_prefix(quote) {
            return quoted.split_once(quote).unwrap_or((quoted, ""));
        }
    }
    let end = text
        .find(|ch: char| ch.is_ascii_whitespace() || ch == '>')
        .unwrap_or(text.len());
    text.split_at(end)
}

fn first_between(html: &str, open: &str, close: &str) -> String {
    let Some(rest) = html.split_once(open).map(|(_, tail)| tail) else {
        return String::new();
    };
    rest.split_once(close)
        .map(|(head, _)| head.trim().to_owned())
        .unwrap_or_default()
}

fn headings(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some((_, tail)) = rest.split_once("<h1") {
        out.push(heading_text(tail));
        rest = tail;
    }
    rest = html;
    while let Some((_, tail)) = rest.split_once("<h2") {
        out.push(heading_text(tail));
        rest = tail;
    }
    out.retain(|text| !text.is_empty());
    out
}

fn heading_text(tail: &str) -> String {
    let Some((_, rest)) = tail.split_once('>') else {
        return String::new();
    };
    let Some((inner, _)) = rest.split_once("</h") else {
        return String::new();
    };
    let mut text = String::new();
    let mut open = false;
    for ch in inner.chars() {
        match ch {
            '<' => open = true,
            '>' => open = false,
            _ if !open => text.push(ch),
            _ => {}
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn hrefs(html: &str) -> Vec<String> {
    attribute_values(html, "href")
}

fn srcs(html: &str) -> Vec<String> {
    attribute_values(html, "src")
}

fn attributes(html: &str, name: &str) -> Vec<String> {
    let needle = format!("{name}=\"");
    let mut out = Vec::new();
    let mut rest = html;
    while let Some((_, tail)) = rest.split_once(needle.as_str()) {
        let Some((value, remainder)) = tail.split_once('"') else {
            break;
        };
        out.push(value.to_owned());
        rest = remainder;
    }
    out
}

fn attribute_values(html: &str, name: &str) -> Vec<String> {
    let needle = format!("{name}=\"");
    let mut out = Vec::new();
    let mut rest = html;
    while let Some((head, tail)) = rest.split_once(needle.as_str()) {
        let before = head.rsplit('<').next().unwrap_or("");
        let Some((value, remainder)) = tail.split_once('"') else {
            break;
        };
        if !before.contains("data-") {
            out.push(value.to_owned());
        }
        rest = remainder;
    }
    out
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
        && !target.starts_with("mailto:")
        && !target.contains("://")
        && !target.starts_with("//")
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
    let mut ids: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for page in &pages {
        let _unused2 = ids.insert(page.route.clone(), page.ids.clone());
    }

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
    if !root.join("print.html").is_file() {
        return vec![RenderedFinding::NoPrint];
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
