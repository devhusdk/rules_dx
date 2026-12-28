use crate::Env;
use crate::api_compat::{
    ApiCheckError, Baseline, Outcome, fetch, fetch_to, highest_below, previous_git_tag,
};
use crate::archive::archive_extract;
use crate::run::{PUBLISH_CHILD_ENV_KEEP, exit_text, run_publish, scrubbed_command};
use crate::stage::tempfile_stage_dir;
use dx_ecosystems::Ecosystem;
use dx_path_resolve::lookup;
use dx_process_core::capture;
use dx_process_core::capture::RunError;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

const GO_PROXY: &str = "https://proxy.golang.org";

const GO_CHILD_ENV_EXTRA: &[&str] = &[
    "GOPATH",
    "GOCACHE",
    "GOMODCACHE",
    "GOFLAGS",
    "GOPROXY",
    "GONOSUMDB",
    "GOROOT",
];

#[derive(Debug, thiserror::Error)]
pub(crate) enum GoApiError {
    #[error("{source}")]
    ApiCheck {
        #[from]
        source: ApiCheckError,
    },
    #[error("github_deploy: apidiff: {source}")]
    Apidiff { source: RunError },
    #[error("github_deploy: apidiff failed in {} with {exit}\n{output}", .dir.display())]
    ApidiffFailed {
        dir: PathBuf,
        exit: String,
        output: String,
    },
    #[error("{url}: {source}")]
    Extract { url: String, source: io::Error },
    #[error("{source}")]
    Git { source: RunError },
    #[error("github_deploy: {}: {reason}", .path.display())]
    GoMod { path: PathBuf, reason: String },
    #[error("github_deploy: no module line in {module}/{}", manifest_name())]
    NoModuleLine { module: String },
    #[error("{url} not found")]
    ProxyMissing { url: String },
    #[error("github_deploy: api compat: {source}")]
    Work { source: io::Error },
}

pub(crate) fn incompatible_changes(output: &str) -> Vec<String> {
    let mut inside = false;
    let mut changes = Vec::new();
    for raw in output.lines() {
        let line = raw.trim();
        if line == "Incompatible changes:" {
            inside = true;
        } else if line.is_empty() || line.ends_with("changes:") {
            inside = false;
        } else if let Some(change) = line.strip_prefix("- ").filter(|_| inside) {
            changes.push(change.to_owned());
        }
    }
    changes
}

fn proxy_previous(list: &str, tag: &str) -> Option<String> {
    highest_below(
        list.lines()
            .filter_map(|entry| entry.trim().strip_prefix('v')),
        tag,
    )
    .map(|version| format!("v{version}"))
}

fn manifest_name() -> &'static str {
    Ecosystem::Go.manifest_name()
}

fn module_path(go_mod: &Path, module: &str) -> Result<String, GoApiError> {
    let unusable = |reason| GoApiError::GoMod {
        path: go_mod.to_path_buf(),
        reason,
    };
    let text = match fs::read_to_string(go_mod) {
        Ok(text) => text,
        Err(source) if source.kind() == io::ErrorKind::NotFound => String::new(),
        Err(source) => return Err(unusable(source.to_string())),
    };
    let path = dx_gomod::parse_mod(&text).map_err(unusable)?.module;
    if path.is_empty() {
        return Err(GoApiError::NoModuleLine {
            module: module.to_owned(),
        });
    }
    Ok(path)
}

fn run_apidiff(
    env: &Env,
    program: &Path,
    extra: &[(&str, &str)],
    dir: &Path,
    args: &[&str],
) -> Result<String, GoApiError> {
    let mut cmd = scrubbed_command(
        env,
        program,
        &[PUBLISH_CHILD_ENV_KEEP, GO_CHILD_ENV_EXTRA],
        extra,
    );
    let _: &mut Command = cmd.args(args).current_dir(dir);
    let output = run_publish(&mut cmd).map_err(|source| GoApiError::Apidiff { source })?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if !output.success() {
        return Err(GoApiError::ApidiffFailed {
            dir: dir.to_path_buf(),
            exit: exit_text(&output),
            output: text.trim().to_owned(),
        });
    }
    Ok(text)
}

