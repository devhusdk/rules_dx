#[cfg(test)]
#[path = "book_tests.rs"]
mod book_tests;

use std::path::{Component, Path, PathBuf};

use dx_atomic_fs::path_io;

use crate::{BuildError, Page, alias_route, api_pages, copy, run_mdbook};

const API_PAGE: &str = "api.md";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Book {
    pub build_dir: PathBuf,
    pub root: PathBuf,
    pub source_url: String,
    pub src: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Api {
    pub page: PathBuf,
    pub summary: PathBuf,
    pub tree: PathBuf,
}

impl Book {
    #[inline]
    pub fn read(root: &Path) -> Result<Self, BuildError> {
        let path = root.join("book.toml");
        let text = path_io::read_to_string(&path)?;
        let config: toml::Table = text.parse().map_err(|source| BuildError::BookToml {
            path: path.clone(),
            source,
        })?;
        Ok(Self {
            build_dir: root.join(setting(&config, &["build", "build-dir"]).unwrap_or("book")),
            root: root.to_path_buf(),
            source_url: setting(&config, &["output", "html", "git-repository-url"])
                .map(source_url)
                .unwrap_or_default(),
            src: root.join(setting(&config, &["book", "src"]).unwrap_or("src")),
        })
    }
}

fn setting<'a>(config: &'a toml::Table, keys: &[&str]) -> Option<&'a str> {
    let (last, parents) = keys.split_last()?;
    let mut table = config;
    for key in parents {
        table = table.get(*key)?.as_table()?;
    }
    table.get(*last)?.as_str()
}

#[must_use]
#[inline]
pub fn source_url(repository: &str) -> String {
    let Some((scheme, rest)) = repository.split_once("://") else {
        return String::new();
    };
    let project = rest.split("/-/").next().unwrap_or(rest);
    let mut parts = project.split('/').filter(|part| !part.is_empty());
    let Some(host) = parts.next() else {
        return String::new();
    };
    let names: Vec<&str> = parts.collect();
    let labels = |name: &str| host.split('.').any(|label| label == name);
    let (names, middle) = match names.as_slice() {
        [owner, repo, ..] if labels("github") => (vec![*owner, *repo], "blob/HEAD/"),
        [_, _, ..] if labels("gitlab") => (names, "-/blob/HEAD/"),
        _ => return String::new(),
    };
    let path = names.join("/");
    let path = path.strip_suffix(".git").unwrap_or(&path);
    format!("{scheme}://{host}/{path}/{middle}")
}

#[inline]
pub fn build_book(
    mdbook: &Path,
    book: &Book,
    api: Option<&Api>,
    work: &Path,
) -> Result<PathBuf, BuildError> {
    let staged = work.join("src");
    let mut pages = Vec::new();
    stage_src(book, &book.src, &staged, &mut pages)?;
    if let Some(api) = api {
        stage_api(api, &staged)?;
    }
    let out = work.join("rendered");
    run_mdbook(
        mdbook,
        &book.root,
        &out,
        &[
            ("MDBOOK_BOOK__SRC", staged.as_os_str()),
            ("MDBOOK_BUILD__CREATE_MISSING", "false".as_ref()),
        ],
    )?;
    let site = [out.clone(), out.join("html")]
        .into_iter()
        .find(|dir| dir.join("index.html").is_file())
        .ok_or(BuildError::NoIndex)?;
    alias_readmes(&pages, &site)?;
    Ok(site)
}

fn alias_readmes(pages: &[String], site: &Path) -> Result<(), BuildError> {
    for alias in pages.iter().filter_map(|route| alias_route(route)) {
        let target = site.join(alias);
        let index = target.with_file_name("index.html");
        if index.is_file() && !target.exists() {
            copy(&index, &target)?;
        }
    }
    Ok(())
}

fn is_skipped(book: &Book, path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if path == book.build_dir || matches!(&*name, ".git" | ".cache") {
        return true;
    }
    path.is_symlink()
        && path.is_dir()
        && (name.starts_with("bazel-")
            || path.canonicalize().is_ok_and(|real| {
                path.parent()
                    .is_some_and(|dir| dir.canonicalize().is_ok_and(|dir| dir.starts_with(real)))
            }))
}

