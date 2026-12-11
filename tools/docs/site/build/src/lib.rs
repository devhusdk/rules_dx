extern crate alloc;

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
use alloc::collections::BTreeSet;
use core::error::Error;
use core::fmt;
use core::time::Duration;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf, StripPrefixError};

use std::process::Command;

use dx_atomic_fs::path_io::{self, PathIoError};
use dx_process_core::capture::{RunError, run_captured};

const MDBOOK_TIMEOUT: Duration = Duration::from_mins(10);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub path: String,
    pub route: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub api_summary: String,
    pub api_tree: String,
    pub book: String,
    pub manifest: String,
    pub mdbook: String,
    pub out: String,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArgsError {
    ApiPair,
    MissingValue { flag: String },
    Required { flag: String },
    Unknown { flag: String },
}

impl fmt::Display for ArgsError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::MissingValue { ref flag } => write!(f, "{flag} needs a value"),
            Self::Unknown { ref flag } => write!(f, "unknown argument '{flag}'"),
            Self::Required { ref flag } => write!(f, "{flag} is required"),
            Self::ApiPair => f.write_str("--api-tree and --api-summary go together"),
        }
    }
}

impl Error for ArgsError {}

#[derive(Debug)]
pub enum BuildError {
    Alias {
        target: PathBuf,
        source: io::Error,
    },
    BadSegment {
        route: String,
    },
    DuplicateRoute {
        route: String,
    },
    EmptyApiTree {
        tree: PathBuf,
    },
    EmptyManifest {
        path: String,
    },
    EmptyRoute,
    Io(PathIoError),
    ManifestLine {
        line: String,
    },
    ManifestPath {
        route: String,
    },
    MdbookExit {
        code: Option<i32>,
        mdbook: String,
    },
    MdbookReported {
        line: String,
    },
    NoRenderedIndex {
        index: PathBuf,
        route: String,
    },
    NoSource {
        route: String,
    },
    NotClean {
        route: String,
    },
    NotMarkdown {
        route: String,
    },
    OutsideApiTree {
        path: PathBuf,
        source: StripPrefixError,
    },
    RunMdbook {
        mdbook: String,
        source: RunError,
    },
    Stage {
        from: PathBuf,
        to: PathBuf,
        source: io::Error,
    },
    Staging(io::Error),
}

impl fmt::Display for BuildError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::EmptyRoute => f.write_str("docs_site: a source route is empty"),
            Self::NotMarkdown { ref route } => {
                write!(f, "docs_site: route '{route}' is not a Markdown page")
            }
            Self::NotClean { ref route } => {
                write!(f, "docs_site: route '{route}' is not a relative clean path")
            }
            Self::BadSegment { ref route } => write!(
                f,
                "docs_site: route '{route}' has an empty or relative segment"
            ),
            Self::NoSource { ref route } => {
                write!(f, "docs_site: route '{route}' names no source page")
            }
            Self::DuplicateRoute { ref route } => {
                write!(f, "docs_site: route '{route}' is declared twice")
            }
            Self::ManifestLine { ref line } => {
                write!(f, "docs_site: page line needs a route and a path: {line}")
            }
            Self::ManifestPath { ref route } => {
                write!(f, "docs_site: page line for route '{route}' names no path")
            }
            Self::EmptyManifest { ref path } => {
                write!(f, "docs_site: page manifest '{path}' holds no page")
            }
            Self::Io(ref error) => write!(f, "docs_site: {error}"),
            Self::OutsideApiTree {
                ref path,
                ref source,
            } => write!(
                f,
                "docs_site: '{}' is outside the API tree: {source}",
                path.display()
            ),
            Self::EmptyApiTree { ref tree } => {
                write!(f, "docs_site: API tree '{}' holds no page", tree.display())
            }
            Self::Staging(ref error) => {
                write!(f, "docs_site: cannot create a staging directory: {error}")
            }
            Self::Stage {
                ref from,
                ref to,
                ref source,
            } => write!(
                f,
                "docs_site: cannot stage '{}' as '{}': {source}",
                from.display(),
                to.display()
            ),
            Self::RunMdbook {
                ref mdbook,
                ref source,
            } => {
                write!(f, "cannot run mdbook '{mdbook}': {source}")
            }
            Self::MdbookReported { ref line } => write!(f, "mdbook reported {line}"),
            Self::MdbookExit { ref mdbook, code } => match code {
                Some(code) => write!(f, "mdbook {mdbook} exited with code {code}"),
                None => write!(f, "mdbook {mdbook} was killed by a signal"),
            },
            Self::NoRenderedIndex {
                ref index,
                ref route,
            } => write!(
                f,
                "docs_site: mdbook rendered no '{}' for route '{route}'",
                index.display()
            ),
            Self::Alias {
                ref target,
                ref source,
            } => {
                write!(
                    f,
                    "docs_site: cannot alias '{}': {source}",
                    target.display()
                )
            }
        }
    }
}

