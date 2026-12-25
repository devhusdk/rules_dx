use super::{dir_arg, no_head, ws};
use crate::backend::{
    BackendError, BackendPlan, CheckPlan, GO_HOST_ENV, GO_HOST_ENV_REASON, Request, Run, StagedRun,
    StagedTool, UvClosure, check_configured, go_whole_graph, host_env_refusal, plan_configured,
    resolver_run_argv, strings,
};
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet, Selection};
use dx_process::BazelHead;
use std::path::Path;

fn scratch_arg(rel: &str) -> String {
    let path = Path::new("/scratch/1").join(rel);
    path.to_string_lossy().into_owned()
}

fn go_set() -> ResolvedSet {
    ResolvedSet {
        name: "gomods".to_owned(),
        ecosystem: Ecosystem::Go,
        dir: "third_party/go".to_owned(),
        manifests: vec!["third_party/go/go.mod".to_owned()],
        locks: vec!["third_party/go/go.sum".to_owned()],
        repository: None,
        unread: None,
    }
}

#[test]
fn configured_go_stages_go_mod_download_with_forced_env() {
    let head = BazelHead::new(
        vec!["--config=dx_build_dev".to_owned()],
        vec!["--@rules_dx//config:x=true".to_owned()],
        vec!["--output_base=/ob".to_owned()],
    );
    let set = go_set();
    let expected = StagedRun {
        tool: StagedTool::GoModDownload,
        argv_head: [
            head.clone().with_settings(Vec::new()).argv("run"),
            strings(&["@rules_dx//go/private/tools:go", "--"]),
        ]
        .concat(),
        env: Vec::new(),
        inputs: vec![
            "third_party/go/go.mod".to_owned(),
            "third_party/go/go.sum".to_owned(),
        ],
        outputs: vec!["third_party/go/go.sum".to_owned()],
        refresh: Vec::new(),
    };
    let closure = UvClosure::default();
    assert_eq!(
        plan_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Full,
            offline: false,
            frozen: false,
            head: &head,
            closure: &closure,
        }),
        Ok(BackendPlan::Staged(expected.clone()))
    );
    for frozen in [false, true] {
        assert_eq!(
            check_configured(&Request {
                workspace: ws(),
                set: &set,
                selection: &Selection::Full,
                offline: false,
                frozen,
                head: &head,
                closure: &closure,
            }),
            Ok(CheckPlan::Staged(expected.clone()))
        );
    }
    assert_eq!(
        plan_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Full,
            offline: false,
            frozen: true,
            head: &head,
            closure: &closure,
        }),
        Err(BackendError::FrozenLocked {
            set: "gomods".to_owned()
        })
    );
    let scratch = Path::new("/scratch/1");
    let argv = expected.argv(scratch).expect("hub");
    assert_eq!(
        argv[expected.argv_head.len()..],
        strings(&["-C", &scratch_arg("out"), "mod", "download", "all"])
    );
    assert_eq!(
        expected.env(scratch),
        vec![
            ("GOENV".to_owned(), "off".to_owned()),
            ("GOWORK".to_owned(), "off".to_owned()),
            ("GOTOOLCHAIN".to_owned(), "local".to_owned()),
            ("GOFLAGS".to_owned(), "-modcacherw".to_owned()),
            ("GOMODCACHE".to_owned(), scratch_arg("gomodcache")),
            ("GOPATH".to_owned(), scratch_arg("gopath")),
            ("GOCACHE".to_owned(), scratch_arg("gocache")),
        ]
    );
    assert_eq!(expected.inputs_dir(scratch), scratch.join("out"));
    assert_eq!(expected.tool_name(), "go");
}

fn hub_refresh(head: &BazelHead, dir: &str, tail: &[&str]) -> Run {
    let mut argv = resolver_run_argv(head, "@rules_dx//elixir/private/tools/lock", &dir_arg(dir));
    argv.extend(strings(tail));
    Run {
        argv,
        env: Vec::new(),
    }
}

fn hex_set() -> ResolvedSet {
    ResolvedSet {
        name: "deps".to_owned(),
        ecosystem: Ecosystem::Hex,
        dir: "third_party/elixir".to_owned(),
        manifests: vec!["third_party/elixir/mix.exs".to_owned()],
        locks: vec![
            "third_party/elixir/mix.lock".to_owned(),
            "third_party/elixir/hex.lock.json".to_owned(),
        ],
        repository: None,
        unread: None,
    }
}