fn stage_src(
    book: &Book,
    dir: &Path,
    staged: &Path,
    pages: &mut Vec<String>,
) -> Result<(), BuildError> {
    path_io::create_dir_all(staged)?;
    for path in path_io::read_dir(dir)? {
        if is_skipped(book, &path) {
            continue;
        }
        let to = staged.join(path.file_name().unwrap_or_default());
        if path.is_dir() {
            stage_src(book, &path, &to, pages)?;
        } else if path.extension().is_some_and(|ext| ext == "md") {
            let text = path_io::read_to_string(&path)?;
            path_io::write_scratch(
                &to,
                rebase_includes(&text, &book.src, dir, staged).as_bytes(),
            )?;
            pages.push(slashed(path.strip_prefix(&book.src).unwrap_or(&path)));
        } else {
            copy(&path, &to)?;
        }
    }
    Ok(())
}

fn stage_api(api: &Api, staged: &Path) -> Result<(), BuildError> {
    let summary = staged.join("SUMMARY.md");
    let text = path_io::read_to_string(&summary)?;
    let chapters = path_io::read_to_string(&api.summary)?;
    path_io::write_scratch(&summary, add_chapters(&text, &chapters).as_bytes())?;
    let mut pages = api_pages(&api.tree)?;
    pages.push(Page {
        path: api.page.to_string_lossy().into_owned(),
        route: API_PAGE.to_owned(),
    });
    for page in pages {
        let to = staged.join(&page.route);
        if to.exists() {
            return Err(BuildError::ApiCollision { route: page.route });
        }
        if let Some(parent) = to.parent() {
            path_io::create_dir_all(parent)?;
        }
        copy(Path::new(&page.path), &to)?;
    }
    Ok(())
}

fn is_list_item(line: &str) -> bool {
    let line = line.trim_start();
    let digits = line.trim_start_matches(|item: char| item.is_ascii_digit());
    let after = if digits.len() < line.len() {
        digits.strip_prefix(['.', ')'])
    } else {
        line.strip_prefix(['-', '*', '+'])
    };
    after.is_some_and(|rest| rest.starts_with([' ', '\t']))
}

#[must_use]
#[inline]
pub fn add_chapters(summary: &str, chapters: &str) -> String {
    let lines: Vec<&str> = summary.lines().collect();
    let at = lines
        .iter()
        .rposition(|line| is_list_item(line))
        .map_or(lines.len(), |last| last + 1);
    let (before, after) = lines.split_at(at);
    let mut out = before.join("\n");
    out.push_str("\n\n");
    out.push_str(chapters);
    if !after.is_empty() {
        out.push('\n');
        out.push_str(&after.join("\n"));
        out.push('\n');
    }
    out
}

#[must_use]
#[inline]
pub fn rebase_includes(text: &str, src: &Path, dir: &Path, staged: &Path) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        out.push_str(before);
        out.push_str("{{");
        rest = after;
        if before.ends_with('\\') {
            continue;
        }
        let Some(path) = include_path(after) else {
            continue;
        };
        let target = lexical(&dir.join(path));
        if Path::new(path).is_absolute() || target.starts_with(lexical(src)) {
            continue;
        }
        let Some((head, tail)) = after.split_once(path) else {
            continue;
        };
        out.push_str(head);
        out.push_str(&relative(&lexical(staged), &target));
        rest = tail;
    }
    out.push_str(rest);
    out
}

fn include_path(link: &str) -> Option<&str> {
    let (body, _) = link.split_once("}}")?;
    let (kind, target) = body
        .trim_start()
        .strip_prefix('#')?
        .split_once(char::is_whitespace)?;
    let target = target.trim();
    let path = match kind {
        "include" | "rustdoc_include" => target.split(':').next(),
        "playground" | "playpen" => target.split_whitespace().next(),
        _ => None,
    }?;
    (!path.is_empty()).then_some(path)
}

fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                let _unused = out.pop();
            }
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => out.push(part),
        }
    }
    out
}

fn slashed(path: &Path) -> String {
    path.components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn relative(from: &Path, to: &Path) -> String {
    let shared = from
        .components()
        .zip(to.components())
        .take_while(|(left, right)| left == right)
        .count();
    let up = from.components().skip(shared).map(|_| "..".to_owned());
    let down = to
        .components()
        .skip(shared)
        .map(|part| part.as_os_str().to_string_lossy().into_owned());
    up.chain(down).collect::<Vec<_>>().join("/")
}
