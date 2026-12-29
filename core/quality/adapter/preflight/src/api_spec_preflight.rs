use std::collections::{BTreeMap, BTreeSet, VecDeque};

use quality_manifest::problem;
pub use quality_manifest::problem::Problem;
use saphyr_parser::{Event, Parser};

pub const RULE_SYNTAX: &str = "dx/api-spec-syntax";
pub const RULE_ROOT: &str = "dx/api-spec-root";
pub const RULE_REMOTE_REF: &str = "dx/api-spec-remote-ref";
pub const RULE_UNRESOLVED_REF: &str = "dx/api-spec-unresolved-ref";

pub const BUILTIN_RULESETS: &[&str] = &[
    "all",
    "minimal",
    "recommended",
    "recommended-strict",
    "spec",
];

const FORBIDDEN_CONFIG_KEYS: &[&str] = &["plugins", "resolve"];

const EXTENDS_BY_NAME: &str = "redocly config extends must list builtin rulesets by name";

#[derive(Debug, Default)]
struct Scanned {
    refs: Vec<(String, u64, u64)>,
    root_keys: Vec<(String, Option<String>)>,
}

enum Frame {
    Map {
        expecting_key: bool,
        pending: Option<String>,
    },
    Seq {
        extends: bool,
    },
}

fn take_key(stack: &mut [Frame]) -> Option<String> {
    match *stack.last_mut()? {
        Frame::Map {
            ref mut expecting_key,
            ref mut pending,
        } => {
            if *expecting_key {
                *expecting_key = false;
                *pending = Some(String::new());
                None
            } else {
                *expecting_key = true;
                pending.take()
            }
        }
        Frame::Seq { extends: _extends } => None,
    }
}

fn set_key(stack: &mut [Frame], key: String) {
    if let Some(last) = stack.last_mut()
        && let Frame::Map {
            ref mut expecting_key,
            ref mut pending,
        } = *last
    {
        *expecting_key = false;
        *pending = Some(key);
    }
}

fn wants_key(stack: &[Frame]) -> bool {
    matches!(
        stack.last(),
        Some(Frame::Map {
            expecting_key: true,
            ..
        })
    )
}

fn syntax(line: usize, col: usize, detail: &str) -> Problem {
    problem::syntax(RULE_SYNTAX, line, col, detail)
}

fn scan(text: &str) -> Result<Scanned, Problem> {
    let mut out = Scanned::default();
    let mut stack: Vec<Frame> = Vec::new();
    let mut documents = 0usize;
    for item in Parser::new_from_str(text) {
        let (event, span) =
            item.map_err(|err| syntax(err.marker().line(), err.marker().col(), err.info()))?;
        match event {
            Event::DocumentStart(_) => {
                documents += 1;
                if documents > 1 {
                    return Err(syntax(
                        span.start.line(),
                        span.start.col(),
                        "more than one document in the stream",
                    ));
                }
            }
            Event::Scalar(value, ..) => {
                if wants_key(&stack) {
                    set_key(&mut stack, value.to_string());
                } else if let Some(key) = take_key(&mut stack) {
                    if key == "$ref" {
                        out.refs.push((
                            value.to_string(),
                            span.start.line() as u64,
                            span.start.col() as u64 + 1,
                        ));
                    }
                    if stack.len() == 1 {
                        out.root_keys.push((key, Some(value.to_string())));
                    }
                }
            }
            Event::Alias(_) => {
                if let Some(key) = take_key(&mut stack)
                    && stack.len() == 1
                {
                    out.root_keys.push((key, None));
                }
            }
            Event::MappingStart(..) | Event::SequenceStart(..) => {
                if let Some(key) = take_key(&mut stack)
                    && stack.len() == 1
                {
                    out.root_keys.push((key, None));
                }
                stack.push(if matches!(event, Event::MappingStart(..)) {
                    Frame::Map {
                        expecting_key: true,
                        pending: None,
                    }
                } else {
                    Frame::Seq { extends: false }
                });
            }
            Event::MappingEnd | Event::SequenceEnd => {
                let _unused = stack.pop();
            }
            Event::Nothing | Event::StreamStart | Event::StreamEnd | Event::DocumentEnd => {}
        }
    }
    Ok(out)
}

