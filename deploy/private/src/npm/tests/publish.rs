use crate::Env;
use crate::npm::policy::{
    npm_access_error, npm_provenance_error, npm_provenance_unavailable, npm_publish_args,
};
use crate::npm::publish::{npm_run_publish, npm_write_npmrc};
use crate::test_support::{fake_env, scratch_dir, stub_tool};
use std::env;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

#[test]
fn npmrc_written_with_owner_only_permissions() {
    let path = npm_write_npmrc("registry.npmjs.org", "tok").expect("npmrc");
    assert_eq!(
        fs::read_to_string(&path).expect("read npmrc"),
        "//registry.npmjs.org/:_authToken=tok\n"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(&path).expect("stat").permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "npmrc must stay owner-only");
    }
    let parent = path.parent().expect("npmrc parent");
    assert_ne!(parent, env::temp_dir().as_path());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(parent).expect("stat").permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "npmrc dir must stay owner-only");
    }
    fs::remove_dir_all(parent).expect("cleanup");
}

#[test]
fn npm_access_error_covers_scope_and_mode() {
    assert!(npm_access_error("npm-demo", "public").is_none());
    assert!(npm_access_error("@s/npm-demo", "public").is_none());
    assert!(npm_access_error("@s/npm-demo", "restricted").is_none());
    let unscoped = npm_access_error("npm-demo", "restricted").expect("unscoped");
    assert!(unscoped.contains("needs a scoped package"), "{unscoped}");
    let unknown = npm_access_error("npm-demo", "private").expect("unknown");
    assert!(unknown.contains("invalid access"), "{unknown}");
    for bad in ["@scope", "@/name", "@a/b/c", "a/b"] {
        assert!(npm_access_error(bad, "public").is_some(), "{bad}");
    }
}

#[test]
fn npm_publish_args_carry_access_and_no_secret() {
    let tgz = Path::new("/stage/p.tgz");
    let public = npm_publish_args(tgz, "latest", "public", "https://r.example", "required");
    let public_next: Vec<String> = public
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    assert_eq!(public_next[..2], ["publish", "/stage/p.tgz"]);
    let flag = |name: &str| {
        let at = public_next
            .iter()
            .position(|path| path == name)
            .expect(name);
        public_next[at + 1].as_str()
    };
    assert_eq!(flag("--tag"), "latest");
    assert_eq!(flag("--access"), "public");
    assert_eq!(flag("--registry"), "https://r.example");
    assert!(public_next.contains(&"--provenance".to_owned()));
    let restricted = npm_publish_args(tgz, "next", "restricted", "https://r.example", "none");
    let restricted_next: Vec<String> = restricted
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    assert!(restricted_next.contains(&"restricted".to_owned()));
    assert!(!restricted_next.contains(&"--provenance".to_owned()));
    assert!(restricted_next.contains(&"--provenance=false".to_owned()));
}

#[test]
fn npm_provenance_policy_rejects_unsupported_combinations() {
    let npmjs = "https://registry.npmjs.org";
    assert!(npm_provenance_error("public", npmjs, "required").is_none());
    assert!(npm_provenance_error("public", npmjs, "none").is_none());
    assert!(npm_provenance_error("restricted", "https://npm.example.com", "none").is_none());
    let restricted = npm_provenance_error("restricted", npmjs, "required").expect("restricted");
    assert!(restricted.contains("not supported with access 'restricted'"));
    let private = npm_provenance_error("public", "https://npm.example.com/repo", "required")
        .expect("registry");
    assert!(private.contains("not supported by registry"));
    let unknown = npm_provenance_error("public", npmjs, "auto").expect("unknown");
    assert!(unknown.contains("want 'required' or 'none'"));
}

#[test]
fn npm_publish_args_state_the_provenance_policy() {
    let tgz = Path::new("x.tgz");
    let required = npm_publish_args(tgz, "latest", "public", "https://r", "required");
    assert!(required.iter().any(|arg| arg == "--provenance"));
    let none = npm_publish_args(tgz, "latest", "restricted", "https://r", "none");
    assert!(none.iter().any(|arg| arg == "--provenance=false"));
    assert!(!none.iter().any(|arg| arg == "--provenance"));
}