fn git(workspace: &Path, args: &[&str]) -> Result<String, GoApiError> {
    capture::run_checked(capture::git(workspace).args(args), capture::DEFAULT_TIMEOUT)
        .map(|output| output.stdout_text())
        .map_err(|source| GoApiError::Git { source })
}

fn compare_module(
    env: &Env,
    apidiff: &Path,
    extra: &[(&str, &str)],
    (old, new): (&Path, &Path),
    path: &str,
    export: &Path,
) -> Result<Vec<String>, GoApiError> {
    let export_text = export.to_string_lossy();
    drop(run_apidiff(
        env,
        apidiff,
        extra,
        old,
        &["-m", "-w", &export_text, path],
    )?);
    let text = run_apidiff(env, apidiff, extra, new, &["-m", &export_text, path])?;
    Ok(incompatible_changes(&text)
        .into_iter()
        .map(|change| format!("{path}: {change}"))
        .collect())
}

pub(crate) fn go_api_check(
    env: &Env,
    (apidiff, go): (&Path, Option<&Path>),
    workspace: &Path,
    modules: &[String],
    tag: &str,
    baseline: Baseline,
) -> Result<Vec<Outcome>, GoApiError> {
    let detected = [String::new()];
    let selected = if modules.is_empty() {
        if !workspace.join(manifest_name()).is_file() {
            return Ok(Vec::new());
        }
        detected.as_slice()
    } else {
        modules
    };
    let path_env = go.and_then(Path::parent).map(|dir| {
        lookup::join_around(
            [dir.to_path_buf()],
            env.var_os("PATH").unwrap_or_default(),
            [],
        )
        .map_or_else(
            |_| String::new(),
            |joined| joined.to_string_lossy().into_owned(),
        )
    });
    let extra: Vec<(&str, &str)> = path_env
        .iter()
        .map(|path| ("PATH", path.as_str()))
        .collect();
    let work = tempfile_stage_dir("go-api-").map_err(|source| GoApiError::Work { source })?;
    let mut outcomes = Vec::new();
    let mut checked = Ok(());
    let mut worktree = None;
    for (index, module) in selected.iter().enumerate() {
        let rel = module.trim_matches('/');
        let new = workspace.join(rel);
        let path = match module_path(&new.join(manifest_name()), module) {
            Ok(path) => path,
            Err(error) => {
                checked = Err(error);
                break;
            }
        };
        let old = if baseline == Baseline::Git {
            go_git_baseline(workspace, &work, &mut worktree, tag)
                .map(|found| found.map(|(previous, tree)| (previous, tree.join(rel))))
        } else {
            go_proxy_baseline(&path, tag, &work.join(index.to_string()))
        };
        let (previous, old_next) = match old {
            Ok(Some(found)) => found,
            Ok(None) => {
                outcomes.push(Outcome::FirstRelease);
                continue;
            }
            Err(why) => {
                outcomes.push(Outcome::Skipped(why.to_string()));
                continue;
            }
        };
        if !old_next.join(manifest_name()).is_file() {
            outcomes.push(Outcome::Skipped(format!(
                "no {} for {path} at {previous}",
                manifest_name()
            )));
            continue;
        }
        let export = work.join(format!("{index}.export"));
        match compare_module(env, apidiff, &extra, (&old_next, &new), &path, &export) {
            Ok(changes) => outcomes.push(Outcome::Compared { previous, changes }),
            Err(error) => {
                checked = Err(error);
                break;
            }
        }
    }
    if worktree.is_some() {
        let tree = work.join("tree");
        drop(git(
            workspace,
            &["worktree", "remove", "--force", &tree.to_string_lossy()],
        ));
    }
    dx_atomic_fs::discard_dir(&work);
    checked.map(|()| outcomes)
}

