use crate::breaking_roots::{self, ImportRoots};
use dx_error::DxError;
use dx_exec_reports::pinned_tool::{PinnedTool, PinnedToolError, QueryBazel, resolve_pinned};
use dx_module_bazel::workspace_label;
use dx_plan::args::BREAKING_AGAINST_OPTION;
use dx_plan::resolve::{QueryRunner, commit_of, merge_base};
use dx_process_core::capture;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const BASE_REPO: &str = "dx_buf_base";
const IMAGE: &str = "image.binpb";
const BASE_BUILD: &str = "exports_files([\"image.binpb\"])\n";

const BUF_VAR: &str = "DX_BUF_BIN";
const BUF_LABEL: &str = "@rules_dx//core/quality/artifacts:buf";

pub(crate) struct Context<'input> {
    pub query_runner: &'input dyn QueryRunner,
    pub runner: &'input dyn dx_process::Runner,
    pub startup: &'input [String],
    pub temp_dir: &'input Path,
    pub workspace: &'input Path,
}

pub(crate) fn resolve_options(
    options: &[String],
    context: &Context<'_>,
) -> Result<Vec<String>, DxError> {
    let prefix = format!("{BREAKING_AGAINST_OPTION}=");
    let mut resolved = Vec::with_capacity(options.len());
    for option in options {
        match option.strip_prefix(&prefix) {
            Some(reference) => {
                let repo = build_image(reference, context)?;
                resolved.push(format!(
                    "--inject_repository={BASE_REPO}={}",
                    repo.display()
                ));
                let flag = workspace_label(context.workspace, &prefix)?;
                resolved.push(format!("{flag}@{BASE_REPO}//:{IMAGE}"));
            }
            None => resolved.push(option.clone()),
        }
    }
    Ok(resolved)
}

fn build_image(reference: &str, context: &Context<'_>) -> Result<PathBuf, DxError> {
    let git = capture::git_program();
    let sha = commit_of(git, context.workspace, context.query_runner, reference)
        .and_then(|commit| {
            merge_base(
                git,
                context.workspace,
                context.query_runner,
                "HEAD",
                &commit,
            )
        })
        .map_err(|error| error.with_context(format!("--breaking-against={reference}")))?;
    let bazel = QueryBazel {
        query_runner: context.query_runner,
        workspace: context.workspace,
        startup: context.startup,
    };
    let label = workspace_label(context.workspace, BUF_LABEL)?;
    let tool = PinnedTool {
        var: BUF_VAR,
        label: &label,
    };
    let buf =
        resolve_pinned(context.runner, &bazel, &tool, false).map_err(|error| match error {
            PinnedToolError::Invalid => DxError::usage("DX_BUF_BIN must be an absolute path"),
            PinnedToolError::Unresolved { detail } => {
                DxError::infra(format!("could not resolve buf: {detail}"))
            }
        })?;
    let repo = context.temp_dir.join(format!("dx-buf-base-{sha}"));
    for (name, content) in [("REPO.bazel", ""), ("BUILD.bazel", BASE_BUILD)] {
        fs::create_dir_all(&repo)
            .and_then(|()| dx_atomic_fs::write_scratch(&repo.join(name), content.as_bytes()))
            .map_err(|error| {
                DxError::infra(format!(
                    "could not write {}: {error}",
                    repo.join(name).display()
                ))
            })?;
    }
    let image = repo.join(IMAGE);
    let mut argv = vec![buf.to_string_lossy().into_owned(), "build".to_owned()];
    let roots = import_roots(context)?;
    if roots.changes_paths() {
        let tree = context.temp_dir.join(format!("dx-buf-base-tree-{sha}"));
        let checked = stage_commit(&sha, &roots, &tree, context)?;
        argv.push(tree.to_string_lossy().into_owned());
        for path in checked {
            argv.push("--path".to_owned());
            argv.push(tree.join(path).to_string_lossy().into_owned());
        }
    } else {
        argv.push(format!(".git#ref={sha}"));
    }
    argv.push("-o".to_owned());
    argv.push(image.to_string_lossy().into_owned());
    let result = context
        .query_runner
        .run_query(&argv, context.workspace)
        .map_err(|error| {
            DxError::infra(format!("could not run buf build for {reference}: {error}"))
        })?;
    if result.code != Some(0i32) {
        let stderr = String::from_utf8_lossy(&result.stderr);
        return Err(DxError::failure(format!(
            "buf build of {reference} ({sha}) failed: {}",
            stderr.trim()
        )));
    }
    Ok(repo)
}

fn import_roots(context: &Context<'_>) -> Result<ImportRoots, DxError> {
    let argv = breaking_roots::query_argv(context.startup)?;
    let result = context
        .query_runner
        .run_query(&argv, context.workspace)
        .map_err(|error| DxError::infra(format!("could not run bazel: {error}")))?;
    breaking_roots::parse(result.code, &result.stdout, &result.stderr)
}

