use alloc::collections::BTreeSet;
use core::str::from_utf8;
use std::fs;
use std::path::Path;

use dx_error::DxError;
use dx_process_core::capture::{
    Captured, DEFAULT_TIMEOUT, finds_no_repository, no_repository, run_captured_with_input,
};

use crate::AdoptError;
use crate::SourceTree;
use crate::error::path_problem;
use crate::git_changes::{ChangeKind, dedupe_changes, parse_name_status_nul};
use crate::lock_hubs::manifest_of;
use crate::module_pin::read_listed;
use crate::source_tree::GitListing;

pub const MAX_FILE_BYTES: u64 = 0x10_0000;

pub(crate) const BAZEL_LOCK: &str = "MODULE.bazel.lock";

pub const BUILD_OUTPUT_DIRS: [&str; 6] = [
    "target",
    "node_modules",
    "__pycache__",
    ".gradle",
    ".venv",
    ".dart_tool",
];

pub const IGNORE_LINES: [&str; 12] = [
    "target/",
    "/bazel-*",
    "node_modules/",
    "__pycache__/",
    "*.pyc",
    ".gradle/",
    ".venv/",
    ".dart_tool/",
    "/build/",
    "/.cache/dx/",
    "/.vscode/.rules_rust_analyzer/",
    "/user.bazelrc",
];

const SOURCE_MANIFESTS: [&str; 5] = [
    "BUILD",
    "BUILD.bazel",
    "pom.xml",
    "CMakeLists.txt",
    "build.gradle",
];

const REGISTRY_MANIFESTS: [&str; 4] = ["cargo", "npm", "go", "uv"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildOutputFinding {
    pub path: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub committed_skipped: Option<String>,
    pub findings: Vec<BuildOutputFinding>,
}

struct Git<'src> {
    tree: &'src SourceTree,
}

impl Git<'_> {
    fn ok_text(&self, args: &[&str]) -> Result<Option<String>, DxError> {
        let output = self.run(args, None)?;
        if !output.success() {
            return Ok(None);
        }
        let text = output.stdout_text().trim().to_owned();
        Ok((!text.is_empty()).then_some(text))
    }

    fn run(&self, args: &[&str], input: Option<&[u8]>) -> Result<Captured, DxError> {
        let mut cmd = self.tree.git();
        let _args = cmd.args(args);
        run_captured_with_input(&mut cmd, input, DEFAULT_TIMEOUT)
            .map_err(|error| DxError::infra(error.to_string()))
    }

    fn stdout(&self, args: &[&str]) -> Result<Vec<u8>, DxError> {
        self.stdout_of(args, None)
    }

    fn stdout_of(&self, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>, DxError> {
        let output = self.run(args, input)?;
        if output.success() {
            return Ok(output.stdout);
        }
        let stderr = output.stderr_text();
        let line = stderr.lines().next().unwrap_or("git failed").trim();
        Err(DxError::infra(line))
    }
}

pub(crate) fn tracked_files(root: &Path) -> Result<BTreeSet<String>, DxError> {
    #[cfg(test)]
    dx_test_git::pin_git();
    let tree = SourceTree::settled(root);
    let git = Git { tree: &tree };
    let absent = matches!(root.try_exists(), Ok(false));
    if absent || no_repository(root) {
        return Ok(BTreeSet::new());
    }
    git.stdout(&["ls-files", "-z", "--cached"])?
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .map(|field| git_path(field).map(str::to_owned))
        .collect()
}

