extern crate alloc;

use crate::AdoptError;
use crate::licenses;
use crate::module_deps;
use alloc::collections::BTreeSet;
use alloc::sync::Arc;
use core::cell::RefCell;
use dx_path::state;
use dx_process_core::capture;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

thread_local! {
    static SNAPSHOT: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

enum PackageScope<'src> {
    Everything,
    Package(&'src str),
    Tree(&'src str),
}

impl<'src> PackageScope<'src> {
    fn split(scopes: Vec<Self>) -> (bool, Vec<&'src str>, BTreeSet<&'src str>) {
        let mut everything = false;
        let mut trees = Vec::new();
        let mut packages = BTreeSet::new();
        for scope in scopes {
            match scope {
                Self::Everything => everything = true,
                Self::Tree(dir) => trees.push(dir),
                Self::Package(dir) => {
                    let _new = packages.insert(dir);
                }
            }
        }
        (everything, trees, packages)
    }
}

#[derive(Debug)]
pub(crate) struct Listed {
    pub dir: String,
    pub name: String,
    pub rel: String,
}

type Shared = Arc<Mutex<Snapshot>>;

#[derive(Debug)]
struct Snapshot {
    files: Vec<String>,
    root: PathBuf,
    walks: Vec<(PathBuf, Vec<String>, Arc<[Listed]>)>,
}

#[derive(Debug)]
pub struct FileSnapshot {
    owner: bool,
}

#[derive(Debug)]
pub struct SnapshotHandle(Option<Shared>);

#[derive(Debug)]
pub struct Entered {
    previous: Option<Shared>,
}

impl FileSnapshot {
    #[must_use]
    #[inline]
    pub fn begin() -> Self {
        let owner = SNAPSHOT.with(|slot| {
            let mut held = slot.borrow_mut();
            let fresh = held.is_none();
            if fresh {
                *held = Some(Arc::new(Mutex::new(Snapshot::empty())));
            }
            fresh
        });
        Self { owner }
    }

    #[inline]
    pub fn forget() {
        if let Some(shared) = active() {
            *locked(&shared) = Snapshot::empty();
        }
    }

    #[must_use]
    #[inline]
    pub fn handle() -> SnapshotHandle {
        SnapshotHandle(active())
    }
}

impl SnapshotHandle {
    #[must_use]
    #[inline]
    pub fn enter(&self) -> Entered {
        Entered {
            previous: SNAPSHOT.with(|slot| slot.replace(self.0.clone())),
        }
    }
}

impl Drop for Entered {
    #[inline]
    fn drop(&mut self) {
        SNAPSHOT.with(|slot| *slot.borrow_mut() = self.previous.take());
    }
}

impl Drop for FileSnapshot {
    #[inline]
    fn drop(&mut self) {
        if self.owner {
            SNAPSHOT.with(|slot| *slot.borrow_mut() = None);
        }
    }
}

fn active() -> Option<Shared> {
    SNAPSHOT.with(|slot| slot.borrow().clone())
}

fn locked(shared: &Shared) -> MutexGuard<'_, Snapshot> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Snapshot {
    const fn empty() -> Self {
        Self {
            files: Vec::new(),
            root: PathBuf::new(),
            walks: Vec::new(),
        }
    }
}

pub(crate) fn snapshot_walk<E>(
    root: &Path,
    skip: &[&str],
    list: impl FnOnce() -> Result<Vec<Listed>, E>,
) -> Result<Arc<[Listed]>, E> {
    let Some(shared) = active() else {
        return Ok(list()?.into());
    };
    let mut snapshot = locked(&shared);
    if let Some(walk) = snapshot
        .walks
        .iter()
        .find(|walk| walk.0 == root && walk.1 == skip)
    {
        return Ok(Arc::clone(&walk.2));
    }
    let listed: Arc<[Listed]> = list()?.into();
    snapshot.walks.push((
        root.to_path_buf(),
        skip.iter().map(|dir| (*dir).to_owned()).collect(),
        Arc::clone(&listed),
    ));
    Ok(listed)
}

fn core_marks() -> impl Iterator<Item = (&'static str, Vec<&'static str>)> {
    dx_families::core_families().iter().map(|family| {
        (
            family.family.as_str(),
            family.marks.iter().map(String::as_str).collect(),
        )
    })
}

fn language_marks() -> Vec<(&'static str, Vec<&'static str>)> {
    let languages = dx_families::quality_marks();
    languages
        .iter()
        .map(|language| {
            let own = language
                .marks
                .iter()
                .filter(|mark| {
                    !languages.iter().any(|other| {
                        other.language != language.language && other.marks.contains(*mark)
                    })
                })
                .map(String::as_str)
                .collect();
            (language.family.as_str(), own)
        })
        .collect()
}

#[must_use]
#[inline]
pub fn detected_families(root: &Path) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut extensions = BTreeSet::new();
    for path in source_files(root) {
        let name = path.rsplit('/').next().unwrap_or_default();
        if let Some((stem, ext)) = name.rsplit_once('.')
            && !stem.is_empty()
        {
            let _inserted_3 = extensions.insert(format!(".{}", ext.to_ascii_lowercase()));
        }
        let _inserted_2 = names.insert(name.to_owned());
    }
    let languages = language_marks();
    let mut found: BTreeSet<String> = core_marks()
        .chain(languages)
        .filter(|entry| {
            entry.1.iter().any(|mark| {
                if mark.starts_with('.') {
                    extensions.contains(*mark)
                } else {
                    names.contains(*mark)
                }
            })
        })
        .map(|(id, _)| id.to_owned())
        .collect();
    if dx_families::hub("go").is_some_and(|hub| names.contains(hub.manifest.as_str())) {
        let _inserted = found.insert("go_module".to_owned());
    }
    found
}