fn rebar_set() -> ResolvedSet {
    ResolvedSet {
        name: "erl".to_owned(),
        ecosystem: Ecosystem::Hex,
        dir: "third_party/erlang".to_owned(),
        manifests: vec!["third_party/erlang/rebar.config".to_owned()],
        locks: vec![
            "third_party/erlang/rebar.lock".to_owned(),
            "third_party/erlang/hex.lock.json".to_owned(),
        ],
        repository: None,
        unread: None,
    }
}

#[test]
fn rebar_check_stages_lock_and_update_names_the_packages() {
    let head = no_head();
    let closure = UvClosure::default();
    let set = rebar_set();
    let Ok(CheckPlan::Staged(check)) = check_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Full,
        offline: false,
        frozen: true,
        head: &head,
        closure: &closure,
    }) else {
        panic!("staged check");
    };
    let scratch = Path::new("/scratch/1");
    let argv = check.argv(scratch).expect("hub");
    let under = format!("--run_under=cd '{}' &&", scratch_arg("out"));
    let target = argv
        .iter()
        .position(|arg| *arg == under)
        .expect("run_under");
    assert_eq!(
        argv[target + 1..],
        strings(&["@rules_dx//erlang/private/tools:rebar3", "--", "lock"])
    );
    assert_eq!(check.outputs, ["third_party/erlang/rebar.lock"]);
    assert_eq!(
        check.inputs,
        [
            "third_party/erlang/rebar.config",
            "third_party/erlang/rebar.lock"
        ]
    );
    let env = check.env(scratch);
    for name in [
        "REBAR_CACHE_DIR",
        "REBAR_GLOBAL_CONFIG_DIR",
        "REBAR_BASE_DIR",
        "HEX_HOME",
    ] {
        assert!(
            env.iter().any(|entry| {
                let (key, value) = (&entry.0, &entry.1);
                key == name && Path::new(value).starts_with(scratch)
            }),
            "{name}"
        );
    }
    assert_eq!(check.tool_name(), "rebar3");
    assert_eq!(
        check.refresh,
        [hub_refresh(&head, "third_party/erlang", &["--check"])]
    );

    let packages = Selection::Packages(vec!["cowboy".to_owned(), "ranch".to_owned()]);
    let Ok(BackendPlan::Staged(update)) = plan_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &packages,
        offline: false,
        frozen: false,
        head: &head,
        closure: &closure,
    }) else {
        panic!("staged update");
    };
    assert_eq!(
        update.argv_head[update.argv_head.len() - 3..],
        strings(&["--", "upgrade", "cowboy,ranch"])
    );
    let Ok(BackendPlan::Staged(all)) = plan_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Full,
        offline: false,
        frozen: false,
        head: &head,
        closure: &closure,
    }) else {
        panic!("staged full update");
    };
    assert_eq!(
        all.argv_head[all.argv_head.len() - 2..],
        strings(&["upgrade", "--all"])
    );
    assert_eq!(all.refresh, [hub_refresh(&head, "third_party/erlang", &[])]);
    assert_eq!(
        plan_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Full,
            offline: true,
            frozen: false,
            head: &head,
            closure: &closure,
        }),
        Err(BackendError::OfflineRequired {
            set: "erl".to_owned()
        })
    );
    assert_eq!(
        plan_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Full,
            offline: false,
            frozen: true,
            head: &head,
            closure: &closure,
        }),
        Err(BackendError::FrozenLocked {
            set: "erl".to_owned()
        })
    );
    assert!(matches!(
        check_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Packages(vec!["cowboy".to_owned()]),
            offline: false,
            frozen: false,
            head: &head,
            closure: &closure,
        }),
        Err(BackendError::Unsupported { .. })
    ));
}

