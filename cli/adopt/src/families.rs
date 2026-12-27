extern crate alloc;

use crate::AdoptError;
use crate::licenses;
use crate::module_deps;
use crate::module_pin::{listed_text, parse_error, read_error, read_listed};
use crate::source_tree::SourceTree;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use core::cell::RefCell;
use dx_atomic_fs::path_io::PathIoError;
use dx_generate::SyncError;
use dx_module_bazel::{MODULE_BAZEL, ModuleFile, RULES_DX, read_module};
use dx_settings::{FamilySelection, Settings};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

thread_local! {
    static SNAPSHOT: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

type IsTranslation = dyn Fn(&Path) -> io::Result<Option<bool>>;

type ReadText = dyn Fn(&Path) -> io::Result<Option<String>>;

type Unread = BTreeMap<String, String>;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct QualityMarks {
    pub found: BTreeSet<String>,
    pub unread: Unread,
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
        Self { walks: Vec::new() }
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

fn without_qt_translations<'path>(
    tree: &SourceTree,
    paths: &'path [String],
    is_translation: &IsTranslation,
) -> Result<(impl Iterator<Item = &'path str>, Unread), PathIoError> {
    let is_ts = |path: &str| dx_families::has_ts_extension(Path::new(path));
    let read_failed = |path: &str, source| PathIoError::Read {
        path: tree.root().join(path),
        source,
    };
    let mut has_typescript = false;
    let mut denied: Vec<(&String, io::Error)> = Vec::new();
    for path in paths.iter().filter(|path| is_ts(path)) {
        match is_translation(&tree.root().join(path)) {
            Ok(Some(false)) => {
                has_typescript = true;
                denied.clear();
                break;
            }
            Ok(Some(true) | None) => {}
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                denied.push((path, error));
            }
            Err(error) => return Err(read_failed(path, error)),
        }
    }
    let unread =
        untracked_unread(tree, denied).map_err(|(path, error)| read_failed(path, error))?;
    let kept = paths
        .iter()
        .map(String::as_str)
        .filter(move |path| has_typescript || !is_ts(path));
    Ok((kept, unread))
}

fn untracked_unread<'path>(
    tree: &SourceTree,
    denied: Vec<(&'path String, io::Error)>,
) -> Result<Unread, (&'path String, io::Error)> {
    let mut unread = Unread::new();
    if denied.is_empty() {
        return Ok(unread);
    }
    let tracked = tree.tracked();
    for (path, error) in denied {
        if tracked.as_ref().is_none_or(|files| files.contains(path)) {
            return Err((path, error));
        }
        drop(unread.insert(path.clone(), error.to_string()));
    }
    Ok(unread)
}

#[inline]
pub fn detected_families(tree: &SourceTree) -> Result<BTreeSet<String>, SyncError> {
    let listing = tree.listing()?;
    let (paths, _) =
        without_qt_translations(tree, &listing.files, &dx_families::is_qt_translation_file)?;
    let mut found = families_of(paths);
    found.extend(loaded_families(tree, &found)?);
    Ok(found)
}

fn loaded_families(
    tree: &SourceTree,
    found: &BTreeSet<String>,
) -> Result<BTreeSet<String>, SyncError> {
    let root = tree.root();
    let mut repos = vec![format!(
        "@{}",
        dx_module_bazel::rules_dx_repo(root).map_err(SyncError::ModuleFile)?
    )];
    let own_name = ModuleFile::parse(&read_module(&root.join(MODULE_BAZEL))?);
    if own_name.is_ok_and(|module| {
        module
            .calls_named("module")
            .any(|call| call.str("name") == Some(RULES_DX))
    }) {
        repos.push(String::new());
    }
    let languages: BTreeMap<&str, &str> = dx_families::quality_marks()
        .iter()
        .filter(|language| !found.contains(&language.family))
        .map(|language| (language.language.as_str(), language.family.as_str()))
        .collect();
    let rules: BTreeMap<&str, &str> = dx_families::core_families()
        .iter()
        .filter(|family| !found.contains(&family.family))
        .flat_map(|family| {
            family
                .rules
                .iter()
                .map(|rule| (rule.as_str(), family.family.as_str()))
        })
        .collect();
    let needles: Vec<String> = repos
        .iter()
        .flat_map(|repo| languages.keys().map(move |name| format!("{repo}//{name}")))
        .chain(rules.keys().map(|rule| (*rule).to_owned()))
        .collect();
    let family_of = |module: &str, symbol: &str| {
        rules.get(symbol).copied().or_else(|| {
            let file = repos
                .iter()
                .find_map(|repo| module.strip_prefix(repo.as_str()))
                .filter(|file| file.starts_with("//"))?;
            dx_families::rule_owners(file)
                .languages(&[])
                .into_iter()
                .find_map(|language| languages.get(language).copied())
        })
    };
    Ok(tree
        .build_files()?
        .iter()
        .filter_map(|build| build.text.as_deref().ok())
        .filter(|text| needles.iter().any(|needle| text.contains(needle.as_str())))
        .filter_map(|text| dx_module_bazel::loaded_calls(text).ok())
        .flatten()
        .filter_map(|(module, symbol)| family_of(&module, &symbol))
        .map(str::to_owned)
        .collect())
}

