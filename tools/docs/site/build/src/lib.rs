extern crate alloc;

pub mod book;

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
use alloc::collections::BTreeSet;
use core::time::Duration;
use std::env;
use std::ffi::OsStr;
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

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ArgsError {
    #[error("--api-tree and --api-summary go together")]
    ApiPair,
    #[error("{flag} needs a value")]
    MissingValue { flag: String },
    #[error("{flag} is required")]
    Required { flag: String },
    #[error("unknown argument '{flag}'")]
    Unknown { flag: String },
}

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error("cannot alias '{}': {source}", .target.display())]
    Alias { target: PathBuf, source: io::Error },
    #[error("the book has its own page '{route}', where the API reference goes")]
    ApiCollision { route: String },
    #[error("route '{route}' has an empty or relative segment")]
    BadSegment { route: String },
    #[error("cannot read '{}': {source}", .path.display())]
    BookToml {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("route '{route}' is declared twice")]
    DuplicateRoute { route: String },
    #[error("API tree '{}' holds no page", .tree.display())]
    EmptyApiTree { tree: PathBuf },
    #[error("page manifest '{path}' holds no page")]
    EmptyManifest { path: String },
    #[error("a source route is empty")]
    EmptyRoute,
    #[error("{0}")]
    Io(#[from] PathIoError),
    #[error("page line needs a route and a path: {line}")]
    ManifestLine { line: String },
    #[error("page line for route '{route}' names no path")]
    ManifestPath { route: String },
    #[error("mdbook {mdbook} {}{}", exit_text(*.code), log_tail(.log))]
    MdbookExit {
        code: Option<i32>,
        log: String,
        mdbook: String,
    },
    #[error("mdbook reported {line}")]
    MdbookReported { line: String },
    #[error("mdbook rendered no index.html")]
    NoIndex,
    #[error("mdbook rendered no '{}' for route '{route}'", .index.display())]
    NoRenderedIndex { index: PathBuf, route: String },
    #[error("route '{route}' names no source page")]
    NoSource { route: String },
    #[error("route '{route}' is not a relative clean path")]
    NotClean { route: String },
    #[error("route '{route}' is not a Markdown page")]
    NotMarkdown { route: String },
    #[error("'{}' is outside the API tree: {source}", .path.display())]
    OutsideApiTree {
        path: PathBuf,
        source: StripPrefixError,
    },
    #[error("cannot run mdbook '{mdbook}': {source}")]
    RunMdbook { mdbook: String, source: RunError },
    #[error("cannot stage '{}' as '{}': {source}", .from.display(), .to.display())]
    Stage {
        from: PathBuf,
        to: PathBuf,
        source: io::Error,
    },
    #[error("cannot create a staging directory: {0}")]
    Staging(#[source] io::Error),
}

const LOG_TAIL_LINES: usize = 20;

fn log_tail(log: &str) -> String {
    let lines: Vec<&str> = log.lines().filter(|line| !line.trim().is_empty()).collect();
    lines
        .iter()
        .skip(lines.len().saturating_sub(LOG_TAIL_LINES))
        .fold(String::new(), |mut tail, line| {
            tail.push('\n');
            tail.push_str(line);
            tail
        })
}

fn exit_text(code: Option<i32>) -> String {
    code.map_or_else(
        || "was killed by a signal".to_owned(),
        |value| format!("exited with code {value}"),
    )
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
    let built = run_mdbook(Path::new(&options.mdbook), &book, &out, &[]);
    drop(scratch);
    built?;
    write_aliases(&pages, &out)
}

fn run_mdbook(
    mdbook: &Path,
    book: &Path,
    out: &Path,
    settings: &[(&str, &OsStr)],
) -> Result<(), BuildError> {
    let name = || mdbook.to_string_lossy().into_owned();
    let output = run_captured(
        Command::new(mdbook)
            .arg("build")
            .arg("--dest-dir")
            .arg(out)
            .arg(book)
            .envs(settings.iter().copied()),
        MDBOOK_TIMEOUT,
    )
    .map_err(|source| BuildError::RunMdbook {
        mdbook: name(),
        source,
    })?;
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    check_log(&log)?;
    if output.success() {
        Ok(())
    } else {
        Err(BuildError::MdbookExit {
            code: output.code,
            log,
            mdbook: name(),
        })
    }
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