#[test]
fn hex_check_stages_deps_get_and_update_names_the_packages() {
    let head = no_head();
    let closure = UvClosure::default();
    let set = hex_set();
    let Ok(CheckPlan::Staged(check)) = check_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Full,
        offline: false,
        frozen: true,
        head: &head,
        closure: &closure,
    }) else {
        panic!("staged check");
    };
    let scratch = Path::new("/scratch/1");
    let argv = check.argv(scratch).expect("hub");
    let under = format!("--run_under=cd '{}' &&", scratch_arg("out"));
    let target = argv
        .iter()
        .position(|arg| *arg == under)
        .expect("run_under");
    assert_eq!(
        argv[target + 1..],
        strings(&["@rules_dx//elixir/private/tools:mix", "--", "deps.get"])
    );
    assert_eq!(check.outputs, ["third_party/elixir/mix.lock"]);
    assert_eq!(
        check.inputs,
        ["third_party/elixir/mix.exs", "third_party/elixir/mix.lock"]
    );
    assert_eq!(
        check.refresh,
        [hub_refresh(&head, "third_party/elixir", &["--check"])]
    );
    let env = check.env(scratch);
    assert!(env.contains(&("MIX_HOME".to_owned(), scratch_arg("mix_home"))));
    assert!(env.contains(&("HEX_HOME".to_owned(), scratch_arg("hex_home"))));
    assert_eq!(check.tool_name(), "mix");

    let packages = Selection::Packages(vec!["jason".to_owned(), "plug".to_owned()]);
    let Ok(BackendPlan::Staged(update)) = plan_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &packages,
        offline: false,
        frozen: false,
        head: &head,
        closure: &closure,
    }) else {
        panic!("staged update");
    };
    let argv_2 = update.argv(scratch).expect("hub");
    assert_eq!(
        argv_2[argv_2.len() - 4..],
        strings(&["--", "deps.update", "jason", "plug"])
    );
    let Ok(BackendPlan::Staged(all)) = plan_configured(&Request {
        workspace: ws(),
        set: &set,
        selection: &Selection::Full,
        offline: false,
        frozen: false,
        head: &head,
        closure: &closure,
    }) else {
        panic!("staged full update");
    };
    assert_eq!(
        all.argv_head[all.argv_head.len() - 2..],
        strings(&["deps.update", "--all"])
    );
    assert_eq!(all.refresh, [hub_refresh(&head, "third_party/elixir", &[])]);
}

#[test]
fn hex_refuses_offline_frozen_and_checks_with_packages() {
    let set = hex_set();
    let head = no_head();
    let closure = UvClosure::default();
    let offline = BackendError::OfflineRequired {
        set: "deps".to_owned(),
    };
    assert_eq!(
        check_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Full,
            offline: true,
            frozen: false,
            head: &head,
            closure: &closure,
        }),
        Err(offline.clone())
    );
    assert_eq!(
        plan_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Full,
            offline: true,
            frozen: false,
            head: &head,
            closure: &closure,
        }),
        Err(offline)
    );
    assert_eq!(
        plan_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Full,
            offline: false,
            frozen: true,
            head: &head,
            closure: &closure,
        }),
        Err(BackendError::FrozenLocked {
            set: "deps".to_owned()
        })
    );
    let packages = Selection::Packages(vec!["jason".to_owned()]);
    assert!(matches!(
        check_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &packages,
            offline: false,
            frozen: false,
            head: &head,
            closure: &closure,
        }),
        Err(BackendError::Unsupported { .. })
    ));
}

#[test]
fn configured_go_requires_network_and_refuses_packages() {
    let set = go_set();
    let head = no_head();
    let closure = UvClosure::default();
    for frozen in [false, true] {
        assert_eq!(
            check_configured(&Request {
                workspace: ws(),
                set: &set,
                selection: &Selection::Full,
                offline: true,
                frozen,
                head: &head,
                closure: &closure,
            }),
            Err(BackendError::OfflineRequired {
                set: "gomods".to_owned()
            })
        );
    }
    assert_eq!(
        plan_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Full,
            offline: true,
            frozen: false,
            head: &head,
            closure: &closure,
        }),
        Err(BackendError::OfflineRequired {
            set: "gomods".to_owned()
        })
    );
    let packages = Selection::Packages(vec!["github.com/google/go-cmp".to_owned()]);
    let want = BackendError::Unsupported {
        set: "gomods".to_owned(),
        reason: go_whole_graph().expect("hub"),
    };
    assert_eq!(
        plan_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &packages,
            offline: false,
            frozen: false,
            head: &head,
            closure: &closure,
        }),
        Err(want.clone())
    );
    assert_eq!(
        check_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &packages,
            offline: false,
            frozen: false,
            head: &head,
            closure: &closure,
        }),
        Err(want)
    );
}

#[test]
fn go_host_env_that_redirects_or_weakens_fetching_is_refused() {
    let set = go_set();
    for key in GO_HOST_ENV {
        let refusal = host_env_refusal(&set, true, &|name| name == key);
        assert_eq!(
            refusal,
            Some(BackendError::Unsupported {
                set: "gomods".to_owned(),
                reason: GO_HOST_ENV_REASON,
            }),
            "{key}"
        );
    }
    assert_eq!(host_env_refusal(&set, false, &|_| false), None);
    assert_eq!(
        host_env_refusal(&set, false, &|name| name == "GOFLAGS"),
        None
    );
}