fn version_ok(value: &str, majors: &[&str]) -> bool {
    majors.iter().any(|major| {
        value == *major
            || value.strip_prefix(major).is_some_and(|rest| {
                rest.strip_prefix('.').is_some_and(|patch| {
                    !patch.is_empty() && patch.bytes().all(|byte| byte.is_ascii_digit())
                })
            })
    })
}

fn root_problem(keys: &[(String, Option<String>)]) -> Option<String> {
    let find = |name: &str| keys.iter().find(|pair| pair.0 == name).map(|pair| &pair.1);
    if find("swagger").is_some() {
        return Some(
            "Swagger 2.0 is not supported: convert the document to OpenAPI 3.0, 3.1 or 3.2"
                .to_owned(),
        );
    }
    match (
        find("openapi").map(Option::as_deref),
        find("asyncapi").map(Option::as_deref),
    ) {
        (Some(_), Some(_)) => Some("a root names both openapi and asyncapi".to_owned()),
        (Some(Some(value)), None) if version_ok(value, &["3.0", "3.1", "3.2"]) => None,
        (Some(value), None) => Some(format!(
            "unsupported openapi version {}: want 3.0, 3.1 or 3.2",
            value.unwrap_or("(not a scalar)")
        )),
        (None, Some(Some(value))) if version_ok(value, &["2.6", "3.0", "3.1"]) => None,
        (None, Some(value)) => Some(format!(
            "unsupported asyncapi version {}: want 2.6, 3.0 or 3.1",
            value.unwrap_or("(not a scalar)")
        )),
        (None, None) => Some(
            "an api_spec root needs an openapi (3.0, 3.1, 3.2) or asyncapi (2.6, 3.0, 3.1) root key"
                .to_owned(),
        ),
    }
}

#[must_use]
pub fn openapi_root_problem(text: &str) -> Option<Problem> {
    let message = match scan(text) {
        Err(problem) => return Some(problem),
        Ok(scanned) => {
            let is_openapi = scanned.root_keys.iter().any(|pair| pair.0 == "openapi");
            match root_problem(&scanned.root_keys) {
                Some(message) => message,
                None if is_openapi => return None,
                None => {
                    "code generation needs an OpenAPI root; AsyncAPI is not supported".to_owned()
                }
            }
        }
    };
    Some(Problem::on_file(RULE_ROOT, message))
}

#[must_use]
pub fn is_remote(reference: &str) -> bool {
    if reference.starts_with("//") || reference.starts_with("\\\\") {
        return true;
    }
    let Some((scheme, _)) = reference.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|ch| ch.is_ascii_alphabetic())
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
        && !scheme.contains('/')
        && !scheme.contains('#')
}

pub fn ref_target(from: &str, reference: &str) -> Result<Option<String>, String> {
    let path = reference.split('#').next().unwrap_or_default();
    if path.is_empty() {
        return Ok(None);
    }
    if path.starts_with('/') || path.contains('\\') {
        return Err(format!(
            "$ref {reference} is not a relative path with forward slashes"
        ));
    }
    let dir = from.rsplit_once('/').map_or("", |(dir, _)| dir);
    dx_path_core::join_relative(dir, path)
        .map(Some)
        .ok_or_else(|| format!("$ref {reference} escapes the workspace"))
}

fn is_document(file: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(_, extension)| matches!(extension, "yaml" | "yml" | "json"))
}

#[must_use]
pub fn check_root(root: &str, docs: &BTreeMap<String, String>) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut queue: VecDeque<String> = VecDeque::from([root.to_owned()]);
    let _unused = seen.insert(root.to_owned());
    while let Some(file) = queue.pop_front() {
        let is_root = file == root;
        let place = |problem: Problem| -> Problem {
            if is_root {
                problem
            } else {
                Problem::on_file(
                    problem.rule,
                    format!("{}: {}", problem.shown_in(&file), problem.message),
                )
            }
        };
        let Some(text) = docs.get(&file) else {
            continue;
        };
        let scanned = match scan(text) {
            Ok(scanned) => scanned,
            Err(problem) => {
                problems.push(place(problem));
                continue;
            }
        };
        if is_root && let Some(message) = root_problem(&scanned.root_keys) {
            problems.push(Problem::on_file(RULE_ROOT, message));
        }
        for (reference, line, column) in scanned.refs {
            if is_remote(&reference) {
                problems.push(place(Problem {
                    column,
                    line,
                    message: format!(
                        "$ref {reference} names a remote document; dx lints API specs offline, so vendor it and list it in refs"
                    ),
                    rule: RULE_REMOTE_REF,
                }));
                continue;
            }
            match ref_target(&file, &reference) {
                Ok(None) => {}
                Ok(Some(target)) if docs.contains_key(&target) => {
                    if is_document(&target) && seen.insert(target.clone()) {
                        queue.push_back(target);
                    }
                }
                Ok(Some(target)) => problems.push(place(Problem {
                    column,
                    line,
                    message: format!(
                        "$ref {reference} names {target}, which is not a staged api_spec source, ref or dep"
                    ),
                    rule: RULE_UNRESOLVED_REF,
                })),
                Err(message) => problems.push(place(Problem {
                    column,
                    line,
                    message,
                    rule: RULE_UNRESOLVED_REF,
                })),
            }
        }
    }
    problems
}

