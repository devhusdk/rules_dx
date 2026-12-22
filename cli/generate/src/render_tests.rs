use crate::tools_gen;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_config::config;
use dx_shipped_configs::SHIPPED_CONFIGS;
use serde_json::{Value, json};

use crate::{GenerateError, Inputs, render};

fn inputs(toml: Option<&str>, families: &[&str], root_files: &[&str]) -> Inputs {
    Inputs {
        config: toml.map(|text| config::parse(text).expect("valid dx.toml")),
        repo: "rules_dx".to_owned(),
        root_files: root_files.iter().map(|file| (*file).to_owned()).collect(),
        families: families.iter().map(|family| (*family).to_owned()).collect(),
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
    let preset = dx_preset::render_with("rules_dx", Some(true));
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

pub(super) fn policy_of(text: Option<String>) -> Value {
    text.map_or(Value::Null, |text| {
        serde_json::from_str(&text).expect("DX_POLICY is JSON")
    })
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
    let error = render(&inputs(None, &["rust"], &[]), &[]).expect_err("no contents");
    assert!(
        matches!(error, GenerateError::MissingConfig { .. }),
        "{error}"
    );
}

#[test]
fn the_bases_are_those_of_the_tools_the_detected_families_run() {
    for (toml, families) in [
        (None, &["python", "core", "rust"][..]),
        (Some(""), &["python"]),
        (Some("[families.lua]\nformat = [\"stylua\"]\n"), &["rust"]),
        (
            Some("[families.python]\ndisabled = true\n"),
            &["python", "core"],
        ),
    ] {
        let case = inputs(toml, families, &["ruff.toml"]);
        let selected = crate::selected_configs(case.config.as_ref(), &case.families)
            .expect("the selected tools");
        let want: BTreeMap<String, &str> = selected
            .iter()
            .filter_map(|config| Some((crate::base_path(config)?, shipped(config.shipped))))
            .collect();
        assert!(!want.is_empty(), "{toml:?}");
        let out = rendered(&case);
        let shipped: BTreeMap<String, &str> = out
            .iter()
            .filter(|entry| entry.0 != dx_preset::PRESET_FILE)
            .map(|(path, bytes)| {
                let text = core::str::from_utf8(bytes).expect("utf-8");
                (path.clone(), text)
            })
            .collect();
        assert_eq!(shipped, want, "{toml:?}");
    }
}

#[test]
fn a_tree_without_families_gets_only_the_rc() {
    let out = rendered(&inputs(None, &[], &["ruff.toml", "clippy.toml"]));
    assert_eq!(out.keys().collect::<Vec<_>>(), [dx_preset::PRESET_FILE]);
    assert_eq!(rendered_env(&out, "DX_FAMILIES").as_deref(), Some(""));
}

struct PolicyCase {
    toml: &'static str,
    detected: &'static [&'static str],
    families: &'static str,
    policy: Value,
}

#[test]
fn the_rc_carries_what_dx_toml_changes_in_the_default_policy() {
    let cases = [
        PolicyCase {
            toml: "",
            detected: &["python"],
            families: "python",
            policy: Value::Null,
        },
        PolicyCase {
            toml: "[families.cc]\n",
            detected: &["python"],
            families: "cc,python",
            policy: Value::Null,
        },
        PolicyCase {
            toml: "[families.lua]\nformat = [\"stylua\"]\nlint = []\ntypecheck = []\n",
            detected: &[],
            families: "lua",
            policy: json!({"families": {"lua": {"format": ["stylua"]}}}),
        },
        PolicyCase {
            toml: "[families.css]\nformat = [\"prettier\"]\n",
            detected: &["python"],
            families: "css,python",
            policy: json!({"families": {"css": {"format": ["prettier"]}}}),
        },
        PolicyCase {
            toml: "[families.python]\nlint = [\"pydoclint\", \"ruff\"]\nformat = [\"ruff\"]\ntypecheck = []\n",
            detected: &["python", "core"],
            families: "core,python",
            policy: json!({"families": {"python": {"format": ["ruff"], "lint": ["pydoclint", "ruff"]}}}),
        },
        PolicyCase {
            toml: "[families.python]\ndisabled = true\n",
            detected: &["python", "core"],
            families: "core",
            policy: json!({"disabled": ["python"]}),
        },
    ];
    for case in cases {
        let out = rendered(&inputs(Some(case.toml), case.detected, &[]));
        assert_eq!(
            rendered_env(&out, "DX_FAMILIES").as_deref(),
            Some(case.families),
            "{}",
            case.toml
        );
        assert_eq!(
            policy_of(rendered_env(&out, "DX_POLICY")),
            case.policy,
            "{}",
            case.toml
        );
    }
}

#[test]
fn a_root_clippy_toml_is_bound_for_rust() {
    let bound = |families: &[&str], roots: &[&str]| {
        generated_rc(&rendered(&inputs(None, families, roots)))
            .iter()
            .filter_map(|pair| setting(&pair.1))
            .filter(|entry| entry.0 == "clippy_toml")
            .map(|entry| entry.1.to_owned())
            .collect::<Vec<String>>()
    };
    let workspace = ["@rules_dx//config:workspace_clippy_toml"];
    assert_eq!(bound(&["rust"], &["clippy.toml"]), workspace);
    assert_eq!(
        bound(&["rust"], &[".clippy.toml", "clippy.toml"]),
        workspace
    );
    assert_eq!(bound(&["rust"], &[]), Vec::<String>::new());
    assert_eq!(bound(&["python"], &["clippy.toml"]), Vec::<String>::new());
}

struct RcCase {
    toml: Option<&'static str>,
    families: &'static [&'static str],
    cc_off: bool,
    settings_off: &'static [&'static str],
    clippy: bool,
}

