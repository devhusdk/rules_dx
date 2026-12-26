use alloc::collections::{BTreeMap, BTreeSet};
use dx_path::state;
use dx_settings::Settings;
use dx_shipped_configs::SHIPPED_CONFIGS;

use crate::{GenerateError, Inputs, render};

fn settings(tags: &str) -> Settings {
    dx_settings::parse(&format!(
        "dx = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx\")\n{tags}"
    ))
    .expect("valid tags")
}

fn inputs(tags: &str, families: &[&str], configs: &[&str]) -> Inputs {
    Inputs {
        repo: "rules_dx".to_owned(),
        configs: configs.iter().map(|file| (*file).to_owned()).collect(),
        families: families.iter().map(|family| (*family).to_owned()).collect(),
        settings: settings(tags),
        gitlab: false,
        schemas: Vec::new(),
    }
}

fn rc_pairs(text: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let mut words = dx_rc::tokenize(line).into_iter();
        let config = words.next().unwrap_or_default();
        pairs.extend(words.map(|flag| (config.clone(), flag)));
    }
    pairs
}

fn generated_rc(out: &BTreeMap<String, Vec<u8>>) -> Vec<(String, String)> {
    let rc = core::str::from_utf8(&out[dx_preset::PRESET_FILE]).expect("utf-8");
    let preset = dx_preset::render("rules_dx");
    rc_pairs(
        rc.strip_prefix(preset.as_str())
            .expect("the rc starts with its preset"),
    )
}

fn setting(flag: &str) -> Option<(&str, &str)> {
    flag.strip_prefix("--@rules_dx//config:")?.split_once('=')
}

pub(super) fn repo_env(rc: &str, name: &str) -> Option<String> {
    let prefix = format!("--repo_env={name}=");
    rc_pairs(rc)
        .iter()
        .find_map(|pair| pair.1.strip_prefix(&prefix).map(str::to_owned))
}

fn rendered_env(out: &BTreeMap<String, Vec<u8>>, name: &str) -> Option<String> {
    repo_env(
        core::str::from_utf8(&out[dx_preset::PRESET_FILE]).expect("utf-8"),
        name,
    )
}

fn rendered(inputs: &Inputs) -> BTreeMap<String, Vec<u8>> {
    let once = render(inputs, SHIPPED_CONFIGS).expect("renders");
    assert_eq!(
        render(inputs, SHIPPED_CONFIGS).expect("renders"),
        once,
        "rendering is stable"
    );
    once
}

fn shipped(path: &str) -> &'static str {
    SHIPPED_CONFIGS
        .iter()
        .find(|entry| entry.0 == path)
        .map(|entry| entry.1)
        .expect("a shipped config")
}

#[test]
fn a_selected_tool_without_its_shipped_config_is_an_error() {
    let error = render(&inputs("", &["rust"], &[]), &[]).expect_err("no contents");
    assert!(
        matches!(error, GenerateError::MissingConfig { .. }),
        "{error}"
    );
}

#[test]
fn the_bases_are_those_of_the_tools_the_detected_families_run() {
    for (tags, families) in [
        ("", &["python", "core", "rust"][..]),
        (
            "dx.tools(language = \"lua\", format = [\"stylua\"])\n",
            &["rust"],
        ),
        (
            "dx.tools(language = \"markdown\", lint = [\"vale\"])\n",
            &["markdown"],
        ),
        (
            "dx.tools(language = \"python\", lint = [], format = [], typecheck = [])\n",
            &["python", "core"],
        ),
    ] {
        let case = inputs(tags, families, &["ruff.toml"]);
        let selected = crate::selected_configs(&case.settings, &case.families);
        let want: BTreeMap<String, &str> = selected
            .iter()
            .flat_map(|config| config.shipped)
            .map(|entry| {
                (
                    format!("{}/{}", crate::bases_dir(), entry.0),
                    shipped(entry.1),
                )
            })
            .collect();
        assert!(!want.is_empty(), "{tags}");
        let out = rendered(&case);
        let shipped: BTreeMap<String, &str> = out
            .iter()
            .filter(|entry| !state::RENDERED.contains(&entry.0.as_str()))
            .map(|(path, bytes)| {
                let text = core::str::from_utf8(bytes).expect("utf-8");
                (path.clone(), text)
            })
            .collect();
        assert_eq!(shipped, want, "{tags}");
    }
}

#[test]
fn a_tree_without_families_gets_only_the_dx_dir() {
    let out = rendered(&inputs("", &[], &["ruff.toml", "clippy.toml"]));
    let paths: BTreeSet<&str> = out.keys().map(String::as_str).collect();
    assert_eq!(paths, BTreeSet::from(state::RENDERED));
    assert_eq!(rendered_env(&out, "DX_FAMILIES").as_deref(), Some(""));
}

#[test]
fn the_rc_names_the_detected_and_the_tagged_families() {
    for (tags, detected, families) in [
        ("", &["python"][..], "python"),
        ("dx.tools(language = \"cc\")\n", &["python"], "cc,python"),
        (
            "dx.tools(language = \"lua\", format = [\"stylua\"])\n",
            &[],
            "lua",
        ),
        (
            "dx.tools(language = \"python\", lint = [], format = [], typecheck = [])\n",
            &["python", "core"],
            "core,python",
        ),
    ] {
        let out = rendered(&inputs(tags, detected, &[]));
        assert_eq!(
            rendered_env(&out, "DX_FAMILIES").as_deref(),
            Some(families),
            "{tags}"
        );
    }
}

