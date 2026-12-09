use crate::config::parse;
use crate::curated_defaults_gen::{CROSS_FAMILY_TOOLS, FAMILIES, OPT_IN_FAMILIES, TOOLS};
use crate::select::{SelectionProblem, effective};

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
            .chain(family.audit)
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
    let config = parse(
        "schema_version = 1\n[families.rust]\nlint = [\"typos\"]\n[families.go]\ndisabled = true\n",
    )
    .unwrap();
    let selection = effective(Some(&config)).unwrap();
    assert_eq!(selection.families["rust"].lint, ["typos"]);
    assert_eq!(selection.families["rust"].format, ["rustfmt"]);
    assert!(!selection.families.contains_key("go"));
    assert_eq!(selection.disabled, ["go".to_owned()].into());
}

#[test]
fn an_unknown_family_gets_a_hint() {
    let error = problem("schema_version = 1\n[families.pythn]\ndisabled = true\n");
    assert!(error.to_string().contains("unknown family `pythn`"));
    assert!(error.to_string().contains("did you mean `python`?"));
}

#[test]
fn an_opt_in_family_runs_only_the_tools_it_names() {
    let mut opt_in = OPT_IN_FAMILIES.iter().copied();
    let (formatted, linted) = (opt_in.next().unwrap(), opt_in.next().unwrap());
    let mut tools = TOOLS.iter().copied();
    let (format_tool, lint_tool) = (tools.next().unwrap(), tools.next().unwrap());
    for family in [formatted, linted] {
        assert!(FAMILIES.iter().all(|curated| curated.id != family));
    }
    let config = parse(&format!(
        "schema_version = 1\n[families.{formatted}]\nformat = [\"{format_tool}\"]\n[families.{linted}]\nlint = [\"{lint_tool}\"]\n"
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
    let error = problem("schema_version = 1\n[families.luaa]\nformat = [\"stylua\"]\n");
    assert!(error.to_string().contains("did you mean `lua`?"));
}

#[test]
fn an_unknown_tool_gets_a_hint() {
    let error = problem("schema_version = 1\n[families.rust]\nlint = [\"clipy\"]\n");
    assert!(error.to_string().contains("unknown tool `clipy`"));
    assert!(error.to_string().contains("did you mean `clippy`?"));
    let unhinted = problem("schema_version = 1\n[families.rust]\nlint = [\"zzzzzzzzzz\"]\n");
    assert!(!unhinted.to_string().contains("did you mean"));
}

#[test]
fn two_owners_of_one_concern_are_rejected() {
    let error =
        problem("schema_version = 1\n[families.javascript]\nlint = [\"eslint\", \"biome\"]\n");
    let text = error.to_string();
    assert!(
        text.contains("`eslint`") && text.contains("`biome`"),
        "{text}"
    );
    assert!(text.contains("`lint`"), "{text}");
}

#[test]
fn skip_tools_drops_a_tool_everywhere() {
    let config = parse("schema_version = 1\nskip_tools = [\"typos\"]\n").unwrap();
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
    let curated = effective(None).unwrap().families["cc"].lint.clone();
    assert!(curated.iter().any(|tool| tool == "typos"));
    let config =
        parse("schema_version = 1\n[families.cc]\nlint = [\"+yamllint\", \"-clang_tidy\"]\n")
            .unwrap();
    let lint = effective(Some(&config)).unwrap().families["cc"]
        .lint
        .clone();
    let mut expected: Vec<String> = curated
        .into_iter()
        .filter(|tool| tool != "clang_tidy")
        .collect();
    expected.push("yamllint".to_owned());
    assert_eq!(lint, expected);
}

#[test]
fn mixed_edits_and_unknown_skips_are_rejected() {
    assert!(matches!(
        problem("schema_version = 1\n[families.cc]\nlint = [\"+yamllint\", \"typos\"]\n"),
        SelectionProblem::MixedEdit { .. }
    ));
    let skipped = problem("schema_version = 1\nskip_tools = [\"nope\"]\n");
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
    let config =
        parse("schema_version = 1\n[families.rust]\nlint = [\"clippy\", \"clippy\"]\n").unwrap();
    let selection = effective(Some(&config)).unwrap();
    assert_eq!(selection.families["rust"].lint, ["clippy"]);
}
