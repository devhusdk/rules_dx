use super::test_support::Harness;
use dx_ecosystems::Ecosystem;

#[test]
fn update_without_dependency_sets_reports_none() {
    let harness = Harness::new("update-no-sets");
    let (code, _, err) = harness.run(&["update"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("no dependency sets"), "{err}");
}

#[test]
fn update_says_that_a_builtin_name_is_not_a_set() {
    let harness = Harness::new("update-builtin");
    for args in [
        ["update", "github-actions"].as_slice(),
        &["update", "--apply", "containers:alpine"],
    ] {
        let (code, _, err) = harness.run(args);
        assert_eq!(code, 2i32, "{err}");
        let builtin = args.last().copied().unwrap_or_default();
        assert!(
            err.contains(&format!("run `dx update --outdated {builtin}`")),
            "{err}"
        );
    }
}

#[test]
fn update_names_a_manifest_without_a_lock() {
    let harness = Harness::new("update-unlocked");
    harness.write_source(
        Ecosystem::Cargo.manifest_name(),
        "[package]\nname = \"app\"\n",
    );
    let (code, _, err) = harness.run(&["update"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(
        err.contains(&format!(
            "no lock yet for {}; run dx generate --apply",
            Ecosystem::Cargo.manifest_name()
        )),
        "{err}"
    );
}