fn has_manifest(root: &Path, dir: &str) -> Result<bool, AdoptError> {
    let base = root.join(dir);
    if SOURCE_MANIFESTS
        .iter()
        .any(|name| base.join(name).is_file())
    {
        return Ok(true);
    }
    for eco in REGISTRY_MANIFESTS {
        if base.join(manifest_of(eco)?).is_file() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn cargo_build_dir(root: &Path, parent: &[&str]) -> Result<bool, AdoptError> {
    let rel = [parent, &[manifest_of("cargo")?]].concat().join("/");
    let Some(manifest) = read_listed(root, &rel)? else {
        return Ok(false);
    };
    Ok(manifest.lines().any(|line| {
        line.split_once('=').is_some_and(|(key, value)| {
            key.trim() == "build" && value.trim().trim_matches('"').starts_with("build/")
        })
    }))
}

fn holds_files(files: &BTreeSet<String>, dir: &str) -> bool {
    let prefix = format!("{dir}/");
    files
        .range(prefix.clone()..)
        .next()
        .is_some_and(|file| file.starts_with(&prefix))
}

fn output_dir(
    root: &Path,
    base: &BTreeSet<String>,
    path: &str,
) -> Result<Option<String>, AdoptError> {
    let parts: Vec<&str> = path.split('/').collect();
    for (index, part) in parts.iter().enumerate().take(parts.len().saturating_sub(1)) {
        let Some(prefix) = parts.get(..=index) else {
            continue;
        };
        let dir = prefix.join("/");
        if part.starts_with("bazel-") && index == 0 {
            return Ok(Some(dir));
        }
        if BUILD_OUTPUT_DIRS.contains(part) {
            return Ok(Some(dir));
        }
        if *part == "build"
            && !holds_files(base, &dir)
            && !has_manifest(root, &dir)?
            && !cargo_build_dir(root, parts.get(..index).unwrap_or_default())?
        {
            return Ok(Some(dir));
        }
    }
    Ok(None)
}

fn allowed(root: &Path) -> Result<Vec<String>, AdoptError> {
    dx_settings::load(root)
        .map(|settings| settings.allowed_large_files)
        .map_err(|detail| AdoptError::Settings { detail })
}

fn is_lock_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name == BAZEL_LOCK || dx_ecosystems::lock_owner(name).is_some()
}

fn is_allowed(allow: &[String], path: &str) -> bool {
    allow.iter().any(|entry| {
        if entry.ends_with('/') {
            path.starts_with(entry.as_str())
        } else {
            entry == path
        }
    })
}

fn is_convenience_link(root: &Path, path: &str) -> bool {
    path.rsplit('/')
        .next()
        .is_some_and(|name| name.starts_with("bazel-"))
        && fs::symlink_metadata(root.join(path)).is_ok_and(|meta| meta.is_symlink())
}

fn classify_kinds(
    root: &Path,
    base: &BTreeSet<String>,
    paths: &[(String, bool)],
) -> Result<Vec<(BuildOutputFinding, bool)>, AdoptError> {
    let allow = allowed(root)?;
    let mut findings = Vec::new();
    let mut seen_dirs = BTreeSet::new();
    for &(ref path, added) in paths {
        if is_allowed(&allow, path) {
            continue;
        }
        if added && let Some(dir) = output_dir(root, base, path)? {
            if seen_dirs.insert(dir.clone()) {
                findings.push((
                    BuildOutputFinding {
                        path: path.clone(),
                        reason: format!("build output under {dir}/"),
                    },
                    false,
                ));
            }
            continue;
        }
        if added && is_convenience_link(root, path) {
            findings.push((
                BuildOutputFinding {
                    path: path.clone(),
                    reason: "Bazel convenience symlink into a local output base".to_owned(),
                },
                false,
            ));
            continue;
        }
        if let Ok(meta) = fs::symlink_metadata(root.join(path))
            && meta.is_file()
            && meta.len() > MAX_FILE_BYTES
            && !is_lock_file(path)
        {
            findings.push((
                BuildOutputFinding {
                    path: path.clone(),
                    reason: format!(
                        "{} bytes is over the {MAX_FILE_BYTES} byte limit; add it to `allowed_large_files` of `dx.settings` in MODULE.bazel to keep it",
                        meta.len()
                    ),
                },
                true,
            ));
        }
    }
    Ok(findings)
}

#[inline]
pub fn classify(
    root: &Path,
    paths: &[(String, bool)],
) -> Result<Vec<BuildOutputFinding>, AdoptError> {
    Ok(classify_kinds(root, &BTreeSet::new(), paths)?
        .into_iter()
        .map(|(finding, _)| finding)
        .collect())
}

fn lfs_paths(git: &Git<'_>, paths: &[String]) -> Result<BTreeSet<String>, DxError> {
    let args = ["check-attr", "--stdin", "-z", "filter"];
    let stdout = git.stdout_of(&args, Some(paths.join("\0").as_bytes()))?;
    let fields: Vec<&[u8]> = stdout.split(|byte| *byte == 0).collect();
    Ok(fields
        .chunks(3)
        .filter_map(|chunk| match *chunk {
            [path, _, kind] if kind == b"lfs" => from_utf8(path).ok().map(ToOwned::to_owned),
            _ => None,
        })
        .collect())
}

fn git_listing(git: &Git<'_>) -> Result<Option<GitListing>, DxError> {
    let listing = git
        .tree
        .listing()
        .map_err(|error| path_problem(git.tree.root(), &error))?;
    if listing.git.is_some() {
        return Ok(listing.git.clone());
    }
    if finds_no_repository(&git.tree.git()) {
        return Ok(None);
    }
    let untracked = git.stdout(&["ls-files", "-z", "--others", "--exclude-standard"])?;
    let tracked = git.stdout(&["ls-files", "-z", "--cached"])?;
    Ok(Some(GitListing { tracked, untracked }))
}

#[inline]
pub fn scan(tree: &SourceTree, merge_base: Option<&str>) -> Result<ScanReport, DxError> {
    let root = tree.root();
    let git = &Git { tree };
    let mut report = ScanReport::default();
    let Some(GitListing { tracked, untracked }) = git_listing(git)? else {
        return Ok(report);
    };
    let mut paths: Vec<(String, bool)> = Vec::new();
    for field in untracked
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
    {
        let path = git_path(field)?;
        paths.push((path.to_owned(), true));
    }
    let reference = if merge_base.is_some() {
        merge_base
    } else if tracked.is_empty() {
        // Why: a commit can only add build output through a tracked file, so without one HEAD says nothing.
        None
    } else {
        let has_head = git
            .ok_text(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?
            .is_some();
        if has_head {
            report.committed_skipped = Some(
                "no default branch or merge base found; checked the working tree only".to_owned(),
            );
        }
        has_head.then_some("HEAD")
    };
    if let Some(reference) = reference {
        let diff = git.stdout(&[
            "diff",
            "--relative",
            "--name-status",
            "-z",
            "--diff-filter=ACMR",
            reference,
        ])?;
        for change in dedupe_changes(parse_name_status_nul(&diff)?) {
            let added = matches!(
                change.kind,
                ChangeKind::Added | ChangeKind::Copied | ChangeKind::Renamed
            );
            paths.push((change.path, added));
        }
    } else {
        for field in tracked
            .split(|byte| *byte == 0)
            .filter(|part| !part.is_empty())
        {
            let path = git_path(field)?;
            paths.push((path.to_owned(), true));
        }
    }
    paths.sort();
    paths.dedup_by(|next, current| next.0 == current.0);
    let base = match reference {
        Some(reference) => files_at(git, reference)?,
        None => BTreeSet::new(),
    };
    let found =
        classify_kinds(root, &base, &paths).map_err(|error| DxError::infra(error.to_string()))?;
    let oversized: Vec<String> = found
        .iter()
        .filter(|&&(_, size)| size)
        .map(|pair| pair.0.path.clone())
        .collect();
    let lfs = if oversized.is_empty() {
        BTreeSet::new()
    } else {
        lfs_paths(git, &oversized)?
    };
    report.findings.extend(
        found
            .into_iter()
            .map(|(finding, _)| finding)
            .filter(|finding| !lfs.contains(&finding.path)),
    );
    Ok(report)
}

fn files_at(git: &Git<'_>, reference: &str) -> Result<BTreeSet<String>, DxError> {
    git.stdout(&["ls-tree", "-r", "-z", "--name-only", reference])?
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .map(|field| git_path(field).map(str::to_owned))
        .collect()
}

fn git_path(field: &[u8]) -> Result<&str, DxError> {
    from_utf8(field).map_err(|error| {
        let lossy = String::from_utf8_lossy(field);
        DxError::failure(format!(
            "git path {lossy:?} is not UTF-8 ({error}): rename the file to a UTF-8 name"
        ))
    })
}

#[cfg(test)]
mod tests {
    use core::ops::Deref;
    use std::path::PathBuf;

    use dx_process_core::capture::run_checked;

    use super::*;
    use dx_test_scratch::dx_module;

    struct Fixture {
        _sandbox: dx_test_scratch::TempDir,
        repo: PathBuf,
    }

    impl Deref for Fixture {
        type Target = PathBuf;
        fn deref(&self) -> &Self::Target {
            &self.repo
        }
    }

    fn sandbox_of(root: &Path) -> &Path {
        root.parent().expect("sandbox")
    }

    fn temp() -> Fixture {
        let sandbox = dx_test_scratch::tempdir("dx-build-output-");
        let repo = sandbox
            .path()
            .canonicalize()
            .expect("canonical")
            .join("repo");
        fs::create_dir_all(&repo).expect("dir");
        fs::write(repo.join("MODULE.bazel"), "").expect("module");
        Fixture {
            _sandbox: sandbox,
            repo,
        }
    }

    fn scan_isolated(root: &Path) -> Result<ScanReport, DxError> {
        scan_in_sandbox(root, sandbox_of(root))
    }

    fn scan_in_sandbox(root: &Path, sandbox: &Path) -> Result<ScanReport, DxError> {
        let sandbox = sandbox.to_path_buf();
        let mut git = dx_process_core::capture::git(root);
        let _base_git = dx_test_git::isolate_git(&mut git, &sandbox);
        let merge_base = run_checked(git.args(["merge-base", "main", "HEAD"]), DEFAULT_TIMEOUT)
            .ok()
            .map(|found| String::from_utf8_lossy(&found.stdout).trim().to_owned());
        scan(
            &SourceTree::with_git(
                root,
                Box::new(move |command| {
                    let _isolated = dx_test_git::isolate_git(command, &sandbox);
                }),
            ),
            merge_base.as_deref(),
        )
    }

    fn names(root: &Path, paths: &[&str]) -> Vec<String> {
        let owned: Vec<(String, bool)> = paths
            .iter()
            .map(|item| ((*item).to_owned(), true))
            .collect();
        classify(root, &owned)
            .expect("hub")
            .into_iter()
            .map(|finding| finding.path)
            .collect()
    }

    #[test]
    fn a_nested_bazel_convenience_symlink_is_rejected() {
        let root = temp();
        fs::create_dir_all(root.join("e2e/root_only_tag")).expect("dir");
        fs::create_dir_all(root.join("execroot/bazel-out")).expect("execroot");
        dx_os_sys_core::fs::link_dir(
            &root.join("execroot/bazel-out"),
            &root.join("e2e/root_only_tag/bazel-out"),
        )
        .expect("link");
        fs::write(root.join("e2e/root_only_tag/bazel-notes"), b"x").expect("file");
        let found = names(
            &root,
            &[
                "e2e/root_only_tag/bazel-out",
                "e2e/root_only_tag/bazel-notes",
            ],
        );
        assert_eq!(found, ["e2e/root_only_tag/bazel-out"]);
    }

    #[test]
    fn known_build_directories_are_rejected() {
        let root = temp();
        let found = names(
            &root,
            &[
                "cli/target/debug/dx",
                "cli/target/debug/dx.d",
                "bazel-out/x",
                "web/node_modules/a/index.js",
                "py/__pycache__/m.pyc",
                "app/.gradle/x",
                "build/out.o",
                "src/main.rs",
            ],
        );
        assert_eq!(
            found,
            [
                "cli/target/debug/dx",
                "bazel-out/x",
                "web/node_modules/a/index.js",
                "py/__pycache__/m.pyc",
                "app/.gradle/x",
                "build/out.o"
            ]
        );
    }

    #[test]
    fn build_directories_inside_source_trees_pass() {
        let root = temp();
        fs::create_dir_all(root.join("tools/site/build")).expect("dir");
        fs::write(root.join("tools/site/build/BUILD.bazel"), "").expect("file");
        let found = names(&root, &["tools/site/build/src/lib.rs"]);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn build_directories_holding_a_registry_manifest_pass() {
        let root = temp();
        for eco in REGISTRY_MANIFESTS {
            let dir = root.join(eco).join("build");
            fs::create_dir_all(&dir).expect("dir");
            fs::write(dir.join(manifest_of(eco).expect("hub")), "").expect("file");
        }
        let paths: Vec<String> = REGISTRY_MANIFESTS
            .iter()
            .map(|eco| format!("{eco}/build/src/main"))
            .collect();
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        let found = names(&root, &refs);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn build_directory_beside_a_cargo_manifest_passes() {
        let root = temp();
        fs::create_dir_all(root.join("crate")).expect("dir");
        fs::write(
            root.join("crate").join(manifest_of("cargo").expect("hub")),
            "[package]\nbuild = \"build/script.rs\"\n",
        )
        .expect("file");
        let found = names(&root, &["crate/build/script.rs"]);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_cargo_manifest_that_is_not_utf_8_still_names_its_build_script() {
        let root = temp();
        let rel = format!("crate/{}", manifest_of("cargo").expect("hub"));
        drop(dx_testing::write_at(
            &root,
            &rel,
            b"[package]\nbuild = \"build/script.rs\"\ndescription = \"\xff\"\n",
        ));
        let found = names(&root, &["crate/build/script.rs"]);
        assert!(found.is_empty(), "{found:?}");
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_cargo_manifest_is_an_error_not_build_output() {
        let root = temp();
        let rel = format!("crate/{}", manifest_of("cargo").expect("hub"));
        let manifest = root.join(&rel);
        fs::create_dir_all(root.join("crate")).expect("dir");
        std::os::unix::fs::symlink(&manifest, &manifest).expect("link to itself");
        let found = classify(&root, &[("crate/build/script.rs".to_owned(), true)]);
        assert!(
            matches!(found, Err(AdoptError::ReadFile { ref path, .. }) if *path == rel),
            "{found:?}"
        );
    }

    #[test]
    fn build_output_in_a_cargo_workspace_root_is_rejected() {
        let root = temp();
        fs::write(
            root.join(manifest_of("cargo").expect("hub")),
            "[workspace]\n",
        )
        .expect("file");
        let found = names(&root, &["build/out.o"]);
        assert_eq!(found, ["build/out.o"]);
    }

    #[test]
    fn build_output_next_to_a_manifest_is_rejected() {
        let root = temp();
        fs::write(root.join("BUILD.bazel"), "").expect("file");
        fs::create_dir_all(root.join("app")).expect("dir");
        fs::write(root.join("app/build.gradle"), "").expect("file");
        let found = names(&root, &["build/out.o", "app/build/outputs/app.apk"]);
        assert_eq!(found, ["build/out.o", "app/build/outputs/app.apk"]);
    }

    #[test]
    fn oversized_files_need_an_allow_entry() {
        let root = temp();
        let big = vec![0u8; usize::try_from(MAX_FILE_BYTES + 1).expect("size")];
        fs::write(root.join("big.bin"), &big).expect("big");
        fs::write(root.join("kept.bin"), &big).expect("kept");
        fs::write(root.join("small.txt"), "x").expect("small");
        fs::write(
            root.join("MODULE.bazel"),
            dx_module("dx.settings(allowed_large_files = [\"kept.bin\"])"),
        )
        .expect("allow");
        fs::write(root.join("MODULE.bazel.lock"), &big).expect("lock");
        let findings = classify(
            &root,
            &[
                ("big.bin".to_owned(), true),
                ("kept.bin".to_owned(), true),
                ("small.txt".to_owned(), true),
                ("MODULE.bazel.lock".to_owned(), true),
            ],
        )
        .expect("hub");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].path, "big.bin");
        assert!(findings[0].reason.contains("allowed_large_files"));
    }

    #[test]
    fn a_broken_setting_is_an_error() {
        let root = temp();
        fs::write(
            root.join("MODULE.bazel"),
            dx_module("dx.settings(allowed_large_files = [\"/x\"])"),
        )
        .expect("module");
        let error = classify(&root, &[("big.bin".to_owned(), true)]).expect_err("broken");
        assert_eq!(
            error.to_string(),
            "MODULE.bazel:2: `allowed_large_files` of `dx.settings` must be a list of paths from the workspace root, with a `/` at the end of a folder, not `/x`"
        );
    }

    fn big() -> Vec<u8> {
        vec![0u8; usize::try_from(MAX_FILE_BYTES + 1).expect("size")]
    }

    fn repo_on_main() -> Fixture {
        let root = temp();
        dx_test_git::init_main(&root, sandbox_of(&root));
        dx_testing::write(&root.join("README.md"), b"x");
        dx_test_git::commit_all(&root, sandbox_of(&root), "init");
        root
    }

    fn found(root: &Path) -> Vec<String> {
        scan_isolated(root)
            .expect("scan")
            .findings
            .into_iter()
            .map(|finding| finding.path)
            .collect()
    }

    #[test]
    fn source_paths_named_like_output_pass_on_main_and_branches() {
        let root = repo_on_main();
        dx_testing::write(&root.join("src/main/java/com/acme/target/Foo.java"), b"x");
        dx_testing::write(&root.join("build/ci/Dockerfile"), b"x");
        dx_testing::write(
            &root.join(format!(
                "testdata/node_modules/pkg/{}",
                manifest_of("npm").expect("hub")
            )),
            b"{}",
        );
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["add", "-f", "-A"],
        ));
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["commit", "-q", "-m", "legacy"],
        ));
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["switch", "-q", "-c", "feature"],
        ));
        dx_testing::write(&root.join("src/lib.rs"), b"x");
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["add", "-A"],
        ));
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["commit", "-q", "-m", "work"],
        ));
        assert_eq!(found(&root), Vec::<String>::new());
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["switch", "-q", "main"],
        ));
        assert!(
            scan_isolated(&root)
                .expect("scan")
                .committed_skipped
                .is_none()
        );
    }

    #[test]
    fn tracked_files_are_empty_without_a_repository_and_an_error_when_git_cannot_read_one() {
        let dir = dx_test_scratch::tempdir("dx-tracked-");
        let root = dir.path();
        assert!(tracked_files(&root.join("absent")).unwrap().is_empty());
        dx_test_git::init_main(root, root);
        fs::write(root.join(".git/config"), "[").unwrap();
        let error = tracked_files(root).unwrap_err();
        assert!(
            error.message().contains("bad config"),
            "{}",
            error.message()
        );
    }

    #[test]
    fn a_build_folder_that_the_base_already_tracks_is_source() {
        let root = repo_on_main();
        dx_testing::write(&root.join("build/gator/Dockerfile"), b"x");
        let git = |args: &[&str]| drop(dx_test_git::git_ok(&root, sandbox_of(&root), args));
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "images"]);
        git(&["switch", "-q", "-c", "feature"]);
        dx_testing::write(&root.join("build/gator/BUILD.bazel"), b"x");
        dx_testing::write(&root.join("app/build/out.o"), b"x");
        assert_eq!(found(&root), ["app/build/out.o"]);
        git(&["add", "-f", "-A"]);
        git(&["commit", "-q", "-m", "work"]);
        assert_eq!(found(&root), ["app/build/out.o"]);
    }

    #[test]
    fn output_is_flagged_committed_staged_and_untracked() {
        let root = repo_on_main();
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["switch", "-q", "-c", "feature"],
        ));
        dx_testing::write(&root.join("cli/target/debug/dx"), b"x");
        assert_eq!(found(&root), ["cli/target/debug/dx"]);
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["add", "-f", "-A"],
        ));
        assert_eq!(found(&root), ["cli/target/debug/dx"]);
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["commit", "-q", "-m", "oops"],
        ));
        assert_eq!(found(&root), ["cli/target/debug/dx"]);
    }

    #[test]
    fn ignored_output_never_counts() {
        let root = repo_on_main();
        dx_testing::write(&root.join(".gitignore"), b"target/\n");
        dx_testing::write(&root.join("target/debug/out"), b"x");
        assert_eq!(found(&root), Vec::<String>::new());
    }

    #[test]
    fn modified_files_are_only_size_checked() {
        let root = repo_on_main();
        dx_testing::write(&root.join("target/x"), b"x");
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["add", "-f", "-A"],
        ));
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["commit", "-q", "-m", "legacy"],
        ));
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["switch", "-q", "-c", "feature"],
        ));
        dx_testing::write(&root.join("target/x"), b"y");
        assert_eq!(found(&root), Vec::<String>::new());
        dx_testing::write(&root.join("target/x"), big());
        assert_eq!(found(&root), ["target/x"]);
    }

    #[test]
    fn allow_file_exempts_both_rules() {
        let root = repo_on_main();
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["switch", "-q", "-c", "feature"],
        ));
        dx_testing::write(&root.join("target/a"), b"x");
        dx_testing::write(&root.join("big.bin"), big());
        dx_testing::write(&root.join("vendor/big2.bin"), big());
        let allow = |paths: &str| {
            let module = dx_module(&format!("dx.settings(allowed_large_files = [{paths}])"));
            dx_testing::write(&root.join("MODULE.bazel"), module);
        };
        allow("\"target/a\", \"vendor/\"");
        assert_eq!(found(&root), ["big.bin"]);
        allow("\"vendor\"");
        assert_eq!(found(&root), ["big.bin", "target/a", "vendor/big2.bin"]);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_to_large_files_pass() {
        let root = repo_on_main();
        dx_testing::write(&root.join("outside.bin"), big());
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["add", "-A"],
        ));
        drop(dx_test_git::git_ok(
            &root,
            sandbox_of(&root),
            &["commit", "-q", "-m", "big"],
        ));
        std::os::unix::fs::symlink("outside.bin", root.join("link.bin")).expect("link");
        assert_eq!(found(&root), Vec::<String>::new());
    }

    #[test]
    fn lfs_files_pass() {
        let root = repo_on_main();
        dx_testing::write(&root.join(".gitattributes"), b"*.bin filter=lfs\n");
        dx_testing::write(&root.join("model.bin"), big());
        dx_testing::write(&root.join("other.dat"), big());
        assert_eq!(found(&root), ["other.dat"]);
    }

    #[test]
    fn lfs_is_read_for_more_files_than_a_command_line_holds() {
        let root = repo_on_main();
        dx_testing::write(&root.join(".gitattributes"), b"*.bin filter=lfs\n");
        let sandbox = sandbox_of(&root).to_path_buf();
        let tree = SourceTree::with_git(
            &root,
            Box::new(move |command| {
                let _isolated = dx_test_git::isolate_git(command, &sandbox);
            }),
        );
        let deep = "a-long-directory-name/".repeat(5);
        let files = |kind: &str| -> Vec<String> {
            (0..35_000u32)
                .map(|index| format!("{deep}{index}.{kind}"))
                .collect()
        };
        let (large, plain) = (files("bin"), files("dat"));
        let found = lfs_paths(&Git { tree: &tree }, &[large.clone(), plain].concat());
        assert_eq!(found.expect("attributes"), BTreeSet::from_iter(large));
    }

    #[test]
    fn missing_default_branch_checks_the_working_tree_and_says_so() {
        let root = temp();
        dx_test_git::init_branch(&root, sandbox_of(&root), "trunk");
        dx_testing::write(&root.join("a.rs"), b"x");
        dx_test_git::commit_all(&root, sandbox_of(&root), "init");
        dx_testing::write(&root.join("target/x"), b"x");
        let report = scan_isolated(&root).expect("scan");
        assert_eq!(report.findings.len(), 1);
        assert!(report.committed_skipped.is_some());
    }

    #[test]
    fn unborn_head_has_no_note() {
        let root = temp();
        dx_test_git::init_main(&root, sandbox_of(&root));
        dx_testing::write(&root.join("target/x"), b"x");
        let report = scan_isolated(&root).expect("scan");
        assert_eq!(report.findings.len(), 1);
        assert!(report.committed_skipped.is_none());
    }

    #[test]
    fn staged_output_is_found_before_the_first_commit() {
        let root = temp();
        dx_test_git::init_main(&root, sandbox_of(&root));
        dx_testing::write(&root.join("target/x"), b"x");
        let _added = dx_test_git::git_ok(&root, sandbox_of(&root), &["add", "-f", "-A"]);
        let report = scan_isolated(&root).expect("scan");
        assert_eq!(report.findings.len(), 1);
        assert!(report.committed_skipped.is_none());
    }

    #[test]
    fn a_workspace_inside_a_repository_is_scanned_for_staged_and_untracked_output() {
        let repository = temp();
        dx_test_git::init_main(&repository, sandbox_of(&repository));
        let root = repository.join("app");
        dx_testing::write(&root.join("target/staged"), b"x");
        let _added =
            dx_test_git::git_ok(&repository, sandbox_of(&repository), &["add", "-f", "-A"]);
        dx_testing::write(&root.join("node_modules/untracked"), b"x");
        dx_testing::write(&repository.join("target/outside"), b"x");
        let report = scan_in_sandbox(&root, sandbox_of(&repository)).expect("scan");
        let paths: Vec<String> = report.findings.into_iter().map(|item| item.path).collect();
        assert_eq!(paths, ["node_modules/untracked", "target/staged"]);
    }

    #[test]
    fn scan_outside_git_finds_nothing() {
        let root = temp();
        let _version = dx_test_git::git_ok(&root, sandbox_of(&root), &["--version"]);
        dx_testing::write(&root.join("target/x"), b"x");
        assert_eq!(scan_isolated(&root), Ok(ScanReport::default()));
    }

    #[test]
    fn corrupt_index_is_an_error() {
        let root = repo_on_main();
        fs::write(root.join(".git/index"), b"garbage").expect("index");
        let error = scan_isolated(&root).expect_err("error");
        assert_ne!(error.message(), "");
    }

    #[test]
    fn non_utf8_names_are_an_error() {
        let error = git_path(b"bad\xff.txt").expect_err("error");
        assert!(error.message().contains("not UTF-8"), "{error}");
        assert!(error.message().contains("bad\u{FFFD}.txt"), "{error}");
        assert_eq!(git_path(b"ok.txt"), Ok("ok.txt"));
    }

    #[test]
    fn init_ignore_lines_cover_the_build_directories() {
        for dir in BUILD_OUTPUT_DIRS {
            assert!(IGNORE_LINES.contains(&format!("{dir}/").as_str()), "{dir}");
        }
        for line in [
            "/.cache/dx/",
            "/.vscode/.rules_rust_analyzer/",
            "/user.bazelrc",
        ] {
            assert!(IGNORE_LINES.contains(&line), "{line}");
        }
    }

    #[test]
    fn isolation_overrides_ambient_excludes() {
        let root = repo_on_main();
        let sandbox = sandbox_of(&root);
        let ambient = sandbox.join("ambient");
        dx_testing::write(&ambient.join("ignore"), b"target/\n");
        dx_testing::write(
            &ambient.join("gitconfig"),
            format!(
                "[core]\n\texcludesFile = {}\n",
                ambient.join("ignore").display()
            ),
        );
        dx_testing::write(&root.join("cli/target/debug/dx"), b"x");
        let sandbox = sandbox.to_path_buf();
        let report = scan(
            &SourceTree::with_git(
                &root,
                Box::new(move |command| {
                    let _global = command.env("GIT_CONFIG_GLOBAL", ambient.join("gitconfig"));
                    let _xdg = command.env("XDG_CONFIG_HOME", &ambient);
                    let _isolated = dx_test_git::isolate_git(command, &sandbox);
                }),
            ),
            None,
        )
        .expect("scan");
        let paths: Vec<String> = report
            .findings
            .into_iter()
            .map(|finding| finding.path)
            .collect();
        assert_eq!(paths, ["cli/target/debug/dx"]);
    }
}
