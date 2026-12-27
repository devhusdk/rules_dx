use super::parse;
use crate::CargoHub;
use crate::MavenInstall;
use crate::ModuleError;
use crate::RepinPolicy;

fn hub_view(hub: &CargoHub<'_>) -> (String, Option<String>, Option<String>, usize) {
    (
        hub.name.to_owned(),
        hub.cargo_lock.map(str::to_owned),
        hub.cargo_toml.map(str::to_owned),
        hub.line,
    )
}

#[test]
fn cargo_hubs_follow_the_rules_rs_crate_extension() {
    let source = "bazel_dep(name = \"rules_rs\", version = \"0.2.6\")\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.annotation(crate = \"blake3\")\ncrate.from_cargo(\n    name = \"dx_crates\",\n    cargo_lock = \"//rust/tests/fixtures/hello:Cargo.lock\",\n    cargo_toml = \"//:Cargo.toml\",\n)\ncrate.from_cargo(name = \"other\", cargo_toml = \"//x:Cargo.toml\")\nfake = use_extension(\"@fake//rs:extensions.bzl\", \"crate\")\nfake.from_cargo(name = \"no\", cargo_toml = \"//no:Cargo.toml\")\nold = use_extension(\"@rules_rust//crate_universe:extensions.bzl\", \"crate\")\nold.from_cargo(name = \"no\", cargo_lockfile = \"//:Cargo.lock\")\n";
    let file = parse(source);
    let hubs: Vec<_> = file
        .cargo_hubs()
        .expect("hubs")
        .iter()
        .map(hub_view)
        .collect();
    assert_eq!(
        hubs,
        [
            (
                "dx_crates".to_owned(),
                Some("//rust/tests/fixtures/hello:Cargo.lock".to_owned()),
                Some("//:Cargo.toml".to_owned()),
                4,
            ),
            (
                "other".to_owned(),
                None,
                Some("//x:Cargo.toml".to_owned()),
                9,
            ),
        ]
    );
    let aliased = parse(
        "bazel_dep(name = \"rules_rs\", version = \"0.2.6\", repo_name = \"rr\")\nc = use_extension(extension_bzl_file = \"@rr//rs:extensions.bzl\", extension_name = \"crate\")\nc.from_cargo(name = \"h\", cargo_lock = \"//:Cargo.lock\", cargo_toml = \"//:Cargo.toml\")\n",
    );
    assert_eq!(
        aliased
            .cargo_hubs()
            .expect("alias")
            .iter()
            .map(hub_view)
            .collect::<Vec<_>>(),
        [(
            "h".to_owned(),
            Some("//:Cargo.lock".to_owned()),
            Some("//:Cargo.toml".to_owned()),
            3,
        )]
    );
    assert_eq!(
        parse("bazel_dep(name = \"rules_rs\", version = \"0.2.6\")\n").cargo_hubs(),
        Ok(Vec::new())
    );
    for (text, line) in [
        (
            "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"h\", cargo_toml = TOML)\n",
            2,
        ),
        (
            "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\n\ncrate.from_cargo(name = \"h\", cargo_toml = \"//\" + P)\n",
            3,
        ),
        (
            "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"h\", cargo_lock = LOCK)\n",
            2,
        ),
        (
            "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = NAME)\n",
            2,
        ),
        (
            "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(**KW)\n",
            2,
        ),
    ] {
        assert_eq!(
            parse(text).cargo_hubs(),
            Err(ModuleError::ComputedCargoHub { line }),
            "{text}"
        );
    }
}

#[test]
fn cargo_hub_visible_name() {
    let head = "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\n";
    let hub = |import: &str| {
        let source = format!(
            "{head}crate.from_cargo(name = \"dx_crates\", cargo_lock = \"//:Cargo.lock\", cargo_toml = \"//:Cargo.toml\")\n{import}"
        );
        let file = parse(&source);
        let hubs = file.cargo_hubs().expect("hubs");
        file.cargo_apparent(&hubs[0]).map(str::to_owned)
    };
    assert_eq!(
        hub("use_repo(crate, \"dx_crates\")\n"),
        Some("dx_crates".to_owned())
    );
    assert_eq!(
        hub("use_repo(crate, crates = \"dx_crates\")\n"),
        Some("crates".to_owned())
    );
    assert_eq!(
        hub("use_repo(crate, \"other\")\nuse_repo(other, \"dx_crates\")\n"),
        None
    );
    assert_eq!(hub(""), None);
}

#[test]
fn maven_installs_follow_the_rules_dx_extensions() {
    for (label, name) in [
        ("//java/private/quality:extensions.bzl", "quality_maven"),
        (
            "@rules_dx//java/private/quality:extensions.bzl",
            "quality_maven",
        ),
        ("//java:extensions.bzl", "maven"),
        ("@rules_dx//java:extensions.bzl", "maven"),
    ] {
        let file = parse(&format!(
            "tools = use_extension(\"{label}\", \"{name}\")\ntools.from_toml(name = \"pmd\", libs_versions_toml = \"//p:libs.versions.toml\")\ntools.install(name = \"pmd\", lock_file = \"//p:maven_install.json\")\n"
        ));
        assert_eq!(file.maven_from_tomls(), [("pmd", "//p:libs.versions.toml")]);
        let installs = file.maven_installs().expect("installs");
        assert_eq!(
            installs
                .iter()
                .map(|install| (install.name, install.lock_file))
                .collect::<Vec<_>>(),
            [("pmd", Some("//p:maven_install.json"))]
        );
    }
}

#[test]
fn maven_installs_follow_the_rules_jvm_external_extension() {
    let source = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(\n    artifacts = [\"a:b:1\"],\n    lock_file = \"//:maven_install.json\",\n)\nmaven.install(name = \"tool\", lock_file = \"//t:lock.json\", fail_if_repin_required = False)\nmaven.install(name = \"c\", fail_if_repin_required = FLAG)\nmaven.install(name = \"d\", fail_if_repin_required = True)\nfake = use_extension(\"@fake//:extensions.bzl\", \"maven\")\nfake.install(name = \"no\")\n";
    let view = |i: &MavenInstall<'_>| {
        (
            i.name.to_owned(),
            i.lock_file.map(str::to_owned),
            i.fail_if_repin_required,
            i.line,
        )
    };
    let file = parse(source);
    let installs = file.maven_installs().expect("installs");
    assert_eq!(
        installs.iter().map(view).collect::<Vec<_>>(),
        [
            (
                "maven".to_owned(),
                Some("//:maven_install.json".to_owned()),
                RepinPolicy::Unset,
                2
            ),
            (
                "tool".to_owned(),
                Some("//t:lock.json".to_owned()),
                RepinPolicy::False,
                6
            ),
            ("c".to_owned(), None, RepinPolicy::Computed, 7),
            ("d".to_owned(), None, RepinPolicy::True, 8),
        ]
    );
    for (text, line) in [
        (
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = N)\n",
            2,
        ),
        (
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(lock_file = L)\n",
            2,
        ),
        (
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(**KW)\n",
            2,
        ),
    ] {
        assert_eq!(
            parse(text).maven_installs(),
            Err(ModuleError::ComputedMavenHub { line }),
            "{text}"
        );
    }
}
