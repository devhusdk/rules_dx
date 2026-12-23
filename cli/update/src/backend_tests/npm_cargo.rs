use super::{abs, dir_arg, no_head, ws};
use crate::backend::{
    BackendError, BackendPlan, CARGO_CHECK_SELECTIVE, CheckPlan, Request, UvClosure,
    cargo_tool_labels, check_configured, null_device, plan_configured, runs_bazel, strings,
};
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet, Selection};
use dx_error::code::ErrorCode;
use dx_path::host::Os;
use dx_process::{BazelHead, rc};
use std::env;
use std::path::PathBuf;

fn ws_arg() -> String {
    ws().to_string_lossy().into_owned()
}

fn npm_set(name: &str, dir: &str) -> ResolvedSet {
    ResolvedSet {
        name: name.to_owned(),
        ecosystem: Ecosystem::Npm,
        dir: dir.to_owned(),
        manifests: vec![format!("{dir}/package.json")],
        locks: vec![format!("{dir}/pnpm-lock.yaml")],
        repository: None,
        unread: None,
    }
}

#[test]
fn null_device_names_the_os_null_file() {
    assert_eq!(null_device(Os::Windows), "NUL");
    assert_eq!(null_device(Os::Linux), "/dev/null");
    assert_eq!(null_device(Os::Macos), "/dev/null");
}

fn npm_env_expected() -> Vec<(String, String)> {
    let null = dx_test_scratch::null_device();
    vec![
        ("npm_config_globalconfig".to_owned(), null.to_owned()),
        ("npm_config_userconfig".to_owned(), null.to_owned()),
    ]
}

fn npm_run(head: &BazelHead, run: &[&str], dir: &str, command: &[&str]) -> Vec<String> {
    [
        head.argv("run"),
        strings(run),
        strings(&["@pnpm//:pnpm", "--", "--dir"]),
        vec![dir_arg(dir)],
        strings(command),
    ]
    .concat()
}

#[test]
fn non_utf8_set_directory_is_refused_before_any_tool_runs() {
    let workspace = PathBuf::from(dx_test_scratch::non_utf8_name("/ws", ""));
    let set = npm_set("frontend", "apps/web");
    let err = plan_configured(&Request {
        workspace: &workspace,
        set: &set,
        selection: &Selection::Full,
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
    .expect_err("non-UTF-8 dir");
    assert_eq!(err.code(), ErrorCode::InvalidPath);
    let shown = PathBuf::from("/ws\u{fffd}").join("apps/web");
    assert!(
        err.to_string().contains(&shown.display().to_string()),
        "{err}"
    );
}

#[test]
fn configured_npm_update_runs_the_consumer_pnpm_in_the_set_directory() {
    let set = npm_set("frontend", "apps/web");
    let head = BazelHead::new(vec![], vec![], vec!["--output_base=/ob".to_owned()]);
    let planned = plan_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Full,
        offline: false,
        frozen: false,
        head: &head,
        closure: &UvClosure::default(),
    })
    .expect("npm update");
    assert_eq!(
        planned,
        BackendPlan::Run {
            argv: npm_run(&head, &[], "apps/web", &["install", "--lockfile-only"]),
            env: npm_env_expected(),
        }
    );
    let BackendPlan::Run { argv, .. } = planned else {
        panic!("npm update runs pnpm");
    };
    assert!(runs_bazel(&argv));
    assert!(argv.contains(&"--output_base=/ob".to_owned()), "{argv:?}");
    let planned_2 = plan_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Packages(vec!["@types/node".to_owned(), "react".to_owned()]),
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
    .expect("npm selective update");
    assert_eq!(
        planned_2,
        BackendPlan::Run {
            argv: npm_run(
                &no_head(),
                &[],
                "apps/web",
                &["update", "@types/node", "react", "--lockfile-only"]
            ),
            env: npm_env_expected(),
        }
    );
}

