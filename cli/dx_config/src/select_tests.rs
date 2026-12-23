use crate::config::parse;
use crate::curated_defaults_gen::{
    CROSS_FAMILY_TOOLS, FAMILIES, OPT_IN_FAMILIES, SUPPORTED, TOOLS,
};
use crate::select::{SelectionProblem, closest, edit_distance, effective};

fn problem(text: &str) -> SelectionProblem {
    effective(Some(&parse(text).unwrap())).unwrap_err()
}

#[test]
fn no_file_is_the_curated_selection() {
    let selection = effective(None).unwrap();
    assert_eq!(selection.families.len(), FAMILIES.len());
    assert_eq!(selection.families["rust"].format, ["rustfmt"]);
}

#[test]
fn curated_tools_are_known_tools() {
    for family in FAMILIES {
        for tool in family
            .lint
            .iter()
            .chain(family.format)
            .chain(family.typecheck)
        {
            assert!(TOOLS.contains(tool), "{} uses unknown {tool}", family.id);
        }
    }
    for tool in CROSS_FAMILY_TOOLS {
        assert!(TOOLS.contains(tool), "{tool}");
    }
}

#[test]
fn a_family_override_replaces_one_capability() {
    let config =
        parse("[families.rust]\nlint = [\"typos\"]\n[families.go]\ndisabled = true\n").unwrap();
    let selection = effective(Some(&config)).unwrap();
    assert_eq!(selection.families["rust"].lint, ["typos"]);
    assert_eq!(selection.families["rust"].format, ["rustfmt"]);
    assert!(!selection.families.contains_key("go"));
    assert_eq!(selection.disabled, ["go".to_owned()].into());
}

#[test]
fn an_unknown_family_gets_a_hint() {
    let error = problem("[families.pythn]\ndisabled = true\n");
    assert!(error.to_string().contains("unknown family `pythn`"));
    assert!(error.to_string().contains("did you mean `python`?"));
}

#[test]
fn an_opt_in_family_runs_only_the_tools_it_names() {
    let mut opt_in = SUPPORTED
        .iter()
        .filter(|family| OPT_IN_FAMILIES.contains(&family.id));
    let formatted = opt_in.find(|family| !family.format.is_empty()).unwrap();
    let linted = opt_in.find(|family| !family.lint.is_empty()).unwrap();
    let (format_tool, lint_tool) = (formatted.format[0], linted.lint[0]);
    let (formatted, linted) = (formatted.id, linted.id);
    for family in [formatted, linted] {
        assert!(FAMILIES.iter().all(|curated| curated.id != family));
    }
    let config = parse(&format!(
        "[families.{formatted}]\nformat = [\"{format_tool}\"]\n[families.{linted}]\nlint = [\"{lint_tool}\"]\n"
    ))
    .unwrap();
    let selection = effective(Some(&config)).unwrap();
    assert_eq!(selection.families[formatted].format, [format_tool]);
    assert_eq!(selection.families[formatted].lint, Vec::<String>::new());
    assert_eq!(selection.families[linted].lint, [lint_tool]);
    let unlisted = effective(None).unwrap();
    assert!(!unlisted.families.contains_key(formatted));
}

#[test]
fn a_misspelled_opt_in_family_gets_a_hint() {
    let error = problem("[families.luaa]\nformat = [\"stylua\"]\n");
    assert!(error.to_string().contains("did you mean `lua`?"));
}

#[test]
fn a_tool_the_family_does_not_support_is_rejected() {
    for (family, capability, entry, tool, hint) in [
        ("rust", "lint", "yamllint", "yamllint", None),
        ("rust", "lint", "+yamllint", "yamllint", None),
        ("rust", "lint", "-yamllint", "yamllint", None),
        ("rust", "lint", "rustfmt", "rustfmt", None),
        ("rust", "lint", "clipy", "clipy", Some("clippy")),
        ("rust", "lint", "zzzzzzzzzz", "zzzzzzzzzz", None),
        ("rust", "format", "+rustfmtt", "rustfmtt", Some("rustfmt")),
        ("rust", "typecheck", "ty", "ty", None),
        ("lua", "format", "rustfmt", "rustfmt", None),
        ("erlang", "lint", "-dialyzer", "dialyzer", None),
    ] {
        let known = SUPPORTED.iter().find(|known| known.id == family).unwrap();
        assert_eq!(
            problem(&format!(
                "[families.{family}]\n{capability} = [\"{entry}\"]\n"
            )),
            SelectionProblem::UnsupportedTool {
                capability,
                family: family.to_owned(),
                hint: hint.map(str::to_owned),
                supported: known.capability(capability),
                tool: tool.to_owned(),
            },
            "{family} {capability} {entry}"
        );
    }
}