fn is_named_file(name: &str) -> bool {
    dx_families::quality_languages()
        .iter()
        .any(|language| language.file_names.iter().any(|file| file == name))
}

#[must_use]
#[inline]
pub fn file_extensions(root: &Path) -> BTreeSet<String> {
    extensions_of(&source_files(root))
}

fn extensions_of(paths: &[String]) -> BTreeSet<String> {
    paths
        .iter()
        .filter_map(|path| {
            let name = path.rsplit('/').next()?;
            if is_named_file(name) {
                return Some(name.to_owned());
            }
            if let Some((head, _)) = name.split_once('.')
                && is_named_file(head)
            {
                return Some(head.to_owned());
            }
            let (stem, ext) = name.rsplit_once('.')?;
            (!stem.is_empty()).then(|| format!(".{}", ext.to_ascii_lowercase()))
        })
        .collect()
}

#[must_use]
#[inline]
pub fn quality_marks(root: &Path) -> BTreeSet<String> {
    with_licenses(root, file_extensions(root))
}

fn with_licenses(root: &Path, mut marks: BTreeSet<String>) -> BTreeSet<String> {
    let module = fs::read_to_string(root.join("MODULE.bazel")).unwrap_or_default();
    marks.extend(license_marks(&module));
    marks
}

fn license_marks(module: &str) -> impl Iterator<Item = String> {
    licenses::accepted_license_ids(module)
        .into_iter()
        .map(|id| dx_families::license_mark(&id))
}

#[inline]
pub fn consumer_quality_marks(
    root: &Path,
    targets: &[String],
) -> Result<BTreeSet<String>, AdoptError> {
    let all = source_files(root);
    let packages = package_dirs(&all);
    let (everything, trees, scoped) =
        PackageScope::split(targets.iter().map(|target| package_scope(target)).collect());
    let files: Vec<String> = all
        .iter()
        .filter(|path| {
            everything
                || trees.iter().any(|dir| under_tree(dir, path))
                || (!scoped.is_empty() && scoped.contains(owning_package(path, &packages)))
        })
        .cloned()
        .collect();
    let module = fs::read_to_string(root.join("MODULE.bazel")).unwrap_or_default();
    let config = dx_config::load(root).map_err(|error| AdoptError::DxConfig {
        detail: error.to_string(),
    })?;
    let mut marks = project_quality_marks(&files, &module, config.as_ref())?;
    marks.extend(content_marks_of(root, &files));
    Ok(marks)
}

#[must_use]
#[inline]
pub fn content_marks(root: &Path) -> BTreeSet<String> {
    content_marks_of(root, &source_files(root))
}

