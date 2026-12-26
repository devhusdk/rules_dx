use crate::backend::{CheckPlan, Request, UvClosure, check_configured, plan_configured};
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet, Selection};
use dx_process::BazelHead;
use std::path::Path;

mod errors;
mod go_hex;
mod lock_steps;
mod maven;
mod npm_cargo;
mod php_perl_julia;
mod swift_opam_pub;
mod uv_bazel;

fn ws() -> &'static Path {
    Path::new("/dx-workspace")
}

fn abs(name: &str) -> String {
    if cfg!(windows) {
        format!("C:\\pinned\\{name}")
    } else {
        format!("/pinned/{name}")
    }
}

fn dir_arg(rel: &str) -> String {
    ws().join(rel).to_string_lossy().into_owned()
}

fn no_head() -> BazelHead {
    BazelHead::default()
}

#[test]
fn every_ecosystem_row_has_a_backend() {
    for ecosystem in Ecosystem::ALL {
        let module = ecosystem.plan_backend();
        let expected = ecosystem.name();
        let resolver = dx_families::hub(ecosystem.name()).is_some_and(|hub| hub.resolver.is_some());
        assert!(
            module == expected || (module == "resolver" && resolver),
            "{} dispatches to {module}",
            ecosystem.name()
        );
    }
}

#[test]
fn only_a_set_that_check_reports_as_pinned_is_named_pinned() {
    for ecosystem in Ecosystem::ALL {
        let set = ResolvedSet {
            name: "deps".to_owned(),
            ecosystem,
            dir: "app".to_owned(),
            manifests: vec![format!("app/{}", ecosystem.manifest_name())],
            locks: vec![format!("app/{}", ecosystem.lockfile())],
            repository: None,
            unread: None,
        };
        let checked = check_configured(&Request {
            workspace: ws(),
            set: &set,
            selection: &Selection::Full,
            offline: false,
            head: &no_head(),
            closure: &UvClosure::default(),
        });
        let is_pinned = matches!(checked, Ok(CheckPlan::Pinned));
        for named in [ecosystem.supported_check(), ecosystem.supported_update()] {
            assert_eq!(named == "pinned", is_pinned, "{}", ecosystem.name());
        }
    }
}

#[test]
fn every_backend_uses_the_name_the_workspace_gives_rules_dx() {
    let dir = dx_test_scratch::tempdir("backend_renamed");
    let closure = UvClosure {
        cargo: Some(abs("cargo")),
        rustc: Some(abs("rustc")),
        python: Some(abs("python")),
        uv: Some(abs("uv")),
        ..UvClosure::default()
    };
    let planned = |set: &ResolvedSet, repo_name: &str| {
        let module = format!("bazel_dep(name = \"rules_dx\", version = \"1.0.0\"{repo_name})\n");
        dx_test_scratch::write(dir.path(), "MODULE.bazel", &module).expect("module");
        let request = Request {
            workspace: dir.path(),
            set,
            selection: &Selection::Full,
            offline: false,
            head: &no_head(),
            closure: &closure,
        };
        format!(
            "{:?}\n{:?}",
            plan_configured(&request).ok(),
            check_configured(&request).ok()
        )
    };
    let mut renamed = 0;
    for ecosystem in Ecosystem::ALL {
        let set = ResolvedSet {
            name: "deps".to_owned(),
            ecosystem,
            dir: "app".to_owned(),
            manifests: vec![format!("app/{}", ecosystem.manifest_name())],
            locks: vec![format!("app/{}", ecosystem.lockfile())],
            repository: None,
            unread: None,
        };
        let plain = planned(&set, "");
        assert_eq!(
            planned(&set, ", repo_name = \"dx\""),
            plain.replace("@rules_dx//", "@dx//"),
            "{}",
            ecosystem.name()
        );
        renamed += usize::from(plain.contains("@rules_dx//"));
    }
    assert!(renamed > 0);
}