#[test]
fn configured_npm_check_verifies_the_lock_without_writing() {
    let set = npm_set("frontend", "apps/web");
    for frozen in [false, true] {
        assert_eq!(
            check_configured(&Request {
                workspace: ws(),
                set: &set,
                selection: &Selection::Full,
                offline: false,
                frozen,
                head: &no_head(),
                closure: &UvClosure::default(),
            })
            .expect("npm check"),
            CheckPlan::Run {
                argv: npm_run(
                    &no_head(),
                    &[],
                    "apps/web",
                    &["install", "--lockfile-only", "--frozen-lockfile"]
                ),
                env: npm_env_expected(),
            },
            "frozen {frozen}"
        );
    }
    let checked = check_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Full,
        offline: true,
        frozen: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
    .expect("npm offline check");
    assert_eq!(
        checked,
        CheckPlan::Run {
            argv: npm_run(
                &no_head(),
                &["--repository_disable_download"],
                "apps/web",
                &[
                    "install",
                    "--lockfile-only",
                    "--frozen-lockfile",
                    "--offline"
                ]
            ),
            env: npm_env_expected(),
        }
    );
    let CheckPlan::Run { argv, .. } = checked else {
        panic!("npm check runs pnpm");
    };
    assert!(runs_bazel(&argv));
    let error = check_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Packages(vec!["react".to_owned()]),
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    })
    .expect_err("selective check");
    assert!(
        matches!(error, BackendError::Unsupported { set: ref unsupported, .. } if unsupported == "frontend"),
        "{error:?}"
    );
}

#[test]
fn configured_npm_offline_and_frozen_updates_refuse_before_running() {
    let set = npm_set("frontend", "apps/web");
    for request in [
        Selection::Full,
        Selection::Packages(vec!["react".to_owned()]),
    ] {
        let error = plan_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &request,
            offline: true,
            frozen: false,
            head: &no_head(),
            closure: &UvClosure::default(),
        })
        .expect_err("offline update");
        assert_eq!(
            error,
            BackendError::OfflineRequired {
                set: "frontend".to_owned()
            }
        );
        let error_2 = plan_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &request,
            offline: false,
            frozen: true,
            head: &no_head(),
            closure: &UvClosure::default(),
        })
        .expect_err("frozen update");
        assert_eq!(
            error_2,
            BackendError::FrozenLocked {
                set: "frontend".to_owned()
            }
        );
    }
}

#[test]
fn configured_npm_root_set_runs_in_the_workspace_root() {
    let set = npm_set("root", ".");
    match plan_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Full,
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &UvClosure::default(),
    }) {
        Ok(BackendPlan::Run { argv, .. }) => {
            let dir = argv
                .iter()
                .skip_while(|arg| *arg != "--dir")
                .nth(1)
                .cloned()
                .unwrap_or_default();
            assert_eq!(dir, ws_arg());
        }
        other => panic!("{other:?}"),
    }
}

pub(super) fn cargo_set(name: &str, dir: &str, repository: &str) -> ResolvedSet {
    let at = |file: &str| match dir {
        "." => file.to_owned(),
        _ => format!("{dir}/{file}"),
    };
    ResolvedSet {
        name: name.to_owned(),
        ecosystem: Ecosystem::Cargo,
        dir: dir.to_owned(),
        manifests: vec![at("Cargo.toml")],
        locks: vec![at("Cargo.lock")],
        repository: Some(repository.to_owned()),
        unread: None,
    }
}

fn cargo_tools() -> UvClosure {
    UvClosure {
        cargo: Some(abs("cargo")),
        rustc: Some(abs("rustc")),
        ..Default::default()
    }
}

fn cargo_env() -> Vec<(String, String)> {
    let cache = rc::user_cache_dir(&|var| env::var(var).ok()).expect("cache");
    let home = cache.join("dx").join("update").join("cargo").join("home");
    vec![
        ("CARGO_HOME".to_owned(), home.to_string_lossy().into_owned()),
        ("RUSTC".to_owned(), abs("rustc")),
        (
            "CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS".to_owned(),
            "fallback".to_owned(),
        ),
    ]
}

fn cargo_run(dir: &str, command: &[&str]) -> Vec<String> {
    let dir = if dir == "." { ws_arg() } else { dir_arg(dir) };
    let manifest = format!("{dir}/Cargo.toml");
    [
        vec![abs("cargo")],
        strings(command),
        strings(&["--manifest-path", &manifest]),
    ]
    .concat()
}

pub(super) fn cargo_fetch(head: &BazelHead, args: &[&str]) -> Vec<String> {
    [head.argv("fetch"), strings(args)].concat()
}

#[test]
fn configured_cargo_update_runs_the_toolchain_cargo_without_loading_the_hub() {
    for (set, dir) in [
        (cargo_set("crates", "apps/rs", "crates"), "apps/rs"),
        (cargo_set("root", ".", "crates"), "."),
    ] {
        let planned = plan_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Full,
            offline: false,
            frozen: false,
            head: &no_head(),
            closure: &cargo_tools(),
        })
        .expect("cargo update");
        assert_eq!(
            planned,
            BackendPlan::Run {
                argv: cargo_run(dir, &["update"]),
                env: cargo_env(),
            },
            "{}",
            set.name
        );
        let BackendPlan::Run { argv, .. } = planned else {
            panic!("cargo update runs the cargo binary");
        };
        assert!(!runs_bazel(&argv), "{argv:?}");
    }
}

