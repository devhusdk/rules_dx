use dx_atomic_fs::path_io::{self, PathIoError};
use dx_deploy_tools::Env;
use dx_error::stdio::counted;
use dx_process_core::capture::{DEFAULT_TIMEOUT, RunError, run_checked};
use std::path::{Path, PathBuf};

const USAGE: &str = "usage: bazel run //deploy/private/release:bump_version -- <version> [--workflow-ref <commit>]\n       bazel run //deploy/private/release:bump_version -- --check\n\nSets the rules_dx version, empties the PINS of the old version in cli/prebuilt/pins.bzl, sets the version in the rules_dx bazel_dep of every <dir>/tests/consumer/consumer.MODULE.bazel, sets the starter workflow pin and the assert-no-secret, remote-cache-helper and free-disk-report action pins in every file that carries them, then refreshes MODULE.bazel.lock.\n--workflow-ref defaults to origin/main and must carry the assert-no-secret, remote-cache-helper and free-disk-report actions and the same reusable workflows and GitLab template as the checkout.\n--check changes nothing and fails when the reusable workflows or the GitLab template at the committed starter pin differ from the checkout.";
const BUMP_FIX: &str = "merge the checkout's version to main or update the checkout, run `git fetch origin main` (or `git fetch origin <commit>`), then run this again";
const CHECK_FIX: &str =
    "run bump_version on the current main, merge the result and tag it as RELEASING.md describes";
const STARTERS: &str = "cli/adopt/src/scaffold/workflow.rs";
const STARTER_PIN: &str = "CONSUMER_WORKFLOW_PIN: &str = \"";
const CONSUMER_WORKFLOW: &str = ".github/workflows/reusable-consumer.yml";
const DOCS_WORKFLOW: &str = ".github/workflows/reusable-docs.yml";
const RELEASE_WORKFLOW: &str = ".github/workflows/reusable-release.yml";
const GITLAB_TEMPLATE: &str = "ci/gitlab/dx.gitlab-ci.yml";
const STARTER_CALLS: [&str; 4] = [
    CONSUMER_WORKFLOW,
    DOCS_WORKFLOW,
    RELEASE_WORKFLOW,
    GITLAB_TEMPLATE,
];
const SCAN_ACTION: &str = ".github/actions/assert-no-secret";
const SCAN_ACTION_PIN: &str = "devhusdk/rules_dx/.github/actions/assert-no-secret@";
const HELPER_ACTION: &str = ".github/actions/remote-cache-helper";
const HELPER_ACTION_PIN: &str = "devhusdk/rules_dx/.github/actions/remote-cache-helper@";
const FREE_DISK_ACTION: &str = ".github/actions/free-disk-report";
const FREE_DISK_ACTION_PIN: &str = "devhusdk/rules_dx/.github/actions/free-disk-report@";
const PINS_FILE: &str = "cli/prebuilt/pins.bzl";
const PINS_MARKER: &str = "\nPINS = ";
const CONSUMER_FIXTURE: &str = "tests/consumer/consumer.MODULE.bazel";
const CONSUMER_DEP: &str = "bazel_dep(name = \"rules_dx\", version = \"";

const MODULE_NAME: &str = "name = \"rules_dx\"";

struct Edit {
    after: Option<&'static str>,
    marker: &'static str,
    pin: bool,
}

#[derive(Debug, thiserror::Error)]
enum BumpError {
    #[error("`{commit}` is not a 40 character commit")]
    Commit { commit: String },
    #[error("{file} at {commit} differs from this checkout; {fix}")]
    DifferentInput {
        commit: String,
        file: &'static str,
        fix: &'static str,
    },
    #[error("{0}")]
    Io(#[source] PathIoError),
    #[error("{}: {}", dx_process::root_lock::ROOT_LOCK, .0)]
    Lock(String),
    #[error("{commit} has no {file}")]
    MissingInput {
        commit: String,
        file: String,
        source: RunError,
    },
    #[error("{file}: no line with `{marker}`")]
    NoMarker { file: String, marker: &'static str },
    #[error("unexpected argument `{arg}`\n{USAGE}")]
    Unexpected { arg: String },
    #[error(
        "cannot find commit `{reference}`; run `git fetch origin main` (or `git fetch origin <commit>`), then run this again: {source}"
    )]
    UnknownCommit { reference: String, source: RunError },
    #[error("{USAGE}")]
    Usage,
    #[error("`{version}` is not a version like 1.2.3")]
    Version { version: String },
    #[error("--workflow-ref needs a commit")]
    WorkflowRefValue,
    #[error("BUILD_WORKSPACE_DIRECTORY must be an absolute path (run with bazel run)")]
    Workspace,
}