fn content_marks_of(root: &Path, paths: &[String]) -> BTreeSet<String> {
    let mut pending: Vec<&[String]> = dx_families::quality_languages()
        .iter()
        .map(|language| language.aspect_yaml_keys.as_slice())
        .filter(|keys| !keys.is_empty())
        .collect();
    let mut marks = BTreeSet::new();
    let yaml = paths.iter().filter(|path| {
        let ext = path.rsplit_once('.').map_or("", |(_, ext)| ext);
        ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml")
    });
    for path in yaml {
        if pending.is_empty() {
            break;
        }
        let Ok(text) = fs::read_to_string(root.join(path)) else {
            continue;
        };
        let (found, rest): (Vec<&[String]>, Vec<&[String]>) = pending
            .into_iter()
            .partition(|keys| has_top_level_keys(&text, keys));
        marks.extend(found.into_iter().map(dx_families::yaml_keys_mark));
        pending = rest;
    }
    marks
}

fn has_top_level_keys(text: &str, keys: &[String]) -> bool {
    text.split("\n---").any(|document| {
        let top: BTreeSet<&str> = document
            .lines()
            .filter(|line| !line.starts_with([' ', '\t', '#', '-']))
            .filter_map(|line| line.split_once(':'))
            .map(|(key, _)| key.trim().trim_matches(['"', '\'']))
            .collect();
        keys.iter().all(|key| top.contains(key.as_str()))
    })
}

fn package_scope(target: &str) -> PackageScope<'_> {
    use dx_path::label::{Label, Repo};
    match Label::parse(target) {
        Some(label) if label.repo == Repo::Local && !label.relative => label
            .package
            .strip_suffix("...")
            .map_or(PackageScope::Package(label.package), |dir| {
                PackageScope::Tree(dir.trim_end_matches('/'))
            }),
        _ => PackageScope::Everything,
    }
}

fn package_dirs(files: &[String]) -> BTreeSet<&str> {
    files
        .iter()
        .filter_map(|path| {
            let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
            matches!(name, "BUILD" | "BUILD.bazel").then_some(dir)
        })
        .collect()
}

fn owning_package<'src>(path: &'src str, packages: &BTreeSet<&str>) -> &'src str {
    let mut dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
    while !dir.is_empty() && !packages.contains(dir) {
        dir = dir.rsplit_once('/').map_or("", |(parent, _)| parent);
    }
    dir
}

fn under_tree(dir: &str, path: &str) -> bool {
    dir.is_empty()
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[inline]
pub fn project_quality_marks(
    paths: &[String],
    module: &str,
    config: Option<&dx_config::DxConfig>,
) -> Result<BTreeSet<String>, AdoptError> {
    let mut marks = extensions_of(paths);
    marks.extend(license_marks(module));
    let selection = dx_config::effective(config).map_err(|error| AdoptError::DxConfig {
        detail: error.to_string(),
    })?;
    marks.extend(
        selected_tools(&selection)
            .iter()
            .map(|id| dx_families::tool_mark(id)),
    );
    marks.extend(
        selection
            .disabled
            .iter()
            .map(|id| dx_families::disabled_mark(id)),
    );
    Ok(marks)
}

fn selected_tools(selection: &dx_config::Selection) -> BTreeSet<String> {
    selection
        .families
        .values()
        .flat_map(|family| {
            family
                .lint
                .iter()
                .chain(&family.format)
                .chain(&family.typecheck)
                .chain(&family.audit)
        })
        .cloned()
        .collect()
}

#[must_use]
#[inline]
pub fn consumer_file_extensions(root: &Path) -> Option<BTreeSet<String>> {
    (!module_deps::is_rules_dx_root(root)).then(|| file_extensions(root))
}

pub(crate) fn has_deployment(root: &Path) -> bool {
    let repo = dx_module_bazel::rules_dx_repo(root);
    source_files(root).iter().any(|path| {
        let name = path.rsplit('/').next().unwrap_or(path);
        matches!(name, "BUILD" | "BUILD.bazel")
            && fs::read_to_string(root.join(path))
                .is_ok_and(|text| declares_deployment(&text, &repo))
    })
}

fn declares_deployment(text: &str, repo: &str) -> bool {
    use dx_path::label::{Label, Repo};
    dx_module_bazel::loaded_calls(text).is_ok_and(|calls| {
        calls.iter().any(|call| {
            let (module, symbol) = (&call.0, &call.1);
            Label::parse(module).is_some_and(|label| {
                !label.relative
                    && label.package == "deploy"
                    && label.name == "defs.bzl"
                    && match label.repo {
                        Repo::Local => true,
                        Repo::Apparent(name) => name.is_empty() || name == repo,
                        Repo::Canonical(_) => false,
                    }
            }) && (matches!(symbol.as_str(), "deployment" | "dx_deployment")
                || symbol.ends_with("_deploy"))
        })
    })
}

fn source_files(root: &Path) -> Vec<String> {
    let Some(shared) = active() else {
        return list_source_files(root);
    };
    let mut snapshot = locked(&shared);
    if snapshot.root == root {
        return snapshot.files.clone();
    }
    let files = list_source_files(root);
    snapshot.files.clone_from(&files);
    snapshot.root = root.to_path_buf();
    files
}

fn list_source_files(root: &Path) -> Vec<String> {
    let ignored = bazelignore(root);
    let mut paths = git_files(root).unwrap_or_else(|| walk(root, false, &[]));
    paths.retain(|path| {
        path != state::DX_DIR
            && !path.starts_with(".dx/")
            && !ignored.iter().any(|dir| {
                path.strip_prefix(dir.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
            })
    });
    paths
}

fn bazelignore(root: &Path) -> Vec<String> {
    let text = fs::read_to_string(root.join(".bazelignore")).unwrap_or_default();
    text.lines()
        .map(|line| line.trim().trim_end_matches('/'))
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.trim_start_matches("./").to_owned())
        .collect()
}

fn git_files(root: &Path) -> Option<Vec<String>> {
    if !root.join(".git").exists() {
        return None;
    }
    let mut git = capture::git_isolated(root);
    if let Some(parent) = root
        .canonicalize()
        .ok()
        .and_then(|dir| dir.parent().map(Path::to_path_buf))
    {
        let _output_3 = git.env("GIT_CEILING_DIRECTORIES", parent);
    }
    let out = capture::run_checked(
        git.args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ]),
        capture::DEFAULT_TIMEOUT,
    )
    .ok()?;
    let text = out.stdout_text();
    Some(
        text.split('\0')
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
            .collect(),
    )
}

