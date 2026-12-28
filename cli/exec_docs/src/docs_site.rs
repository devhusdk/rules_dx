use core::fmt::Display;
use dx_atomic_fs::path_io;
use dx_bep::{Foreign, OutputAccount, OutputEvents};
use dx_exec_core::common::own_account;
use dx_plan::plan::{DOCS_SHARD_OUTPUT_GROUP, DOCS_TOOLS_OUTPUT_GROUP};
use dx_site_build::book::{Api, Book, build_book};
use dx_site_check::rendered::broken_links;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const DOCS_DIR: &str = ".cache/dx/docs";

const BOOK_TOML: &str = "[book]\ntitle = \"API reference\"\nlanguage = \"en\"\n";

const SUMMARY: &str = "# Summary\n\n[Overview](README.md)\n";

const README: &str =
    "# API reference\n\nThe API of the libraries in this repository. Pick one on the left.\n";

fn failed(detail: String) -> dx_error::DxError {
    dx_error::DxError::failure(detail)
}

pub(crate) fn group_account(
    events: &OutputEvents,
    group: &str,
    workspace: &Path,
) -> Result<OutputAccount, dx_error::DxError> {
    let account = own_account(events, group, workspace, &Foreign::default())?;
    let cut = account
        .problem
        .clone()
        .or_else(|| (!account.ended).then(|| "they stop before Bazel's last event".to_owned()));
    match cut {
        Some(problem) => Err(failed(format!("invalid build events: {problem}"))),
        None => Ok(account),
    }
}

pub(crate) fn built_shards(
    events: &OutputEvents,
    workspace: &Path,
) -> Result<Vec<PathBuf>, dx_error::DxError> {
    let account = group_account(events, DOCS_SHARD_OUTPUT_GROUP, workspace)?;
    let mut shards: Vec<PathBuf> = account
        .targets
        .into_iter()
        .flat_map(|target| target.artifacts)
        .map(|artifact| workspace.join(artifact.exec_path))
        .collect();
    shards.sort();
    shards.dedup();
    Ok(shards)
}

fn built_mdbook(events: &OutputEvents, workspace: &Path) -> Result<PathBuf, dx_error::DxError> {
    let account = group_account(events, DOCS_TOOLS_OUTPUT_GROUP, workspace)?;
    let mut tools = BTreeMap::new();
    for artifact in account
        .targets
        .into_iter()
        .flat_map(|target| target.artifacts)
    {
        for line in String::from_utf8_lossy(&artifact.bytes).lines() {
            if let Some((name, path)) = line.split_once('\t') {
                let _unused = tools.insert(name.to_owned(), workspace.join(path));
            }
        }
    }
    tools
        .remove("mdbook")
        .ok_or_else(|| failed("the docs build did not report the mdbook tool".to_owned()))
}

fn text(path: &Path) -> String {
    path.display().to_string()
}

fn aggregate_options(
    shards: &[PathBuf],
    source_url: &str,
    work: &Path,
) -> dx_site_aggregate::Options {
    dx_site_aggregate::Options {
        shards: shards.iter().map(|shard| text(shard)).collect(),
        source_url: source_url.to_owned(),
        summary: text(&work.join("api_summary.md")),
        api: text(&work.join("api.md")),
        api_tree: text(&work.join("api")),
        records: text(&work.join("records.json")),
    }
}

fn refused<T, E>(tool: &str, result: Result<T, E>) -> Result<T, dx_error::DxError>
where
    E: Display,
{
    result.map_err(|refusal| failed(format!("{tool}: {refusal}")))
}

pub(crate) fn find_book(workspace: &Path, targets: &[String]) -> Option<PathBuf> {
    let dir = match targets {
        [] => "",
        [scope] => scope.strip_prefix("//")?.strip_suffix("...")?,
        _ => return None,
    };
    let dir = workspace.join(dir.trim_end_matches('/'));
    [dir.clone(), dir.join("docs")]
        .into_iter()
        .find(|root| root.join("book.toml").is_file())
}

pub(crate) fn has_pages(root: &Path) -> bool {
    Book::read(root).map_or(true, |book| book.src.join("SUMMARY.md").is_file())
}

fn write_default_book(root: &Path) -> Result<(), dx_error::DxError> {
    for (name, content) in [
        ("book.toml", BOOK_TOML),
        ("src/README.md", README),
        ("src/SUMMARY.md", SUMMARY),
    ] {
        let path = root.join(name);
        path_io::create_dir_all(path.parent().unwrap_or(root))
            .and_then(|()| path_io::write_scratch(&path, content.as_bytes()))
            .map_err(|error| failed(error.to_string()))?;
    }
    Ok(())
}

fn replace_site(rendered: &Path, site: &Path, previous: &Path) -> Result<(), dx_error::DxError> {
    let cannot_write =
        |error: io::Error| failed(format!("cannot write {}: {error}", site.display()));
    let kept = match fs::rename(site, previous) {
        Ok(()) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(cannot_write(error)),
    };
    fs::rename(rendered, site).map_err(|error| {
        if kept {
            let _restored = fs::rename(previous, site);
        }
        cannot_write(error)
    })
}