impl Error for BuildError {
    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Io(ref error) => Some(error),
            Self::OutsideApiTree { ref source, .. } => Some(source),
            Self::RunMdbook { ref source, .. } => Some(source),
            Self::Staging(ref source)
            | Self::Stage { ref source, .. }
            | Self::Alias { ref source, .. } => Some(source),
            Self::EmptyRoute
            | Self::NotMarkdown { .. }
            | Self::NotClean { .. }
            | Self::BadSegment { .. }
            | Self::NoSource { .. }
            | Self::DuplicateRoute { .. }
            | Self::ManifestLine { .. }
            | Self::ManifestPath { .. }
            | Self::EmptyManifest { .. }
            | Self::EmptyApiTree { .. }
            | Self::MdbookReported { .. }
            | Self::MdbookExit { .. }
            | Self::NoRenderedIndex { .. } => None,
        }
    }
}

impl From<PathIoError> for BuildError {
    #[inline]
    fn from(error: PathIoError) -> Self {
        Self::Io(error)
    }
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{}", usage());
        return 0;
    }
    let options = match parse(args) {
        Ok(options) => options,
        Err(detail) => {
            eprintln!("site_build: {detail}\n{}", usage());
            return 2;
        }
    };
    match run(&options) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("site_build: {error}");
            1
        }
    }
}

#[must_use]
#[inline]
pub fn usage() -> String {
    let mut line = String::from("usage: site_build --mdbook FILE --book FILE --summary FILE");
    line.push_str(" --manifest FILE --out DIR [--api-tree DIR --api-summary FILE]");
    line
}

#[inline]
pub fn parse(args: &[String]) -> Result<Options, ArgsError> {
    let mut options = Options::default();
    let mut index = 0;
    while let Some(flag) = args.get(index).cloned() {
        let Some(value) = args.get(index + 1) else {
            return Err(ArgsError::MissingValue { flag });
        };
        match flag.as_str() {
            "--mdbook" => options.mdbook.clone_from(value),
            "--book" => options.book.clone_from(value),
            "--summary" => options.summary.clone_from(value),
            "--manifest" => options.manifest.clone_from(value),
            "--out" => options.out.clone_from(value),
            "--api-tree" => options.api_tree.clone_from(value),
            "--api-summary" => options.api_summary.clone_from(value),
            _ => return Err(ArgsError::Unknown { flag }),
        }
        index += 2;
    }
    for (flag, value) in [
        ("--mdbook", &options.mdbook),
        ("--book", &options.book),
        ("--summary", &options.summary),
        ("--manifest", &options.manifest),
        ("--out", &options.out),
    ] {
        if value.is_empty() {
            return Err(ArgsError::Required {
                flag: flag.to_owned(),
            });
        }
    }
    if options.api_tree.is_empty() != options.api_summary.is_empty() {
        return Err(ArgsError::ApiPair);
    }
    Ok(options)
}

#[inline]
pub fn check_route(route: &str) -> Result<(), BuildError> {
    if route.is_empty() {
        return Err(BuildError::EmptyRoute);
    }
    if !Path::new(route)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
    {
        return Err(BuildError::NotMarkdown {
            route: route.to_owned(),
        });
    }
    if route.starts_with('/') || route.contains('\\') || route.contains(char::is_whitespace) {
        return Err(BuildError::NotClean {
            route: route.to_owned(),
        });
    }
    for part in route.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(BuildError::BadSegment {
                route: route.to_owned(),
            });
        }
    }
    Ok(())
}

#[inline]
pub fn check_pages(pages: &[Page]) -> Result<(), BuildError> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for page in pages {
        check_route(&page.route)?;
        if page.path.is_empty() {
            return Err(BuildError::NoSource {
                route: page.route.clone(),
            });
        }
        if !seen.insert(page.route.as_str()) {
            return Err(BuildError::DuplicateRoute {
                route: page.route.clone(),
            });
        }
    }
    Ok(())
}

#[must_use]
#[inline]
pub fn alias_route(route: &str) -> Option<String> {
    let name = route.strip_suffix(".md")?;
    if name != "README" && !name.ends_with("/README") {
        return None;
    }
    Some(format!("{name}.html"))
}

#[inline]
pub fn check_manifest(text: &str) -> Result<(), BuildError> {
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let Some((route, path)) = line.split_once('\t') else {
            return Err(BuildError::ManifestLine {
                line: line.to_owned(),
            });
        };
        if path.is_empty() {
            return Err(BuildError::ManifestPath {
                route: route.to_owned(),
            });
        }
    }
    Ok(())
}

