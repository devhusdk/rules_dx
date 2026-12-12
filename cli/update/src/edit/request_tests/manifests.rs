use super::MAVEN_HEAD;
use super::maven_module;
use crate::edit::request::EditError;
use crate::edit::request::EditPlanOutcome;
use crate::edit::request::UpdateRequest;

#[test]
fn edits_rewrite_exactly_one_requirement() {
    let update = UpdateRequest::parse("bazel:.bazelversion", "9.3.0").expect("bazelversion");
    assert_eq!(update.plan_edit("9.2.0\n").expect("edit"), "9.3.0\n");
    assert_eq!(update.plan_edit("9.2.0").expect("edit"), "9.3.0");
    assert!(matches!(
        update.plan_edit("9.2.0\n9.3.0\n"),
        Err(EditError::UnsupportedManifest { .. })
    ));

    let module = "bazel_dep(name = \"rules_rust\", version = \"0.74.0\")\n\
                  bazel_dep(name = \"gazelle\", version = \"0.54.0\")\n";
    let update_2 = UpdateRequest::parse("bazel:rules_rust", "0.75.0").expect("module");
    let widened = update_2.plan_edit(module).expect("edit");
    assert!(
        widened.contains("name = \"rules_rust\", version = \"0.75.0\""),
        "{widened}"
    );
    assert!(
        widened.contains("name = \"gazelle\", version = \"0.54.0\""),
        "{widened}"
    );
    assert!(matches!(
        update_2.plan_edit("bazel_dep(name = \"other\", version = \"1.0.0\")\n"),
        Err(EditError::NotFound { .. })
    ));

    let cargo = "[dependencies]\nanyhow = \"1\"\nserde = \"1\"\n";
    let update_3 = UpdateRequest::parse_grammar("cargo:anyhow", "1.2.3").expect("cargo");
    let widened_2 = update_3.plan_edit(cargo).expect("edit");
    assert!(widened_2.contains("anyhow = \"1.2.3\""), "{widened_2}");
    assert!(widened_2.contains("serde = \"1\""), "{widened_2}");

    let npm =
        "{\n  \"devDependencies\": {\n    \"jest\": \"30.2.0\",\n    \"vue\": \"3.5.42\"\n  }\n}\n";
    let update_4 = UpdateRequest::parse_grammar("npm:jest", "30.3.0").expect("npm");
    let widened_3 = update_4.plan_edit(npm).expect("edit");
    assert!(widened_3.contains("\"jest\": \"30.3.0\""), "{widened_3}");
    assert!(widened_3.contains("\"vue\": \"3.5.42\""), "{widened_3}");
    assert!(matches!(
        update_4.plan_edit("{\n}\n"),
        Err(EditError::NotFound { .. })
    ));

    let gomod = "module example.com/root\n\nrequire example.com/mod v1.2.3\n";
    let update_5 = UpdateRequest::parse_grammar("go:example.com/mod", "1.3.0").expect("go");
    let widened_4 = update_5.plan_edit(gomod).expect("edit");
    assert!(widened_4.contains("example.com/mod v1.3.0"), "{widened_4}");

    let module_2 = maven_module(
        "        \"junit:junit:4.13.2\",\n        \"org.junit.jupiter:junit-jupiter-api:6.1.3\",\n",
    );
    let update_6 = UpdateRequest::parse_grammar("maven:junit:junit", "4.13.3").expect("maven");
    let widened_5 = update_6.plan_edit(&module_2).expect("edit");
    assert!(widened_5.contains("\"junit:junit:4.13.3\""), "{widened_5}");
    assert!(
        widened_5.contains("\"org.junit.jupiter:junit-jupiter-api:6.1.3\""),
        "{widened_5}"
    );
    assert!(matches!(
        update_6.plan_edit(&maven_module("")),
        Err(EditError::NotFound { .. })
    ));

    let paket = "source https://api.nuget.org/v3/index.json\nframework: net10.0\n\nnuget FSharp.Core 10.1.201\nnuget xunit.v3 4.0.0\n";
    let update_7 = UpdateRequest::parse_grammar("nuget:FSharp.Core", "10.1.202").expect("nuget");
    let widened_6 = update_7.plan_edit(paket).expect("edit");
    assert!(
        widened_6.contains("nuget FSharp.Core 10.1.202"),
        "{widened_6}"
    );
    assert!(widened_6.contains("nuget xunit.v3 4.0.0"), "{widened_6}");
    assert!(matches!(
        update_7.plan_edit("source https://api.nuget.org/v3/index.json\n"),
        Err(EditError::NotFound { .. })
    ));
}