#[test]
fn an_unsupported_tool_names_the_choices() {
    for (supported, hint, message) in [
        (
            &["clippy", "typos"][..],
            Some("clippy"),
            "family `rust` in dx.toml has no `lint` tool `clipy`; choose from `clippy`, `typos`; did you mean `clippy`?",
        ),
        (
            &["clippy"],
            None,
            "family `rust` in dx.toml has no `lint` tool `clipy`; choose from `clippy`",
        ),
        (
            &[],
            None,
            "family `rust` in dx.toml has no `lint` tool `clipy`; leave the list empty",
        ),
    ] {
        let problem = SelectionProblem::UnsupportedTool {
            capability: "lint",
            family: "rust".to_owned(),
            hint: hint.map(str::to_owned),
            supported,
            tool: "clipy".to_owned(),
        };
        assert_eq!(problem.to_string(), message);
    }
}

#[test]
fn every_supported_tool_is_accepted() {
    for family in SUPPORTED {
        for capability in ["lint", "format", "typecheck"] {
            for tool in family.capability(capability) {
                for entry in [(*tool).to_owned(), format!("-{tool}")] {
                    let text = format!("[families.{}]\n{capability} = [\"{entry}\"]\n", family.id);
                    let selection = effective(Some(&parse(&text).unwrap()));
                    assert!(selection.is_ok(), "{text}: {selection:?}");
                }
            }
        }
    }
}

#[test]
fn two_owners_of_one_concern_are_rejected() {
    let error = problem("[families.javascript]\nlint = [\"eslint\", \"biome\"]\n");
    let text = error.to_string();
    assert!(
        text.contains("`eslint`") && text.contains("`biome`"),
        "{text}"
    );
    assert!(text.contains("`lint`"), "{text}");
}

#[test]
fn skip_tools_drops_a_tool_everywhere() {
    let config = parse("skip_tools = [\"typos\"]\n").unwrap();
    let selection = effective(Some(&config)).unwrap();
    assert!(
        selection
            .families
            .values()
            .all(|family| !family.lint.iter().any(|tool| tool == "typos"))
    );
    assert_eq!(selection.families["rust"].format, ["rustfmt"]);
}

#[test]
fn plus_and_minus_edit_the_curated_list() {
    let curated = effective(None).unwrap().families["python"].lint.clone();
    assert!(curated.iter().any(|tool| tool == "typos"));
    let config = parse("[families.python]\nlint = [\"+pydoclint\", \"-ruff\"]\n").unwrap();
    let lint = effective(Some(&config)).unwrap().families["python"]
        .lint
        .clone();
    let mut expected: Vec<String> = curated.into_iter().filter(|tool| tool != "ruff").collect();
    expected.push("pydoclint".to_owned());
    assert_eq!(lint, expected);
}

#[test]
fn mixed_edits_and_unknown_skips_are_rejected() {
    assert!(matches!(
        problem("[families.python]\nlint = [\"+pydoclint\", \"typos\"]\n"),
        SelectionProblem::MixedEdit { .. }
    ));
    let skipped = problem("skip_tools = [\"nope\"]\n");
    assert!(
        matches!(skipped, SelectionProblem::UnknownSkippedTool { ref tool, .. } if tool == "nope"),
        "{skipped:?}"
    );
    assert!(
        skipped
            .to_string()
            .starts_with("unknown tool `nope` in dx.toml `skip_tools`"),
        "{skipped}"
    );
}

#[test]
fn a_full_list_names_each_tool_once() {
    let config = parse("[families.rust]\nlint = [\"clippy\", \"clippy\"]\n").unwrap();
    let selection = effective(Some(&config)).unwrap();
    assert_eq!(selection.families["rust"].lint, ["clippy"]);
}

#[test]
fn edit_distance_counts_changed_characters() {
    for (source, target, want) in [
        ("", "", 0),
        ("", "abc", 3),
        ("abc", "", 3),
        ("abc", "abc", 0),
        ("pythn", "python", 1),
        ("kitten", "sitting", 3),
        ("\u{e6}b", "ab", 1),
    ] {
        assert_eq!(edit_distance(source, target), want, "{source} {target}");
    }
}

#[test]
fn a_hint_allows_one_change_per_three_characters() {
    for (name, candidate, want) in [
        ("clipy", "clippy", Some("clippy")),
        ("abcdefXYZ", "abcdefghi", Some("abcdefghi")),
        ("abcdeWXYZ", "abcdefghi", None),
        ("\u{e6}\u{e6}\u{e6}def", "abcdef", None),
    ] {
        assert_eq!(
            closest(name, [candidate].into_iter()).as_deref(),
            want,
            "{name}"
        );
    }
}
