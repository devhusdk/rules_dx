use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use runfiles::{Runfiles, RunfilesBuilder};

#[derive(Debug)]
pub struct Resolver {
    directory: bool,
    inner: Runfiles,
    source: PathBuf,
}

impl Resolver {
    #[inline]
    pub fn for_binary(binary: &Path) -> io::Result<Self> {
        let beside = tree_beside(binary);
        if let Some(tree) = beside.as_ref().filter(|candidate| populated(candidate)) {
            return Self::new(Runfiles::builder().directory(tree), tree.clone(), true);
        }
        if let Some(manifest) = manifest_beside(binary) {
            let text = read_manifest(&manifest)?;
            return Self::new(Runfiles::builder().manifest(text), manifest, false);
        }
        if let Some(tree) = beside {
            let manifest = tree.join("MANIFEST");
            if manifest.is_file() {
                let text = read_manifest(&manifest)?;
                return Self::new(Runfiles::builder().manifest(text), manifest, false);
            }
            return Self::new(Runfiles::builder().directory(&tree), tree, true);
        }
        for ancestor in binary.ancestors().skip(1) {
            let Some(name) = ancestor.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !name.ends_with(".runfiles") {
                continue;
            }
            let manifest = with_suffix(ancestor, "_manifest");
            if manifest.is_file() {
                let text = read_manifest(&manifest)?;
                return Self::new(Runfiles::builder().manifest(text), manifest, false);
            }
            let marker = ancestor.join("MANIFEST");
            if marker.is_file() {
                let text = read_manifest(&marker)?;
                return Self::new(Runfiles::builder().manifest(text), marker, false);
            }
            if ancestor.is_dir() {
                return Self::new(
                    Runfiles::builder().directory(ancestor),
                    ancestor.to_path_buf(),
                    true,
                );
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "no runfiles beside {}: read {}",
                binary.display(),
                manifest_for(binary).display()
            ),
        ))
    }

    #[inline]
    pub fn for_environment() -> io::Result<Self> {
        Self::for_variables(
            env::var_os("RUNFILES_MANIFEST_FILE"),
            env::var_os("RUNFILES_DIR"),
            env::var_os("TEST_SRCDIR"),
        )
    }

    #[inline]
    pub fn for_process() -> io::Result<Self> {
        Self::for_launch(
            [
                env::var_os("RUNFILES_MANIFEST_FILE"),
                env::var_os("RUNFILES_DIR"),
                env::var_os("TEST_SRCDIR"),
            ],
            env::args_os().next().map(PathBuf::from).as_deref(),
            env::current_exe().ok().as_deref(),
        )
    }

    #[inline]
    pub fn for_launch(
        [manifest, tree, test_srcdir]: [Option<OsString>; 3],
        argv0: Option<&Path>,
        exe: Option<&Path>,
    ) -> io::Result<Self> {
        let declared = manifest.as_ref().is_some_and(|value| !value.is_empty());
        let resolved = Self::for_variables(manifest, tree, test_srcdir);
        if declared {
            return resolved;
        }
        resolved.or_else(|error| {
            argv0
                .into_iter()
                .chain(exe)
                .find_map(|binary| Self::for_executable(binary).ok())
                .ok_or(error)
        })
    }

    #[inline]
    pub fn for_variables(
        manifest: Option<OsString>,
        tree: Option<OsString>,
        test_srcdir: Option<OsString>,
    ) -> io::Result<Self> {
        if let Some(manifest) = manifest.filter(|value| !value.is_empty()) {
            let manifest = PathBuf::from(manifest);
            let text = read_manifest(&manifest)?;
            return Self::new(Runfiles::builder().manifest(text), manifest, false);
        }
        let candidates: Vec<PathBuf> = [tree, test_srcdir]
            .into_iter()
            .flatten()
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .collect();
        let Some(chosen) = candidates
            .iter()
            .find(|candidate| candidate.is_dir())
            .or_else(|| candidates.first())
        else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "none of RUNFILES_MANIFEST_FILE, RUNFILES_DIR or TEST_SRCDIR is set",
            ));
        };
        let inner = chosen.join("MANIFEST");
        if inner.is_file() {
            let text = read_manifest(&inner)?;
            return Self::new(Runfiles::builder().manifest(text), inner, false);
        }
        Self::for_tree(chosen)
    }

    #[inline]
    pub fn for_executable(exe: &Path) -> io::Result<Self> {
        if exe.is_absolute() {
            return Self::for_executable_in(Path::new(""), exe);
        }
        Self::for_executable_in(&env::current_dir()?, exe)
    }

    fn for_executable_in(cwd: &Path, exe: &Path) -> io::Result<Self> {
        let joined = cwd.join(exe);
        if let Some(tree) = tree_ancestor(&joined).filter(|tree| tree.is_dir()) {
            return Self::for_tree(&tree);
        }
        Self::for_binary(&joined)
    }

    #[inline]
    pub fn for_tree(tree: &Path) -> io::Result<Self> {
        if !tree.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("no runfiles tree at {}", tree.display()),
            ));
        }
        Self::new(
            Runfiles::builder().directory(tree),
            tree.to_path_buf(),
            true,
        )
    }

    #[inline]
    pub fn lookup(&self, key: &str) -> io::Result<PathBuf> {
        self.lookup_from(key, "")
    }

    #[inline]
    pub fn lookup_from(&self, key: &str, source_repo: &str) -> io::Result<PathBuf> {
        let not_found = || {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{key} is not in {}", self.source.display()),
            )
        };
        if !is_plain_key(key) {
            return Err(not_found());
        }
        let path = self
            .inner
            .rlocation_from(key, source_repo)
            .ok_or_else(not_found)?;
        if self.directory && !path.exists() {
            return Err(not_found());
        }
        Ok(path)
    }

    fn new(builder: RunfilesBuilder, source: PathBuf, directory: bool) -> io::Result<Self> {
        let inner = builder
            .build()
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
        Ok(Self {
            directory,
            inner,
            source,
        })
    }

    #[must_use]
    #[inline]
    pub fn source(&self) -> &Path {
        &self.source
    }
}

