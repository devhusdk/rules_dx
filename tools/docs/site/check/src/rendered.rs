//! Checks that one rendered mdBook site holds together as a browsable website.

#[cfg(test)]
#[path = "rendered_tests.rs"]
mod rendered_tests;
use alloc::collections::BTreeMap;
use core::error::Error;
use core::fmt::{self, Write as _};

use std::path::{Path, PathBuf};

use documentation_ir::tool::{PathIoError, path_io};

/// One rendered site tree to inspect.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rendered {
    /// The landing.
    pub landing: bool,
    /// The root.
    pub root: PathBuf,
}

/// One page of a rendered site.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// The assets.
    pub assets: Vec<String>,
    /// The code blocks.
    pub code_blocks: usize,
    /// The has nav.
    pub has_nav: bool,
    /// The has viewport.
    pub has_viewport: bool,
    /// The headings.
    pub headings: Vec<String>,
    /// The highlighted.
    pub highlighted: usize,
    /// The ids.
    pub ids: Vec<String>,
    /// The links.
    pub links: Vec<String>,
    /// The list items.
    pub list_items: usize,
    /// The route.
    pub route: String,
    /// The tables.
    pub tables: usize,
    /// The title.
    pub title: String,
}

/// Why one logical asset does not resolve to a single file.
#[derive(Debug)]
pub enum AssetError {
    /// The list case.
    List {
        /// The logical.
        logical: String,
        /// The source.
        source: PathIoError,
    },
    /// The missing case.
    Missing {
        /// The logical.
        logical: String,
    },
    /// The several case.
    Several {
        /// The logical.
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

/// One reason a rendered site does not hold together.
#[derive(Debug)]
pub enum RenderedFinding {
    /// The asset case.
    Asset(AssetError),
    /// The empty link.
    EmptyLink {
        /// The route.
        route: String,
    },
    /// The malformed anchor.
    MalformedAnchor {
        /// The link.
        link: String,
        /// The route.
        route: String,
    },
    /// The missing anchor.
    MissingAnchor {
        /// The link.
        link: String,
        /// The route.
        route: String,
    },
    /// The missing asset.
    MissingAsset {
        /// The asset.
        asset: String,
        /// The route.
        route: String,
    },
    /// The missing link.
    MissingLink {
        /// The link.
        link: String,
        /// The route.
        route: String,
    },
    /// The no code block case.
    NoCodeBlock,
    /// The no heading.
    NoHeading {
        /// The route.
        route: String,
    },
    /// The no highlighted code case.
    NoHighlightedCode,
    /// The no index case.
    NoIndex,
    /// The no list case.
    NoList,
    /// The no navigation.
    NoNavigation {
        /// The route.
        route: String,
    },
    /// The no pages case.
    NoPages,
    /// The no print case.
    NoPrint,
    /// The no search object case.
    NoSearchObject,
    /// The no search toggle case.
    NoSearchToggle,
    /// The no sidebar toggle case.
    NoSidebarToggle,
    /// The no title.
    NoTitle {
        /// The route.
        route: String,
    },
    /// The no viewport.
    NoViewport {
        /// The route.
        route: String,
    },
    /// The publishes.
    Publishes {
        /// The needle.
        needle: String,
        /// The route.
        route: String,
    },
    /// The read case.
    Read(PathIoError),
    /// The repeated route.
    RepeatedRoute {
        /// The route.
        route: String,
    },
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

/// The usage line for one rendered-site inspection.
#[must_use]
#[inline]
pub fn usage() -> String {
    let mut line = String::from("usage: site_check --rendered DIR [--landing] [--forbid TEXT]");
    line.push_str("...");
    line
}

/// Every `.html` page of one rendered site, sorted by route.
///
/// # Errors
///
/// Returns the first directory that cannot be listed or page that cannot be read.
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
        code_blocks: html.matches("<pre><code").count(),
        has_nav: html.contains("<nav"),
        has_viewport: html.contains("name=\"viewport\""),
        headings: headings(&html),
        highlighted: html.matches("class=\"language-").count(),
        ids: attributes(&html, "id"),
        links: hrefs(&html),
        list_items: html.matches("<li>").count(),
        route,
        tables: html.matches("<table").count(),
        title: first_between(&html, "<title>", "</title>"),
    })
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

/// Splits one rendered target into its route and its anchor.
#[must_use]
#[inline]
pub fn split_target(target: &str) -> (String, String) {
    match target.split_once('#') {
        Some((route, anchor)) => (route.to_owned(), anchor.to_owned()),
        None => (target.to_owned(), String::new()),
    }
}

/// Returns True when one link target never leaves the site.
#[must_use]
#[inline]
pub fn is_internal(target: &str) -> bool {
    !target.is_empty()
        && !target.starts_with('#')
        && !target.starts_with("mailto:")
        && !target.contains("://")
        && !target.starts_with("//")
}

/// Percent-decodes one URL fragment, or None when the encoding is malformed.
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

/// Resolves one relative link to the route it addresses inside the site.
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

/// Returns the file one resolved link addresses inside the site.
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

/// Returns True when one page is a fragment the site serves beside its chapters.
#[must_use]
#[inline]
pub fn is_fragment(route: &str) -> bool {
    matches!(route, "toc.html" | "print.html" | "404.html")
}

/// Resolves one logical asset path such as `css/general.css` to the single exact or
/// `<stem>-<hex>.<ext>` file under `root`.
///
/// # Errors
///
/// Returns an error when the directory cannot be listed or holds no match or several.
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
        if !page.has_viewport {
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

/// Returns the findings for one rendered site, empty when it holds.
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

/// Returns a report naming one route per rendered page, for negative-case fixtures.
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