#[must_use]
#[inline]
pub fn tree_paths(root: &Path) -> Vec<String> {
    walk(root, true, &["node_modules"])
}

fn walk(root: &Path, links: bool, skipped: &[&str]) -> Vec<String> {
    let mut files = Vec::new();
    let mut pending = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let rel = format!("{prefix}{name}");
            match (
                kind.is_dir(),
                kind.is_file() || (links && kind.is_symlink()),
            ) {
                (true, _) => {
                    if name != ".git"
                        && name != state::DX_DIR
                        && !name.starts_with("bazel-")
                        && !skipped.contains(&name.as_str())
                    {
                        pending.push((entry.path(), format!("{rel}/")));
                    }
                }
                (false, true) => files.push(rel),
                (false, false) => {}
            }
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load_graph;
    use alloc::collections::BTreeMap;
    use dx_config::{config, schema};
    use dx_test_scratch::{tempdir, write};

    const MODULE_FILE: &str = "MODULE.bazel";

    const MODULE: &str =
        "module(name = \"app\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";
    #[test]
    fn a_disabled_family_adds_its_mark() {
        let config = config::parse("schema_version = 1\n\n[families.go]\ndisabled = true\n")
            .expect("config");
        let paths = vec!["a/main.go".to_owned(), "b/lib.rs".to_owned()];
        let marks = project_quality_marks(&paths, "", Some(&config)).expect("marks");
        assert!(
            marks.contains(&dx_families::disabled_mark("go")),
            "{marks:?}"
        );
        assert!(
            !marks.contains(&dx_families::disabled_mark("rust")),
            "{marks:?}"
        );
        let plain_marks = project_quality_marks(&paths, "", None).expect("marks");
        assert!(
            !plain_marks.contains(&dx_families::disabled_mark("go")),
            "{plain_marks:?}"
        );
    }

    #[test]
    fn a_snapshot_lists_the_files_once_until_it_drops() {
        let root = tempdir("dx-families-snapshot-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        let guard = FileSnapshot::begin();
        assert_eq!(source_files(root.path()), ["a.py"]);
        write(root.path(), "b.py", "x = 1\n").unwrap();
        assert_eq!(source_files(root.path()), ["a.py"]);
        drop(guard);
        assert_eq!(source_files(root.path()).len(), 2);
    }

    #[test]
    fn a_nested_snapshot_reuses_the_outer_listing_and_leaves_it_on_drop() {
        let root = tempdir("dx-families-nested-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        let outer = FileSnapshot::begin();
        assert_eq!(source_files(root.path()), ["a.py"]);
        write(root.path(), "b.py", "x = 1\n").unwrap();
        let inner = FileSnapshot::begin();
        assert_eq!(source_files(root.path()), ["a.py"]);
        drop(inner);
        assert_eq!(source_files(root.path()), ["a.py"]);
        drop(outer);
        assert_eq!(source_files(root.path()).len(), 2);
    }

    #[test]
    fn a_thread_that_enters_the_handle_shares_the_listing() {
        let root = tempdir("dx-families-handle-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        let guard = FileSnapshot::begin();
        assert_eq!(source_files(root.path()), ["a.py"]);
        write(root.path(), "b.py", "x = 1\n").unwrap();
        let handle = FileSnapshot::handle();
        let (shared, apart) = std::thread::scope(|scope| {
            let shared = scope.spawn(|| {
                let _entered = handle.enter();
                source_files(root.path())
            });
            let apart = scope.spawn(|| source_files(root.path()));
            (shared.join().unwrap(), apart.join().unwrap())
        });
        assert_eq!(shared, ["a.py"]);
        assert_eq!(apart.len(), 2);
        drop(guard);
    }

    #[test]
    fn forget_clears_the_listing_but_keeps_the_snapshot_active() {
        let root = tempdir("dx-families-forget-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        let guard = FileSnapshot::begin();
        assert_eq!(source_files(root.path()), ["a.py"]);
        write(root.path(), "b.py", "x = 1\n").unwrap();
        FileSnapshot::forget();
        assert_eq!(source_files(root.path()).len(), 2);
        write(root.path(), "c.py", "x = 1\n").unwrap();
        assert_eq!(source_files(root.path()).len(), 2);
        drop(guard);
        assert_eq!(source_files(root.path()).len(), 3);
    }

    #[test]
    fn a_snapshot_walks_each_root_once_until_it_drops() {
        let root = tempdir("dx-families-walk-");
        let other = tempdir("dx-families-walk-other-");
        write(root.path(), "a/BUILD", "").unwrap();
        write(other.path(), "c/BUILD", "").unwrap();
        let walked = |dir: &Path| {
            let mut rels = Vec::new();
            load_graph::walk_workspace(dir, &[".git"], |_name, rel, _dir| {
                rels.push(rel.to_owned());
                false
            })
            .unwrap();
            rels
        };
        let guard = FileSnapshot::begin();
        assert_eq!(walked(root.path()), ["a/BUILD"]);
        assert_eq!(walked(other.path()), ["c/BUILD"]);
        write(root.path(), "b/BUILD", "").unwrap();
        assert_eq!(walked(root.path()), ["a/BUILD"]);
        drop(guard);
        assert_eq!(walked(root.path()).len(), 2);
    }

    #[test]
    fn deployment_calls_from_rules_dx_deploy_count() {
        let load = |label: &str, symbols: &str, body: &str| {
            format!("load(\"{label}\", {symbols})\n{body}")
        };
        let defs = "@rules_dx//deploy:defs.bzl";
        for (text, repo) in [
            (
                load(defs, "\"npm_deploy\"", "npm_deploy(name = \"a\")\n"),
                "rules_dx",
            ),
            (
                load(defs, "my = \"oci_deploy\"", "my(name = \"a\")\n"),
                "rules_dx",
            ),
            (
                load(defs, "\"deployment\"", "deployment(name = \"a\")\n"),
                "rules_dx",
            ),
            (
                load(defs, "\"dx_deployment\"", "dx_deployment(name = \"a\")\n"),
                "rules_dx",
            ),
            (
                load(
                    "//deploy:defs.bzl",
                    "\"npm_deploy\"",
                    "npm_deploy(name = \"a\")\n",
                ),
                "rules_dx",
            ),
            (
                load(
                    "@dx//deploy:defs.bzl",
                    "\"npm_deploy\"",
                    "npm_deploy(name = \"a\")\n",
                ),
                "dx",
            ),
        ] {
            assert!(declares_deployment(&text, repo), "{text}");
        }
        for text in [
            load(
                defs,
                "\"consumer_archive\", \"dx_sbom\", \"sbom\"",
                "consumer_archive(name = \"a\")\ndx_sbom(name = \"b\")\nsbom(name = \"c\")\n",
            ),
            load(
                "@other//:defs.bzl",
                "\"npm_deploy\"",
                "npm_deploy(name = \"a\")\n",
            ),
            load(defs, "\"npm_deploy\"", "x = 1\n"),
            load(defs, "\"deployment\"", "cross_deployment(name = \"a\")\n"),
            load(defs, "\"npm_deploy\"", "npm_deploy(\n"),
        ] {
            assert!(!declares_deployment(&text, "rules_dx"), "{text}");
        }
    }

    fn dx_toml_family_ids() -> BTreeSet<String> {
        schema::family_ids()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn detected_families_are_dx_toml_ids() {
        let dir = tempdir("dx-detected-families-");
        assert!(detected_families(dir.path()).is_empty());
        write(dir.path(), "a.py", "").unwrap();
        write(dir.path(), "src/b.rs", "").unwrap();
        write(dir.path(), "Dockerfile", "").unwrap();
        write(dir.path(), "docs/guide.adoc", "").unwrap();
        write(dir.path(), "schema/a.capnp", "").unwrap();
        write(dir.path(), "ui/Main.qml", "").unwrap();
        write(dir.path(), "app/Program.cs", "").unwrap();
        write(dir.path(), "lib/Lib.fs", "").unwrap();
        let found = detected_families(dir.path());
        assert_eq!(
            found,
            BTreeSet::from(
                [
                    "asciidoc",
                    "capnp",
                    "csharp",
                    "dockerfile",
                    "fsharp",
                    "python",
                    "qml",
                    "rust",
                ]
                .map(str::to_owned)
            )
        );
        let ids = dx_toml_family_ids();
        for id in &found {
            assert!(ids.contains(id), "{id} is not a dx.toml family id");
        }
    }

    #[test]
    fn every_detectable_family_is_a_dx_toml_id() {
        let ids = dx_toml_family_ids();
        for (id, marks) in core_marks().chain(language_marks()) {
            if !marks.is_empty() {
                assert!(ids.contains(id), "{id} is not a dx.toml family id");
            }
        }
    }

    #[test]
    fn languages_with_shared_files_only_are_not_detected_by_file() {
        let dir = tempdir("dx-shared-families-");
        write(dir.path(), "deploy.yaml", "").unwrap();
        write(dir.path(), "app.lua", "").unwrap();
        write(dir.path(), "kernel.cu", "").unwrap();
        let found = detected_families(dir.path());
        assert!(found.contains("lua"), "{found:?}");
        assert!(found.contains("cc"), "{found:?}");
        assert!(!found.contains("cuda"), "{found:?}");
        assert!(found.contains("yaml"), "{found:?}");
        for content_only in ["ansible", "kubernetes", "cloudformation"] {
            assert!(!found.contains(content_only), "{found:?}");
        }
    }

    #[test]
    fn core_families_have_no_lang_json_quality_entry() {
        for (id, _) in core_marks() {
            assert!(
                dx_families::quality_marks()
                    .iter()
                    .all(|language| language.language != id && language.family != id),
                "{id} has a lang.json quality entry; drop its core_aspects.json family"
            );
        }
    }

    #[test]
    fn core_families_keep_their_marks() {
        let marks: BTreeMap<&str, Vec<&str>> = core_marks().collect();
        assert_eq!(marks.get("json"), Some(&vec![".json"]));
        assert_eq!(
            marks.get("starlark"),
            Some(&vec![".bazel", ".bzl", ".star", "BUILD", "WORKSPACE"])
        );
        assert_eq!(marks.get("core"), Some(&vec![".yaml", ".yml"]));
        assert_eq!(marks.get("css"), Some(&vec![]));
    }

    #[test]
    fn quality_marks_add_the_accepted_licenses_to_the_extensions() {
        let dir = workspace(&["app/Main.java"], false);
        assert!(!quality_marks(dir.path()).contains("license:android-sdk-license"));
        write(
            dir.path(),
            MODULE_FILE,
            "lic = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")\nlic.accept(ids = [\"android-sdk-license\"])\n",
        )
        .unwrap();
        let marks = quality_marks(dir.path());
        assert!(marks.contains(".java"), "{marks:?}");
        assert!(marks.contains("license:android-sdk-license"), "{marks:?}");
    }

    #[test]
    fn every_workspace_marks_only_the_files_in_scope_rules_dx_included() {
        let dir = tempdir("families");
        write(dir.path(), "src/a.py", "").unwrap();
        write(dir.path(), "src/BUILD.bazel", "").unwrap();
        write(dir.path(), "tools/b.rs", "").unwrap();
        write(dir.path(), "tools/BUILD.bazel", "").unwrap();
        for module in ["", "module(name = \"rules_dx\")\n"] {
            write(dir.path(), MODULE_FILE, module).unwrap();
            let marks =
                consumer_quality_marks(dir.path(), &["//src:a".to_owned()]).expect("dx.toml");
            assert!(marks.contains(".py"), "{module:?}: {marks:?}");
            assert!(!marks.contains(".rs"), "{module:?}: {marks:?}");
        }
    }

    #[test]
    fn only_yaml_with_top_level_api_version_and_kind_marks_a_kubernetes_manifest() {
        let manifest = dx_families::yaml_keys_mark(&["apiVersion".to_owned(), "kind".to_owned()]);
        let whole = ["//...".to_owned()];
        let dir = tempdir("dx-yaml-keys-");
        write(dir.path(), MODULE_FILE, "").unwrap();
        write(dir.path(), "ci.yml", "name: ci\non:\n  push: {}\n").unwrap();
        write(
            dir.path(),
            "nested.yaml",
            "spec:\n  apiVersion: v1\n  kind: Pod\n",
        )
        .unwrap();
        write(
            dir.path(),
            "data.json",
            "{\"apiVersion\": \"v1\", \"kind\": \"Pod\"}",
        )
        .unwrap();
        let plain = consumer_quality_marks(dir.path(), &whole).expect("dx.toml");
        assert!(
            plain.contains(".yml") && plain.contains(".json"),
            "{plain:?}"
        );
        assert!(!plain.contains(&manifest), "{plain:?}");
        write(
            dir.path(),
            "deploy/app.yaml",
            "# app\n---\napiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: app\n",
        )
        .unwrap();
        let found = consumer_quality_marks(dir.path(), &whole).expect("dx.toml");
        assert!(found.contains(&manifest), "{found:?}");
        assert!(content_marks(dir.path()).contains(&manifest));
    }

    #[test]
    fn consumer_quality_marks_name_the_tools_dx_toml_turns_on() {
        let dir = workspace(&["README.md"], false);
        let whole = ["//...".to_owned()];
        let marks = || consumer_quality_marks(dir.path(), &whole).expect("dx.toml");
        let defaults = marks();
        assert!(defaults.contains(".md"), "{defaults:?}");
        assert!(
            defaults.contains(&dx_families::tool_mark("biome")),
            "{defaults:?}"
        );
        assert!(
            !defaults.contains(&dx_families::tool_mark("vale")),
            "{defaults:?}"
        );
        write(
            dir.path(),
            "dx.toml",
            "schema_version = 1\n\n[families.markdown]\nlint = [\"vale\"]\n",
        )
        .unwrap();
        let opted = marks();
        assert!(opted.contains(&dx_families::tool_mark("vale")), "{opted:?}");
        write(dir.path(), "dx.toml", "[families.nope]\n").unwrap();
        let _failure = consumer_quality_marks(dir.path(), &whole).unwrap_err();
    }

    #[test]
    fn consumer_quality_marks_hold_only_the_files_under_the_scoped_packages() {
        let dir = workspace(
            &[
                "app/lib.rs",
                "app/BUILD.bazel",
                "app/sub/BUILD.bazel",
                "app/sub/c.go",
                "apple/x.json",
                "web/a.ts",
                "web/BUILD.bazel",
                "README.md",
            ],
            false,
        );
        let marks = |scoped: &[&str]| {
            let targets: Vec<String> = scoped.iter().map(|target| (*target).to_owned()).collect();
            consumer_quality_marks(dir.path(), &targets).expect("dx.toml")
        };
        for (scope, subpackages) in [
            (&["//app/..."][..], true),
            (&["//app:app"], false),
            (&["//app"], false),
            (&["//app/...:all"], true),
        ] {
            let scoped = marks(scope);
            assert_eq!(scoped.contains(".go"), subpackages, "{scope:?}: {scoped:?}");
            assert!(
                scoped.contains(".rs") && scoped.contains(".bazel"),
                "{scope:?}: {scoped:?}"
            );
            assert!(
                !scoped.contains(".json") && !scoped.contains(".ts"),
                "{scope:?}: {scoped:?}"
            );
            assert!(!scoped.contains(".md"), "{scope:?}: {scoped:?}");
        }
        let both = marks(&["//app/...", "//web:a"]);
        assert!(both.contains(".rs") && both.contains(".ts"), "{both:?}");
        for (scope, subpackages) in [
            (&["//..."][..], true),
            (&["@other//x:y"], true),
            (&["//:all"], false),
            (&["//:readme"], false),
        ] {
            let scoped_marks = marks(scope);
            assert!(
                scoped_marks.contains(".md") && scoped_marks.contains(".json"),
                "{scope:?}: {scoped_marks:?}"
            );
            assert_eq!(
                scoped_marks.contains(".rs"),
                subpackages,
                "{scope:?}: {scoped_marks:?}"
            );
        }
    }

    #[test]
    fn docs_treat_a_workspace_without_module_deps_as_a_consumer_and_rules_dx_not() {
        let dir = tempdir("families");
        write(dir.path(), MODULE_FILE, "").unwrap();
        write(dir.path(), "src/a.go", "").unwrap();
        let extensions = consumer_file_extensions(dir.path()).expect("consumer extensions");
        assert!(extensions.contains(".go"), "{extensions:?}");
        assert!(!extensions.contains(".rs"), "{extensions:?}");
        write(dir.path(), MODULE_FILE, "module(name = \"rules_dx\")\n").unwrap();
        assert_eq!(consumer_file_extensions(dir.path()), None);
    }

    fn workspace(files: &[&str], with_git: bool) -> dx_test_scratch::TempDir {
        let dir = tempdir("families");
        write(dir.path(), MODULE_FILE, MODULE).unwrap();
        for file in files {
            write(dir.path(), file, "").unwrap();
        }
        if with_git {
            dx_test_git::init_main(dir.path(), dir.path());
        }
        dir
    }

    #[test]
    fn dx_directory_files_are_not_sources() {
        let dir = workspace(&["A.java", ".dx/config/ruff/extra.toml"], true);
        let extensions = file_extensions(dir.path());
        assert!(extensions.contains(".java"));
        assert!(!extensions.contains(".toml"));
    }

    #[test]
    fn a_tree_without_git_is_walked() {
        let dir = workspace(&["src/A.java", ".git/x.go", "bazel-out/y.go"], false);
        let extensions = file_extensions(dir.path());
        assert!(extensions.contains(".java"));
        assert!(!extensions.contains(".go"));
    }

    #[test]
    fn a_broken_git_dir_under_a_parent_repo_is_walked() {
        let outer = tempdir("families");
        dx_test_git::init_main(outer.path(), outer.path());
        let root = outer.path().join("app");
        write(&root, MODULE_FILE, MODULE).unwrap();
        for file in ["src/A.java", ".git/x.go", "bazel-out/y.go"] {
            write(&root, file, "").unwrap();
        }
        let extensions = file_extensions(&root);
        assert!(extensions.contains(".java"));
        assert!(!extensions.contains(".go"));
    }

    #[test]
    fn lang_json_file_names_are_reported() {
        let dir = workspace(&["CMakeLists.txt", "sub/Makefile", "README"], true);
        let extensions = file_extensions(dir.path());
        assert!(extensions.contains("CMakeLists.txt"));
        assert!(extensions.contains("Makefile"));
        assert!(!extensions.contains("README"));
    }

    #[test]
    fn a_file_name_before_a_dot_is_reported() {
        let dir = workspace(&["Dockerfile.prod", "web/app.Dockerfile"], true);
        let extensions = file_extensions(dir.path());
        assert!(extensions.contains("Dockerfile"));
        assert!(extensions.contains(".dockerfile"));
        assert!(!extensions.contains(".prod"));
    }

    #[test]
    fn bazelignore_dirs_are_skipped() {
        let dir = workspace(&["vendor/A.java", ".bazelignore"], true);
        write(dir.path(), ".bazelignore", "# vendored\nvendor/\n").unwrap();
        assert!(!file_extensions(dir.path()).contains(".java"));
    }
}