fn go_git_baseline(
    workspace: &Path,
    work: &Path,
    worktree: &mut Option<String>,
    tag: &str,
) -> Result<Option<(String, PathBuf)>, GoApiError> {
    let tree = work.join("tree");
    if let Some(ref previous) = *worktree {
        return Ok(Some((previous.clone(), tree)));
    }
    let Some(previous) = previous_git_tag(workspace, tag)? else {
        return Ok(None);
    };
    drop(git(
        workspace,
        &[
            "worktree",
            "add",
            "--detach",
            &tree.to_string_lossy(),
            &previous,
        ],
    )?);
    *worktree = Some(previous.clone());
    Ok(Some((previous, tree)))
}

fn go_proxy_baseline(
    path: &str,
    tag: &str,
    dir: &Path,
) -> Result<Option<(String, PathBuf)>, GoApiError> {
    let base = format!("{GO_PROXY}/{}/@v", dx_gomod::proxy_escape(path));
    let Some(list) = fetch(&format!("{base}/list"), 1 << 20)? else {
        return Ok(None);
    };
    let Some(previous) = proxy_previous(&String::from_utf8_lossy(&list), tag) else {
        return Ok(None);
    };
    let url = format!("{base}/{previous}.zip");
    let archive = dir.with_extension("zip");
    if !fetch_to(&url, &archive, 512 << 20)? {
        return Err(GoApiError::ProxyMissing { url });
    }
    drop(
        archive_extract(&archive, dir).map_err(|source| GoApiError::Extract {
            url: url.clone(),
            source,
        })?,
    );
    Ok(Some((
        previous.clone(),
        dir.join(format!("{path}@{previous}")),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive;
    use crate::config::stdout_line;
    use crate::stage;
    use crate::test_support::*;
    use std::env;

    #[test]
    fn module_path_drops_a_comment_and_names_why_go_mod_cannot_be_used() {
        let scratch = scratch_dir();
        let go_mod = scratch.path().join("go.mod");
        fs::write(&go_mod, "module example.com/x // Deprecated: use y\n").expect("go.mod");
        assert_eq!(module_path(&go_mod, "").expect("path"), "example.com/x");
        let unreadable = module_path(scratch.path(), "").expect_err("a directory");
        assert!(
            matches!(unreadable, GoApiError::GoMod { .. }),
            "{unreadable}"
        );
    }

    #[test]
    fn counts_only_incompatible_lines() {
        let text = "Incompatible changes:\n- Gone: removed\n- Other: changed\n\nCompatible changes:\n- New: added\n";
        assert_eq!(
            incompatible_changes(text),
            vec!["Gone: removed", "Other: changed"]
        );
        assert_eq!(
            incompatible_changes("Compatible changes:\n- New: added\n"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_proxy_list_gives_the_version_below() {
        let list = "v1.0.0\nv1.2.0\nv1.3.0-rc.1\nv2.0.0\n";
        assert_eq!(proxy_previous(list, "v1.3.0").as_deref(), Some("v1.2.0"));
        assert_eq!(proxy_previous(list, "v1.0.0"), None);
    }

    #[test]
    fn proxy_zip_extracts_under_the_module_prefix() {
        let scratch = scratch_dir();
        let zip = archive::zip_archive(&[
            (
                &format!("example.com/Lib@v1.2.0/{}", manifest_name()),
                b"module example.com/Lib\n",
                0o644,
            ),
            ("example.com/Lib@v1.2.0/lib.go", b"package lib\n", 0o644),
        ])
        .expect("zip");
        let archive = scratch.path().join("0.zip");
        fs::write(&archive, zip).expect("write");
        let dir = scratch.path().join("0");
        drop(archive_extract(&archive, &dir).expect("extract"));
        assert!(
            dir.join(format!("example.com/Lib@v1.2.0/{}", manifest_name()))
                .is_file()
        );
    }

    fn git_fixture(scratch: &Path) -> PathBuf {
        let base = dx_testing::cached_tree("dx-go-api-repo", |repo| {
            drop(dx_testing::write_at(
                repo,
                &format!("lib/{}", manifest_name()),
                "module example.com/lib\n\ngo 1.22\n",
            ));
            drop(dx_testing::write_at(
                repo,
                "lib/lib.go",
                "package lib\n\nfunc Hello() {}\n",
            ));
            dx_test_git::init_main(repo, repo);
            dx_test_git::commit_all(repo, repo, "x");
            dx_test_git::tag(repo, repo, "v1.2.0");
        });
        let repo = scratch.join("repo");
        dx_testing::copy_tree(base, &repo);
        repo
    }

    #[test]
    fn removed_function_is_reported_against_the_tag() {
        let scratch = scratch_dir();
        let repo = git_fixture(scratch.path());
        let fake = stub_tool(scratch.path(), "apidiff");
        let args_log = scratch.path().join("args");
        let modules = vec!["lib".to_owned()];
        let run = |tag: &str| {
            go_api_check(
                &Env::default(),
                (&fake, None),
                &repo,
                &modules,
                tag,
                Baseline::Git,
            )
        };
        assert_eq!(
            run("v1.3.0").expect("compared"),
            vec![Outcome::Compared {
                previous: "v1.2.0".to_owned(),
                changes: vec!["example.com/lib: Hello: removed".to_owned()],
            }]
        );
        let logged = fs::read_to_string(&args_log).expect("args");
        assert!(logged.contains("-m") && logged.contains("-w"), "{logged}");
        assert!(logged.contains("example.com/lib"), "{logged}");
        assert_eq!(
            run("v1.0.0").expect("first release"),
            vec![Outcome::FirstRelease]
        );
        assert_eq!(
            go_api_check(
                &Env::default(),
                (&fake, None),
                &repo,
                &[],
                "v1.3.0",
                Baseline::Git
            )
            .expect("no modules"),
            Vec::new()
        );
        let listed = git(&repo, &["worktree", "list"]).expect("list");
        assert_eq!(listed.lines().count(), 1, "{listed}");
        let missing = vec!["missing".to_owned()];
        let error = go_api_check(
            &Env::default(),
            (&fake, None),
            &repo,
            &missing,
            "v1.3.0",
            Baseline::Git,
        )
        .expect_err("no manifest");
        assert!(matches!(&error, GoApiError::NoModuleLine { module } if module == "missing"));
        assert_eq!(
            error.to_string(),
            format!(
                "github_deploy: no module line in missing/{}",
                manifest_name()
            )
        );
    }

    #[test]
    fn real_apidiff_flags_a_removed_function() {
        let (Some(apidiff), Some(go)) = (env::var("APIDIFF_BIN").ok(), env::var("DX_TEST_GO").ok())
        else {
            stdout_line(format_args!(
                "skipped: run under Bazel for the apidiff pin and the Go toolchain"
            ));
            return;
        };
        let apidiff_checked =
            stage::resolve_runfile(&runfiles_env(&[]), &apidiff).expect("apidiff");
        let go_checked = stage::resolve_runfile(&runfiles_env(&[]), &go).expect("go");
        let go_dir = go_checked.parent().expect("go dir");
        let scratch = scratch_dir();
        let repo = git_fixture(scratch.path());
        drop(dx_testing::write_at(&repo, "lib/lib.go", "package lib\n"));
        let cache = scratch.path().join("gocache");
        let path = dx_testing::path_prepended([go_dir]);
        let env = fake_env(&[
            ("PATH", path.to_str()),
            ("GOCACHE", cache.to_str()),
            ("GOFLAGS", Some("-mod=mod")),
            ("GOPROXY", Some("off")),
        ]);
        let modules = vec!["lib".to_owned()];
        let outcomes = go_api_check(
            &env,
            (&apidiff_checked, Some(&go_checked)),
            &repo,
            &modules,
            "v1.3.0",
            Baseline::Git,
        )
        .expect("apidiff ran");
        assert!(
            matches!(outcomes.as_slice(), [Outcome::Compared { previous, changes }] if previous == "v1.2.0" && changes.len() == 1),
            "{outcomes:?}"
        );
    }
}