fn bound_flag(families: &[&str], configs: &[&str], flag: &str) -> Vec<String> {
    generated_rc(&rendered(&inputs("", families, configs)))
        .iter()
        .filter_map(|pair| setting(&pair.1))
        .filter(|entry| entry.0 == flag)
        .map(|entry| entry.1.to_owned())
        .collect()
}

#[test]
fn nested_clippy_configs_are_bound_for_rust() {
    let workspace = ["@rules_dx//config:workspace_nested_clippy_configs"];
    for (families, configs, want) in [
        (["rust"], ["a/clippy.toml"], workspace.as_slice()),
        (["rust"], ["a/b/.clippy.toml"], workspace.as_slice()),
        (["rust"], ["clippy.toml"], &[]),
        (["rust"], ["a/ruff.toml"], &[]),
        (["python"], ["a/clippy.toml"], &[]),
    ] {
        assert_eq!(
            bound_flag(&families, &configs, "nested_clippy_configs"),
            want,
            "{families:?} {configs:?}"
        );
    }
}

#[test]
fn a_root_clippy_toml_is_bound_for_rust() {
    let bound = |families: &[&str], roots: &[&str]| bound_flag(families, roots, "clippy_toml");
    let workspace = ["@rules_dx//config:workspace_clippy_toml"];
    assert_eq!(bound(&["rust"], &["clippy.toml"]), workspace);
    assert_eq!(
        bound(&["rust"], &[".clippy.toml", "clippy.toml"]),
        workspace
    );
    assert_eq!(bound(&["rust"], &[]), Vec::<String>::new());
    assert_eq!(bound(&["rust"], &["a/clippy.toml"]), Vec::<String>::new());
    assert_eq!(bound(&["python"], &["clippy.toml"]), Vec::<String>::new());
}

struct RcCase {
    families: &'static [&'static str],
    cc_off: bool,
    settings_off: &'static [&'static str],
    tags: &'static str,
}

const fn rc_case(
    families: &'static [&'static str],
    cc_off: bool,
    settings_off: &'static [&'static str],
) -> RcCase {
    RcCase {
        families,
        cc_off,
        settings_off,
        tags: "",
    }
}

#[test]
fn the_rc_holds_the_detected_families_and_their_flags() {
    let cases = [
        rc_case(&["python"], true, &["go", "rust", "scala"]),
        rc_case(&["java", "python", "core"], true, &["go", "rust", "scala"]),
        rc_case(&["go"], true, &["python", "rust", "scala"]),
        rc_case(&["go", "yaml"], true, &["python", "rust", "scala"]),
        rc_case(&["cc"], false, &["go", "python", "rust", "scala"]),
        rc_case(&["go", "haskell"], false, &["python", "rust", "scala"]),
        rc_case(&["python", "core", "cc"], false, &["go", "rust", "scala"]),
        rc_case(&["rust"], false, &["go", "python", "scala"]),
        rc_case(&["cc", "rust"], false, &["go", "python", "scala"]),
        rc_case(&["python", "core", "rust"], false, &["go", "scala"]),
        rc_case(&[], false, &[]),
        rc_case(&["core", "json", "markdown"], false, &[]),
        RcCase {
            tags: "dx.tools(language = \"cc\")\n",
            ..rc_case(&["python"], false, &["go", "rust", "scala"])
        },
    ];
    for case in cases {
        let named = settings(case.tags).named;
        let detected: BTreeSet<&str> = case
            .families
            .iter()
            .copied()
            .chain(named.iter().map(String::as_str))
            .collect();
        let families: Vec<&str> = detected.iter().copied().collect();
        let mut expected: BTreeSet<(String, String)> = BTreeSet::from([
            (
                "common".to_owned(),
                format!("--repo_env=DX_FAMILIES={}", families.join(",")),
            ),
            (
                "common".to_owned(),
                "--repo_env=DX_CONFIGS=a/ruff.toml,ruff.toml".to_owned(),
            ),
        ]);
        for (_, flags) in dx_families::setup_flags(detected.iter().copied()) {
            expected.extend(rc_pairs(&flags.join("\n")));
        }
        let settings_off: Vec<String> = case
            .settings_off
            .iter()
            .map(|&language| language.to_owned())
            .collect();
        expected.extend(rc_pairs(&dx_preset::render_build_settings_off(
            &settings_off,
        )));
        if case.cc_off {
            expected.extend(rc_pairs(&dx_preset::render_cc_off("rules_dx")));
        }
        let found: BTreeSet<(String, String)> = generated_rc(&rendered(&inputs(
            case.tags,
            case.families,
            &["ruff.toml", "a/ruff.toml"],
        )))
        .into_iter()
        .collect();
        assert_eq!(found, expected, "{detected:?}");
    }
}

#[test]
fn a_named_schema_is_written_beside_the_attributes_that_mark_it_generated() {
    let without = rendered(&inputs("", &[], &[]));
    for schema in dx_audit_schema::ALL {
        assert!(!without.contains_key(&schema.path()), "{}", schema.name);
        let named = rendered(&Inputs {
            schemas: vec![schema],
            ..inputs("", &[], &[])
        });
        assert_eq!(named[&schema.path()], schema.text.as_bytes());
        assert_eq!(named.len(), without.len() + 1);
    }
}