fn paket_edit(line: &str) -> Result<String, EditError> {
    let update = UpdateRequest::parse_grammar("nuget:Newtonsoft.Json", "13.0.3")?;
    update.plan_edit(&format!(
        "source https://api.nuget.org/v3/index.json\n{line}\nnuget Other.Pkg >= 1.0.0\n"
    ))
}

#[test]
fn paket_requirements_are_replaced_as_structured_syntax() {
    let cases = [
        (
            "nuget Newtonsoft.Json 12.0.0",
            "nuget Newtonsoft.Json 13.0.3",
        ),
        (
            "nuget Newtonsoft.Json >= 12.0.0",
            "nuget Newtonsoft.Json 13.0.3",
        ),
        (
            "nuget Newtonsoft.Json >=12.0.0",
            "nuget Newtonsoft.Json 13.0.3",
        ),
        (
            "nuget Newtonsoft.Json ~> 12.0",
            "nuget Newtonsoft.Json 13.0.3",
        ),
        (
            "nuget Newtonsoft.Json >= 12.0.0 < 14.0.0",
            "nuget Newtonsoft.Json 13.0.3",
        ),
        (
            "nuget Newtonsoft.Json >= 12.0.0 prerelease",
            "nuget Newtonsoft.Json 13.0.3 prerelease",
        ),
        (
            "nuget Newtonsoft.Json ~> 12.0 storage: none, copy_local: false # keep 12.0",
            "nuget Newtonsoft.Json 13.0.3 storage: none, copy_local: false # keep 12.0",
        ),
        (
            "  NuGet newtonsoft.json >= 12.0.0 # keep",
            "  NuGet newtonsoft.json 13.0.3 # keep",
        ),
    ];
    for (before, after) in cases {
        let edited = paket_edit(before).unwrap_or_else(|err| panic!("{before}: {err:?}"));
        let expected = format!(
            "source https://api.nuget.org/v3/index.json\n{after}\nnuget Other.Pkg >= 1.0.0\n"
        );
        assert_eq!(edited, expected, "{before}");
    }
}

#[test]
fn paket_edits_touch_only_the_selected_group_declaration() {
    let update = UpdateRequest::parse_grammar("nuget:Newtonsoft.Json", "13.0.3").expect("nuget");
    let paket =
        "group Build\n  nuget Newtonsoft.Json >= 12.0.0\n\ngroup Main\n  nuget Other.Pkg ~> 1.0\n";
    assert_eq!(
        update.plan_edit(paket).expect("edit"),
        "group Build\n  nuget Newtonsoft.Json 13.0.3\n\ngroup Main\n  nuget Other.Pkg ~> 1.0\n"
    );
    let paket_2 = "nuget Newtonsoft.Json >= 12.0.0\ngroup Build\n  nuget Newtonsoft.Json ~> 12.0\n";
    assert!(matches!(
        update.plan_edit(paket_2),
        Err(EditError::Ambiguous { count: 2, .. })
    ));
}

