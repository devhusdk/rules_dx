use crate::Env;
use crate::api_compat::{ApiCheckMode, Outcome, conclude};
use crate::config::stdout_line;
use crate::maven::api::{japicmp_changes, maven_api_compare};
use crate::resolve_runfile;
use crate::tempfile_stage_dir;
use crate::test_support::{runfiles_env, stub_tool};
use std::env;
use std::fs;

#[test]
fn maven_api_compare_lists_japicmp_changes() {
    let scratch = tempfile_stage_dir("maven-api-test-").expect("scratch");
    let java = stub_tool(&scratch, "japicmp-removed");
    let log = scratch.join("args");
    let japicmp = scratch.join("japicmp.jar");
    let jar = scratch.join("new.jar");
    let old_jar = scratch.join("old.jar");
    fs::write(&old_jar, b"old").expect("old jar");
    let outcome = maven_api_compare(&Env::default(), (&java, &japicmp), "1.2.0", &jar, &old_jar)
        .expect("ran");
    assert_eq!(
        outcome,
        Outcome::Compared {
            previous: "1.2.0".to_owned(),
            changes: vec!["---! REMOVED METHOD: PUBLIC(-) void gone()".to_owned()],
        }
    );
    let logged = fs::read_to_string(&log).expect("args");
    for flag in [
        "--only-incompatible",
        "--error-on-binary-incompatibility",
        "--error-on-source-incompatibility",
        "--ignore-missing-classes",
    ] {
        assert!(logged.contains(flag), "{logged}");
    }
    dx_atomic_fs::discard_dir(&scratch);
}

#[test]
fn maven_api_compare_with_real_japicmp() {
    let Some(java) = env::var("MAVEN_API_JAVA")
        .ok()
        .filter(|item| !item.is_empty())
    else {
        stdout_line(format_args!(
            "skipped: run under Bazel for the managed JDK and the japicmp pin"
        ));
        return;
    };
    let resolve = |name: &str| {
        let rloc = env::var(name).expect(name);
        resolve_runfile(&runfiles_env(&[]), &rloc).expect(name)
    };
    let java_next = java
        .split_whitespace()
        .find(|path| path.ends_with("/bin/java") || path.ends_with("/bin/java.exe"))
        .expect("the runtime lists bin/java");
    let java_checked = resolve_runfile(&runfiles_env(&[]), java_next).expect("java");
    let japicmp = resolve("JAPICMP_JAR");
    let old_jar = resolve("MAVEN_API_OLD_JAR");
    let new_jar = resolve("MAVEN_API_NEW_JAR");
    let outcome = maven_api_compare(
        &Env::default(),
        (&java_checked, &japicmp),
        "1.2.0",
        &new_jar,
        &old_jar,
    )
    .expect("ran");
    let fail = ApiCheckMode::Fail;
    let refused = conclude("maven_deploy", fail, "1.3.0", outcome)
        .expect_err("minor refused")
        .to_string();
    assert!(refused.contains("1.2.0 -> 1.3.0"), "{refused}");
    let outcome_next = maven_api_compare(
        &Env::default(),
        (&java_checked, &japicmp),
        "1.2.0",
        &new_jar,
        &old_jar,
    )
    .expect("ran");
    conclude("maven_deploy", fail, "2.0.0", outcome_next).expect("a major bump allows the removal");
}

#[test]
fn japicmp_changes_skip_class_headers() {
    let out = "***! MODIFIED CLASS: PUBLIC a.B\n    ---! REMOVED METHOD: PUBLIC(-) void x()\n    ***! MODIFIED METHOD: PUBLIC void y()\n";
    assert_eq!(japicmp_changes(out).len(), 2);
}