#[must_use]
#[inline]
pub fn manifest_pages(text: &str) -> Vec<Page> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| {
            line.split_once('\t').map(|(route, path)| Page {
                route: route.to_owned(),
                path: path.to_owned(),
            })
        })
        .collect()
}

#[inline]
pub fn check_log(log: &str) -> Result<(), BuildError> {
    for line in log.lines() {
        for marker in ["[WARN]", "[ERROR]"] {
            if let Some((_, after)) = line.split_once(marker) {
                let text = format!("{marker}{after}");
                return Err(BuildError::MdbookReported {
                    line: text.trim().to_owned(),
                });
            }
        }
    }
    Ok(())
}

#[inline]
pub fn run(options: &Options) -> Result<(), BuildError> {
    let manifest = path_io::read_to_string(Path::new(&options.manifest))?;
    if manifest.is_empty() {
        return Err(BuildError::EmptyManifest {
            path: options.manifest.clone(),
        });
    }
    check_manifest(&manifest)?;
    let mut pages = manifest_pages(&manifest);
    if !options.api_tree.is_empty() {
        pages.extend(api_pages(Path::new(&options.api_tree))?);
    }
    check_pages(&pages)?;
    let scratch = tempfile::Builder::new()
        .prefix("dx-site-build-")
        .tempdir()
        .map_err(BuildError::Staging)?;
    let book = scratch.path().join("book");
    stage(&book, options, &pages)?;
    let out = absolute(&options.out);
    if let Some(parent) = out.parent() {
        path_io::create_dir_all(parent)?;
    }
    let build = run_captured(
        Command::new(&options.mdbook)
            .arg("build")
            .arg("--dest-dir")
            .arg(&out)
            .arg(&book),
        MDBOOK_TIMEOUT,
    );
    drop(scratch);
    let output = build.map_err(|source| BuildError::RunMdbook {
        mdbook: options.mdbook.clone(),
        source,
    })?;
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    check_log(&log)?;
    if !output.success() {
        return Err(BuildError::MdbookExit {
            code: output.code,
            mdbook: options.mdbook.clone(),
        });
    }
    write_aliases(&pages, &out)
}

fn stage(book: &Path, options: &Options, pages: &[Page]) -> Result<(), BuildError> {
    let src = book.join("src");
    path_io::create_dir_all(&src)?;
    copy(Path::new(&options.book), &book.join("book.toml"))?;
    let summary = src.join("SUMMARY.md");
    let mut text = path_io::read_to_string(Path::new(&options.summary))?;
    if !options.api_summary.is_empty() {
        let fragment = path_io::read_to_string(Path::new(&options.api_summary))?;
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&fragment);
    }
    path_io::write_scratch(&summary, text.as_bytes())?;
    for page in pages {
        let to = src.join(&page.route);
        if let Some(parent) = to.parent() {
            path_io::create_dir_all(parent)?;
        }
        copy(Path::new(&page.path), &to)?;
    }
    Ok(())
}

#[inline]
pub fn api_pages(tree: &Path) -> Result<Vec<Page>, BuildError> {
    let mut pages = Vec::new();
    let mut pending = vec![tree.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for path in path_io::read_dir(&dir)? {
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            let rel = path
                .strip_prefix(tree)
                .map_err(|source| BuildError::OutsideApiTree {
                    path: path.clone(),
                    source,
                })?;
            pages.push(Page {
                route: format!("api/{}", rel.to_string_lossy().replace('\\', "/")),
                path: path.to_string_lossy().into_owned(),
            });
        }
    }
    pages.sort_by(|left, right| {
        left.route
            .cmp(&right.route)
            .then_with(|| left.path.cmp(&right.path))
    });
    if pages.is_empty() {
        return Err(BuildError::EmptyApiTree {
            tree: tree.to_path_buf(),
        });
    }
    Ok(pages)
}

fn copy(from: &Path, to: &Path) -> Result<(), BuildError> {
    let _unused = fs::copy(from, to).map_err(|source| BuildError::Stage {
        from: from.to_path_buf(),
        to: to.to_path_buf(),
        source,
    })?;
    Ok(())
}

fn write_aliases(pages: &[Page], out: &Path) -> Result<(), BuildError> {
    for page in pages {
        let Some(alias) = alias_route(&page.route) else {
            continue;
        };
        let target = out.join(&alias);
        let index = target.with_file_name("index.html");
        if !index.is_file() {
            return Err(BuildError::NoRenderedIndex {
                index,
                route: page.route.clone(),
            });
        }
        let _unused =
            fs::copy(&index, &target).map_err(|source| BuildError::Alias { target, source })?;
    }
    Ok(())
}

fn absolute(path: &str) -> PathBuf {
    let candidate = PathBuf::from(path);
    if candidate.is_absolute() {
        return candidate;
    }
    match env::current_dir() {
        Ok(cwd) => cwd.join(candidate),
        Err(_) => candidate,
    }
}