#[test]
fn configured_cargo_update_without_resolved_tools_names_the_missing_cargo() {
    let error = plan_configured(&Request {
        workspace: ws(),
        set: &cargo_set("crates", ".", "crates"),
        selection: &Selection::Full,
        offline: false,
        frozen: false,
        head: &no_head(),
        closure: &UvClosure {
            cargo_detail: Some("exit 1: no toolchain".to_owned()),
            ..Default::default()
        },
    })
    .expect_err("no cargo");
    let text = error.to_string();
    assert!(text.contains("DX_CARGO_BIN"), "{text}");
    assert!(text.contains("exit 1: no toolchain"), "{text}");
}

#[test]
fn cargo_tool_labels_name_the_consumer_rules_dx_repo() {
    let scratch = dx_test_scratch::tempdir("cargo_backend");
    let workspace = scratch.path();
    std::fs::write(
        workspace.join("MODULE.bazel"),
        "bazel_dep(name = \"rules_dx\", version = \"0.0.0\", repo_name = \"dx\")\n",
    )
    .expect("module");
    assert_eq!(
        cargo_tool_labels(workspace).expect("labels"),
        (
            "@dx//rust:cargo_binary".to_owned(),
            "@dx//rust:rustc_binary".to_owned()
        )
    );
}

#[test]
fn configured_cargo_check_fetches_the_hub() {
    let set = cargo_set("tools", "tools/rs", "tool_crates");
    for frozen in [false, true] {
        assert_eq!(
            check_configured(&Request {
                workspace: ws(),
                set: &set,
                selection: &Selection::Full,
                offline: false,
                frozen,
                head: &no_head(),
                closure: &UvClosure::default(),
            })
            .expect("cargo check"),
            CheckPlan::Run {
                argv: cargo_fetch(&no_head(), &["--repo=@tool_crates"]),
                env: Vec::new(),
            },
            "frozen {frozen}"
        );
    }
    assert_eq!(
        check_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Full,
            offline: true,
            frozen: false,
            head: &no_head(),
            closure: &UvClosure::default(),
        })
        .expect("cargo offline check"),
        CheckPlan::Run {
            argv: cargo_fetch(
                &no_head(),
                &["--repository_disable_download", "--repo=@tool_crates"]
            ),
            env: Vec::new(),
        }
    );
}

#[test]
fn configured_cargo_refuses_offline_frozen_and_package_updates() {
    let set = cargo_set("crates", "apps/rs", "crates");
    for (offline, frozen, want) in [
        (
            true,
            false,
            BackendError::OfflineRequired {
                set: "crates".to_owned(),
            },
        ),
        (
            false,
            true,
            BackendError::FrozenLocked {
                set: "crates".to_owned(),
            },
        ),
    ] {
        assert_eq!(
            plan_configured(&Request {
                workspace: ws(),
                set: &set,
                selection: &Selection::Full,
                offline,
                frozen,
                head: &no_head(),
                closure: &UvClosure::default(),
            }),
            Err(want)
        );
    }
    let packages = Selection::Packages(vec!["serde".to_owned()]);
    for (offline, frozen, want) in [
        (
            true,
            false,
            BackendError::OfflineRequired {
                set: "crates".to_owned(),
            },
        ),
        (
            false,
            true,
            BackendError::FrozenLocked {
                set: "crates".to_owned(),
            },
        ),
    ] {
        assert_eq!(
            plan_configured(&Request {
                workspace: ws(),
                set: &set,
                selection: &packages,
                offline,
                frozen,
                head: &no_head(),
                closure: &UvClosure::default(),
            }),
            Err(want)
        );
    }
    assert_eq!(
        check_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &packages,
            offline: false,
            frozen: false,
            head: &no_head(),
            closure: &UvClosure::default(),
        }),
        Err(BackendError::Unsupported {
            set: "crates".to_owned(),
            reason: CARGO_CHECK_SELECTIVE,
        })
    );
}

#[test]
fn configured_cargo_package_update_names_each_crate() {
    let set = cargo_set("crates", "apps/rs", "crates");
    assert_eq!(
        plan_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Packages(vec!["serde".to_owned(), "full".to_owned()]),
            offline: false,
            frozen: false,
            head: &no_head(),
            closure: &cargo_tools(),
        })
        .expect("cargo package plan"),
        BackendPlan::Run {
            argv: cargo_run("apps/rs", &["update", "-p", "serde", "-p", "full"]),
            env: cargo_env(),
        }
    );
}
