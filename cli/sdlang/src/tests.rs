use super::{Tag, parse};

const RECIPE: &str = r#"name "app" // the name
# a comment
-- another
/* one
more */ authors "Ann" "Bob"
dependency "a:b" \
  version="~>1.0" optional=true; lflags `-L\path`
configuration "unittest" {
  dependency "quoted \"name\"" path = "../q"
  x:nested { on }
}
"a value without a name" 3 null
"#;

fn shown(tag: &Tag) -> String {
    let attributes: Vec<String> = tag
        .attributes
        .iter()
        .map(|(name, value)| format!(" {name}={value}"))
        .collect();
    let children: Vec<String> = tag.children.iter().map(shown).collect();
    format!(
        "{}:{} {:?}{} [{}]",
        tag.line,
        tag.name,
        tag.values,
        attributes.concat(),
        children.join(", ")
    )
}

#[test]
fn every_form_of_a_tag_is_read_with_its_line() {
    let tags = parse(RECIPE).unwrap();
    assert_eq!(
        tags.iter().map(shown).collect::<Vec<_>>(),
        [
            r#"1:name ["app"] []"#,
            r#"5:authors ["Ann", "Bob"] []"#,
            r#"6:dependency ["a:b"] optional=true version=~>1.0 []"#,
            r#"7:lflags ["-L\\path"] []"#,
            r#"8:configuration ["unittest"] [9:dependency ["quoted \"name\""] path=../q [], 10:x:nested [] [10:on [] []]]"#,
            r#"12: ["a value without a name", "3", "null"] []"#,
        ]
    );
}

#[test]
fn broken_text_is_an_error_with_a_line() {
    for (text, error) in [
        ("name \"app", "line 1: a string has no end"),
        ("name \"app\ntwo\"", "line 1: a string has no end"),
        ("name `app\n", "line 2: a string has no end"),
        ("\n/* open", "line 2: a comment has no end"),
        ("a {\nb 1\n", "line 3: a block has no end"),
        ("a 1\n}\n", "line 2: a } closes no block"),
        ("{ }", "line 1: a block has no name"),
        (
            "a =",
            "line 1: a = needs a name before it and a value after it",
        ),
        (
            "a b={",
            "line 1: a = needs a name before it and a value after it",
        ),
        ("a \\ b", "line 1: a \\ is not at the end of the line"),
    ] {
        assert_eq!(parse(text).unwrap_err().to_string(), error, "{text:?}");
    }
    let deep = parse(&"a {".repeat(10_000)).unwrap_err().to_string();
    assert_eq!(deep, "line 1: blocks are nested too deeply");
}