#[must_use]
#[inline]
pub fn families_of<'path>(paths: impl IntoIterator<Item = &'path str>) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut extensions = BTreeSet::new();
    for path in paths {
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

#[inline]
pub fn file_extensions(tree: &SourceTree) -> Result<BTreeSet<String>, PathIoError> {
    let listing = tree.listing()?;
    without_qt_translations(tree, &listing.files, &dx_families::is_qt_translation_file)
        .map(|(paths, _)| extensions_of(paths))
}

fn extensions_of<'path>(paths: impl IntoIterator<Item = &'path str>) -> BTreeSet<String> {
    paths
        .into_iter()
        .filter_map(|path| mark_of(path.rsplit('/').next()?))
        .collect()
}

fn mark_of(name: &str) -> Option<String> {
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
}

pub(crate) fn is_program_name(name: &str) -> bool {
    static MARKS: OnceLock<BTreeSet<&str>> = OnceLock::new();
    let marks = MARKS.get_or_init(|| {
        dx_families::quality_languages()
            .iter()
            .filter(|language| {
                !language.file_extensions.iter().any(|extension| {
                    dx_ecosystems::is_generated_source_name(&format!("a{extension}"))
                })
            })
            .flat_map(|language| language.file_extensions.iter().chain(&language.file_names))
            .map(String::as_str)
            .collect()
    });
    mark_of(name).is_some_and(|mark| marks.contains(mark.as_str()))
}

#[inline]
pub fn quality_marks(tree: &SourceTree) -> Result<BTreeSet<String>, AdoptError> {
    let root = tree.root();
    let mut marks = file_extensions(tree).map_err(|error| AdoptError::path_io(root, &error))?;
    marks.extend(license_marks(
        &module_deps::module_text(root)?,
        &module_deps::rules_dx_repo(root)?,
    )?);
    Ok(marks)
}

fn license_marks(
    module: &str,
    repo: &str,
) -> Result<impl Iterator<Item = String> + use<>, AdoptError> {
    let file = ModuleFile::parse(module)
        .map_err(|error| parse_error(MODULE_BAZEL, error.line())(error))?;
    Ok(licenses::accepted_license_ids(&file, repo)
        .into_iter()
        .map(|id| dx_families::license_mark(&id)))
}

#[inline]
pub fn consumer_quality_marks(
    tree: &SourceTree,
    targets: &[String],
) -> Result<QualityMarks, AdoptError> {
    let listing = tree
        .listing()
        .map_err(|error| AdoptError::path_io(tree.root(), &error))?;
    let all = &listing.files;
    let packages = package_dirs(all);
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
    quality_marks_of(tree, &files)
}

#[inline]
pub fn owned_quality_marks(
    tree: &SourceTree,
    owned: &[String],
) -> Result<QualityMarks, AdoptError> {
    let owned: BTreeSet<&str> = owned.iter().map(String::as_str).collect();
    let files: Vec<String> = tree
        .listing()
        .map_err(|error| AdoptError::path_io(tree.root(), &error))?
        .files
        .iter()
        .filter(|path| owned.contains(path.as_str()))
        .cloned()
        .collect();
    quality_marks_of(tree, &files)
}

fn quality_marks_of(tree: &SourceTree, files: &[String]) -> Result<QualityMarks, AdoptError> {
    let root = tree.root();
    let module = module_deps::module_text(root)?;
    let repo = module_deps::rules_dx_repo(root)?;
    let settings = dx_settings::load(root).map_err(|detail| AdoptError::Settings { detail })?;
    let mut marks = content_marks_of(tree, files, &listed_text)?;
    let (paths, unread) =
        without_qt_translations(tree, files, &dx_families::is_qt_translation_file)
            .map_err(|error| AdoptError::path_io(root, &error))?;
    marks.unread.extend(unread);
    marks
        .found
        .extend(project_quality_marks(paths, &module, &repo, &settings)?);
    Ok(marks)
}