const fn rc_case(
    families: &'static [&'static str],
    cc_off: bool,
    settings_off: &'static [&'static str],
    clippy: bool,
) -> RcCase {
    RcCase {
        toml: None,
        families,
        cc_off,
        settings_off,
        clippy,
    }
}

#[test]
fn the_rc_holds_the_detected_families_and_their_flags() {
    let clippy = tools_gen::TOOL_CONFIGS
        .iter()
        .find(|config| config.kind == "flags")
        .expect("clippy is the flags tool");
    let cases = [
        rc_case(&["python"], true, &["go", "rust", "scala"], false),
        rc_case(
            &["java", "python", "core"],
            true,
            &["go", "rust", "scala"],
            false,
        ),
        rc_case(&["go"], true, &["python", "rust", "scala"], false),
        rc_case(&["go", "yaml"], true, &["python", "rust", "scala"], false),
        rc_case(&["cc"], false, &["go", "python", "rust", "scala"], false),
        rc_case(
            &["go", "haskell"],
            false,
            &["python", "rust", "scala"],
            false,
        ),
        rc_case(
            &["python", "core", "cc"],
            false,
            &["go", "rust", "scala"],
            false,
        ),
        rc_case(&["rust"], false, &["go", "python", "scala"], true),
        rc_case(&["cc", "rust"], false, &["go", "python", "scala"], true),
        rc_case(&["python", "core", "rust"], false, &["go", "scala"], true),
        rc_case(&[], false, &[], false),
        rc_case(&["core", "json", "markdown"], false, &[], false),
        RcCase {
            toml: Some("[families.cc]\n"),
            ..rc_case(&["python"], false, &["go", "rust", "scala"], false)
        },
    ];
    for case in cases {
        let named = case
            .toml
            .map(|text| config::parse(text).expect("valid dx.toml"));
        let detected: BTreeSet<&str> = case
            .families
            .iter()
            .copied()
            .chain(
                named
                    .iter()
                    .flat_map(|named| named.families.keys().map(String::as_str)),
            )
            .collect();
        let families: Vec<&str> = detected.iter().copied().collect();
        let mut expected: BTreeSet<(String, String)> = BTreeSet::from([(
            "common".to_owned(),
            format!("--repo_env=DX_FAMILIES={}", families.join(",")),
        )]);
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
        if case.clippy {
            expected.extend(
                shipped(clippy.shipped)
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .chain(["-Dwarnings"])
                    .map(|line| {
                        (
                            "common".to_owned(),
                            format!("--@rules_dx//config:clippy_flag={line}"),
                        )
                    }),
            );
        }
        let found = generated_rc(&rendered(&inputs(case.toml, case.families, &[])));
        let clippy_flags: Vec<&str> = found
            .iter()
            .filter_map(|pair| setting(&pair.1))
            .filter(|entry| entry.0 == "clippy_flag")
            .map(|entry| entry.1)
            .collect();
        assert_eq!(
            clippy_flags.last().copied(),
            case.clippy.then_some("-Dwarnings"),
            "{detected:?}"
        );
        let found: BTreeSet<(String, String)> = found.into_iter().collect();
        assert_eq!(found, expected, "{detected:?}");
    }
}