pub(crate) fn build_site(
    events: &OutputEvents,
    workspace: &Path,
    book_root: Option<&Path>,
    shards: &[PathBuf],
) -> Result<PathBuf, dx_error::DxError> {
    let mdbook = built_mdbook(events, workspace)?;
    let root = workspace.join(DOCS_DIR);
    let work = root.join("work");
    let site = root.join("site");
    dx_atomic_fs::discard_dir(&work);
    let default_book = work.join("book");
    if book_root.is_none() {
        write_default_book(&default_book)?;
    }
    let book = refused("site_build", Book::read(book_root.unwrap_or(&default_book)))?;
    let api = if shards.is_empty() {
        None
    } else {
        path_io::create_dir_all(&work).map_err(|error| failed(error.to_string()))?;
        let options = aggregate_options(shards, &book.source_url, &work);
        refused("site_aggregate", dx_site_aggregate::run(&options))?;
        Some(Api {
            page: options.api.into(),
            summary: options.summary.into(),
            tree: options.api_tree.into(),
        })
    };
    let rendered = refused(
        "site_build",
        build_book(&mdbook, &book, api.as_ref(), &work),
    )?;
    let findings = refused("site_check", broken_links(&rendered))?;
    if !findings.is_empty() {
        let lines: Vec<String> = findings.iter().map(ToString::to_string).collect();
        return Err(failed(format!("site_check: {}", lines.join("\n"))));
    }
    replace_site(&rendered, &site, &work.join("previous"))?;
    dx_atomic_fs::discard_dir(&work);
    Ok(site)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_path::posix_str;

    #[test]
    fn aggregate_gets_every_shard_once_in_order() {
        let shards = [PathBuf::from("/w/a/a.shard"), PathBuf::from("/w/b/b.shard")];
        let options = aggregate_options(
            &shards,
            "https://x.test/",
            Path::new("/w/.cache/dx/docs/work"),
        );
        let listed: Vec<String> = options.shards.iter().map(|item| posix_str(item)).collect();
        assert_eq!(listed, ["/w/a/a.shard", "/w/b/b.shard"]);
        assert_eq!(posix_str(&options.api_tree), "/w/.cache/dx/docs/work/api");
        assert_eq!(options.source_url, "https://x.test/");
    }

    #[test]
    fn the_book_of_a_scope_is_in_its_directory_or_its_docs() {
        let dir = dx_test_scratch::tempdir("docs-find-book");
        let root = dir.path();
        for book in ["docs/book.toml", "a/book.toml", "a/docs/book.toml"] {
            dx_test_scratch::write_file(root, book, "");
        }
        for (targets, expected) in [
            (&[][..], Some("docs")),
            (&["//..."], Some("docs")),
            (&["//a/..."], Some("a")),
            (&["//docs/..."], Some("docs")),
            (&["//b/..."], None),
            (&["//a:all"], None),
            (&["//a:site"], None),
            (&["//a/...", "//docs/..."], None),
        ] {
            let targets: Vec<String> = targets.iter().map(|&item| item.to_owned()).collect();
            assert_eq!(
                find_book(root, &targets),
                expected.map(|name| root.join(name)),
                "{targets:?}"
            );
        }
    }

    #[test]
    fn a_new_site_replaces_the_old_one_only_once_it_can() {
        let dir = dx_test_scratch::tempdir("docs-replace-site");
        let root = dir.path();
        let [rendered, site, previous] =
            ["rendered", "site", "previous"].map(|name| root.join(name));
        dx_test_scratch::write_file(root, "site/index.html", "old");
        assert!(replace_site(&rendered, &site, &previous).is_err());
        assert_eq!(fs::read_to_string(site.join("index.html")).unwrap(), "old");
        dx_test_scratch::write_file(root, "rendered/index.html", "new");
        replace_site(&rendered, &site, &previous).unwrap();
        assert_eq!(fs::read_to_string(site.join("index.html")).unwrap(), "new");
    }

    #[test]
    fn a_refusal_names_its_tool() {
        refused("site_build", Ok::<(), String>(())).unwrap();
        let error = refused::<(), _>("site_build", Err("no pages")).err();
        assert!(
            error.is_some_and(|error| error.to_string().contains("site_build: no pages")),
            "refusal lost its tool name"
        );
    }

    #[test]
    fn an_undecodable_shard_is_refused() {
        let dir = dx_test_scratch::tempdir("docs-site-shard");
        let shard = dir.path().join("bad.shard");
        fs::write(&shard, b"not a shard").unwrap();
        let work = dir.path().join("work");
        fs::create_dir_all(&work).unwrap();
        let refusal = dx_site_aggregate::run(&aggregate_options(&[shard], "", &work))
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(refusal.contains("bad.shard"), "{refusal}");
    }
}
