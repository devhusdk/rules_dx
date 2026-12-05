use crate::api_compat::{
    ApiCheckError, Baseline, Outcome, fetch, fetch_to, highest_below, previous_git_tag,
};
use crate::archive::archive_extract;
use crate::run::{PUBLISH_CHILD_ENV_KEEP, exit_text, run_publish, scrubbed_command};
use crate::stage::tempfile_stage_dir;
use core::error::Error;
use core::fmt;
use dx_ecosystems::Ecosystem;
use dx_process_core::capture;
use dx_process_core::capture::RunError;
use std::env;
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

#[derive(Debug)]
pub(crate) enum GoApiError {
    ApiCheck {
        source: ApiCheckError,
    },
    Apidiff {
        source: RunError,
    },
    ApidiffFailed {
        dir: PathBuf,
        exit: String,
        output: String,
    },
    Extract {
        url: String,
        source: io::Error,
    },
    Git {
        source: RunError,
    },
    NoModuleLine {
        module: String,
    },
    ProxyMissing {
        url: String,
    },
    Work {
        source: io::Error,
    },
}

impl fmt::Display for GoApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Apidiff { ref source } => write!(f, "github_deploy: apidiff: {source}"),
            Self::ApidiffFailed {
                ref dir,
                ref exit,
                ref output,
            } => write!(
                f,
                "github_deploy: apidiff failed in {} with {exit}\n{output}",
                dir.display()
            ),
            Self::Git { ref source } => write!(f, "{source}"),
            Self::Work { ref source } => write!(f, "github_deploy: api compat: {source}"),
            Self::NoModuleLine { ref module } => write!(
                f,
                "github_deploy: no module line in {module}/{}",
                manifest_name()
            ),
            Self::ApiCheck { ref source } => write!(f, "{source}"),
            Self::ProxyMissing { ref url } => write!(f, "{url} not found"),
            Self::Extract {
                ref url,
                ref source,
            } => write!(f, "{url}: {source}"),
        }
    }
}

impl Error for GoApiError {
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Apidiff { ref source } | Self::Git { ref source } => Some(source),
            Self::Work { ref source } => Some(source),
            Self::Extract {
                ref source,
                url: ref _url,
            } => Some(source),
            Self::ApiCheck { ref source } => Some(source),
            Self::ApidiffFailed {
                dir: ref _dir,
                exit: ref _exit,
                output: ref _output,
            } => None,
            Self::NoModuleLine {
                module: ref _module,
            } => None,
            Self::ProxyMissing { url: ref _url } => None,
        }
    }
}

impl From<ApiCheckError> for GoApiError {
    fn from(source: ApiCheckError) -> Self {
        Self::ApiCheck { source }
    }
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
        } else {
            continue;
        }
    }
    changes
}

