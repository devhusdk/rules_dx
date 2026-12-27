use super::parse;
use crate::ModuleError;
use crate::Str;
use crate::Value;
use crate::load_labels;
use crate::loaded_calls;
use alloc::collections::BTreeSet;

#[test]
fn calls_read_literals_bindings_and_repo_aliases() {
    let source = "module(name = \"root\")\n\nbazel_dep(name = \"rules_jvm_external\", version = \"7.1\", repo_name = \"jvm\")\nbazel_dep(name = \"rules_cc\", version = \"0.2.22\")\n\nrust = use_extension(\"@rules_rust//rust:extensions.bzl\", \"rust\")\nrust.toolchain(\n    edition = \"2021\",\n    versions = [\"1.98.0\", VERSION],\n)\nuse_repo(rust, \"rust_toolchains\")\n";
    let file = parse(source);
    let names: Vec<&str> = file.calls().iter().map(|call| call.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "module",
            "bazel_dep",
            "bazel_dep",
            "use_extension",
            "rust.toolchain",
            "use_repo"
        ]
    );
    assert_eq!(file.repo_name("rules_jvm_external"), Some("jvm"));
    assert_eq!(file.repo_name("rules_cc"), Some("rules_cc"));
    assert_eq!(file.repo_name("missing"), None);
    let extension = &file.calls()[3];
    assert_eq!(extension.binding.as_deref(), Some("rust"));
    assert_eq!(extension.line, 6);
    let toolchain = &file.calls()[4];
    assert_eq!(toolchain.str("edition"), Some("2021"));
    assert_eq!(toolchain.str("versions"), None);
    assert_eq!(toolchain.str_list("versions"), ["1.98.0"]);
    assert_eq!(toolchain.str_list("edition"), Vec::<&str>::new());
    let start = source.rfind("\"rust_toolchains\"").expect("repo");
    assert_eq!(
        file.calls()[5].positional,
        [
            Value::Ident("rust".to_owned()),
            Value::Str(Str {
                span: start..start + "\"rust_toolchains\"".len(),
                value: "rust_toolchains".to_owned(),
            }),
        ]
    );
    assert_eq!(
        file.bazel_dep_version("rules_cc")
            .map(|value_value| value_value.value.as_str()),
        Ok("0.2.22")
    );
}

#[test]
fn a_repository_name_is_found_whatever_defines_it() {
    for source in [
        "module(name = \"hub\")\n",
        "module(name = \"hub\", repo_name = \"\")\n",
        "module(name = \"app\", repo_name = \"hub\")\n",
        "bazel_dep(name = \"hub\", version = \"1\")\n",
        "bazel_dep(name = \"dep\", version = \"1\", repo_name = \"hub\")\n",
        "use_repo(ext, \"other\", \"hub\")\n",
        "use_repo(ext, hub = \"other\")\n",
        "archive = use_repo_rule(\"@tools//:http.bzl\", \"archive\")\narchive(name = \"hub\")\n",
    ] {
        assert!(parse(source).defines_repo("hub"), "{source}");
    }
    for source in [
        "",
        "module(name = \"hub\", repo_name = \"app\")\n",
        "bazel_dep(name = \"hub\", version = \"1\", repo_name = \"dep\")\n",
        "bazel_dep(name = \"hub\", version = \"1\", repo_name = None)\n",
        "use_repo(hub, \"other\")\n",
        "use_repo(ext, other = \"hub\")\n",
        "ext.tag(name = \"hub\")\n",
    ] {
        assert!(!parse(source).defines_repo("hub"), "{source}");
    }
}