const fn version(marker: &'static str) -> Edit {
    Edit {
        marker,
        after: None,
        pin: false,
    }
}

const fn pin(marker: &'static str) -> Edit {
    Edit {
        marker,
        after: None,
        pin: true,
    }
}

fn targets() -> Vec<(&'static str, Vec<Edit>)> {
    vec![
        (
            "MODULE.bazel",
            vec![Edit {
                marker: "    version = \"",
                after: Some(MODULE_NAME),
                pin: false,
            }],
        ),
        (PINS_FILE, vec![version("DX_VERSION = \"")]),
        (
            "cli/adopt/src/version.rs",
            vec![
                version("DX_VERSION: &str = \""),
                version("MODULE_VERSION: &str = \""),
            ],
        ),
        (
            "cli/shim/src/protocol.rs",
            vec![version("SHIM_VERSION: &str = \"")],
        ),
        (STARTERS, vec![pin(STARTER_PIN)]),
        (
            "examples/consumer-ci/.github/workflows/ci.yml",
            vec![pin("reusable-consumer.yml@")],
        ),
        (
            "examples/docs-ci/.github/workflows/docs.yml",
            vec![pin("reusable-docs.yml@")],
        ),
        (
            "docs/github-ci.md",
            vec![pin("reusable-consumer.yml@"), pin("reusable-docs.yml@")],
        ),
        (
            CONSUMER_WORKFLOW,
            vec![
                pin(SCAN_ACTION_PIN),
                pin(HELPER_ACTION_PIN),
                pin(FREE_DISK_ACTION_PIN),
            ],
        ),
        (
            DOCS_WORKFLOW,
            vec![pin(SCAN_ACTION_PIN), pin(HELPER_ACTION_PIN)],
        ),
    ]
}

