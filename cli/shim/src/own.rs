use alloc::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use dx_digest::Fields;
use dx_os_sys_core::fs as os_fs;
use dx_path::state;
use dx_tree_digest::digest_table::{self, Table};
use dx_tree_digest::stamp_key::{self, Host};

use crate::head;
use crate::protocol::LaunchError;

const RECORD: &str = "dx";
const BUILD_FILES: [&str; 2] = ["BUILD", "BUILD.bazel"];
const REPO_FILES: [&str; 4] = ["MODULE.bazel", "REPO.bazel", "WORKSPACE", "WORKSPACE.bazel"];

pub(crate) fn dx(workspace: &Path, startup: &[String]) -> Result<PathBuf, LaunchError> {
    let bin = bin_path(workspace);
    let path = state::launcher_dir(workspace).join(RECORD);
    let host = Host::current();
    let saved = Record::load(&path);
    let before = Tree::scan(workspace, startup, &host);
    if let (Some(tree), Some(record)) = (&before, &saved)
        && record.matches(tree, &bin)
    {
        return Ok(bin);
    }
    head::build(workspace, startup, "cannot build dx")?;
    let Some(before) = before else {
        return Ok(bin);
    };
    let packages = match saved {
        Some(record) if record.structure == before.structure => record.packages,
        _ => head::closure(workspace, startup).unwrap_or_else(|| before.packages()),
    };
    if Tree::scan(workspace, startup, &host).is_some_and(|after| after == before)
        && let Some(seen) = stamp(&bin)
    {
        let record = Record {
            key: before.key(&packages),
            stamp: seen,
            structure: before.structure,
            packages,
        };
        drop(record.save(&path));
    }
    Ok(bin)
}

fn bin_path(workspace: &Path) -> PathBuf {
    workspace
        .join("bazel-bin/cli/cli")
        .join(dx_path::host::host_filename("dx"))
}

#[derive(Debug, PartialEq, Eq)]
struct Tree {
    table: Table,
    structure: String,
}

impl Tree {
    fn scan(workspace: &Path, startup: &[String], host: &Host) -> Option<Self> {
        let table = digest_table::scan(workspace).ok()?;
        let environment = stamp_key::environment(workspace, startup, host)?;
        let mut fields = Fields::new();
        for (path, entry) in table.iter().filter(|&(path, _)| !is_code(path)) {
            fields.field(path.as_bytes());
            fields.field(&entry.digest);
        }
        for part in [environment.as_str(), head::TARGET]
            .into_iter()
            .chain(startup.iter().map(String::as_str))
        {
            fields.field(part.as_bytes());
        }
        Some(Self {
            structure: dx_digest::to_hex(&fields.blake3()),
            table,
        })
    }

    fn packages(&self) -> BTreeSet<String> {
        self.table
            .iter()
            .filter_map(|(path, _)| {
                let (dir, name) = split(path);
                BUILD_FILES.contains(&name).then(|| dir.to_owned())
            })
            .collect()
    }

    fn key(&self, closure: &BTreeSet<String>) -> String {
        let packages = self.packages();
        let nested: BTreeSet<&str> = self
            .table
            .iter()
            .filter_map(|(path, _)| {
                let (dir, name) = split(path);
                (!dir.is_empty() && REPO_FILES.contains(&name)).then_some(dir)
            })
            .collect();
        let mut fields = Fields::new();
        fields.field(self.structure.as_bytes());
        for (path, entry) in self
            .table
            .iter()
            .filter(|&(path, _)| is_code(path) && reaches(path, &packages, &nested, closure))
        {
            fields.field(path.as_bytes());
            fields.field(&entry.digest);
        }
        dx_digest::to_hex(&fields.blake3())
    }
}

fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn is_code(path: &str) -> bool {
    split(path)
        .1
        .rsplit_once('.')
        .is_some_and(|(_, extension)| dx_families::source_extensions().contains(extension))
}

fn reaches(
    path: &str,
    packages: &BTreeSet<String>,
    nested: &BTreeSet<&str>,
    closure: &BTreeSet<String>,
) -> bool {
    let mut owner = None;
    let mut dir = split(path).0;
    loop {
        if nested.contains(dir) {
            return true;
        }
        if owner.is_none() && packages.contains(dir) {
            owner = Some(dir);
        }
        if dir.is_empty() {
            break;
        }
        dir = split(dir).0;
    }
    owner.is_none_or(|package| closure.contains(package))
}

#[derive(Debug, PartialEq, Eq)]
struct Record {
    key: String,
    stamp: String,
    structure: String,
    packages: BTreeSet<String>,
}

impl Record {
    fn load(path: &Path) -> Option<Self> {
        let text = fs::read_to_string(path).ok()?;
        let mut lines = text.lines();
        let mut next = || lines.next().map(str::to_owned);
        let (key, stamp, structure) = (next()?, next()?, next()?);
        let packages = lines
            .map(|line| line.strip_prefix("//").map(str::to_owned))
            .collect::<Option<_>>()?;
        Some(Self {
            key,
            stamp,
            structure,
            packages,
        })
    }

    fn matches(&self, tree: &Tree, bin: &Path) -> bool {
        self.structure == tree.structure
            && stamp(bin).is_some_and(|seen| seen == self.stamp)
            && self.key == tree.key(&self.packages)
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        let mut text = format!("{}\n{}\n{}\n", self.key, self.stamp, self.structure);
        for package in &self.packages {
            text.push_str("//");
            text.push_str(package);
            text.push('\n');
        }
        fs::create_dir_all(path.parent().unwrap_or(path))?;
        dx_atomic_fs::write_scratch(path, text.as_bytes())
    }
}