#[test]
fn maven_artifacts_follow_the_rules_jvm_external_extension() {
    let source = "bazel_dep(name = \"rules_jvm_external\", version = \"7.1\", repo_name = \"jvm\")\n\nmvn = use_extension(\n    \"@jvm//:extensions.bzl\",\n    \"maven\",\n)\nmvn.install(\n    artifacts = [\n        \"junit:junit:4.13.2\",  # \"fake:dep:1.0\"\n        'org.example:demo:jar:tests:1.0.0',\n    ],\n    repositories = [\"https://repo1.maven.org/maven2\"],\n)\nmvn.install(name = \"other\")\nother = use_extension(\"@other//:extensions.bzl\", \"maven\")\nother.install(artifacts = [\"no:no:1\"])\nmaven.install(artifacts = [\"no:no:2\"])\n";
    let file = parse(source);
    let artifacts = file.maven_artifacts().expect("artifacts");
    let values: Vec<&str> = artifacts
        .iter()
        .map(|left_value| left_value.value.as_str())
        .collect();
    assert_eq!(
        values,
        ["junit:junit:4.13.2", "org.example:demo:jar:tests:1.0.0"]
    );
    let edited = file
        .replace(artifacts[1], "org.example:demo:jar:tests:2.0.0")
        .expect("edit");
    assert_eq!(
        edited,
        source.replace(
            "'org.example:demo:jar:tests:1.0.0'",
            "'org.example:demo:jar:tests:2.0.0'"
        )
    );
    let keyword = parse(
        "maven = use_extension(extension_bzl_file = \"@rules_jvm_external//:extensions.bzl\", extension_name = \"maven\")\nmaven.install(artifacts = [\"a:b:1\"])\n",
    );
    assert_eq!(
        keyword.maven_artifacts().expect("keyword")[0].value,
        "a:b:1"
    );
    for (text, line) in [
        (
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(artifacts = ARTIFACTS)\n",
            2,
        ),
        (
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\n\nmaven.install(artifacts = [\"a:b:\" + V])\n",
            3,
        ),
        (
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(**KW)\n",
            2,
        ),
    ] {
        assert_eq!(
            parse(text).maven_artifacts(),
            Err(ModuleError::ComputedArtifacts { line }),
            "{text}"
        );
    }
}

#[test]
fn maven_artifacts_of_returns_only_the_named_install() {
    let source = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(artifacts = [\"junit:junit:4.13.2\"])\nmaven.install(name = \"other\", artifacts = [\"junit:junit:4.12\", \"a:b:1\"])\n";
    let file = parse(source);
    let values = |name: &str| -> Vec<String> {
        file.maven_artifacts_of(name)
            .expect("artifacts")
            .iter()
            .map(|left_value| left_value.value.clone())
            .collect()
    };
    assert_eq!(values("maven"), ["junit:junit:4.13.2"]);
    assert_eq!(values("other"), ["junit:junit:4.12", "a:b:1"]);
    assert_eq!(values("missing"), Vec::<String>::new());
    let computed = parse(
        "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = NAME, artifacts = [\"a:b:1\"])\n",
    );
    assert_eq!(
        computed.maven_artifacts_of("maven"),
        Err(ModuleError::ComputedMavenHub { line: 2 })
    );
}

#[test]
fn load_labels_lists_plain_and_relative_loads_in_order() {
    let source = "load(\"//tools:defs.bzl\", \"x\")\nload(\":local.bzl\", y = \"z\")\n\ndef f(*, a):\n    return a\n\nload(\"@rules_cc//cc:defs.bzl\", \"cc_library\")\n";
    assert_eq!(
        load_labels(source).expect("parses"),
        ["//tools:defs.bzl", ":local.bzl", "@rules_cc//cc:defs.bzl"]
    );
    assert_eq!(
        load_labels("x = 1\n").expect("no loads"),
        Vec::<String>::new()
    );
}

#[test]
fn loaded_calls_follows_aliases_and_nested_calls() {
    let source = "load(\"@rules_dx//deploy:defs.bzl\", \"npm_deploy\", my = \"oci_deploy\", \"unused\")\n# npm_deploy(name = \"c\")\n\nmy(name = \"a\")\n\n[npm_deploy(name = n) for n in [\"x\"]]\n\nother(name = \"b\")\n";
    let found = |module: &str, their: &str| (module.to_owned(), their.to_owned());
    assert_eq!(
        loaded_calls(source).expect("parses"),
        [
            found("@rules_dx//deploy:defs.bzl", "oci_deploy"),
            found("@rules_dx//deploy:defs.bzl", "npm_deploy"),
        ]
    );
    assert_eq!(loaded_calls("x(1)\n").expect("no loads"), []);
}

#[test]
fn identifier_reads_count_callees_aliases_and_comprehensions() {
    let source = "o = local_path_override\no(path = \"a\")\nlocal_path_override(path = P)\n[local_path_override(path = n) for n in [\"b\"]]\n";
    let reads = parse(source).identifier_reads().expect("parses");
    let count = |name: &str| reads.get(name).copied().unwrap_or_default();
    assert_eq!(
        [
            count("local_path_override"),
            count("o"),
            count("n"),
            count("P"),
            count("path")
        ],
        [3, 1, 1, 1, 0]
    );
}

#[test]
fn loaded_calls_reports_syntax_errors() {
    assert!(matches!(
        loaded_calls("load(\"//a:b.bzl\", \"x\")\nx(\n"),
        Err(ModuleError::StarlarkSyntax {
            line: _line,
            message: _message
        })
    ));
}

#[test]
fn load_labels_reports_syntax_errors() {
    assert!(matches!(
        load_labels("x = 1\nload(\"//a:b.bzl\"\n"),
        Err(ModuleError::StarlarkSyntax {
            line: _line,
            message: _message
        })
    ));
}

#[test]
fn dict_arguments_keep_literal_keys_and_values() {
    let source = "pip.parse(\n    target_settings = {\"\": [\"@@//a:b\"]},\n    requirements_by_platform = {\"//:r.txt\": \"linux_*\", KEY: f()},\n)\n";
    let file = parse(source);
    let call = &file.calls()[0];
    let text = |value: &Value| match *value {
        Value::Str(ref literal) => literal.value.clone(),
        ref other @ (Value::List(_)
        | Value::Dict(_)
        | Value::Ident(_)
        | Value::Int(_)
        | Value::Computed { .. }) => {
            panic!("not a string: {other:?}")
        }
    };
    let Some(settings) = call.arg("target_settings").and_then(Value::as_dict) else {
        panic!("target_settings is not a dict");
    };
    assert_eq!(settings.len(), 1);
    assert_eq!(text(&settings[0].0), "");
    let Value::List(ref items) = settings[0].1 else {
        panic!("value is not a list");
    };
    assert_eq!(items.iter().map(text).collect::<Vec<_>>(), ["@@//a:b"]);
    let Some(platforms) = call
        .arg("requirements_by_platform")
        .and_then(Value::as_dict)
    else {
        panic!("requirements_by_platform is not a dict");
    };
    assert_eq!(platforms.len(), 2);
    assert_eq!(text(&platforms[0].0), "//:r.txt");
    assert_eq!(text(&platforms[0].1), "linux_*");
    assert_eq!(platforms[1].0, Value::Ident("KEY".to_owned()));
    assert_eq!(platforms[1].1, Value::Computed { line: 3 });
}

#[test]
fn files_of_the_main_repository_are_found_in_every_literal() {
    let file = parse(
        "module(name = \"mod\", repo_name = \"own\")\nt.a(\"//a:1\", x = [\"@//b:2\", [\"@@//c:sub/3\"]])\nt.b(x = {\"@own//d:4\": \":5\"}, y = \"@mod//e:6\", z = [\"f/7\", \"f/8\", \"1.0\"], w = NAME)\n",
    );
    assert_eq!(file.own_repo_name(), Some("own"));
    assert_eq!(
        file.main_repo_files(file.own_repo_name(), &|path| path == "f/7"),
        BTreeSet::from(["a/1", "b/2", "c/sub/3", "d/4", "5", "f/7"].map(str::to_owned))
    );
    assert_eq!(
        file.main_repo_packages(file.own_repo_name()),
        BTreeSet::from(["", "a", "b", "c", "d"].map(str::to_owned))
    );
}

#[test]
fn hub_locks_are_the_files_of_the_main_repository_that_the_tags_name() {
    let extension = "@rules_dx//lang:extensions.bzl";
    let hub = |lock: &str| {
        let file = parse(&format!(
            "hub = use_extension(\"{extension}\", \"hub\")\nhub.other(name = \"b\", lock = \"//b:lock\")\nhub.lock(name = \"a\", lock = {lock})\n"
        ));
        file.hub_locks(extension, "hub", "lock", Some("own"))
            .map(|locks| {
                locks
                    .into_iter()
                    .map(|(name, path)| (name.to_owned(), path))
                    .collect::<Vec<_>>()
            })
    };
    for (label, path) in [
        ("\"//a:lock\"", "a/lock"),
        ("\"@own//a:lock\"", "a/lock"),
        ("\":lock\"", "lock"),
        ("\"lock\"", "lock"),
    ] {
        assert_eq!(hub(label), Ok(vec![("a".to_owned(), path.to_owned())]));
    }
    assert_eq!(hub("\"@other//a:lock\""), Ok(Vec::new()));
    assert_eq!(hub("NAME").map_err(|error| error.line()), Err(Some(3)));
}

#[test]
fn tabs_in_strings_are_kept() {
    let source = "module(\n\tname\t=\t\"a\tb\",\n\tversion = '''\t1''',\n)\n";
    let file = parse(source);
    let call = file.calls_named("module").next().expect("module");
    assert_eq!(call.str("name"), Some("a\tb"));
    assert_eq!(call.str("version"), Some("\t1"));
    assert_eq!(file.source(), source);
}
