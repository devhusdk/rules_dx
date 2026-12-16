use super::parse;
use crate::ModuleError;
use crate::Str;
use crate::Value;
use crate::globals;
use crate::load_labels;
use crate::loaded_calls;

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
fn globals_needs_follow_reads_and_reexports() {
    let source = r#"load(":prebuilt.bzl", _prebuilt = "dx_prebuilt")
load(":repo.bzl", "hub_repo")
load(":tools.bzl", "TOOLS")
load(":license.bzl", "LICENSE_IDS")

_BUILD = "exports_files()"

def _pins_impl(mctx):
    for tool in mctx.modules:
        hub_repo(name = tool, build = _BUILD)

dx_pins = module_extension(implementation = _pins_impl)

dx_licenses = module_extension(implementation = lambda mctx: LICENSE_IDS)

dx_prebuilt = _prebuilt
"#;
    let globals = globals(source).expect("parses");
    let needs = |name: &str| globals.needs(name).into_iter().collect::<Vec<_>>();
    assert_eq!(needs("dx_pins"), [(":repo.bzl", "hub_repo")]);
    assert_eq!(needs("dx_licenses"), [(":license.bzl", "LICENSE_IDS")]);
    assert_eq!(needs("dx_prebuilt"), [(":prebuilt.bzl", "dx_prebuilt")]);
    assert_eq!(needs("missing"), []);
}

#[test]
fn globals_load_time_calls_reach_the_globals_they_can_mutate() {
    let source = r#"load(":a.bzl", "A")
load(":b.bzl", "B")
load(":c.bzl", "C")

_KINDS = []

def _register(kind):
    _KINDS.append(kind)

_register(A)

_TABLE = {}

_TABLE["b"] = B

_IGNORED = _register

first, second = C, _TABLE

kinds = _KINDS
"#;
    let globals = globals(source).expect("parses");
    let needs = |name: &str| globals.needs(name).into_iter().collect::<Vec<_>>();
    assert_eq!(needs("kinds"), [(":a.bzl", "A")]);
    assert_eq!(needs("second"), [(":b.bzl", "B"), (":c.bzl", "C")]);
}

#[test]
fn globals_pure_builtins_mutate_nothing_unless_rebound() {
    let source = r#"load(":impl.bzl", "IMPL")
load(":doc.bzl", "DOC")

def _impl(mctx):
    return IMPL

ext = module_extension(
    implementation = _impl,
    doc = DOC,
    tag_classes = {"pin": tag_class(attrs = {"name": attr.string(doc = ", ".join(DOC))})},
)
"#;
    let needs = |text: &str, name: &str| {
        globals(text)
            .expect("parses")
            .needs(name)
            .into_iter()
            .map(|(module, symbol)| (module.to_owned(), symbol.to_owned()))
            .collect::<Vec<_>>()
    };
    let found = |module: &str, symbol: &str| (module.to_owned(), symbol.to_owned());
    assert_eq!(needs(source, "_impl"), [found(":impl.bzl", "IMPL")]);
    assert_eq!(
        needs(source, "ext"),
        [found(":doc.bzl", "DOC"), found(":impl.bzl", "IMPL")]
    );
    let other = source.replace("\", \".join(DOC)", "make()");
    assert_eq!(
        needs(&other, "_impl"),
        [found(":doc.bzl", "DOC"), found(":impl.bzl", "IMPL")]
    );
    let rebound = format!("load(\":ext.bzl\", \"tag_class\")\n{source}");
    assert_eq!(
        needs(&rebound, "_impl"),
        [
            found(":doc.bzl", "DOC"),
            found(":ext.bzl", "tag_class"),
            found(":impl.bzl", "IMPL"),
        ]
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
        ref
        other @ (Value::List(_) | Value::Dict(_) | Value::Ident(_) | Value::Computed { .. }) => {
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