pub fn check_config(text: &str) -> Result<(), String> {
    let mut stack: Vec<Frame> = Vec::new();
    let mut documents = 0usize;
    for item in Parser::new_from_str(text) {
        let (event, _) = item.map_err(|err| format!("redocly config is not valid YAML: {err}"))?;
        let in_extends = matches!(stack.last(), Some(Frame::Seq { extends: true }));
        match event {
            Event::DocumentStart(_) => {
                documents += 1;
                if documents > 1 {
                    return Err("redocly config holds more than one YAML document".to_owned());
                }
            }
            Event::Scalar(value, ..) => {
                if wants_key(&stack) {
                    if FORBIDDEN_CONFIG_KEYS.contains(&value.as_ref()) {
                        return Err(format!(
                            "redocly config key `{value}` is not allowed: dx runs Redocly offline, without plugins or resolver headers"
                        ));
                    }
                    set_key(&mut stack, value.to_string());
                } else if in_extends || take_key(&mut stack).as_deref() == Some("extends") {
                    builtin(&value)?;
                }
            }
            Event::Alias(_) => {
                if in_extends || take_key(&mut stack).as_deref() == Some("extends") {
                    return Err(EXTENDS_BY_NAME.to_owned());
                }
            }
            Event::MappingStart(..) | Event::SequenceStart(..) => {
                if in_extends {
                    return Err(EXTENDS_BY_NAME.to_owned());
                }
                let extends = take_key(&mut stack).as_deref() == Some("extends");
                if matches!(event, Event::MappingStart(..)) {
                    if extends {
                        return Err(EXTENDS_BY_NAME.to_owned());
                    }
                    stack.push(Frame::Map {
                        expecting_key: true,
                        pending: None,
                    });
                } else {
                    stack.push(Frame::Seq { extends });
                }
            }
            Event::MappingEnd | Event::SequenceEnd => {
                let _unused = stack.pop();
            }
            Event::Nothing | Event::StreamStart | Event::StreamEnd | Event::DocumentEnd => {}
        }
    }
    Ok(())
}