#[inline]
pub fn launched_test_binary() -> Result<PathBuf, String> {
    let key = env::var("DX_TEST_BINARY")
        .map_err(|error| format!("DX_TEST_BINARY is not set: {error}"))?;
    let resolver =
        Resolver::for_process().map_err(|error| format!("cannot open runfiles: {error}"))?;
    resolver
        .lookup(&key)
        .ok()
        .filter(|path| path.exists())
        .ok_or_else(|| format!("{key} is not in the runfiles"))
}

#[must_use]
#[inline]
pub fn manifest_beside(binary: &Path) -> Option<PathBuf> {
    names_beside(binary)
        .into_iter()
        .map(|name| with_suffix(&name, ".runfiles_manifest"))
        .find(|candidate| candidate.is_file())
}

fn names_beside(binary: &Path) -> Vec<PathBuf> {
    let mut names = vec![binary.to_path_buf(), binary.with_extension("")];
    if binary.extension().is_none() {
        names.push(binary.with_extension("exe"));
    }
    names
}

#[must_use]
#[inline]
pub fn manifest_for(binary: &Path) -> PathBuf {
    manifest_beside(binary).unwrap_or_else(|| with_suffix(binary, ".runfiles_manifest"))
}

#[must_use]
#[inline]
pub fn runfiles_dir_beside(binary: &Path) -> Option<PathBuf> {
    tree_beside(binary)
}

fn read_manifest(manifest: &Path) -> io::Result<String> {
    fs::read_to_string(manifest)
        .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", manifest.display())))
}

fn is_plain_key(key: &str) -> bool {
    !key.is_empty()
        && (dx_path_core::is_absolute(key)
            || !key.contains('\\') && key.split('/').all(|part| !matches!(part, "." | "..")))
}

fn tree_ancestor(exe: &Path) -> Option<PathBuf> {
    let mut root = PathBuf::new();
    for component in exe.components() {
        root.push(component.as_os_str());
        if component
            .as_os_str()
            .to_string_lossy()
            .ends_with(".runfiles")
        {
            return Some(root);
        }
    }
    None
}

fn tree_beside(binary: &Path) -> Option<PathBuf> {
    names_beside(binary)
        .into_iter()
        .map(|name| with_suffix(&name, ".runfiles"))
        .find(|candidate| candidate.is_dir())
}

