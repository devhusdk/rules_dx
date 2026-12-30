extern crate alloc;

use crate::AdoptError;
use crate::module_deps;
use crate::module_pin::read_listed;
use crate::source_tree::SourceTree;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use core::cell::RefCell;
use dx_atomic_fs::path_io::PathIoError;
use dx_generate::SyncError;
use dx_module_bazel::{MODULE_BAZEL, ModuleFile, RULES_DX, read_module};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

type Marks = (&'static str, Vec<&'static str>);

thread_local! {
    static SNAPSHOT: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

type IsTranslation = dyn Fn(&Path) -> io::Result<Option<bool>>;

pub(crate) type Unread = BTreeMap<String, String>;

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

fn core_marks() -> impl Iterator<Item = Marks> {
    dx_families::core_families().iter().map(|family| {
        (
            family.family.as_str(),
            family.marks.iter().map(String::as_str).collect(),
        )
    })
}

fn language_marks() -> &'static [Marks] {
    static MARKS: OnceLock<Vec<Marks>> = OnceLock::new();
    MARKS.get_or_init(own_language_marks)
}

fn own_language_marks() -> Vec<Marks> {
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

pub(crate) fn untracked_unread<'path>(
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
    let mut found: BTreeSet<String> = core_marks()
        .chain(language_marks().iter().cloned())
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

pub(crate) fn file_extensions(tree: &SourceTree) -> Result<BTreeSet<String>, PathIoError> {
    let listing = tree.listing()?;
    let (paths, _) =
        without_qt_translations(tree, &listing.files, &dx_families::is_qt_translation_file)?;
    Ok(paths
        .filter_map(|path| mark_of(path.rsplit('/').next()?))
        .collect())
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
            let extensions = file_extensions(&tree).unwrap();
            assert_eq!(extensions.contains(".ts"), typescript, "{files:?}");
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

    #[test]
    fn a_file_it_may_not_read_is_an_error_if_git_fails_in_a_repository() {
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
            let path = "left/run".to_owned();
            let denied = vec![(&path, io::ErrorKind::PermissionDenied.into())];
            let (failed, _) = untracked_unread(&tree, denied).expect_err(case);
            assert_eq!(failed, &path, "{case}");
        }
    }

    #[test]
    fn a_nested_workspace_knows_the_files_its_repository_tracks() {
        let outer = tempdir("families");
        let nested = outer.path().join("nested");
        write(&nested, "kept/run", "").unwrap();
        dx_test_git::init_main(outer.path(), outer.path());
        dx_test_git::commit_all(outer.path(), outer.path(), "init");
        let tree = SourceTree::changing(&nested);
        let [kept, left] = ["kept/run", "left/run"].map(str::to_owned);
        let denied = |path| vec![(path, io::ErrorKind::PermissionDenied.into())];
        let _denied = untracked_unread(&tree, denied(&kept)).expect_err("tracked");
        let unread = untracked_unread(&tree, denied(&left)).expect("untracked");
        assert_eq!(Vec::from_iter(unread.into_keys()), [left]);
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
        for (id, marks) in core_marks().chain(language_marks().iter().cloned()) {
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
    fn a_deployment_shows_despite_a_non_utf8_byte() {
        let dir = workspace(&[], false);
        fs::write(
            dir.path().join("BUILD.bazel"),
            b"# caf\xe9\nload(\"@rules_dx//deploy:defs.bzl\", \"deployment\")\n\ndeployment(name = \"npm\")\n",
        )
        .unwrap();
        assert!(has_deployment(&SourceTree::changing(dir.path())).expect("deployment"));
    }

    #[test]
    fn a_program_is_known_by_its_whole_name_its_first_part_or_its_extension() {
        for (name, known) in [
            ("App.TS", true),
            ("CMakeLists.txt", true),
            ("Dockerfile.prod", true),
            ("Makefile", true),
            ("README", false),
            ("app.Dockerfile", true),
            ("app.prod", false),
        ] {
            assert_eq!(is_program_name(name), known, "{name}");
        }
    }

    #[test]
    fn dx_directory_files_are_not_sources() {
        let dir = workspace(&["A.java", ".dx/config/extra.go"], true);
        let families = detected_families(&SourceTree::changing(dir.path())).unwrap();
        assert!(families.contains("java"));
        assert!(!families.contains("go"));
    }

    #[test]
    fn a_tree_without_git_is_walked() {
        let dir = workspace(&["src/A.java", ".git/x.go", "bazel-out/y.go"], false);
        let families = detected_families(&SourceTree::changing(dir.path())).unwrap();
        assert!(families.contains("java"));
        assert!(!families.contains("go"));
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
        let families = detected_families(&SourceTree::changing(&root)).unwrap();
        assert!(families.contains("java"));
        assert!(!families.contains("go"));
    }

    #[test]
    fn upper_case_extensions_and_nested_bazel_named_directories_count() {
        let dir = workspace(&["App.TS", "tools/bazel-lint/a.go"], true);
        let families = detected_families(&SourceTree::changing(dir.path())).unwrap();
        assert!(families.contains("typescript"), "{families:?}");
        assert!(families.contains("go"), "{families:?}");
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
            !detected_families(&SourceTree::changing(dir.path()))
                .unwrap()
                .contains("typescript")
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
            !detected_families(&SourceTree::changing(dir.path()))
                .unwrap()
                .contains("java")
        );
    }
}