#[test]
fn paket_malformed_requirements_fail_without_edits() {
    for line in [
        "nuget Newtonsoft.Json",
        "nuget Newtonsoft.Json >=",
        "nuget Newtonsoft.Json >= >= 1.0",
        "nuget Newtonsoft.Json >= 12.0.0 < ",
        "nuget Newtonsoft.Json storage: none",
        "nuget Newtonsoft.Json >= 12.0.0 || 13.0",
        "nuget Newtonsoft.Json >=1.0$",
    ] {
        assert!(
            matches!(paket_edit(line), Err(EditError::UnsupportedManifest { .. })),
            "{line}"
        );
    }
}

#[test]
fn maven_and_nuget_edits_fail_closed_on_ambiguous_and_prefixes() {
    let module = maven_module("        \"junit:junit:4.13.2\",\n        \"junit:junit:4.13.2\",\n");
    let update = UpdateRequest::parse_grammar("maven:junit:junit", "4.13.3").expect("maven");
    assert!(matches!(
        update.plan_edit(&module),
        Err(EditError::Ambiguous { count: 2, .. })
    ));
    let module_2 = maven_module("        \"junit:junit-jupiter:1.0.0\",\n");
    assert!(matches!(
        update.plan_edit(&module_2),
        Err(EditError::NotFound { .. })
    ));
    let paket = "nuget FSharp.Core 10.1.201\nnuget FSharp.Core 10.1.201\n";
    let update_2 = UpdateRequest::parse_grammar("nuget:FSharp.Core", "10.1.202").expect("nuget");
    assert!(matches!(
        update_2.plan_edit(paket),
        Err(EditError::Ambiguous { count: 2, .. })
    ));
    let paket_2 = "nuget xunit.v3.assert 4.0.0\n";
    let update_3 = UpdateRequest::parse_grammar("nuget:xunit.v3", "4.0.1").expect("nuget prefix");
    assert!(matches!(
        update_3.plan_edit(paket_2),
        Err(EditError::NotFound { .. })
    ));
}

#[test]
fn cargo_toml_preserves_format_and_fails_closed() {
    let update = UpdateRequest::parse_grammar("cargo:anyhow", "1.2.3").expect("cargo");

    let cargo = "[dependencies]\nanyhow = { version = \"1\", features = [\"derive\"] } # keep\nserde = \"1\"\n";
    let widened = update.plan_edit(cargo).expect("inline");
    assert!(
        widened.contains("anyhow = { version = \"1.2.3\""),
        "{widened}"
    );
    assert!(widened.contains("features = [\"derive\"]"), "{widened}");
    assert!(widened.contains("# keep"), "{widened}");
    assert!(widened.contains("serde = \"1\""), "{widened}");

    let cargo_2 = "[dependencies.anyhow]\nversion = \"1\"\nfeatures = [\"derive\"]\n";
    let widened_2 = update.plan_edit(cargo_2).expect("table");
    assert!(widened_2.contains("version = \"1.2.3\""), "{widened_2}");
    assert!(widened_2.contains("features ="), "{widened_2}");

    let cargo_3 = "[dev-dependencies]\nanyhow = \"1\"\n";
    let widened_3 = update.plan_edit(cargo_3).expect("dev");
    assert!(widened_3.contains("anyhow = \"1.2.3\""), "{widened_3}");

    let cargo_4 = "[dependencies]\nanyhow = \"1\"\n[dev-dependencies]\nanyhow = \"1\"\n";
    assert!(matches!(
        update.plan_edit(cargo_4),
        Err(EditError::Ambiguous { count: 2, .. })
    ));

    let cargo_5 = "[dependencies]\nanyhow = { git = \"https://example.com/repo\", tag = \"v1\" }\n";
    assert!(matches!(
        update.plan_edit(cargo_5),
        Err(EditError::UnsupportedManifest { .. })
    ));
    let cargo_6 = "[dependencies]\nanyhow = { path = \"../anyhow\" }\n";
    assert!(matches!(
        update.plan_edit(cargo_6),
        Err(EditError::UnsupportedManifest { .. })
    ));

    let cargo_7 = "[dependencies]\nanyhow = { workspace = true }\n";
    assert!(matches!(
        update.plan_edit(cargo_7),
        Err(EditError::UnsupportedManifest { .. })
    ));
    let cargo_8 = "[dependencies]\nanyhow = { optional = true }\n";
    assert!(matches!(
        update.plan_edit(cargo_8),
        Err(EditError::UnsupportedManifest { .. })
    ));

    assert!(matches!(
        update.plan_edit("[dependencies\nanyhow = "),
        Err(EditError::UnsupportedManifest { .. })
    ));
    assert!(matches!(
        update.plan_edit("[dependencies]\nserde = \"1\"\n"),
        Err(EditError::NotFound { .. })
    ));
}