fn stamp(bin: &Path) -> Option<String> {
    let meta = fs::metadata(bin).ok().filter(fs::Metadata::is_file)?;
    let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!(
        "{} {} {}",
        meta.len(),
        mtime.as_nanos(),
        os_fs::inode(&meta)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(path, text).expect("write");
    }

    fn workspace() -> dx_test_scratch::TempDir {
        let dir = dx_test_scratch::tempdir("dx-shim-own-");
        write(dir.path(), "MODULE.bazel", "module(name = \"rules_dx\")\n");
        write(dir.path(), ".bazelrc", "build --jobs=1\n");
        dir
    }

    fn host() -> Host {
        Host::new(vec![("HOME".to_owned(), "/home/dx".to_owned())], None)
    }

    fn tree(root: &Path) -> Tree {
        Tree::scan(root, &[], &host()).expect("tree")
    }

    fn closure(packages: &[&str]) -> BTreeSet<String> {
        packages.iter().map(|&package| package.to_owned()).collect()
    }

    #[test]
    fn the_tree_follows_sources_rc_files_and_startup_but_not_outputs() {
        let dir = workspace();
        let root = dir.path();
        let startup = vec!["--output_base=/ob".to_owned()];
        let scan = |options: &[String], host: &Host| Tree::scan(root, options, host).expect("tree");
        let first = scan(&startup, &host());
        write(root, "bazel-bin/cli/cli/dx", "dx");
        write(root, ".dx/local/launcher/dx", "record");
        assert_eq!(scan(&startup, &host()), first);

        write(root, "main.rs", "fn main() {}\n");
        let edited = scan(&startup, &host());
        assert_eq!(edited.structure, first.structure);
        assert_ne!(edited.key(&edited.packages()), first.key(&first.packages()));

        write(root, ".bazelrc", "build --jobs=2\n");
        let configured = scan(&startup, &host());
        assert_ne!(configured.structure, edited.structure);

        let other = scan(&["--output_base=/other".to_owned()], &host());
        assert_ne!(other.structure, configured.structure);

        let pinned = Host::new(
            vec![
                ("HOME".to_owned(), "/home/dx".to_owned()),
                ("USE_BAZEL_VERSION".to_owned(), "9.0.0".to_owned()),
            ],
            None,
        );
        assert_ne!(scan(&startup, &pinned).structure, configured.structure);
    }

    #[test]
    fn only_code_in_the_closure_unowned_or_in_a_nested_repo_moves_the_key() {
        let dir = workspace();
        let root = dir.path();
        for rel in [
            "cli/BUILD.bazel",
            "cli/main.rs",
            "docs/BUILD.bazel",
            "docs/guide.rs",
            "docs/notes.txt",
            "loose/free.rs",
            "fixture/repo/MODULE.bazel",
            "fixture/repo/BUILD.bazel",
            "fixture/repo/src.rs",
        ] {
            write(root, rel, "one\n");
        }
        let packages = closure(&["cli"]);
        let first = tree(root);
        assert_eq!(first.packages(), closure(&["cli", "docs", "fixture/repo"]));
        let key = first.key(&packages);

        write(root, "docs/guide.rs", "two\n");
        write(root, "docs/deep/new.rs", "new\n");
        let outside = tree(root);
        assert_eq!(outside.structure, first.structure);
        assert_eq!(outside.key(&packages), key);
        assert_ne!(
            outside.key(&outside.packages()),
            first.key(&first.packages())
        );

        for rel in ["cli/main.rs", "loose/free.rs", "fixture/repo/src.rs"] {
            let before = tree(root).key(&packages);
            write(root, rel, "changed\n");
            let after = tree(root);
            assert_eq!(after.structure, first.structure, "{rel}");
            assert_ne!(after.key(&packages), before, "{rel}");
        }

        for rel in ["docs/notes.txt", "docs/BUILD.bazel", "docs/defs.bzl"] {
            let before = tree(root).structure;
            write(root, rel, "changed\n");
            assert_ne!(tree(root).structure, before, "{rel}");
        }
    }

    #[test]
    fn a_record_matches_only_its_tree_and_the_binary_it_saw() {
        let dir = workspace();
        let root = dir.path();
        write(root, "BUILD.bazel", "\n");
        write(root, "main.rs", "fn main() {}\n");
        let bin = bin_path(root);
        let path = state::launcher_dir(root).join(RECORD);
        assert_eq!(Record::load(&path), None);
        fs::create_dir_all(bin.parent().expect("bin dir")).expect("outputs");
        fs::write(&bin, "dx one").expect("bin");

        let built = tree(root);
        let packages = closure(&["", "cli/cli"]);
        let record = Record {
            key: built.key(&packages),
            stamp: stamp(&bin).expect("stamp"),
            structure: built.structure,
            packages,
        };
        record.save(&path).expect("save");
        let loaded = Record::load(&path).expect("load");
        assert_eq!(loaded, record);
        assert!(loaded.matches(&tree(root), &bin));

        write(root, "main.rs", "fn main() { edited() }\n");
        assert!(!loaded.matches(&tree(root), &bin));
        write(root, "main.rs", "fn main() {}\n");
        assert!(loaded.matches(&tree(root), &bin));

        fs::write(&bin, "dx rebuilt").expect("rebuilt");
        assert!(!loaded.matches(&tree(root), &bin));
        fs::remove_file(&bin).expect("remove");
        assert!(!loaded.matches(&tree(root), &bin));

        fs::write(&path, format!("{}\n{}\n", record.key, record.stamp)).expect("old record");
        assert_eq!(Record::load(&path), None);
    }
}