fn content_marks_of(
    tree: &SourceTree,
    paths: &[String],
    read: &ReadText,
) -> Result<QualityMarks, AdoptError> {
    let mut pending: Vec<&[String]> = dx_families::quality_languages()
        .iter()
        .map(|language| language.aspect_yaml_keys.as_slice())
        .filter(|keys| !keys.is_empty())
        .collect();
    let mut marks = QualityMarks::default();
    let mut denied: Vec<(&String, io::Error)> = Vec::new();
    let yaml = paths.iter().filter(|path| {
        let ext = path.rsplit_once('.').map_or("", |(_, ext)| ext);
        ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml")
    });
    for path in yaml {
        if pending.is_empty() {
            break;
        }
        let text = match read(&tree.root().join(path)) {
            Ok(Some(text)) => text,
            Ok(None) => continue,
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                denied.push((path, error));
                continue;
            }
            Err(error) => return Err(read_error(tree.root(), path)(error)),
        };
        let (found, rest): (Vec<&[String]>, Vec<&[String]>) = pending
            .into_iter()
            .partition(|keys| has_top_level_keys(&text, keys));
        marks
            .found
            .extend(found.into_iter().map(dx_families::yaml_keys_mark));
        pending = rest;
    }
    marks.unread = untracked_unread(tree, denied)
        .map_err(|(path, error)| read_error(tree.root(), path)(error))?;
    Ok(marks)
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

pub(crate) fn package_dirs(files: &[String]) -> BTreeSet<&str> {
    files
        .iter()
        .filter_map(|path| {
            let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
            matches!(name, "BUILD" | "BUILD.bazel").then_some(dir)
        })
        .collect()
}

pub(crate) fn owning_package<'src>(path: &'src str, packages: &BTreeSet<&str>) -> &'src str {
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
pub fn project_quality_marks<'path>(
    paths: impl IntoIterator<Item = &'path str>,
    module: &str,
    repo: &str,
    settings: &Settings,
) -> Result<BTreeSet<String>, AdoptError> {
    let mut marks = extensions_of(paths);
    marks.extend(license_marks(module, repo)?);
    marks.extend(
        settings
            .families
            .values()
            .flat_map(FamilySelection::tools)
            .map(|id| dx_families::tool_mark(id)),
    );
    marks.extend(
        settings
            .families
            .iter()
            .filter(|(_, selection)| selection.tools().next().is_none())
            .map(|(id, _)| dx_families::disabled_mark(id)),
    );
    Ok(marks)
}