#[test]
fn cargo_boundary_prefers_exact_table_key() {
    let update = UpdateRequest::parse_grammar("cargo:anyhow", "1.2.3").expect("cargo");
    let cargo = "[dependencies]\nmy-anyhow = \"1\"\n";
    assert!(matches!(
        update.plan_edit(cargo),
        Err(EditError::NotFound { .. })
    ));
    let cargo_2 = "[dependencies]\nmy-anyhow = \"1\"\nanyhow = \"1\"\n";
    let widened = update.plan_edit(cargo_2).expect("exact");
    assert!(widened.contains("anyhow = \"1.2.3\""), "{widened}");
    assert!(widened.contains("my-anyhow = \"1\""), "{widened}");
}

#[test]
fn module_bazel_edits_one_literal_version_token() {
    let update = UpdateRequest::parse("bazel:rules_rust", "0.75.0").expect("module");
    for (before, after) in [
        (
            "bazel_dep(name = \"rules_rust\",version=\"0.74.0\")\n",
            "bazel_dep(name = \"rules_rust\",version=\"0.75.0\")\n",
        ),
        (
            "bazel_dep(name = \"rules_rust\", version   =   \"0.74.0\")\n",
            "bazel_dep(name = \"rules_rust\", version   =   \"0.75.0\")\n",
        ),
        (
            "bazel_dep(\n    version = '0.74.0',  # (pinned)\n    name = 'rules_rust',\n)\n",
            "bazel_dep(\n    version = '0.75.0',  # (pinned)\n    name = 'rules_rust',\n)\n",
        ),
        (
            "# bazel_dep(name = \"rules_rust\", version = \"0.1.0\")\nX = \"bazel_dep(name = 'rules_rust', version = '0.2.0')\"\nbazel_dep(name = \"rules_rust\", version = \"\"\"0.74.0\"\"\", dev_dependency = [1, (2)] != [])\n",
            "# bazel_dep(name = \"rules_rust\", version = \"0.1.0\")\nX = \"bazel_dep(name = 'rules_rust', version = '0.2.0')\"\nbazel_dep(name = \"rules_rust\", version = \"\"\"0.75.0\"\"\", dev_dependency = [1, (2)] != [])\n",
        ),
    ] {
        assert_eq!(
            update
                .plan_edit_outcome(update.target_manifest(), before)
                .expect(before),
            EditPlanOutcome::Changed(after.to_owned())
        );
        assert_eq!(
            update
                .plan_edit_outcome(update.target_manifest(), after)
                .expect(after),
            EditPlanOutcome::Unchanged
        );
    }
    for (source, reason) in [
        (
            "bazel_dep(name = \"rules_rust\", version = V)\n",
            "bazel_dep \"rules_rust\" at line 1 has a computed version",
        ),
        (
            "bazel_dep(name = \"rules_rust\")\n",
            "bazel_dep \"rules_rust\" at line 1 has no version",
        ),
        (
            "bazel_dep(name = NAME, version = \"0.74.0\")\n",
            "bazel_dep at line 1 has no literal name",
        ),
    ] {
        assert_eq!(
            update.plan_edit(source),
            Err(EditError::UnsupportedManifest {
                manifest: "MODULE.bazel".to_owned(),
                reason: reason.to_owned(),
            }),
            "{source}"
        );
    }
    assert!(matches!(
        update.plan_edit("bazel_dep(name = \"rules_rust\", version = \"0.74.0\"\n"),
        Err(EditError::UnsupportedManifest { manifest, reason })
            if manifest == "MODULE.bazel" && reason.contains("does not parse")
    ));
    assert!(matches!(
        update.plan_edit("# bazel_dep(name = \"rules_rust\", version = \"0.74.0\")\n"),
        Err(EditError::NotFound { .. })
    ));
}