fn builtin(name: &str) -> Result<(), String> {
    if BUILTIN_RULESETS.contains(&name) {
        Ok(())
    } else {
        Err(format!(
            "redocly config extends {name}, which is not a builtin ruleset: want one of {}",
            BUILTIN_RULESETS.join(", ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn docs(files: &[(&str, &str)]) -> BTreeMap<String, String> {
        files
            .iter()
            .map(|pair| ((pair.0).to_owned(), (pair.1).to_owned()))
            .collect()
    }

    fn rules(problems: &[Problem]) -> Vec<&'static str> {
        problems.iter().map(|problem| problem.rule).collect()
    }

    #[test]
    fn openapi_root_problem_accepts_only_openapi() {
        assert_eq!(openapi_root_problem("openapi: 3.1.0\n"), None);
        for text in [
            "asyncapi: 3.0.0\n",
            "swagger: '2.0'\n",
            "info: {}\n",
            "openapi: 2.0.0\n",
        ] {
            let problem = openapi_root_problem(text);
            assert_eq!(problem.map(|found| found.rule), Some(RULE_ROOT), "{text}");
        }
        let syntax = openapi_root_problem("openapi: [\n");
        assert_eq!(syntax.map(|problem| problem.rule), Some(RULE_SYNTAX));
    }

    #[test]
    fn api_spec_supported_roots_pass() {
        for text in [
            "openapi: 3.0.3\ninfo: {}\n",
            "openapi: 3.1.0\n",
            "openapi: '3.2.0'\n",
            "{\"openapi\": \"3.1.1\", \"paths\": {}}",
            "asyncapi: 2.6.0\n",
            "asyncapi: 3.0.0\n",
            "asyncapi: 3.1.0\n",
        ] {
            let problems = check_root("api/root.yaml", &docs(&[("api/root.yaml", text)]));
            assert!(problems.is_empty(), "{text}: {problems:?}");
        }
    }

    #[test]
    fn api_spec_rejects_swagger_and_unknown_roots() {
        for (text, wanted) in [
            ("swagger: '2.0'\n", "Swagger 2.0"),
            ("openapi: 2.0.0\n", "unsupported openapi version 2.0.0"),
            ("openapi: 3.1.x\n", "unsupported openapi version"),
            ("openapi: {major: 3}\n", "(not a scalar)"),
            ("asyncapi: 2.5.0\n", "unsupported asyncapi version"),
            ("openapi: 3.1.0\nasyncapi: 3.0.0\n", "both"),
            ("info: {}\n", "needs an openapi"),
            ("", "needs an openapi"),
        ] {
            let problems = check_root("r.yaml", &docs(&[("r.yaml", text)]));
            assert_eq!(rules(&problems), [RULE_ROOT], "{text}");
            assert!(problems[0].message.contains(wanted), "{problems:?}");
        }
    }

    #[test]
    fn api_spec_nested_version_keys_do_not_count() {
        for (name, text, want) in [
            ("nested only", "info:\n  openapi: 3.1.0\n", &[RULE_ROOT][..]),
            ("scalar", "openapi: 3.1.0\ninfo:\n  swagger: x\n", &[]),
            ("mapping", "openapi: 3.1.0\ninfo:\n  swagger: {}\n", &[]),
            ("sequence", "openapi: 3.1.0\nx:\n- swagger: []\n", &[]),
            (
                "alias",
                "openapi: 3.1.0\nx: &a {}\ninfo:\n  swagger: *a\n",
                &[],
            ),
            (
                "root alias",
                "x: &a 3.1.0\nopenapi: 3.1.0\nswagger: *a\n",
                &[RULE_ROOT],
            ),
        ] {
            let problems = check_root("r.yaml", &docs(&[("r.yaml", text)]));
            assert_eq!(rules(&problems), want, "{name}: {problems:?}");
        }
    }

    #[test]
    fn api_spec_places_a_bad_ref_on_its_value() {
        for (reference, rule) in [
            ("gone.yaml", RULE_UNRESOLVED_REF),
            ("../../x.yaml", RULE_UNRESOLVED_REF),
            ("https://e.test/a.yaml", RULE_REMOTE_REF),
        ] {
            let text = format!("openapi: 3.1.0\nx:\n  $ref: {reference}\n");
            let problems = check_root("r.yaml", &docs(&[("r.yaml", &text)]));
            assert_eq!(rules(&problems), [rule], "{reference}");
            assert_eq!(
                (problems[0].line, problems[0].column),
                (3, 9),
                "{reference}"
            );
        }
    }

    #[test]
    fn api_spec_syntax_errors_and_streams_fail() {
        let problems = check_root("r.yaml", &docs(&[("r.yaml", "openapi: [3.1\n")]));
        assert_eq!(rules(&problems), [RULE_SYNTAX]);
        let stream_problems = check_root(
            "r.yaml",
            &docs(&[("r.yaml", "openapi: 3.1.0\n---\nx: 1\n")]),
        );
        assert_eq!(rules(&stream_problems), [RULE_SYNTAX]);
        assert_eq!(stream_problems[0].line, 2);
    }

    #[test]
    fn api_spec_follows_refs_through_fragments() {
        let files = docs(&[
            (
                "api/root.yaml",
                "openapi: 3.1.0\npaths:\n  /pets:\n    $ref: paths/pets.yaml\n",
            ),
            (
                "api/paths/pets.yaml",
                "get:\n  responses:\n    '200':\n      $ref: '../schemas/pet.yaml#/Pet'\n",
            ),
            (
                "api/schemas/pet.yaml",
                "Pet:\n  $ref: '#/Other'\nOther: {}\n",
            ),
        ]);
        let actual = check_root("api/root.yaml", &files);
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn api_spec_reads_only_yaml_and_json_refs() {
        let files = docs(&[
            (
                "api/root.yaml",
                "openapi: 3.1.0\nx:\n  $ref: samples/get.cs\ny:\n  $ref: docs/about.md\n",
            ),
            (
                "api/samples/get.cs",
                "class Get {\n  string a = \"$ref: {\";\n}\n",
            ),
            ("api/docs/about.md", "- [a](b)\n: : :\n"),
        ]);
        let actual = check_root("api/root.yaml", &files);
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn api_spec_reports_fragment_problems_on_the_root() {
        let files = docs(&[
            ("api/root.yaml", "openapi: 3.1.0\nx:\n  $ref: frag.yaml\n"),
            ("api/frag.yaml", "a:\n  b:\n    $ref: missing.yaml\n"),
        ]);
        let problems = check_root("api/root.yaml", &files);
        assert_eq!(rules(&problems), [RULE_UNRESOLVED_REF]);
        assert_eq!(problems[0].shown_in("api/root.yaml"), "api/root.yaml");
        assert!(
            problems[0].message.starts_with("api/frag.yaml:3:"),
            "{problems:?}"
        );
        assert!(problems[0].message.contains("api/missing.yaml"));
    }

    #[test]
    fn api_spec_rejects_remote_escaping_and_absolute_refs() {
        for reference in [
            "https://example.com/pet.yaml",
            "//example.com/pet.yaml",
            "file:///etc/passwd",
        ] {
            let text = format!("openapi: 3.1.0\nx:\n  $ref: '{reference}'\n");
            let problems = check_root("r.yaml", &docs(&[("r.yaml", &text)]));
            assert_eq!(rules(&problems), [RULE_REMOTE_REF], "{reference}");
            assert_eq!(problems[0].line, 3);
        }
        for reference in ["../../etc/passwd", "/etc/passwd", "a\\\\b.yaml"] {
            let text = format!("openapi: 3.1.0\nx:\n  $ref: \"{reference}\"\n");
            let problems = check_root("api/r.yaml", &docs(&[("api/r.yaml", &text)]));
            assert_eq!(rules(&problems), [RULE_UNRESOLVED_REF], "{reference}");
        }
    }

    #[test]
    fn api_spec_ref_cycles_terminate() {
        let files = docs(&[
            ("r.yaml", "openapi: 3.1.0\nx:\n  $ref: a.yaml\n"),
            ("a.yaml", "y:\n  $ref: r.yaml\n"),
        ]);
        let actual = check_root("r.yaml", &files);
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn api_spec_remote_detection() {
        assert!(is_remote("http://x/y"));
        assert!(is_remote("C:/x"));
        assert!(!is_remote("schemas/pet.yaml#/Pet"));
        assert!(!is_remote("#/components/schemas/Pet"));
        assert!(!is_remote("dir/a:b.yaml"));
        assert_eq!(
            ref_target("api/r.yaml", "./s/../p.yaml#/x"),
            Ok(Some("api/p.yaml".to_owned()))
        );
        assert_eq!(ref_target("api/r.yaml", "#/x"), Ok(None));
    }

    #[test]
    fn api_spec_config_accepts_builtin_extends() {
        let curated = "extends:\n  - spec\nrules:\n  no-unresolved-refs: error\ntelemetry: off\n";
        assert_eq!(check_config(curated), Ok(()));
        assert_eq!(check_config("extends: [recommended, minimal]\n"), Ok(()));
        assert_eq!(check_config("extends: recommended-strict\n"), Ok(()));
        assert_eq!(check_config(""), Ok(()));
    }

    #[test]
    fn api_spec_config_rejects_plugins_resolve_and_foreign_extends() {
        for (text, wanted) in [
            ("plugins:\n  - ./p.js\n", "`plugins`"),
            ("resolve:\n  http:\n    headers: []\n", "`resolve`"),
            ("apis:\n  main:\n    plugins: [x]\n", "`plugins`"),
            ("extends:\n  - ./local.yaml\n", "not a builtin ruleset"),
            ("extends:\n  - https://x/y.yaml\n", "not a builtin ruleset"),
            (
                "apis:\n  a:\n    extends: [p/all]\n",
                "not a builtin ruleset",
            ),
            ("extends:\n  - {name: x}\n", EXTENDS_BY_NAME),
            ("extends: {a: b}\n", EXTENDS_BY_NAME),
            ("extends: [spec\n", "not valid YAML"),
            ("a: 1\n---\nb: 2\n", "more than one"),
        ] {
            let err = check_config(text).expect_err(text);
            assert!(err.contains(wanted), "{text}: {err}");
        }
    }
}