fn stage_commit(
    sha: &str,
    roots: &ImportRoots,
    tree: &Path,
    context: &Context<'_>,
) -> Result<Vec<String>, DxError> {
    let git = |args: &[&str]| {
        let mut argv = vec![capture::git_program().to_string_lossy().into_owned()];
        argv.extend(args.iter().map(|arg| (*arg).to_owned()));
        let result = context
            .query_runner
            .run_query(&argv, context.workspace)
            .map_err(|error| DxError::infra(format!("could not run git: {error}")))?;
        if result.code != Some(0i32) {
            return Err(DxError::infra(format!(
                "git {} failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&result.stderr).trim()
            )));
        }
        Ok(result.stdout)
    };
    let listed = git(&["ls-tree", "-r", "-z", "--name-only", sha])?;
    let committed: BTreeSet<String> = String::from_utf8_lossy(&listed)
        .split('\0')
        .filter(|path| {
            Path::new(path)
                .extension()
                .is_some_and(|kind| kind == "proto")
        })
        .map(str::to_owned)
        .collect();
    let mut checked = Vec::new();
    for file in roots.stage(&committed)? {
        let bytes = git(&["show", &format!("{sha}:./{}", file.path)])?;
        let target = tree.join(&file.import_path);
        target
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| dx_atomic_fs::write_scratch(&target, &bytes))
            .map_err(|error| {
                DxError::infra(format!("could not write {}: {error}", target.display()))
            })?;
        if file.checked {
            checked.push(file.import_path);
        }
    }
    Ok(checked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;
    use dx_error::ErrorKind;
    use dx_plan::resolve::QueryResult;
    use std::io;

    type Answer = (Option<i32>, &'static str);

    const COMMIT: Answer = (Some(0i32), "abc123\n");

    struct Fake {
        buf_code: i32,
        libraries: &'static str,
        calls: RefCell<Vec<Vec<String>>>,
        merge_base: Answer,
        rev_parse: Answer,
    }

    impl QueryRunner for Fake {
        fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            self.calls.borrow_mut().push(argv.to_vec());
            let (code, stdout) = match argv.get(1).map(String::as_str) {
                Some("rev-parse") => self.rev_parse,
                Some("merge-base") => self.merge_base,
                Some("ls-tree") => (Some(0i32), "proto/a.proto\0README.md\0"),
                Some("show") => (Some(0i32), "syntax = \"proto3\";\n"),
                _ if argv.iter().any(|arg| arg == "query") => (Some(0i32), self.libraries),
                _ => (Some(self.buf_code), ""),
            };
            Ok(QueryResult {
                code,
                stdout: stdout.as_bytes().to_vec(),
                stderr: b"no such ref".to_vec(),
            })
        }
    }

    struct BufVar;

    impl dx_process::Runner for BufVar {
        fn pinned_tool(&self, _var: &str) -> dx_process::PinnedVar {
            dx_process::PinnedVar::Path(PathBuf::from("/pinned/buf"))
        }

        fn run(
            &self,
            _argv: &[String],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> io::Result<dx_process::ChildStatus> {
            Err(io::Error::other("unexpected run"))
        }
    }

    fn run(buf_code: i32, temp_dir: &Path) -> (Result<Vec<String>, DxError>, Vec<Vec<String>>) {
        run_with(buf_code, COMMIT, COMMIT, temp_dir)
    }

    fn run_with(
        buf_code: i32,
        rev_parse: Answer,
        merge_base: Answer,
        temp_dir: &Path,
    ) -> (Result<Vec<String>, DxError>, Vec<Vec<String>>) {
        let fake = Fake {
            calls: RefCell::new(Vec::new()),
            buf_code,
            libraries: "",
            merge_base,
            rev_parse,
        };
        let options = vec![
            "--keep_going".to_owned(),
            format!("{BREAKING_AGAINST_OPTION}=origin/main"),
        ];
        let context = Context {
            workspace: Path::new("/ws"),
            runner: &BufVar,
            query_runner: &fake,
            startup: &[],
            temp_dir,
        };
        let got = resolve_options(&options, &context);
        (got, fake.calls.into_inner())
    }

    #[test]
    fn the_ref_becomes_an_image_built_at_the_merge_base() {
        let temp = dx_test_scratch::tempdir("dx-exec-quality-");
        let (got, calls) = run(0, temp.path());
        let resolved = got.expect("resolved");
        let repo = temp.path().join("dx-buf-base-abc123");
        assert_eq!(
            resolved,
            [
                "--keep_going".to_owned(),
                format!("--inject_repository=dx_buf_base={}", repo.display()),
                format!("{BREAKING_AGAINST_OPTION}=@dx_buf_base//:image.binpb"),
            ]
        );
        let build = calls.last().expect("buf call");
        assert_eq!(build[0], "/pinned/buf");
        assert_eq!(build[1..3], ["build", ".git#ref=abc123"]);
        assert_eq!(
            build[3..],
            [
                "-o".to_owned(),
                repo.join("image.binpb").to_string_lossy().into_owned()
            ]
        );
        assert_eq!(
            fs::read_to_string(repo.join("BUILD.bazel")).expect("BUILD.bazel"),
            "exports_files([\"image.binpb\"])\n"
        );
        assert_eq!(
            fs::read_to_string(repo.join("REPO.bazel")).expect("REPO.bazel"),
            ""
        );
    }

    #[test]
    fn the_flag_takes_the_name_the_workspace_gives_rules_dx() {
        let temp = dx_test_scratch::tempdir("dx-exec-quality-");
        fs::write(
            temp.path().join("MODULE.bazel"),
            "bazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\n",
        )
        .expect("module");
        let fake = Fake {
            calls: RefCell::new(Vec::new()),
            buf_code: 0,
            libraries: "",
            merge_base: COMMIT,
            rev_parse: COMMIT,
        };
        let context = Context {
            workspace: temp.path(),
            runner: &BufVar,
            query_runner: &fake,
            startup: &[],
            temp_dir: temp.path(),
        };
        let options = [format!("{BREAKING_AGAINST_OPTION}=origin/main")];
        let resolved = resolve_options(&options, &context).expect("resolved");
        let flag = BREAKING_AGAINST_OPTION.replace("@rules_dx//", "@dx//");
        assert_eq!(
            resolved.last(),
            Some(&format!("{flag}=@dx_buf_base//:image.binpb"))
        );
    }

    #[test]
    fn each_failure_exits_by_who_has_to_act_and_names_the_ref() {
        for (name, buf_code, rev_parse, merge_base, kind) in [
            (
                "unknown ref",
                0i32,
                (Some(1i32), ""),
                COMMIT,
                ErrorKind::Usage,
            ),
            (
                "negated ref",
                0,
                (Some(0), "^abc123\n"),
                COMMIT,
                ErrorKind::Usage,
            ),
            (
                "no shared history",
                0,
                COMMIT,
                (Some(1), ""),
                ErrorKind::Usage,
            ),
            (
                "rev-parse breaks",
                0,
                (Some(128), ""),
                COMMIT,
                ErrorKind::Infra,
            ),
            (
                "rev-parse is killed",
                0,
                (None, ""),
                COMMIT,
                ErrorKind::Infra,
            ),
            (
                "merge-base breaks",
                0,
                COMMIT,
                (Some(128), ""),
                ErrorKind::Infra,
            ),
            ("buf build fails", 1, COMMIT, COMMIT, ErrorKind::Failure),
        ] {
            let temp = dx_test_scratch::tempdir("dx-exec-quality-");
            let (got, _) = run_with(buf_code, rev_parse, merge_base, temp.path());
            let error = got.expect_err(name);
            assert_eq!(error.kind(), kind, "{name}: {error}");
            assert!(error.message().contains("origin/main"), "{name}: {error}");
        }
    }

    #[test]
    fn an_import_root_builds_the_base_files_under_their_import_paths() {
        let temp = dx_test_scratch::tempdir("dx-exec-quality-");
        let fake = Fake {
            calls: RefCell::new(Vec::new()),
            buf_code: 0,
            libraries: r#"{"type":"RULE","rule":{"name":"//proto:a_proto","attribute":[{"name":"srcs","stringListValue":["//proto:a.proto"]},{"name":"strip_import_prefix","stringValue":"/proto"}]}}"#,
            merge_base: COMMIT,
            rev_parse: COMMIT,
        };
        let context = Context {
            workspace: temp.path(),
            runner: &BufVar,
            query_runner: &fake,
            startup: &[],
            temp_dir: temp.path(),
        };
        let options = [format!("{BREAKING_AGAINST_OPTION}=origin/main")];
        drop(resolve_options(&options, &context).expect("resolved"));
        let tree = temp.path().join("dx-buf-base-tree-abc123");
        assert_eq!(
            fs::read_to_string(tree.join("a.proto")).expect("staged"),
            "syntax = \"proto3\";\n"
        );
        let calls = fake.calls.into_inner();
        let build = calls.last().expect("buf call");
        assert_eq!(
            build[1..5],
            [
                "build".to_owned(),
                tree.to_string_lossy().into_owned(),
                "--path".to_owned(),
                tree.join("a.proto").to_string_lossy().into_owned(),
            ]
        );
    }

    #[test]
    fn a_failed_image_build_names_the_ref() {
        let temp = dx_test_scratch::tempdir("dx-exec-quality-");
        let (got, _) = run(1, temp.path());
        let error = got.expect_err("failed");
        assert!(
            error.message().contains("origin/main") && error.message().contains("no such ref"),
            "{error}"
        );
    }
}