#[test]
fn npm_layouts_change_only_the_selected_requirement() {
    let update = UpdateRequest::parse_grammar("npm:lodash", "4.17.21").expect("npm");
    for (before, after) in [
        (
            r#"{"name":"demo","dependencies":{"lodash":"4.17.20"}}"#,
            r#"{"name":"demo","dependencies":{"lodash":"4.17.21"}}"#,
        ),
        (
            "{\n  \"name\": \"demo\",\n  \"dependencies\": {\n    \"lodash\": \"4.17.20\"\n  }\n}\n",
            "{\n  \"name\": \"demo\",\n  \"dependencies\": {\n    \"lodash\": \"4.17.21\"\n  }\n}\n",
        ),
        (
            "{\"name\":\"lodash\",\"scripts\":{\"lodash\":\"x\"},\"devDependencies\":{\n\"lodash\"\n:\n\"^4\"}}",
            "{\"name\":\"lodash\",\"scripts\":{\"lodash\":\"x\"},\"devDependencies\":{\n\"lodash\"\n:\n\"4.17.21\"}}",
        ),
    ] {
        assert_eq!(update.plan_edit(before).expect("edit"), after, "{before}");
    }
}

#[test]
fn npm_rejects_ambiguous_malformed_and_unselected_shapes() {
    let update = UpdateRequest::parse_grammar("npm:lodash", "4.17.21").expect("npm");
    for source in [
        r#"{"dependencies":{"lodash":"1","lodash":"2"}}"#,
        r#"{"dependencies":{"lodash":"1"},"devDependencies":{"lodash":"2"}}"#,
    ] {
        assert!(
            matches!(update.plan_edit(source), Err(EditError::Ambiguous { .. })),
            "{source}"
        );
    }
    for source in [
        r#"{"dependencies":{"lodash":"1"},"dependencies":{"x":"1"}}"#,
        r#"{"dependencies":{"lodash":1}}"#,
        r#"{"dependencies":{"lodash":"1"}"#,
        "[]",
        r#"{"dependencies":[]}"#,
    ] {
        assert!(
            matches!(
                update.plan_edit(source),
                Err(EditError::UnsupportedManifest { .. })
            ),
            "{source}"
        );
    }
    for source in [
        r#"{"name":"lodash","scripts":{"lodash":"1"}}"#,
        r#"{"dependencies":{"other":"1"}}"#,
    ] {
        assert!(
            matches!(update.plan_edit(source), Err(EditError::NotFound { .. })),
            "{source}"
        );
    }
}

#[test]
fn maven_update_keeps_packaging_and_classifier() {
    let update = UpdateRequest::parse_grammar("maven:g:a", "2.0.0").expect("maven");
    for (old, new) in [
        ("g:a:1.0.0", "g:a:2.0.0"),
        ("g:a:jar:1.0.0", "g:a:jar:2.0.0"),
        ("g:a:jar:tests:1.0.0", "g:a:jar:tests:2.0.0"),
    ] {
        for quote in ['"', '\''] {
            let module = maven_module(&format!(
                "        # \"g:a:0.0.1\"\n        \"x:y:1\",\n        {quote}{old}{quote},  # \"g:a:0.0.2\"\n"
            ));
            let expected = maven_module(&format!(
                "        # \"g:a:0.0.1\"\n        \"x:y:1\",\n        {quote}{new}{quote},  # \"g:a:0.0.2\"\n"
            ));
            assert_eq!(update.plan_edit(&module).expect("edit"), expected);
        }
    }
    let compact =
        format!("{MAVEN_HEAD}maven.install(artifacts = [\"g:a:jar:tests:1.0.0\", \"x:y:1\"])\n");
    assert_eq!(
        update.plan_edit(&compact).expect("edit"),
        format!("{MAVEN_HEAD}maven.install(artifacts = [\"g:a:jar:tests:2.0.0\", \"x:y:1\"])\n")
    );
}

