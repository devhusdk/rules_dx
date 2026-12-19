use dx_adopt::dependency_sets::Ecosystem;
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