#[test]
fn npm_provenance_unavailable_without_identity() {
    let env = Env::default();
    let error = npm_provenance_unavailable(&env, "required").expect("unavailable");
    assert!(error.contains("publishing nothing"));
    assert!(npm_provenance_unavailable(&env, "none").is_none());
    let oidc_env = fake_env(&[(
        "ACTIONS_ID_TOKEN_REQUEST_URL",
        Some("https://ci.example/token"),
    )]);
    assert!(npm_provenance_unavailable(&oidc_env, "required").is_none());
}

fn fake_npm(dir: &Path, exit: i32) -> PathBuf {
    stub_tool(dir, &format!("record-{exit}"))
}

#[test]
fn npm_run_publish_passes_policy_and_keeps_the_token_out_of_args() {
    let scratch = scratch_dir();
    let npm = fake_npm(scratch.path(), 0);
    let args = npm_publish_args(
        Path::new("x.tgz"),
        "latest",
        "public",
        "https://registry.npmjs.org",
        "required",
    );
    let env = fake_env(&[
        ("DX_LEAK_PROBE", Some("1")),
        ("NPM_API_TOKEN", Some("sekret")),
        ("GITHUB_TOKEN", Some("gh-sekret")),
        ("CI_JOB_TOKEN", Some("job-sekret")),
        ("CI_PROJECT_URL", Some("https://gitlab.example/p")),
        (
            "ACTIONS_ID_TOKEN_REQUEST_URL",
            Some("https://ci.example/token"),
        ),
    ]);
    let code = npm_run_publish(
        &env,
        &npm,
        Path::new("npm-cli.js"),
        "registry.npmjs.org",
        "sekret",
        &args,
    );
    assert_eq!(code, 0i32);
    let seen = fs::read_to_string(scratch.path().join("args.txt")).expect("args");
    assert!(seen.contains("--provenance\n"));
    assert!(seen.contains("--userconfig"));
    assert!(!seen.contains("sekret"));
    let child_env = fs::read_to_string(scratch.path().join("env.txt")).expect("env");
    assert!(!child_env.contains("DX_LEAK_PROBE"), "{child_env}");
    assert!(!child_env.contains("sekret"), "{child_env}");
    assert!(
        child_env
            .lines()
            .any(|line| line == "ACTIONS_ID_TOKEN_REQUEST_URL=https://ci.example/token")
    );
    assert!(
        child_env
            .lines()
            .any(|line| line == "CI_PROJECT_URL=https://gitlab.example/p")
    );
}

#[test]
fn npm_run_publish_refuses_a_token_that_breaks_the_npmrc_line() {
    let scratch = scratch_dir();
    let npm = fake_npm(scratch.path(), 0);
    for token in ["tok\nregistry=https://evil.invalid/", "tok en", "tok\r"] {
        assert_eq!(
            npm_run_publish(
                &Env::default(),
                &npm,
                Path::new("npm-cli.js"),
                "registry.npmjs.org",
                token,
                &[]
            ),
            1i32
        );
        assert!(
            !scratch.path().join("args.txt").exists(),
            "{token:?} ran npm"
        );
    }
}

#[test]
fn npm_run_publish_surfaces_tool_failure_and_refusal() {
    let scratch = scratch_dir();
    let args = npm_publish_args(
        Path::new("x.tgz"),
        "latest",
        "public",
        "https://r",
        "required",
    );
    let refused = fake_npm(scratch.path(), 1);
    assert_eq!(
        npm_run_publish(
            &Env::default(),
            &refused,
            Path::new("npm-cli.js"),
            "r",
            "tok",
            &args
        ),
        1i32
    );
    let failed = fake_npm(scratch.path(), 7);
    assert_eq!(
        npm_run_publish(
            &Env::default(),
            &failed,
            Path::new("npm-cli.js"),
            "r",
            "tok",
            &args
        ),
        7i32
    );
    assert_eq!(
        npm_run_publish(
            &Env::default(),
            &scratch.path().join("absent"),
            Path::new("npm-cli.js"),
            "r",
            "tok",
            &args
        ),
        1i32
    );
}

#[cfg(unix)]
#[test]
fn npm_run_publish_reports_a_signal_death_as_failure() {
    let scratch = scratch_dir();
    let args = npm_publish_args(
        Path::new("x.tgz"),
        "latest",
        "public",
        "https://r",
        "required",
    );
    let killed = scratch.path().join("killed");
    dx_testing::executable_script(&killed, "#!/bin/sh\nkill -9 $$\n");
    assert_eq!(
        npm_run_publish(
            &Env::default(),
            &killed,
            Path::new("npm-cli.js"),
            "r",
            "tok",
            &args
        ),
        1i32
    );
}