fn populated(tree: &Path) -> bool {
    fs::read_dir(tree).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            !matches!(
                entry.file_name().to_str(),
                Some("MANIFEST" | "_repo_mapping")
            )
        })
    })
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::write_at;

    #[test]
    fn inherited_variables_resolve_a_manifest_before_a_tree() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-variables-");
        let dir = scratch.path().to_path_buf();
        let target = dir.join("real.txt");
        fs::write(&target, "x").unwrap();
        let manifest = dir.join("m_manifest");
        fs::write(
            &manifest,
            format!("_main/pkg/real.txt {}\n", target.display()),
        )
        .unwrap();
        let resolver = Resolver::for_variables(
            Some(manifest.clone().into_os_string()),
            Some(dir.clone().into_os_string()),
            None,
        )
        .unwrap();
        assert_eq!(resolver.source(), manifest);
        assert_eq!(resolver.lookup("_main/pkg/real.txt").unwrap(), target);
        let tree = Resolver::for_variables(None, Some(dir.clone().into_os_string()), None).unwrap();
        assert_eq!(tree.source(), dir);
        let unset = Resolver::for_variables(Some(OsString::new()), None, None).unwrap_err();
        assert_eq!(unset.kind(), io::ErrorKind::NotFound);
        assert!(unset.to_string().contains("RUNFILES_DIR"), "{unset}");
    }

    #[test]
    fn a_missing_runfiles_dir_falls_back_to_test_srcdir() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-test-srcdir-");
        let dir = scratch.path().to_path_buf();
        let target = write_at(&dir, "tree/_main/pkg/real.txt", "x");
        let tree = dir.join("tree");
        let absent = dir.join("absent").into_os_string();
        let only =
            Resolver::for_variables(None, None, Some(tree.clone().into_os_string())).unwrap();
        assert_eq!(only.source(), tree);
        assert_eq!(found(&only, "_main/pkg/real.txt"), target);
        let skipped = Resolver::for_variables(
            Some(OsString::new()),
            Some(absent.clone()),
            Some(tree.clone().into_os_string()),
        )
        .unwrap();
        assert_eq!(skipped.source(), tree);
        let missing = Resolver::for_variables(None, Some(absent), None).unwrap_err();
        assert!(
            missing.to_string().contains("no runfiles tree"),
            "{missing}"
        );
    }

    #[test]
    fn a_manifest_inside_the_tree_wins_over_the_tree() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-inner-manifest-");
        let dir = scratch.path().to_path_buf();
        let listed = write_at(&dir, "elsewhere.txt", "listed");
        let manifest = write_at(
            &dir,
            "tree/MANIFEST",
            &format!("_main/pkg/app.txt {}\n", listed.display()),
        );
        let resolver =
            Resolver::for_variables(None, None, Some(dir.join("tree").into_os_string())).unwrap();
        assert_eq!(resolver.source(), manifest);
        assert_eq!(found(&resolver, "_main/pkg/app.txt"), listed);
    }

    #[test]
    fn a_key_resolves_from_an_explicit_tree_root() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-explicit-tree-");
        let dir = scratch.path().to_path_buf();
        let target = write_at(&dir, "tree/_main/pkg/tool.txt", "from the tree\n");
        let resolver = Resolver::for_tree(&dir.join("tree")).expect("resolver");
        assert_eq!(found(&resolver, "_main/pkg/tool.txt"), target);
    }

    #[test]
    fn an_explicit_tree_root_must_exist() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-missing-tree-");
        let dir = scratch.path().to_path_buf();
        let error = Resolver::for_tree(&dir.join("absent")).expect_err("no such tree");
        assert!(error.to_string().contains("no runfiles tree"), "{error}");
    }

    #[test]
    fn a_missing_manifest_names_the_one_the_binary_asked_for() {
        let missing = manifest_for(Path::new("/out/bin/prettier.exe"));
        assert!(missing.ends_with("/out/bin/prettier.exe.runfiles_manifest"));
    }

    #[test]
    fn a_suffixless_binary_keeps_its_name() {
        let missing = manifest_for(Path::new("/out/bin/prettier"));
        assert!(missing.ends_with("/out/bin/prettier.runfiles_manifest"));
    }

    #[test]
    fn a_missing_tree_is_not_named() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-dir-missing-");
        assert_eq!(
            runfiles_dir_beside(&scratch.path().join("rst2html.exe")),
            None
        );
    }

    #[test]
    fn a_bat_launcher_finds_the_tree_without_its_suffix() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-dir-bat-");
        let dir = scratch.path().to_path_buf();
        put(&dir, "x.runfiles/_main/pkg/tool.txt", "from the tree\n");
        assert_eq!(
            runfiles_dir_beside(&dir.join("x.bat")),
            Some(dir.join("x.runfiles"))
        );
    }

    #[test]
    fn an_extensionless_binary_finds_the_exe_runfiles() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-extensionless-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool", "binary\n");
        let target = write_at(
            &dir,
            "tool.exe.runfiles/_main/pkg/tool.txt",
            "from the exe tree\n",
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), dir.join("tool.exe.runfiles"));
        assert_eq!(found(&resolver, "_main/pkg/tool.txt"), target);
    }

    #[test]
    fn a_tool_inside_another_targets_runfiles_reads_that_manifest() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-enclosing-");
        let dir = scratch.path().to_path_buf();
        let tool = write_at(&dir, "tool.txt", "from the enclosing manifest\n");
        let binary = write_at(&dir, "test.runfiles/_main/pkg/bin/tool.exe", "binary\n");
        let manifest = write_at(
            &dir,
            "test.runfiles_manifest",
            &format!("_main/pkg/tool.txt {}\n", tool.display()),
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), manifest);
        assert_eq!(found(&resolver, "_main/pkg/tool.txt"), tool);
    }

    #[test]
    fn a_key_resolves_from_the_manifest_beside_the_binary() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-manifest-");
        let dir = scratch.path().to_path_buf();
        let tool = write_at(&dir, "tool.txt", "from the manifest\n");
        let binary = write_at(&dir, "tool.exe", "not really a binary\n");
        let manifest = write_at(
            &dir,
            "tool.exe.runfiles_manifest",
            &format!("_main/pkg/tool.txt {}\n", tool.display()),
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), manifest);
        assert_eq!(found(&resolver, "_main/pkg/tool.txt"), tool);
    }

    fn escaped(path: &Path) -> String {
        path.to_string_lossy()
            .replace('\\', "\\b")
            .replace('\n', "\\n")
    }

    #[test]
    fn a_key_with_spaces_and_escapes_resolves() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-escapes-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        let spaced = write_at(&dir, "a b/c.txt", "spaced\n");
        let tabbed = write_at(&dir, "tabbed/c.txt", "tabbed\n");
        let manifest = write_at(
            &dir,
            "tool.exe.runfiles_manifest",
            &format!(
                " _main/a\\sb/c\t {}\n _main/a\tb/c\\n {}\n_main/plain out/plain\n",
                escaped(&spaced),
                escaped(&tabbed)
            ),
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), manifest);
        assert_eq!(found(&resolver, "_main/a b/c\t"), spaced);
        assert_eq!(found(&resolver, "_main/a\tb/c\n"), tabbed);
        assert_eq!(found(&resolver, "_main/plain"), PathBuf::from("out/plain"));
    }

    #[test]
    fn a_suffixless_manifest_beside_a_suffixed_binary_is_read() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-suffixless-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        let manifest = write_at(
            &dir,
            "tool.runfiles_manifest",
            "_main/pkg/tool.txt out/tool\n",
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), manifest);
        assert_eq!(
            found(&resolver, "_main/pkg/tool.txt"),
            PathBuf::from("out/tool")
        );
    }

    #[test]
    fn a_key_from_another_repository_resolves_through_the_repo_mapping() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-mapping-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        let mapping = write_at(&dir, "repo_mapping", ",dep,dep+1.0.0+\n");
        let manifest = write_at(
            &dir,
            "tool.exe.runfiles_manifest",
            &format!(
                "_repo_mapping {}\ndep+1.0.0+/pkg/tool.txt out/tool.txt\n",
                mapping.display()
            ),
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), manifest);
        assert_eq!(
            found(&resolver, "dep/pkg/tool.txt"),
            PathBuf::from("out/tool.txt")
        );
        drop(
            resolver
                .lookup_from("dep/pkg/tool.txt", "other_repo")
                .unwrap_err(),
        );
    }

    #[test]
    fn an_absolute_key_is_returned_as_written() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-absolute-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        put(
            &dir,
            "tool.exe.runfiles_manifest",
            "_main/pkg/tool.txt out/tool\n",
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        let absolute = dir.join("elsewhere");
        let key = absolute.to_string_lossy().into_owned();
        assert_eq!(found(&resolver, &key), absolute);
    }

    #[test]
    fn an_executable_inside_a_runfiles_tree_reads_that_tree() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-exe-tree-");
        let dir = scratch.path().to_path_buf();
        let exe = write_at(&dir, "x.runfiles/_main/pkg/x", "binary\n");
        let target = write_at(&dir, "x.runfiles/_main/pkg/data.txt", "from the tree\n");
        put(
            &dir,
            "x.runfiles/_main/pkg/x.runfiles/_main/pkg/data.txt",
            "nested\n",
        );
        let resolver = Resolver::for_executable(&exe).expect("resolver");
        assert_eq!(resolver.source(), dir.join("x.runfiles"));
        assert_eq!(found(&resolver, "_main/pkg/data.txt"), target);
    }

    #[test]
    fn a_relative_executable_is_read_against_the_working_directory() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-exe-relative-");
        let dir = scratch.path().to_path_buf();
        let target = write_at(&dir, "x.runfiles/_main/pkg/data.txt", "from the tree\n");
        put(&dir, "x.runfiles/_main/pkg/x", "binary\n");
        let resolver = Resolver::for_executable_in(&dir, Path::new("x.runfiles/_main/pkg/x"))
            .expect("resolver");
        assert_eq!(resolver.source(), dir.join("x.runfiles"));
        assert_eq!(found(&resolver, "_main/pkg/data.txt"), target);
    }

    #[test]
    fn an_executable_outside_any_tree_reads_the_runfiles_beside_it() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-exe-beside-");
        let dir = scratch.path().to_path_buf();
        let exe = write_at(&dir, "bin/x", "binary\n");
        let target = write_at(&dir, "bin/x.runfiles/_main/pkg/data.txt", "beside\n");
        let resolver = Resolver::for_executable(&exe).expect("resolver");
        assert_eq!(resolver.source(), dir.join("bin/x.runfiles"));
        assert_eq!(found(&resolver, "_main/pkg/data.txt"), target);
    }

    #[test]
    fn tree_ancestor_stops_at_the_first_runfiles_dir() {
        assert_eq!(
            tree_ancestor(Path::new(
                "/b/case.runfiles/_main/pkg/case.runfiles/_main/case"
            )),
            Some(PathBuf::from("/b/case.runfiles"))
        );
        assert_eq!(tree_ancestor(Path::new("/out/bin/tool")), None);
    }

    #[test]
    fn a_launch_resolves_beside_argv0_before_the_current_exe() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-launch-");
        let dir = scratch.path().to_path_buf();
        let invoked = write_at(&dir, "sandbox/tool.exe", "binary\n");
        let target = write_at(
            &dir,
            "sandbox/tool.exe.runfiles/_main/pkg/tool.txt",
            "from argv0\n",
        );
        let real = write_at(&dir, "real/tool.exe", "binary\n");
        let resolver = Resolver::for_launch([None, None, None], Some(&invoked), Some(&real))
            .expect("resolver");
        assert_eq!(found(&resolver, "_main/pkg/tool.txt"), target);
    }

    #[test]
    fn a_launch_falls_back_to_the_current_exe() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-launch-exe-");
        let dir = scratch.path().to_path_buf();
        let real = write_at(&dir, "real/tool.exe", "binary\n");
        let target = write_at(
            &dir,
            "real/tool.exe.runfiles/_main/pkg/tool.txt",
            "from the exe\n",
        );
        let resolver = Resolver::for_launch(
            [None, None, None],
            Some(&dir.join("missing/tool.exe")),
            Some(&real),
        )
        .expect("resolver");
        assert_eq!(found(&resolver, "_main/pkg/tool.txt"), target);
    }

    #[test]
    fn a_launch_with_a_declared_manifest_does_not_fall_back() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-launch-declared-");
        let dir = scratch.path().to_path_buf();
        let real = write_at(&dir, "real/tool.exe", "binary\n");
        put(&dir, "real/tool.exe.runfiles/_main/pkg/tool.txt", "x\n");
        let declared = Some(dir.join("absent.manifest").into_os_string());
        let error = Resolver::for_launch([declared, None, None], Some(&real), Some(&real))
            .expect_err("declared manifest");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_key_resolves_from_the_tree_beside_the_binary() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-tree-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        let target = write_at(
            &dir,
            "tool.exe.runfiles/_main/pkg/tool.txt",
            "from the tree\n",
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), dir.join("tool.exe.runfiles"));
        assert_eq!(found(&resolver, "_main/pkg/tool.txt"), target);
    }

    #[test]
    fn the_manifest_inside_the_tree_beside_the_binary_is_read() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-tree-manifest-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        let mapping = write_at(&dir, "repo_mapping", ",dep,dep+\n");
        let tool = write_at(&dir, "real/tool.txt", "from the tree manifest\n");
        put(
            &dir,
            "tool.exe.runfiles/MANIFEST",
            &format!(
                "_repo_mapping {}\ndep+/pkg/tool.txt {}\n",
                mapping.display(),
                tool.display()
            ),
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), dir.join("tool.exe.runfiles/MANIFEST"));
        assert_eq!(found(&resolver, "dep/pkg/tool.txt"), tool);
        assert_eq!(found(&resolver, "dep+/pkg/tool.txt"), tool);
        drop(resolver.lookup("dep/pkg/absent.txt").unwrap_err());
    }

    #[test]
    fn a_populated_tree_wins_over_its_stale_manifest() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-stale-tree-manifest-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        let tool = write_at(
            &dir,
            "tool.exe.runfiles/_main/pkg/tool.txt",
            "from the tree\n",
        );
        put(&dir, "tool.exe.runfiles/_repo_mapping", ",dep,dep+\n");
        let data = write_at(
            &dir,
            "tool.exe.runfiles/dep+/pkg/data.txt",
            "from the dep\n",
        );
        put(
            &dir,
            "tool.exe.runfiles/MANIFEST",
            "_repo_mapping /build-machine/out/_repo_mapping\n\
             _main/pkg/tool.txt /build-machine/out/tool.txt\n\
             dep+/pkg/data.txt /build-machine/out/data.txt\n",
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), dir.join("tool.exe.runfiles"));
        assert_eq!(found(&resolver, "_main/pkg/tool.txt"), tool);
        assert_eq!(found(&resolver, "dep/pkg/data.txt"), data);
    }

    #[test]
    fn a_tree_with_only_a_manifest_and_mapping_reads_the_manifest() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-tree-manifest-mapping-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        let mapping = write_at(&dir, "real/repo_mapping", ",dep,dep+\n");
        let tool = write_at(&dir, "real/tool.txt", "from the tree manifest\n");
        put(&dir, "tool.exe.runfiles/_repo_mapping", ",dep,dep+\n");
        let manifest = write_at(
            &dir,
            "tool.exe.runfiles/MANIFEST",
            &format!(
                "_repo_mapping {}\ndep+/pkg/tool.txt {}\n",
                mapping.display(),
                tool.display()
            ),
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), manifest);
        assert_eq!(found(&resolver, "dep/pkg/tool.txt"), tool);
        drop(resolver.lookup("dep/pkg/absent.txt").unwrap_err());
    }

    #[test]
    fn a_suffixless_tree_beside_a_suffixed_binary_is_read() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-suffixless-tree-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        put(&dir, "tool.runfiles/_main/pkg/tool.txt", "from the tree\n");
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(
            found(&resolver, "_main/pkg/tool.txt"),
            dir.join("tool.runfiles/_main/pkg/tool.txt")
        );
    }

    #[test]
    fn a_populated_tree_wins_over_a_stale_sibling_manifest() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-both-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        let tree = dir.join("tool.exe.runfiles");
        put(
            &dir,
            "tool.exe.runfiles/_main/pkg/tool.txt",
            "from the tree\n",
        );
        put(&dir, "tool.exe.runfiles/dep+/pkg/dep.txt", "dep\n");
        put(&dir, "tool.exe.runfiles/_repo_mapping", ",dep,dep+\n");
        put(
            &dir,
            "tool.exe.runfiles_manifest",
            "_main/pkg/tool.txt /build-machine/tool.txt\ndep+/pkg/dep.txt /build-machine/dep.txt\n",
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), tree);
        assert_eq!(
            found(&resolver, "_main/pkg/tool.txt"),
            tree.join("_main/pkg/tool.txt")
        );
        assert_eq!(
            resolver.lookup_from("dep/pkg/dep.txt", "").expect("mapped"),
            tree.join("dep+/pkg/dep.txt")
        );
    }

    #[test]
    fn a_sibling_manifest_wins_over_a_tree_holding_only_manifest_and_mapping() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-windows-layout-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        put(
            &dir,
            "tool.exe.runfiles/MANIFEST",
            "_main/pkg/tool.txt out/a.txt\n",
        );
        put(&dir, "tool.exe.runfiles/_repo_mapping", "");
        let manifest = write_at(
            &dir,
            "tool.exe.runfiles_manifest",
            "_main/pkg/tool.txt out/a.txt\n",
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), manifest);
    }

    #[test]
    fn a_suffixless_populated_tree_wins_over_a_suffixed_sibling_manifest() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-suffixless-both-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        put(&dir, "tool.runfiles/_main/pkg/tool.txt", "from the tree\n");
        put(
            &dir,
            "tool.exe.runfiles_manifest",
            "_main/pkg/tool.txt /build-machine/tool.txt\n",
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), dir.join("tool.runfiles"));
    }

    #[test]
    fn a_binary_under_the_filesystem_root_with_no_runfiles_is_an_error() {
        let error = Resolver::for_binary(Path::new("/no-such-dir/tool")).expect_err("no runfiles");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_runfiles_name_that_is_not_on_disk_is_not_a_tree() {
        let error =
            Resolver::for_binary(Path::new("/no-such-dir/x.runfiles/tool")).expect_err("none");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn an_empty_tree_with_no_manifest_is_read_as_a_tree() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-empty-tree-alone-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        fs::create_dir_all(dir.join("tool.exe.runfiles")).expect("tree");
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), dir.join("tool.exe.runfiles"));
    }

    #[test]
    fn a_tool_inside_another_targets_runfiles_reads_the_manifest_inside_it() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-enclosing-inner-");
        let dir = scratch.path().to_path_buf();
        let tool = write_at(&dir, "tool.txt", "from the inner manifest\n");
        let binary = write_at(&dir, "test.runfiles/_main/pkg/bin/tool.exe", "binary\n");
        let manifest = write_at(
            &dir,
            "test.runfiles/MANIFEST",
            &format!("_main/pkg/tool.txt {}\n", tool.display()),
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), manifest);
        assert_eq!(found(&resolver, "_main/pkg/tool.txt"), tool);
    }

    #[test]
    fn a_tool_inside_another_targets_runfiles_reads_that_tree() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-enclosing-tree-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "test.runfiles/_main/pkg/bin/tool.exe", "binary\n");
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), dir.join("test.runfiles"));
        assert_eq!(
            found(&resolver, "_main/pkg/bin/tool.exe"),
            dir.join("test.runfiles/_main/pkg/bin/tool.exe")
        );
    }

    #[test]
    fn an_empty_tree_falls_back_to_the_sibling_manifest() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-empty-tree-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        fs::create_dir_all(dir.join("tool.exe.runfiles")).expect("tree");
        let manifest = write_at(
            &dir,
            "tool.exe.runfiles_manifest",
            "_main/pkg/tool.txt out/a.txt\n",
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(resolver.source(), manifest);
    }

    #[test]
    fn a_missing_key_reports_the_key_and_the_file_it_read() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-missing-key-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        let manifest = write_at(
            &dir,
            "tool.exe.runfiles_manifest",
            "_main/pkg/tool.txt out/tool.txt\n",
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        let error = resolver
            .lookup("_main/pkg/absent.txt")
            .expect_err("no such key");
        let message = error.to_string();
        assert!(
            message.contains("_main/pkg/absent.txt"),
            "key missing from: {message}"
        );
        assert!(
            message.contains(&manifest.display().to_string()),
            "file missing from: {message}"
        );
    }

    #[test]
    fn a_directory_lookup_of_a_missing_key_reports_the_key_and_the_tree() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-directory-missing-key-");
        let dir = scratch.path().to_path_buf();
        let tree = dir.join("tree");
        put(&dir, "tree/_main/pkg/tool.txt", "from the tree\n");
        let resolver = Resolver::for_tree(&tree).expect("resolver");
        assert_eq!(
            found(&resolver, "_main/pkg/tool.txt"),
            tree.join("_main/pkg/tool.txt")
        );
        let error = resolver
            .lookup("_main/pkg/absent.txt")
            .expect_err("no such key");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        let message = error.to_string();
        assert!(
            message.contains("_main/pkg/absent.txt"),
            "key missing from: {message}"
        );
        assert!(
            message.contains(&tree.display().to_string()),
            "tree missing from: {message}"
        );
    }

    #[test]
    fn a_binary_with_no_runfiles_reports_the_file_it_looked_for() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-no-runfiles-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        let error = Resolver::for_binary(&binary).expect_err("nothing beside the binary");
        let message = error.to_string();
        assert!(
            message.contains(&binary.display().to_string()),
            "binary missing from: {message}"
        );
        assert!(
            message.contains("runfiles_manifest"),
            "manifest name missing from: {message}"
        );
    }

    #[test]
    fn a_malformed_repository_mapping_is_reported() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-bad-mapping-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool.exe", "binary\n");
        let mapping = write_at(&dir, "repo_mapping", "not,enough\n");
        put(
            &dir,
            "tool.exe.runfiles_manifest",
            &format!("_repo_mapping {}\n", mapping.display()),
        );
        let error = Resolver::for_binary(&binary).expect_err("bad mapping");
        assert!(
            error.to_string().contains("RepoMappingInvalidFormat"),
            "error text: {error}"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_sibling_tree_and_manifest_are_found_under_a_non_utf8_path() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt as _;

        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-non-utf8-");
        let dir = scratch.path().to_path_buf();
        let parent = dir.join(OsStr::from_bytes(b"d\xff"));
        fs::create_dir_all(parent.join("bin.runfiles")).expect("tree");
        let binary = write_at(&parent, "bin", "binary\n");
        let manifest = write_at(&parent, "bin.runfiles_manifest", "");
        assert_eq!(tree_beside(&binary), Some(parent.join("bin.runfiles")));
        assert_eq!(manifest_beside(&binary), Some(manifest.clone()));
        assert_eq!(manifest_for(&binary), manifest);
    }

    fn found(resolver: &Resolver, key: &str) -> PathBuf {
        resolver.lookup(key).expect("runfile")
    }

    fn put(dir: &Path, name: &str, body: &str) {
        drop(write_at(dir, name, body));
    }

    #[cfg(unix)]
    #[test]
    fn a_manifest_that_is_not_text_names_itself_in_the_error() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-binary-manifest-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool", "binary\n");
        fs::write(dir.join("tool.runfiles_manifest"), b"_main/a \xff\n").unwrap();
        let error = Resolver::for_binary(&binary).expect_err("not text");
        assert!(
            error.to_string().contains("tool.runfiles_manifest"),
            "{error}"
        );
    }

    #[test]
    fn a_manifest_with_crlf_lines_resolves() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-crlf-");
        let dir = scratch.path().to_path_buf();
        let binary = write_at(&dir, "tool", "binary\n");
        put(
            &dir,
            "tool.runfiles_manifest",
            "_main/a out/a\r\n_main/b out/b\r\n",
        );
        let resolver = Resolver::for_binary(&binary).expect("resolver");
        assert_eq!(found(&resolver, "_main/a"), PathBuf::from("out/a"));
        assert_eq!(found(&resolver, "_main/b"), PathBuf::from("out/b"));
    }

    #[test]
    fn a_tree_lookup_never_leaves_the_tree() {
        let scratch = dx_test_scratch::tempdir("dx-path-runfiles-escape-");
        let dir = scratch.path().to_path_buf();
        put(&dir, "secret.txt", "x");
        put(&dir, "tree/_main/a.txt", "x");
        let resolver = Resolver::for_tree(&dir.join("tree")).expect("resolver");
        for key in ["../secret.txt", "_main/../../secret.txt", "", "/secret.txt"] {
            drop(resolver.lookup(key).unwrap_err());
        }
    }
}