fn valid_version(text: &str) -> bool {
    let (core, pre) = match text.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (text, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    let number = |part: &&str| {
        !part.is_empty()
            && part.chars().all(|ch| ch.is_ascii_digit())
            && (*part == "0" || !part.starts_with('0'))
    };
    parts.len() == 3
        && parts.iter().all(number)
        && pre.is_none_or(|pre| {
            !pre.is_empty()
                && pre
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-')
        })
}

fn valid_commit(text: &str) -> bool {
    text.len() == 40 && text.chars().all(|ch| matches!(ch, '0'..='9' | 'a'..='f'))
}

fn rewrite(text: &str, edit: &Edit, value: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut previous = "";
    let mut hits = 0i32;
    for line in text.split_inclusive('\n') {
        let allowed = edit.after.is_none_or(|after| previous.contains(after));
        match line.find(edit.marker).filter(|_| allowed) {
            Some(at) => {
                let start = at + edit.marker.len();
                let (head, tail) = line.split_at_checked(start).unwrap_or((line, ""));
                let rest = tail
                    .find(|ch: char| matches!(ch, '"' | '/') || ch.is_whitespace())
                    .and_then(|n| tail.get(n..))
                    .unwrap_or("");
                out.push_str(head);
                out.push_str(value);
                out.push_str(rest);
                hits += 1i32;
            }
            None => out.push_str(line),
        }
        previous = line;
    }
    (hits > 0).then_some(out)
}

fn consumer_fixtures(root: &Path) -> Result<Vec<String>, BumpError> {
    let entries = std::fs::read_dir(root).map_err(|source| {
        BumpError::Io(PathIoError::Read {
            path: root.to_path_buf(),
            source,
        })
    })?;
    let mut found: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .map(|dir| format!("{dir}/{CONSUMER_FIXTURE}"))
        .filter(|file| root.join(file).is_file())
        .collect();
    found.sort();
    Ok(found)
}

fn empty_pins(text: &str) -> Option<String> {
    let at = text.find(PINS_MARKER)?;
    let head = text.get(..=at)?;
    Some(format!("{head}PINS = {{}}\n"))
}

fn write_checkouts(files: &[(&Path, &[u8])]) -> Result<(), BumpError> {
    dx_atomic_fs::write_atomic_all(files)
        .map_err(|(path, source)| BumpError::Io(PathIoError::Write { path, source }))
}

fn bump(root: &Path, version: &str, commit: &str) -> Result<usize, BumpError> {
    if !valid_version(version) {
        return Err(BumpError::Version {
            version: version.to_owned(),
        });
    }
    if !valid_commit(commit) {
        return Err(BumpError::Commit {
            commit: commit.to_owned(),
        });
    }
    let mut targets: Vec<(String, Vec<Edit>)> = targets()
        .into_iter()
        .map(|(file, edits)| (file.to_owned(), edits))
        .collect();
    for file in consumer_fixtures(root)? {
        targets.push((
            file,
            vec![Edit {
                marker: CONSUMER_DEP,
                after: None,
                pin: false,
            }],
        ));
    }
    let mut changed = Vec::new();
    for (file, edits) in targets {
        let path = root.join(&file);
        let old = path_io::read_to_string(&path).map_err(BumpError::Io)?;
        let mut text = old.clone();
        for edit in &edits {
            let value = if edit.pin { commit } else { version };
            text = rewrite(&text, edit, value).ok_or_else(|| BumpError::NoMarker {
                file: file.clone(),
                marker: edit.marker,
            })?;
        }
        if file == PINS_FILE && text != old {
            text = empty_pins(&text).ok_or_else(|| BumpError::NoMarker {
                file: file.clone(),
                marker: PINS_MARKER.trim_start(),
            })?;
        }
        if text != old {
            changed.push((path, text));
        }
    }
    let batch: Vec<(&Path, &[u8])> = changed
        .iter()
        .map(|(path, text)| (path.as_path(), text.as_bytes()))
        .collect();
    write_checkouts(&batch)?;
    Ok(changed.len())
}

fn git_output(root: &Path, args: &[&str]) -> Result<String, RunError> {
    let out = run_checked(
        dx_process_core::capture::git(root).args(args),
        DEFAULT_TIMEOUT,
    )?;
    Ok(out.stdout_text())
}

fn resolve_commit(root: &Path, reference: &str) -> Result<String, BumpError> {
    let commit = git_output(
        root,
        &["rev-parse", "--verify", &format!("{reference}^{{commit}}")],
    )
    .map_err(|source| BumpError::UnknownCommit {
        reference: reference.to_owned(),
        source,
    })?
    .trim()
    .to_owned();
    for file in [
        format!("{SCAN_ACTION}/action.yml"),
        format!("{HELPER_ACTION}/helper.cjs"),
        format!("{FREE_DISK_ACTION}/action.yml"),
    ] {
        if let Err(source) = git_output(root, &["cat-file", "-e", &format!("{commit}:{file}")]) {
            return Err(BumpError::MissingInput {
                commit,
                file,
                source,
            });
        }
    }
    Ok(commit)
}

fn repin(file: &str, text: String, commit: &str) -> Result<String, BumpError> {
    targets()
        .into_iter()
        .filter(|target| target.0 == file)
        .flat_map(|target| target.1)
        .try_fold(text, |pinned, edit| {
            rewrite(&pinned, &edit, commit).ok_or_else(|| BumpError::NoMarker {
                file: file.to_owned(),
                marker: edit.marker,
            })
        })
}

fn require_the_checkout_at(root: &Path, commit: &str, fix: &'static str) -> Result<(), BumpError> {
    for file in STARTER_CALLS {
        let at_commit = git_output(root, &["cat-file", "blob", &format!("{commit}:{file}")])
            .map_err(|source| BumpError::MissingInput {
                commit: commit.to_owned(),
                file: file.to_owned(),
                source,
            })?;
        let text = path_io::read_to_string(&root.join(file)).map_err(BumpError::Io)?;
        let checkout = repin(file, text, commit)?;
        if !repin(file, at_commit, commit).is_ok_and(|pinned| pinned == checkout) {
            return Err(BumpError::DifferentInput {
                commit: commit.to_owned(),
                file,
                fix,
            });
        }
    }
    Ok(())
}

fn check(root: &Path) -> Result<String, BumpError> {
    let text = path_io::read_to_string(&root.join(STARTERS)).map_err(BumpError::Io)?;
    let pinned = text
        .split_once(STARTER_PIN)
        .and_then(|parts| parts.1.split_once('"'))
        .map(|parts| parts.0)
        .ok_or_else(|| BumpError::NoMarker {
            file: STARTERS.to_owned(),
            marker: STARTER_PIN,
        })?;
    let commit = resolve_commit(root, pinned)?;
    require_the_checkout_at(root, &commit, CHECK_FIX)?;
    Ok(format!(
        "bump_version: the starter pin {commit} matches the checkout"
    ))
}

fn absolute(workspace: Option<PathBuf>) -> Result<PathBuf, BumpError> {
    workspace
        .filter(|path| path.is_absolute())
        .ok_or(BumpError::Workspace)
}

fn run(
    args: &[String],
    workspace: Option<PathBuf>,
    refresh_lock: impl FnOnce(&Path) -> Result<(), BumpError>,
) -> Result<String, BumpError> {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Ok(USAGE.to_owned());
    }
    if matches!(args, [only] if only == "--check") {
        return check(&absolute(workspace)?);
    }
    let mut version = None;
    let mut reference = "origin/main".to_owned();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--workflow-ref" => {
                iter.next()
                    .ok_or(BumpError::WorkflowRefValue)?
                    .clone_into(&mut reference);
            }
            other if !other.starts_with('-') && version.is_none() => version = Some(other),
            other => {
                return Err(BumpError::Unexpected {
                    arg: other.to_owned(),
                });
            }
        }
    }
    let version = version.ok_or(BumpError::Usage)?;
    let root = absolute(workspace)?;
    if !valid_version(version) {
        return Err(BumpError::Version {
            version: version.to_owned(),
        });
    }
    let commit = resolve_commit(&root, &reference)?;
    require_the_checkout_at(&root, &commit, BUMP_FIX)?;
    let count = bump(&root, version, &commit)?;
    refresh_lock(&root)?;
    Ok(format!(
        "bump_version: {} changed, version {version}, workflow pin {commit}",
        counted(count, "file", "files")
    ))
}

