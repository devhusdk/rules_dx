use super::configured;
use crate::edit::request::ConfiguredKind;
use crate::edit::request::EditError;
use crate::edit::request::EditPlanOutcome;
use crate::edit::request::UpdateRequest;
use crate::edit::request::WidenVersion;
use crate::pins::{DigestSources, Rewritten};
use dx_ecosystems::UpdateSet;

const OPAM: &str = r#"opam-version: "2.0"
depends: [
  "ocaml" {>= "4.14"}
  "astring" {>= "0.8.5"}
  "cmdliner" {>= "1.1.0" & with-test}
  "alcotest" {with-test & = "1.7.0" & os = "linux"}
  "dune"
  "fmt" {>= "0.8" & < "1.0"}
]
build: ["dune" "build"]
"#;

const JULIA_PROJECT: &str = "name = \"app\"

[deps]
JSON = \"682c06a0\"
Preferences = \"21216c6a\"
Tables = \"bd369af6\"
Dates = \"ade2ca70\"

[compat]
Preferences = \"=1.5.0\" # pinned
Tables = \"1.2\"
Dates = \"1.0, 2\"
julia = \"1.10\"
";

fn opam_request(package: &str, version: &str) -> Result<UpdateRequest, EditError> {
    configured(
        ConfiguredKind::Opam,
        &["app/app.opam"],
        None,
        &format!("set:{package}"),
        version,
    )
}

#[test]
fn opam_edit_keeps_the_operator_and_filters() {
    let request = opam_request("astring", "0.8.10").expect("opam");
    assert_eq!(request.set, UpdateSet::Opam);
    assert_eq!(
        request.plan_edit(OPAM).expect("ge"),
        OPAM.replace("\"0.8.5\"", "\"0.8.10\"")
    );
    let filtered = opam_request("cmdliner", "1.3.0")
        .expect("opam")
        .plan_edit(OPAM)
        .expect("filtered");
    assert_eq!(filtered, OPAM.replace("\"1.1.0\"", "\"1.3.0\""));
    let tail = opam_request("alcotest", "1.8.0~rc1")
        .expect("opam")
        .plan_edit(OPAM)
        .expect("filter first");
    assert_eq!(tail, OPAM.replace("\"1.7.0\"", "\"1.8.0~rc1\""));
}

#[test]
fn opam_refuses_undeclared_and_unconstrained_packages() {
    assert!(matches!(
        opam_request("lwt", "5.7.0").expect("opam").plan_edit(OPAM),
        Err(EditError::NotFound { .. })
    ));
    for package in ["dune", "fmt"] {
        assert!(
            matches!(
                opam_request(package, "1.0.0")
                    .expect("opam")
                    .plan_edit(OPAM),
                Err(EditError::UnsupportedManifest { .. })
            ),
            "{package}"
        );
    }
}

#[test]
fn opam_versions_start_with_a_digit_after_an_optional_v() {
    for good in ["1.2.0", "0.9.0~rc1", "2.0+dev", "5", "v0.17.0"] {
        assert!(opam_request("astring", good).is_ok(), "{good}");
    }
    for bad in ["v", "vv1", "latest", ">=1.0", "1 0"] {
        assert!(opam_request("astring", bad).is_err(), "{bad}");
    }
}

fn julia_edit(package: &str, version: &str) -> Result<String, EditError> {
    configured(
        ConfiguredKind::Julia,
        &["app/Project.toml"],
        None,
        &format!("set:{package}"),
        version,
    )?
    .plan_edit(JULIA_PROJECT)
}

#[test]
fn julia_edit_rewrites_the_compat_entry_keeping_its_operator_and_comment() {
    let request = configured(
        ConfiguredKind::Julia,
        &["app/Project.toml"],
        None,
        "set:Tables",
        "1.4.0",
    )
    .expect("julia");
    assert_eq!(request.set, UpdateSet::Julia);
    assert_eq!(request.target().refresh_selector(), "set:Tables");
    assert_eq!(
        julia_edit("Preferences", "1.6.0").expect("exact"),
        JULIA_PROJECT.replace("\"=1.5.0\"", "\"=1.6.0\"")
    );
    assert_eq!(
        julia_edit("Tables", "1.4.0").expect("bare"),
        JULIA_PROJECT.replace("\"1.2\"", "\"1.4.0\"")
    );
}

#[test]
fn julia_edit_adds_a_missing_compat_entry_and_table() {
    let added = julia_edit("JSON", "0.21.4").expect("add");
    assert_eq!(
        added,
        JULIA_PROJECT.replace(
            "julia = \"1.10\"\n",
            "julia = \"1.10\"\nJSON = \"0.21.4\"\n"
        )
    );
    let no_compat = "[deps]\nJSON = \"682c06a0\"\n";
    let request = configured(
        ConfiguredKind::Julia,
        &["Project.toml"],
        None,
        "set:JSON",
        "0.21.4",
    )
    .expect("julia");
    assert_eq!(
        request.plan_edit(no_compat).expect("table"),
        "[deps]\nJSON = \"682c06a0\"\n\n[compat]\nJSON = \"0.21.4\"\n"
    );
}

#[test]
fn julia_edit_refuses_undeclared_packages_and_range_lists() {
    assert!(matches!(
        julia_edit("Missing", "1.0.0"),
        Err(EditError::NotFound { .. })
    ));
    assert!(matches!(
        julia_edit("julia", "1.11.0"),
        Err(EditError::NotFound { .. })
    ));
    assert!(matches!(
        julia_edit("Dates", "2.0.0"),
        Err(EditError::UnsupportedManifest { .. })
    ));
}

#[test]
fn pins_request_targets_the_file_and_plans_the_resolved_text() {
    let update =
        UpdateRequest::parse("pins:powershell/toolchain/pins.json", "v7.6.0").expect("pins");
    assert_eq!(update.target_manifest(), "powershell/toolchain/pins.json");
    assert_eq!(update.version, WidenVersion::Release("7.6.0".to_owned()));
    assert!(matches!(
        update.plan_edit("{}\n"),
        Err(EditError::PinsUnresolved { .. })
    ));
    let resolved = update.with_resolved_pins(Rewritten {
        sources: DigestSources::default(),
        text: "{\"version\": \"7.6.0\"}\n".to_owned(),
    });
    assert_eq!(
        resolved.plan_edit_outcome("powershell/toolchain/pins.json", "{}\n"),
        Ok(EditPlanOutcome::Changed(
            "{\"version\": \"7.6.0\"}\n".to_owned()
        ))
    );
}

#[test]
fn pins_selectors_refuse_paths_outside_the_workspace() {
    for bad in [
        "pins:../pins.json",
        "pins:/etc/pins.json",
        "pins:a/b.json",
        "pins:a//pins.json",
        "pins:a/pins.json#",
        "pins:a/pins.json#x/y",
        "pins:a/b.json#x",
    ] {
        assert!(UpdateRequest::parse(bad, "1.0.0").is_err(), "{bad}");
    }
    drop(UpdateRequest::parse("pins:a/pins.json", "latest").expect_err("expected an error"));
}

#[test]
fn pins_archive_request_targets_the_file_of_the_archive() {
    let update = UpdateRequest::parse("pins:dart/pins.json#rules_dart", "0.9.2").expect("pins");
    assert_eq!(update.target_manifest(), "dart/pins.json");
    assert_eq!(update.package, "dart/pins.json#rules_dart");
}