fn proxy_escape(path: &str) -> String {
    let mut out = String::new();
    for ch in path.chars() {
        if ch.is_ascii_uppercase() {
            out.push('!');
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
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

fn module_path(go_mod: &Path) -> Option<String> {
    let text = fs::read_to_string(go_mod).ok()?;
    text.lines().find_map(|line| {
        let path = line.trim().strip_prefix("module")?.trim();
        (!path.is_empty()).then(|| path.trim_matches('"').to_owned())
    })
}

fn run_apidiff(
    program: &Path,
    extra: &[(&str, &str)],
    dir: &Path,
    args: &[&str],
) -> Result<String, GoApiError> {
    let mut cmd = scrubbed_command(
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
    apidiff: &Path,
    extra: &[(&str, &str)],
    (old, new): (&Path, &Path),
    path: &str,
    export: &Path,
) -> Result<Vec<String>, GoApiError> {
    let export_text = export.to_string_lossy();
    drop(run_apidiff(
        apidiff,
        extra,
        old,
        &["-m", "-w", &export_text, path],
    )?);
    let text = run_apidiff(apidiff, extra, new, &["-m", &export_text, path])?;
    Ok(incompatible_changes(&text)
        .into_iter()
        .map(|change| format!("{path}: {change}"))
        .collect())
}

pub(crate) fn go_api_check(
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
        let mut dirs = vec![dir.to_path_buf()];
        dirs.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
        env::join_paths(dirs).map_or_else(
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
        let Some(path) = module_path(&new.join(manifest_name())) else {
            checked = Err(GoApiError::NoModuleLine {
                module: module.clone(),
            });
            break;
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
        match compare_module(apidiff, &extra, (&old_next, &new), &path, &export) {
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
    let base = format!("{GO_PROXY}/{}/@v", proxy_escape(path));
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
    #[cfg(unix)]
    use crate::config::stdout_line;
    #[cfg(unix)]
    use crate::stage;
    use crate::test_support::*;

    #[test]
    fn counts_only_incompatible_lines() {
        let text = "Incompatible changes:\n- Gone: removed\n- Other: changed\n\nCompatible changes:\n- New: added\n";
        assert_eq!(
            incompatible_changes(text),
            vec!["Gone: removed", "Other: changed"]
        );
        assert_eq!(
            incompatible_changes("Compatible changes:\n- New: added\n"),
            [] as [alloc::string::String; 0]
        );
    }

    #[test]
    fn proxy_paths_escape_capitals_and_pick_the_version_below() {
        assert_eq!(
            proxy_escape("github.com/Azure/SDK"),
            "github.com/!azure/!s!d!k"
        );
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

    #[cfg(unix)]
    fn git_fixture(scratch: &Path) -> PathBuf {
        let repo = scratch.join("repo");
        fs::create_dir_all(&repo).expect("repo dir");
        drop(write_crate_file(
            &repo,
            &format!("lib/{}", manifest_name()),
            "module example.com/lib\n\ngo 1.22\n",
        ));
        drop(write_crate_file(
            &repo,
            "lib/lib.go",
            "package lib\n\nfunc Hello() {}\n",
        ));
        for args in [
            &["init", "-q"][..],
            &["add", "."],
            &["commit", "-q", "-m", "x"],
            &["tag", "v1.2.0"],
        ] {
            drop(dx_test_scratch::git(&repo, &repo, args).unwrap());
        }
        repo
    }

    #[cfg(unix)]
    #[test]
    fn removed_function_is_reported_against_the_tag() {
        let scratch = scratch_dir();
        let repo = git_fixture(scratch.path());
        let args_log = scratch.path().join("args");
        let fake = scratch.path().join("apidiff");
        dx_testing::executable_script(
            &fake,
            &format!(
                "#!/bin/sh\necho \"$@\" >> {}\ncase \"$*\" in *-w*) exit 0;; esac\necho 'Incompatible changes:'\necho '- Hello: removed'\n",
                args_log.display()
            ),
        );
        let modules = vec!["lib".to_owned()];
        let run = |tag: &str| go_api_check((&fake, None), &repo, &modules, tag, Baseline::Git);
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
            go_api_check((&fake, None), &repo, &[], "v1.3.0", Baseline::Git).expect("no modules"),
            Vec::new()
        );
        let listed = git(&repo, &["worktree", "list"]).expect("list");
        assert_eq!(listed.lines().count(), 1, "{listed}");
        let missing = vec!["missing".to_owned()];
        let error = go_api_check((&fake, None), &repo, &missing, "v1.3.0", Baseline::Git)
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

    #[cfg(unix)]
    #[test]
    fn real_apidiff_flags_a_removed_function() {
        if env_test_in_child("go_api::tests::real_apidiff_flags_a_removed_function") {
            return;
        }
        let (Some(apidiff), Some(go)) = (env::var("APIDIFF_BIN").ok(), env::var("DX_TEST_GO").ok())
        else {
            stdout_line(format_args!(
                "skipped: run under Bazel for the apidiff pin and the Go toolchain"
            ));
            return;
        };
        let apidiff_checked = stage::resolve_runfile(&apidiff).expect("apidiff");
        let go_checked = stage::resolve_runfile(&go).expect("go");
        let go_dir = go_checked
            .parent()
            .expect("go dir")
            .to_string_lossy()
            .into_owned();
        let scratch = scratch_dir();
        let repo = git_fixture(scratch.path());
        drop(write_crate_file(&repo, "lib/lib.go", "package lib\n"));
        let cache = scratch.path().join("gocache");
        let path = format!("{go_dir}:{}", env::var("PATH").unwrap_or_default());
        with_env(
            &[
                ("PATH", Some(path.as_str())),
                ("GOCACHE", cache.to_str()),
                ("GOFLAGS", Some("-mod=mod")),
                ("GOPROXY", Some("off")),
            ],
            || {
                let modules = vec!["lib".to_owned()];
                let outcomes = go_api_check(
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
            },
        );
    }
}