fn refresh_module_lock(root: &Path) -> Result<(), BumpError> {
    let head = dx_process::BazelHead::new(Vec::new(), Vec::new(), Vec::new());
    let runner =
        dx_process::runner::BinaryLauncher::new(dx_process::runner::InheritStdout::Always, |_| {});
    dx_process::root_lock::refresh(&runner, root, &head)
        .map(|_| ())
        .map_err(|error| BumpError::Lock(error.to_string()))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let workspace = Env::process()
        .var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from);
    match run(&args, workspace, refresh_module_lock) {
        Ok(message) => println!("{message}"),
        Err(message) => {
            eprintln!("bump_version: {message}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::read_file;
    use std::fs;

    const OLD: &str = "e97ab7b550d08e047c35edc5f50c7d242227842f";
    const NEW: &str = "0123456789abcdef0123456789abcdef01234567";

    fn fixture(root: &Path) {
        let files = [
            (
                "MODULE.bazel",
                "module(\n    name = \"rules_dx\",\n    version = \"0.0.0\",\n)\nbazel_dep(name = \"x\", version = \"9.9.9\")\n",
            ),
            (
                "cli/prebuilt/pins.bzl",
                "DX_VERSION = \"0.0.0\"\n\nPINS = {\n    \"dx\": {\n        \"linux_x86_64\": \"00\",\n    },\n}\n",
            ),
            (
                "cli/adopt/src/version.rs",
                "pub const DX_VERSION: &str = \"0.0.0\";\npub const MODULE_VERSION: &str = \"0.0.0\";\n",
            ),
            (
                "cli/shim/src/protocol.rs",
                "pub const SHIM_VERSION: &str = \"0.0.0\";\n",
            ),
            (
                "cli/adopt/src/scaffold/workflow.rs",
                "pub const CONSUMER_WORKFLOW_PIN: &str = \"e97ab7b550d08e047c35edc5f50c7d242227842f\";\n",
            ),
            (
                ".github/workflows/reusable-docs.yml",
                "name: docs\n        uses: devhusdk/rules_dx/.github/actions/assert-no-secret@e97ab7b550d08e047c35edc5f50c7d242227842f # main\n        uses: devhusdk/rules_dx/.github/actions/remote-cache-helper@e97ab7b550d08e047c35edc5f50c7d242227842f # main\n",
            ),
            (
                ".github/workflows/reusable-consumer.yml",
                "name: consumer\n        uses: devhusdk/rules_dx/.github/actions/remote-cache-helper@e97ab7b550d08e047c35edc5f50c7d242227842f # main\n        uses: devhusdk/rules_dx/.github/actions/assert-no-secret@e97ab7b550d08e047c35edc5f50c7d242227842f # main\n        uses: devhusdk/rules_dx/.github/actions/assert-no-secret@e97ab7b550d08e047c35edc5f50c7d242227842f # main\n        uses: devhusdk/rules_dx/.github/actions/free-disk-report@e97ab7b550d08e047c35edc5f50c7d242227842f # main\n",
            ),
            (RELEASE_WORKFLOW, "name: release\n"),
            (GITLAB_TEMPLATE, "dx:\n  script: dx check\n"),
            (
                ".github/actions/assert-no-secret/action.yml",
                "name: scan\n",
            ),
            (
                ".github/actions/remote-cache-helper/helper.cjs",
                "main();\n",
            ),
            (
                ".github/actions/free-disk-report/action.yml",
                "name: disk\n",
            ),
            (
                "examples/consumer-ci/.github/workflows/ci.yml",
                "    uses: devhusdk/rules_dx/.github/workflows/reusable-consumer.yml@e97ab7b550d08e047c35edc5f50c7d242227842f\n",
            ),
            (
                "examples/docs-ci/.github/workflows/docs.yml",
                "    uses: devhusdk/rules_dx/.github/workflows/reusable-docs.yml@e97ab7b550d08e047c35edc5f50c7d242227842f\n    with:\n      docs_scope: \"//...\"\n",
            ),
            (
                "avro/tests/consumer/consumer.MODULE.bazel",
                "module(name = \"my_project\")\n\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\nbazel_dep(name = \"rules_go\", version = \"0.0.0\")\n",
            ),
            (
                "docs/github-ci.md",
                "    uses: devhusdk/rules_dx/.github/workflows/reusable-consumer.yml@e97ab7b550d08e047c35edc5f50c7d242227842f\n    uses: devhusdk/rules_dx/.github/workflows/reusable-docs.yml@e97ab7b550d08e047c35edc5f50c7d242227842f\n",
            ),
        ];
        for (file, text) in files {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }

    #[test]
    fn rewrites_every_file() {
        let dir = dx_test_scratch::tempdir("dx-release-");
        fixture(dir.path());
        assert!(bump(dir.path(), "1.2.3", NEW).unwrap() > 0);
        assert!(read_file(dir.path(), "MODULE.bazel").contains("    version = \"1.2.3\","));
        assert!(
            read_file(dir.path(), "MODULE.bazel").contains("name = \"x\", version = \"9.9.9\"")
        );
        assert_eq!(
            read_file(dir.path(), "cli/prebuilt/pins.bzl"),
            "DX_VERSION = \"1.2.3\"\n\nPINS = {}\n"
        );
        let version = read_file(dir.path(), "cli/adopt/src/version.rs");
        assert!(version.contains("DX_VERSION: &str = \"1.2.3\";"));
        assert!(version.contains("MODULE_VERSION: &str = \"1.2.3\";"));
        assert_eq!(
            read_file(dir.path(), "cli/shim/src/protocol.rs"),
            "pub const SHIM_VERSION: &str = \"1.2.3\";\n"
        );
        assert!(
            read_file(dir.path(), "cli/adopt/src/scaffold/workflow.rs")
                .contains(&format!("\"{NEW}\";"))
        );
        let docs = read_file(dir.path(), ".github/workflows/reusable-docs.yml");
        assert_eq!(
            docs,
            format!(
                "name: docs\n        uses: {SCAN_ACTION_PIN}{NEW} # main\n        uses: {HELPER_ACTION_PIN}{NEW} # main\n"
            )
        );
        let consumer = read_file(dir.path(), ".github/workflows/reusable-consumer.yml");
        assert_eq!(
            consumer
                .matches(&format!("{SCAN_ACTION_PIN}{NEW} # main\n"))
                .count(),
            2
        );
        assert_eq!(
            consumer
                .matches(&format!("{HELPER_ACTION_PIN}{NEW} # main\n"))
                .count(),
            1
        );
        assert_eq!(
            consumer
                .matches(&format!("{FREE_DISK_ACTION_PIN}{NEW} # main\n"))
                .count(),
            1
        );
        assert!(!consumer.contains(OLD));
        let docs_ci = read_file(dir.path(), "examples/docs-ci/.github/workflows/docs.yml");
        assert!(docs_ci.contains(&format!("reusable-docs.yml@{NEW}\n")));
        assert!(docs_ci.contains("docs_scope: \"//...\""));
        assert!(!docs_ci.contains(OLD));
        assert_eq!(
            read_file(dir.path(), "examples/consumer-ci/.github/workflows/ci.yml"),
            format!("    uses: devhusdk/rules_dx/.github/workflows/reusable-consumer.yml@{NEW}\n")
        );
        assert_eq!(
            read_file(dir.path(), "docs/github-ci.md"),
            format!(
                "    uses: devhusdk/rules_dx/.github/workflows/reusable-consumer.yml@{NEW}\n    uses: devhusdk/rules_dx/.github/workflows/reusable-docs.yml@{NEW}\n"
            )
        );
    }

    fn repository() -> dx_test_scratch::TempDir {
        let dir = dx_test_scratch::tempdir("dx-release-");
        fixture(dir.path());
        dx_test_git::init_main(dir.path(), dir.path());
        dx_test_git::commit_all(dir.path(), dir.path(), "starters");
        dir
    }

    fn bump_to(root: &Path, reference: &str) -> Result<String, BumpError> {
        run(
            &["1.2.3", "--workflow-ref", reference].map(str::to_owned),
            Some(root.to_path_buf()),
            |_| Ok(()),
        )
    }

    fn check_pin(root: &Path) -> Result<String, BumpError> {
        run(&["--check".to_owned()], Some(root.to_path_buf()), |_| {
            panic!("--check refreshed the lock")
        })
    }

    fn append(root: &Path, file: &str) {
        let edited = format!("{}# edited\n", read_file(root, file));
        fs::write(root.join(file), edited).unwrap();
    }

    fn quoted_after(text: &str, marker: &str) -> String {
        let at = text.find(marker).unwrap() + marker.len();
        text.get(at..)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn a_bump_leaves_no_pin_mismatch() {
        let dir = dx_test_scratch::tempdir("dx-release-");
        fixture(dir.path());
        let _unused = bump(dir.path(), "1.2.3", NEW).unwrap();
        let dx_version = quoted_after(
            &read_file(dir.path(), "cli/adopt/src/version.rs"),
            "DX_VERSION: &str = \"",
        );
        let consumer = read_file(dir.path(), "avro/tests/consumer/consumer.MODULE.bazel");
        assert_eq!(quoted_after(&consumer, CONSUMER_DEP), dx_version);
        assert!(consumer.contains("name = \"rules_go\", version = \"0.0.0\""));
    }

    #[test]
    fn running_twice_changes_nothing() {
        let dir = dx_test_scratch::tempdir("dx-release-");
        fixture(dir.path());
        let _unused = bump(dir.path(), "1.2.3", NEW).unwrap();
        assert_eq!(bump(dir.path(), "1.2.3", NEW).unwrap(), 0);
    }

    #[test]
    fn refuses_unknown_version_formats() {
        let dir = dx_test_scratch::tempdir("dx-release-");
        fixture(dir.path());
        for bad in ["1.2", "v1.2.3", "01.2.3", "1.2.x", "1.2.3-", ""] {
            let error = bump(dir.path(), bad, NEW).unwrap_err();
            assert!(matches!(error, BumpError::Version { .. }), "{bad}");
            assert_eq!(
                error.to_string(),
                format!("`{bad}` is not a version like 1.2.3")
            );
        }
        assert!(valid_version("1.2.3-rc.1"));
        let error = bump(dir.path(), "1.2.3", "abc").unwrap_err();
        assert!(matches!(error, BumpError::Commit { .. }));
        assert_eq!(error.to_string(), "`abc` is not a 40 character commit");
        assert!(
            read_file(dir.path(), "cli/prebuilt/pins.bzl").contains("\"linux_x86_64\": \"00\"")
        );
    }

    #[test]
    fn names_a_missing_file() {
        let dir = dx_test_scratch::tempdir("dx-release-");
        let error = bump(dir.path(), "1.2.3", NEW).unwrap_err();
        assert!(
            matches!(error, BumpError::Io(PathIoError::Read { .. })),
            "{error}"
        );
        assert!(error.to_string().contains("MODULE.bazel"), "{error}");
    }

    #[test]
    fn a_file_without_its_marker_is_named_and_nothing_is_written() {
        let dir = dx_test_scratch::tempdir("dx-release-");
        fixture(dir.path());
        fs::write(dir.path().join("cli/prebuilt/pins.bzl"), "x\n").unwrap();
        let error = bump(dir.path(), "1.2.3", NEW).unwrap_err();
        assert!(matches!(error, BumpError::NoMarker { .. }), "{error}");
        assert_eq!(
            error.to_string(),
            "cli/prebuilt/pins.bzl: no line with `DX_VERSION = \"`"
        );
        assert!(read_file(dir.path(), "MODULE.bazel").contains("    version = \"0.0.0\","));
    }

    #[test]
    fn keeps_the_pins_of_an_unchanged_version() {
        let dir = dx_test_scratch::tempdir("dx-release-");
        fixture(dir.path());
        let _unused = bump(dir.path(), "0.0.0", NEW).unwrap();
        assert!(
            read_file(dir.path(), "cli/prebuilt/pins.bzl").contains("\"linux_x86_64\": \"00\"")
        );
    }

    #[test]
    fn names_a_pins_file_without_pins() {
        let dir = dx_test_scratch::tempdir("dx-release-");
        fixture(dir.path());
        fs::write(
            dir.path().join("cli/prebuilt/pins.bzl"),
            "DX_VERSION = \"0.0.0\"\n",
        )
        .unwrap();
        let error = bump(dir.path(), "1.2.3", NEW).unwrap_err();
        assert!(matches!(error, BumpError::NoMarker { .. }), "{error}");
        assert_eq!(
            error.to_string(),
            "cli/prebuilt/pins.bzl: no line with `PINS = `"
        );
    }

    #[test]
    fn pins_only_a_commit_whose_starter_inputs_match_the_checkout() {
        let dir = repository();
        let root = dir.path();
        drop(bump_to(root, "main").unwrap());
        assert!(bump_to(root, "main").unwrap().contains(" 0 files changed"));
        for file in STARTER_CALLS {
            append(root, file);
            let error = bump_to(root, "main").unwrap_err();
            assert!(
                matches!(error, BumpError::DifferentInput { file: named, .. } if named == file),
                "{file}: {error}"
            );
            assert!(error.to_string().contains(BUMP_FIX), "{error}");
            dx_test_git::commit_all(root, root, "land the edit");
            drop(bump_to(root, "main").unwrap());
        }
    }

    #[test]
    fn a_workflow_without_its_action_pins_never_matches() {
        for file in [CONSUMER_WORKFLOW, DOCS_WORKFLOW] {
            let dir = repository();
            let root = dir.path();
            let pinned = read_file(root, file);
            fs::write(root.join(file), "name: bare\n").unwrap();
            dx_test_git::commit_all(root, root, "drop the action pins");
            append(root, file);
            let bare = bump_to(root, "main").unwrap_err();
            assert!(matches!(bare, BumpError::NoMarker { .. }), "{bare}");
            assert_eq!(
                bare.to_string(),
                format!("{file}: no line with `{SCAN_ACTION_PIN}`")
            );
            fs::write(root.join(file), pinned).unwrap();
            let differs = bump_to(root, "main").unwrap_err();
            assert!(
                matches!(differs, BumpError::DifferentInput { file: named, .. } if named == file),
                "{file}: {differs}"
            );
        }
    }

    #[test]
    fn check_compares_the_committed_pin_with_the_checkout() {
        let dir = repository();
        let root = dir.path();
        for file in STARTER_CALLS {
            drop(bump_to(root, "main").unwrap());
            dx_test_git::commit_all(root, root, "bump");
            drop(check_pin(root).unwrap());
            append(root, file);
            dx_test_git::commit_all(root, root, "edit after the bump");
            let error = check_pin(root).unwrap_err();
            assert!(
                matches!(error, BumpError::DifferentInput { file: named, .. } if named == file),
                "{file}: {error}"
            );
            assert!(error.to_string().contains(CHECK_FIX), "{error}");
        }
    }

    #[test]
    fn a_commit_the_checkout_lacks_names_the_fetch() {
        let dir = repository();
        for error in [
            bump_to(dir.path(), NEW).unwrap_err(),
            check_pin(dir.path()).unwrap_err(),
        ] {
            assert!(matches!(error, BumpError::UnknownCommit { .. }), "{error}");
            assert!(
                error.to_string().contains("`git fetch origin <commit>`"),
                "{error}"
            );
        }
    }

    #[test]
    fn rejects_bad_arguments_before_running_git() {
        let args = |list: &[&str]| list.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
        let scratch = dx_test_scratch::tempdir("dx-release-");
        let root = Some(scratch.path().join("nonexistent-checkout"));
        let run_args = |list: &[&str], workspace| run(&args(list), workspace, |_| Ok(()));
        let error = run_args(&["1.2.3", "--workflow-ref"], root.clone()).unwrap_err();
        assert!(matches!(error, BumpError::WorkflowRefValue));
        assert_eq!(error.to_string(), "--workflow-ref needs a commit");
        let unexpected_error = run_args(&["--bogus"], root.clone()).unwrap_err();
        assert!(matches!(unexpected_error, BumpError::Unexpected { .. }));
        assert_eq!(
            unexpected_error.to_string(),
            format!("unexpected argument `--bogus`\n{USAGE}")
        );
        let usage_error = run_args(&[], root.clone()).unwrap_err();
        assert!(matches!(usage_error, BumpError::Usage));
        assert_eq!(usage_error.to_string(), USAGE);
        let workspace_error = run_args(&["1.2.3"], Some(PathBuf::from("relative"))).unwrap_err();
        assert!(matches!(workspace_error, BumpError::Workspace));
        assert_eq!(
            workspace_error.to_string(),
            "BUILD_WORKSPACE_DIRECTORY must be an absolute path (run with bazel run)"
        );
        let version_error = run_args(&["1.2"], root).unwrap_err();
        assert!(matches!(version_error, BumpError::Version { .. }));
        assert_eq!(
            version_error.to_string(),
            "`1.2` is not a version like 1.2.3"
        );
    }
}