#[test]
fn maven_update_rejects_malformed_dynamic_and_ambiguous_without_output() {
    let update = UpdateRequest::parse_grammar("maven:g:a", "2.0.0").expect("maven");
    for artifacts in [
        "\"g:a\"",
        "\"g:a:\"",
        "\"g:a:jar:c:1:extra\"",
        "\"g:a::1.0\"",
    ] {
        let module = format!("{MAVEN_HEAD}maven.install(artifacts = [{artifacts}])\n");
        assert!(
            matches!(
                update.plan_edit(&module),
                Err(EditError::UnsupportedManifest { .. })
            ),
            "{artifacts}"
        );
    }
    for module in [
        format!("{MAVEN_HEAD}maven.install(artifacts = ARTIFACTS)\n"),
        format!("{MAVEN_HEAD}maven.install(artifacts = [\"g:a:\" + V])\n"),
        format!("{MAVEN_HEAD}maven.install(artifacts = [\"g:a:1.0\"] + EXTRA)\n"),
    ] {
        assert!(
            matches!(
                update.plan_edit(&module),
                Err(EditError::UnsupportedManifest { .. })
            ),
            "{module}"
        );
    }
    let multiple = format!(
        "{MAVEN_HEAD}maven.install(artifacts = [\"g:a:1.0\"])\nmaven.install(artifacts = [\"g:a:jar:tests:1.0\"])\n"
    );
    assert!(matches!(
        update.plan_edit(&multiple),
        Err(EditError::Ambiguous { count: 2, .. })
    ));
    let commented = format!("{MAVEN_HEAD}maven.install(artifacts = [])  # \"g:a:1.0\"\n");
    assert!(matches!(
        update.plan_edit(&commented),
        Err(EditError::NotFound { .. })
    ));
}

#[test]
fn go_update_edits_the_requirement_not_the_comment() {
    let update = UpdateRequest::parse_grammar("go:example.com/pkg", "1.2.0").expect("go");
    let input = "module example.com/app\nrequire example.com/pkg v1.0.0 // pinned after v0.9.0\n";
    assert_eq!(
        update.plan_edit(input).expect("edit"),
        "module example.com/app\nrequire example.com/pkg v1.2.0 // pinned after v0.9.0\n"
    );
}

#[test]
fn go_update_ignores_replace_and_exclude_and_rejects_malformed_files() {
    let update = UpdateRequest::parse_grammar("go:example.com/pkg", "1.2.0").expect("go");
    let input = "module example.com/app\nreplace example.com/pkg => example.com/fork v1.0.0\nexclude example.com/pkg v1.1.0\n";
    assert!(matches!(
        update.plan_edit(input),
        Err(EditError::NotFound { .. })
    ));
    assert!(matches!(
        update.plan_edit("module example.com/app\nrequire (\n\texample.com/pkg v1.0.0\n"),
        Err(EditError::UnsupportedManifest { .. })
    ));
    let both = "module example.com/app\nrequire example.com/pkg v1.0.0\nrequire (\n\texample.com/pkg v1.1.0\n)\n";
    assert!(matches!(
        update.plan_edit(both),
        Err(EditError::Ambiguous { count: 2, .. })
    ));
}