pub(crate) fn has_deployment(tree: &SourceTree) -> Result<bool, AdoptError> {
    let root = tree.root();
    let repo = module_deps::rules_dx_repo(root)?;
    let listing = tree
        .listing()
        .map_err(|error| AdoptError::path_io(tree.root(), &error))?;
    let build_files = listing.files.iter().filter(|path| {
        let name = path.rsplit('/').next().unwrap_or(path);
        matches!(name, "BUILD" | "BUILD.bazel")
    });
    for path in build_files {
        if read_listed(root, path)?.is_some_and(|text| declares_deployment(&text, &repo)) {
            return Ok(true);
        }
    }
    Ok(false)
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
            }) && (symbol == "deployment" || symbol.ends_with("_deploy"))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load_graph;
    use dx_test_scratch::{tempdir, write};
    use std::fs;
    use std::process::Command;

    const MODULE_FILE: &str = "MODULE.bazel";

    const MODULE: &str =
        "module(name = \"app\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";
    #[test]
    fn a_family_without_tools_adds_its_mark() {
        let settings = |tags: &str| {
            dx_settings::parse(&format!(
                "dx = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx\")\n{tags}\n"
            ))
            .expect("settings")
        };
        let paths = ["a/main.go".to_owned(), "b/lib.rs".to_owned()];
        let marks = project_quality_marks(
            paths.iter().map(String::as_str),
            "",
            RULES_DX,
            &settings("dx.tools(language = \"go\", lint = [], format = [], typecheck = [])"),
        )
        .expect("marks");
        assert!(
            marks.contains(&dx_families::disabled_mark("go")),
            "{marks:?}"
        );
        assert!(
            !marks.contains(&dx_families::disabled_mark("rust")),
            "{marks:?}"
        );
        let plain_marks = project_quality_marks(
            paths.iter().map(String::as_str),
            "",
            RULES_DX,
            &settings(""),
        )
        .expect("marks");
        assert!(
            !plain_marks.contains(&dx_families::disabled_mark("go")),
            "{plain_marks:?}"
        );
    }

    fn content_marks(tree: &SourceTree) -> Result<QualityMarks, AdoptError> {
        let listing = tree
            .listing()
            .map_err(|error| AdoptError::path_io(tree.root(), &error))?;
        content_marks_of(tree, &listing.files, &listed_text)
    }

    fn walked(dir: &Path) -> Vec<String> {
        let mut rels = Vec::new();
        load_graph::walk_workspace(dir, &[".git"], |_name, rel, _dir| {
            rels.push(rel.to_owned());
            false
        })
        .unwrap();
        rels.sort();
        rels
    }

    #[test]
    fn a_nested_snapshot_reuses_the_outer_walk_and_leaves_it_on_drop() {
        let root = tempdir("dx-families-nested-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        let outer = FileSnapshot::begin();
        assert_eq!(walked(root.path()), ["a.py"]);
        write(root.path(), "b.py", "x = 1\n").unwrap();
        let inner = FileSnapshot::begin();
        assert_eq!(walked(root.path()), ["a.py"]);
        drop(inner);
        assert_eq!(walked(root.path()), ["a.py"]);
        drop(outer);
        assert_eq!(walked(root.path()).len(), 2);
    }

    #[test]
    fn a_thread_that_enters_the_handle_shares_the_walk() {
        let root = tempdir("dx-families-handle-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        let guard = FileSnapshot::begin();
        assert_eq!(walked(root.path()), ["a.py"]);
        write(root.path(), "b.py", "x = 1\n").unwrap();
        let handle = FileSnapshot::handle();
        let (shared, apart) = std::thread::scope(|scope| {
            let shared = scope.spawn(|| {
                let _entered = handle.enter();
                walked(root.path())
            });
            let apart = scope.spawn(|| walked(root.path()));
            (shared.join().unwrap(), apart.join().unwrap())
        });
        assert_eq!(shared, ["a.py"]);
        assert_eq!(apart.len(), 2);
        drop(guard);
    }

    #[test]
    fn forget_clears_the_walk_but_keeps_the_snapshot_active() {
        let root = tempdir("dx-families-forget-");
        write(root.path(), "a.py", "x = 1\n").unwrap();
        let guard = FileSnapshot::begin();
        assert_eq!(walked(root.path()), ["a.py"]);
        write(root.path(), "b.py", "x = 1\n").unwrap();
        FileSnapshot::forget();
        assert_eq!(walked(root.path()).len(), 2);
        write(root.path(), "c.py", "x = 1\n").unwrap();
        assert_eq!(walked(root.path()).len(), 2);
        drop(guard);
        assert_eq!(walked(root.path()).len(), 3);
    }

    #[test]
    fn a_snapshot_walks_each_root_once_until_it_drops() {
        let root = tempdir("dx-families-walk-");
        let other = tempdir("dx-families-walk-other-");
        write(root.path(), "a/BUILD", "").unwrap();
        write(other.path(), "c/BUILD", "").unwrap();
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
                "\"consumer_archive\", \"resources\"",
                "consumer_archive(name = \"a\")\nresources(name = \"b\")\n",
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

    #[test]
    fn detected_families_are_languages_of_the_tools_tag() {
        let dir = tempdir("dx-detected-families-");
        assert!(
            detected_families(&SourceTree::changing(dir.path()))
                .unwrap()
                .is_empty()
        );
        write(dir.path(), "a.py", "").unwrap();
        write(dir.path(), "src/b.rs", "").unwrap();
        write(dir.path(), "Dockerfile", "").unwrap();
        write(dir.path(), "docs/guide.adoc", "").unwrap();
        write(dir.path(), "schema/a.capnp", "").unwrap();
        write(dir.path(), "ui/Main.qml", "").unwrap();
        write(dir.path(), "app/Program.cs", "").unwrap();
        write(dir.path(), "lib/Lib.fs", "").unwrap();
        let found = detected_families(&SourceTree::changing(dir.path())).unwrap();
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
        let ids = dx_settings::language_ids();
        for id in &found {
            assert!(
                ids.contains(id.as_str()),
                "{id} is no language of `dx.tools`"
            );
        }
    }

    #[test]
    fn a_file_with_any_extension_of_a_language_turns_it_on() {
        for (path, family) in [
            ("schema/ping.avdl", "avro"),
            ("schema/ping.avsc", "avro"),
            ("web/site.css", "css"),
            ("web/theme.less", "css"),
            ("web/theme.scss", "css"),
            ("lib/Greet.pm", "perl"),
            ("t/greet.t", "perl"),
            ("notes/plot.ipynb", "jupyter"),
        ] {
            assert_eq!(
                families_of([path]),
                BTreeSet::from([family.to_owned()]),
                "{path}"
            );
        }
    }

    #[test]
    fn qt_translations_are_not_typescript() {
        const LINGUIST: &str = "<?xml version=\"1.0\"?>\n<!DOCTYPE TS>\n<TS/>\n";
        for (files, typescript) in [
            (vec![("i18n/de.ts", LINGUIST)], false),
            (
                vec![("da.ts", "\u{feff}\n<!DOCTYPE TS>\n"), ("de.ts", LINGUIST)],
                false,
            ),
            (vec![("app.ts", "export {};\n"), ("de.ts", LINGUIST)], true),
            (vec![("de.ts", LINGUIST), ("web/app.ts", "")], true),
        ] {
            let dir = workspace(&[], false);
            for (path, text) in &files {
                write(dir.path(), path, text).unwrap();
            }
            let tree = SourceTree::changing(dir.path());
            let found = detected_families(&tree).unwrap();
            assert_eq!(found.contains("typescript"), typescript, "{files:?}");
            let marks = consumer_quality_marks(&tree, &["//...".to_owned()]).unwrap();
            for extensions in [file_extensions(&tree).unwrap(), marks.found] {
                assert_eq!(extensions.contains(".ts"), typescript, "{files:?}");
            }
        }
    }

    #[test]
    fn a_missing_ts_file_does_not_turn_typescript_on() {
        let dir = workspace(&["da.ts", "de.ts"], false);
        write(dir.path(), "de.ts", "<!DOCTYPE TS>\n").unwrap();
        dx_test_git::init_main(dir.path(), dir.path());
        dx_test_git::commit_all(dir.path(), dir.path(), "init");
        fs::remove_file(dir.path().join("da.ts")).unwrap();
        let tree = SourceTree::changing(dir.path());
        assert!(tree.listing().unwrap().has("da.ts"));
        assert!(!detected_families(&tree).unwrap().contains("typescript"));
        assert!(!file_extensions(&tree).unwrap().contains(".ts"));
    }

    #[test]
    fn only_a_tracked_ts_file_it_may_not_read_stops_detection() {
        let dir = workspace(&["kept.ts"], false);
        dx_test_git::init_main(dir.path(), dir.path());
        dx_test_git::commit_all(dir.path(), dir.path(), "init");
        let tree = SourceTree::changing(dir.path());
        let denied = io::ErrorKind::PermissionDenied;
        let other = io::ErrorKind::Other;
        for (files, kind, want) in [
            (vec!["left.ts"], denied, Some((false, vec!["left.ts"]))),
            (vec!["left.ts", "web.ts"], denied, Some((true, vec![]))),
            (vec!["kept.ts", "web.ts"], denied, Some((true, vec![]))),
            (vec!["kept.ts"], denied, None),
            (vec!["left.ts"], other, None),
        ] {
            let paths: Vec<String> = files.iter().map(|path| (*path).to_owned()).collect();
            let found = without_qt_translations(&tree, &paths, &move |path| {
                if path.ends_with("web.ts") {
                    return Ok(Some(false));
                }
                Err(kind.into())
            })
            .map(|(kept, unread)| {
                let typescript = families_of(kept).contains("typescript");
                (typescript, unread.into_keys().collect::<Vec<_>>())
            });
            let want = want.map(|(typescript, unread)| {
                (
                    typescript,
                    unread.into_iter().map(str::to_owned).collect::<Vec<_>>(),
                )
            });
            assert_eq!(found.ok(), want, "{files:?} {kind:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_ts_file_that_cannot_be_read_is_reported() {
        let dir = workspace(&[], true);
        std::os::unix::fs::symlink("loop.ts", dir.path().join("loop.ts")).unwrap();
        let error = detected_families(&SourceTree::changing(dir.path())).expect_err("symlink loop");
        assert!(error.to_string().contains("loop.ts"), "{error}");
    }

    #[test]
    fn every_detectable_family_is_a_language_of_the_tools_tag() {
        let ids = dx_settings::language_ids();
        for (id, marks) in core_marks().chain(language_marks()) {
            if !marks.is_empty() {
                assert!(ids.contains(id), "{id} is no language of `dx.tools`");
            }
        }
    }

    #[test]
    fn a_loaded_rule_turns_on_the_language_it_belongs_to() {
        const NAMED: &str =
            "bazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\n";
        let load = |label: &str, rule: &str| {
            format!("load(\"{label}\", \"{rule}\")\n\n{rule}(name = \"a\")\n")
        };
        for (module, build, family, on) in [
            (
                MODULE,
                load("@rules_dx//api_spec:defs.bzl", "openapi_library"),
                "api_spec",
                true,
            ),
            (
                MODULE,
                load("@rules_dx//kubernetes:defs.bzl", "kubernetes_library"),
                "kubernetes",
                true,
            ),
            (
                MODULE,
                load("@rules_dx//cuda:defs.bzl", "cuda_library"),
                "cuda",
                true,
            ),
            (
                MODULE,
                load("@rules_dx//capnproto:defs.bzl", "capnp_library"),
                "capnp",
                true,
            ),
            (
                MODULE,
                load("@rules_dx//deploy:defs.bzl", "oci_image_from_binary"),
                "oci_image",
                true,
            ),
            (
                MODULE,
                load("@rules_oci//oci:defs.bzl", "oci_image"),
                "oci_image",
                true,
            ),
            (
                MODULE,
                load("@rules_dx//deploy:defs.bzl", "npm_deploy"),
                "oci_image",
                false,
            ),
            (
                MODULE,
                load("//kubernetes:defs.bzl", "kubernetes_library"),
                "kubernetes",
                false,
            ),
            (
                MODULE,
                load("@other//kubernetes:defs.bzl", "kubernetes_library"),
                "kubernetes",
                false,
            ),
            (
                MODULE,
                "load(\"@rules_dx//kubernetes:defs.bzl\", \"x\")\n".to_owned(),
                "kubernetes",
                false,
            ),
            (
                NAMED,
                load("@dx//kubernetes:defs.bzl", "kubernetes_library"),
                "kubernetes",
                true,
            ),
            (
                NAMED,
                load("@rules_dx//kubernetes:defs.bzl", "kubernetes_library"),
                "kubernetes",
                false,
            ),
            (
                "bazel_dep(name = \"rules_dx\", version = \"1.0.0\")\ninclude(\"//:not_written_yet.MODULE.bazel\")\n",
                load("@rules_dx//kubernetes:defs.bzl", "kubernetes_library"),
                "kubernetes",
                true,
            ),
            (
                "module(name = \"rules_dx\")\n",
                load("//kubernetes:defs.bzl", "kubernetes_library"),
                "kubernetes",
                true,
            ),
        ] {
            let dir = tempdir("dx-loaded-families-");
            write(dir.path(), MODULE_FILE, module).unwrap();
            write(dir.path(), "deploy/BUILD.bazel", &build).unwrap();
            let found = detected_families(&SourceTree::changing(dir.path())).unwrap();
            assert_eq!(found.contains(family), on, "{module}{build}{found:?}");
        }
    }

    #[test]
    fn languages_with_shared_files_only_are_not_detected_by_file() {
        let dir = tempdir("dx-shared-families-");
        write(dir.path(), "deploy.yaml", "").unwrap();
        write(dir.path(), "app.lua", "").unwrap();
        write(dir.path(), "kernel.cu", "").unwrap();
        let found = detected_families(&SourceTree::changing(dir.path())).unwrap();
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
        assert_eq!(marks.get("css"), Some(&vec![".css", ".less", ".scss"]));
    }

    #[test]
    fn quality_marks_add_the_accepted_licenses_to_the_extensions() {
        let dir = workspace(&["app/Main.java"], false);
        assert!(
            !quality_marks(&SourceTree::changing(dir.path()))
                .expect("marks")
                .contains("license:android-sdk-license")
        );
        write(
            dir.path(),
            MODULE_FILE,
            "lic = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")\nlic.accept(ids = [\"android-sdk-license\"])\n",
        )
        .unwrap();
        let marks = quality_marks(&SourceTree::changing(dir.path())).expect("marks");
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
                consumer_quality_marks(&SourceTree::changing(dir.path()), &["//src:a".to_owned()])
                    .expect("marks")
                    .found;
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
        let plain = consumer_quality_marks(&SourceTree::changing(dir.path()), &whole)
            .expect("marks")
            .found;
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
        let found = consumer_quality_marks(&SourceTree::changing(dir.path()), &whole)
            .expect("marks")
            .found;
        assert!(found.contains(&manifest), "{found:?}");
        assert!(
            content_marks(&SourceTree::changing(dir.path()))
                .expect("marks")
                .found
                .contains(&manifest)
        );
    }

    #[test]
    fn consumer_quality_marks_name_the_tools_a_tag_turns_on() {
        let dir = workspace(&["README.md"], false);
        let whole = ["//...".to_owned()];
        let marks = || {
            consumer_quality_marks(&SourceTree::changing(dir.path()), &whole)
                .expect("marks")
                .found
        };
        let defaults = marks();
        assert!(defaults.contains(".md"), "{defaults:?}");
        let settings = dx_settings::load(dir.path()).expect("default settings");
        let default_tools: BTreeSet<String> = settings
            .families
            .values()
            .flat_map(FamilySelection::tools)
            .map(|id| dx_families::tool_mark(id))
            .collect();
        assert!(!default_tools.is_empty(), "no tool runs by default");
        assert!(default_tools.is_subset(&defaults), "{defaults:?}");
        let add_tag = |tag: &str| {
            let module = format!(
                "{MODULE}dx = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx\")\n{tag}\n"
            );
            write(dir.path(), MODULE_FILE, &module).unwrap();
        };
        let taplo = dx_families::tool_mark("taplo");
        add_tag("dx.tools(language = \"toml\", format = [], lint = [])");
        let without = marks();
        assert!(!without.contains(&taplo), "{without:?}");
        add_tag("dx.tools(language = \"toml\", format = [], lint = [\"taplo\"])");
        let opted = marks();
        assert!(opted.contains(&taplo), "{opted:?}");
        for rejected in [
            "dx.tools(language = \"nope\")",
            "dx.tools(language = \"rust\", lint = [\"yamllint\"])",
        ] {
            add_tag(rejected);
            let failure =
                consumer_quality_marks(&SourceTree::changing(dir.path()), &whole).unwrap_err();
            assert!(
                matches!(failure, AdoptError::Settings { .. }),
                "{rejected}: {failure:?}"
            );
        }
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
            consumer_quality_marks(&SourceTree::changing(dir.path()), &targets)
                .expect("marks")
                .found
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
    fn owned_quality_marks_hold_only_the_owned_workspace_files() {
        let dir = workspace(
            &["app/lib.rs", "app/BUILD.bazel", "app/testdata/a.jl"],
            false,
        );
        let owned = owned_quality_marks(
            &SourceTree::changing(dir.path()),
            &["app/lib.rs".to_owned(), "gone/b.go".to_owned()],
        )
        .expect("marks")
        .found;
        assert!(owned.contains(".rs"), "{owned:?}");
        for mark in [".bazel", ".jl", ".go"] {
            assert!(!owned.contains(mark), "{mark}: {owned:?}");
        }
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
        let extensions = file_extensions(&SourceTree::changing(dir.path())).unwrap();
        assert!(extensions.contains(".java"));
        assert!(!extensions.contains(".toml"));
    }

    #[test]
    fn a_tree_without_git_is_walked() {
        let dir = workspace(&["src/A.java", ".git/x.go", "bazel-out/y.go"], false);
        let extensions = file_extensions(&SourceTree::changing(dir.path())).unwrap();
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
        let extensions = file_extensions(&SourceTree::changing(&root)).unwrap();
        assert!(extensions.contains(".java"));
        assert!(!extensions.contains(".go"));
    }

    #[test]
    fn lang_json_file_names_are_reported() {
        let dir = workspace(&["CMakeLists.txt", "sub/Makefile", "README"], true);
        let extensions = file_extensions(&SourceTree::changing(dir.path())).unwrap();
        assert!(extensions.contains("CMakeLists.txt"));
        assert!(extensions.contains("Makefile"));
        assert!(!extensions.contains("README"));
    }

    #[test]
    fn a_file_name_before_a_dot_is_reported() {
        let dir = workspace(&["Dockerfile.prod", "web/app.Dockerfile"], true);
        let extensions = file_extensions(&SourceTree::changing(dir.path())).unwrap();
        assert!(extensions.contains("Dockerfile"));
        assert!(extensions.contains(".dockerfile"));
        assert!(!extensions.contains(".prod"));
    }

    #[test]
    fn upper_case_extensions_and_nested_bazel_named_directories_count() {
        let dir = workspace(&["App.TS", "tools/bazel-lint/a.go"], true);
        let extensions = file_extensions(&SourceTree::changing(dir.path())).unwrap();
        assert!(extensions.contains(".ts"), "{extensions:?}");
        assert!(extensions.contains(".go"), "{extensions:?}");
    }

    #[test]
    fn a_bazelignore_with_a_non_utf8_byte_still_applies() {
        let dir = workspace(&["node_modules/x/index.ts"], true);
        fs::write(
            dir.path().join(".bazelignore"),
            b"# caf\xe9\nnode_modules\n",
        )
        .unwrap();
        assert!(
            !file_extensions(&SourceTree::changing(dir.path()))
                .unwrap()
                .contains(".ts")
        );
    }

    #[test]
    fn a_non_utf8_byte_does_not_hide_what_a_file_declares() {
        let dir = workspace(&[], false);
        for (path, bytes) in [
            (
                MODULE_FILE,
                &b"# caf\xe9\nlic = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")\nlic.accept(ids = [\"android-sdk-license\"])\n"[..],
            ),
            ("app.yaml", b"# caf\xe9\napiVersion: v1\nkind: ConfigMap\n"),
            (
                "BUILD.bazel",
                b"# caf\xe9\nload(\"@rules_dx//deploy:defs.bzl\", \"deployment\")\n\ndeployment(name = \"npm\")\n",
            ),
        ] {
            fs::write(dir.path().join(path), bytes).unwrap();
        }
        let tree = SourceTree::changing(dir.path());
        let whole = ["//...".to_owned()];
        for marks in [
            quality_marks(&tree).expect("marks"),
            consumer_quality_marks(&tree, &whole).expect("marks").found,
        ] {
            assert!(marks.contains("license:android-sdk-license"), "{marks:?}");
        }
        let manifest = dx_families::yaml_keys_mark(&["apiVersion".to_owned(), "kind".to_owned()]);
        let found = content_marks(&tree).expect("marks").found;
        assert!(found.contains(&manifest), "{found:?}");
        assert!(has_deployment(&tree).expect("deployment"));
    }

    #[test]
    fn an_unreadable_module_file_is_an_error_and_not_a_missing_license() {
        let dir = tempdir("families");
        fs::create_dir_all(dir.path().join(MODULE_FILE)).unwrap();
        let whole = ["//...".to_owned()];
        for result in [
            quality_marks(&SourceTree::changing(dir.path())),
            consumer_quality_marks(&SourceTree::changing(dir.path()), &whole)
                .map(|marks| marks.found),
        ] {
            let error = result.expect_err("unreadable module file");
            assert!(error.to_string().contains(MODULE_FILE), "{error}");
        }
        fs::remove_dir(dir.path().join(MODULE_FILE)).unwrap();
        let broken = "module(name = \"m\")\nx = = 1\n";
        let defaults = dx_settings::load(dir.path()).unwrap();
        fs::write(dir.path().join(MODULE_FILE), broken).unwrap();
        let tree = SourceTree::changing(dir.path());
        for result in [
            quality_marks(&tree),
            consumer_quality_marks(&tree, &whole).map(|marks| marks.found),
            project_quality_marks(core::iter::empty(), broken, RULES_DX, &defaults),
        ] {
            let error = result.expect_err("broken module file");
            assert_eq!(
                error.location(),
                Some(dx_error::Location::new(MODULE_FILE).with_line(Some(2)))
            );
        }
    }

    #[test]
    fn a_yaml_file_it_may_not_read_is_an_error_only_if_git_tracks_it() {
        let outer = tempdir("families");
        for root in [outer.path().to_path_buf(), outer.path().join("nested")] {
            write(&root, "kept/app.yaml", "").unwrap();
        }
        dx_test_git::init_main(outer.path(), outer.path());
        dx_test_git::commit_all(outer.path(), outer.path(), "init");
        let bare = tempdir("families");
        for (root, tracks) in [
            (outer.path().to_path_buf(), true),
            (outer.path().join("nested"), true),
            (bare.path().to_path_buf(), false),
        ] {
            let tree = SourceTree::changing(&root);
            let marks = |rel: &str, kind: io::ErrorKind| {
                content_marks_of(&tree, &[rel.to_owned()], &move |_| Err(kind.into()))
            };
            let denied = io::ErrorKind::PermissionDenied;
            assert_eq!(
                marks("left/app.yaml", denied).expect("untracked"),
                QualityMarks {
                    unread: BTreeMap::from([(
                        "left/app.yaml".to_owned(),
                        io::Error::from(denied).to_string()
                    )]),
                    ..QualityMarks::default()
                },
                "{root:?}"
            );
            assert_eq!(marks("kept/app.yaml", denied).is_err(), tracks, "{root:?}");
            let error = marks("left/app.yaml", io::ErrorKind::Other).expect_err("not a denial");
            assert!(
                matches!(error, AdoptError::ReadFile { ref path, .. } if path == "left/app.yaml"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_yaml_file_it_may_not_read_is_an_error_if_git_fails_in_a_repository() {
        for (case, repository, linked) in [
            ("a clone", "app/.git", false),
            ("a linked worktree", "app/.git", true),
            ("a folder below a clone", ".git", false),
        ] {
            let scratch = tempdir("families");
            let root = scratch.path().join("app");
            fs::create_dir_all(&root).unwrap();
            let entry = scratch.path().join(repository);
            if linked {
                fs::write(&entry, "gitdir: elsewhere\n").unwrap();
            } else {
                fs::create_dir_all(&entry).unwrap();
            }
            let absent = scratch.path().join("absent-git");
            let tree = SourceTree::with_git(
                &root,
                Box::new(move |command| *command = Command::new(&absent)),
            );
            let error = content_marks_of(&tree, &["left/app.yaml".to_owned()], &|_| {
                Err(io::ErrorKind::PermissionDenied.into())
            })
            .expect_err(case);
            assert!(
                matches!(error, AdoptError::ReadFile { ref path, .. } if path == "left/app.yaml"),
                "{case}: {error}"
            );
        }
    }

    #[test]
    fn a_yaml_file_it_may_not_read_hides_no_other_file() {
        let dir = tempdir("families");
        let paths = ["denied.yaml".to_owned(), "pod.yaml".to_owned()];
        let marks = content_marks_of(&SourceTree::changing(dir.path()), &paths, &|path| {
            if path.ends_with("denied.yaml") {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(Some("apiVersion: v1\nkind: Pod\n".to_owned()))
        })
        .expect("marks");
        assert!(marks.unread.keys().eq(["denied.yaml"]), "{marks:?}");
        assert!(
            marks.found.contains(&dx_families::yaml_keys_mark(&[
                "apiVersion".to_owned(),
                "kind".to_owned()
            ])),
            "{marks:?}"
        );
    }

    #[test]
    fn ignored_dirs_are_skipped() {
        let dir = workspace(&["vendor/A.java", "REPO.bazel"], true);
        write(
            dir.path(),
            "REPO.bazel",
            "ignore_directories([\"vendor\"])\n",
        )
        .unwrap();
        assert!(
            !file_extensions(&SourceTree::changing(dir.path()))
                .unwrap()
                .contains(".java")
        );
    }
}
