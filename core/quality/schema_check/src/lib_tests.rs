use core::fmt::Write as _;
use std::collections::BTreeMap;

use crate::node::{INVALID, MISMATCH, MISSING, REMOTE, SYNTAX, UNREAD};
use crate::{Problem, Schemas, check_file};

const SCHEMAS: &[(&str, &str)] = &[
    (
        "a/own.json",
        r##"{
          "type": "object",
          "properties": {
            "$schema": {"type": "string"},
            "name": {"$ref": "#/$defs/name"},
            "deep": {"type": "array", "items": {"type": "object", "properties": {"n": {"type": "integer"}}, "additionalProperties": false}}
          },
          "additionalProperties": false,
          "$defs": {"name": {"type": "string"}}
        }"##,
    ),
    ("shared/any.json", "{}"),
    (
        "shared/split.json",
        r#"{"properties": {"name": {"$ref": "../a/own.json#/$defs/name"}}}"#,
    ),
    (
        "shared/with id.json",
        r#"{"$id": "https://e.test/one.json", "properties": {"name": {"$ref": "two.json"}}}"#,
    ),
    (
        "shared/two.json",
        r#"{"$id": "https://e.test/two.json", "type": "string"}"#,
    ),
    (
        "shared/tree.json",
        r##"{"$schema": "https://json-schema.org/draft/2020-12/schema", "$dynamicAnchor": "node", "properties": {"kids": {"items": {"$dynamicRef": "#node"}}, "name": {"type": "string"}}}"##,
    ),
    (
        "shared/gone_ref.json",
        r#"{"properties": {"name": {"$ref": "gone.json"}}}"#,
    ),
    (
        "shared/broken_ref.json",
        r#"{"properties": {"name": {"$ref": "broken.json"}}}"#,
    ),
    (
        "shared/remote_ref.json",
        r#"{"properties": {"name": {"$ref": "https://e.test/x.json#/y"}}}"#,
    ),
    ("shared/broken.json", "{"),
    ("shared/no_schema.json", r#"{"type": "text"}"#),
];

fn check(path: &str, bytes: &[u8]) -> Vec<Problem> {
    let files: BTreeMap<String, Vec<u8>> = SCHEMAS
        .iter()
        .map(|(name, text)| ((*name).to_owned(), text.as_bytes().to_vec()))
        .collect();
    check_file(path, bytes, &Schemas::new(&files))
}

type Want = (&'static str, u64, u64, &'static str);

fn assert_found(file: &str, cases: &[(&str, &str, &[Want])]) {
    for &(name, text, wants) in cases {
        let found = check(file, text.as_bytes());
        let seen: Vec<_> = found
            .iter()
            .map(|problem| (problem.kind, problem.at.line, problem.at.column))
            .collect();
        let wanted: Vec<_> = wants.iter().map(|want| (want.0, want.1, want.2)).collect();
        assert_eq!(seen, wanted, "{file}: {name}: {found:?}");
        for (problem, want) in found.iter().zip(wants) {
            assert!(problem.message.contains(want.3), "{name}: {problem:?}");
        }
    }
}

#[test]
fn json_files_are_checked_against_the_schema_in_their_root_key() {
    assert_found(
        "a/f.json",
        &[
            ("clean", r#"{"$schema": "own.json", "name": "x"}"#, &[]),
            ("names no schema", "{", &[]),
            (
                "wrong type on its own line",
                "{\n  \"$schema\": \"./own.json\",\n  \"name\": 1\n}\n",
                &[(MISMATCH, 3, 3, "/name: ")],
            ),
            (
                "every unknown key, with comments and a trailing comma",
                "{\n  // why\n  \"$schema\": \"own.json\",\n  \"x\": 1,\n  /* \u{e5} */ \"a/b\": 2,\n}\n",
                &[(MISMATCH, 4, 3, "/x: "), (MISMATCH, 5, 11, "/a~1b: ")],
            ),
            (
                "inside an array",
                "{\"$schema\": \"own.json\",\n \"deep\": [{\"n\": 1},\n  {\"n\": 1.5}]}",
                &[(MISMATCH, 3, 4, "/deep/1/n: ")],
            ),
            (
                "syntax error",
                "{\"$schema\": \"own.json\",\n \"name\" \"x\"}",
                &[(SYNTAX, 2, 9, "not validated")],
            ),
            (
                "key set twice",
                "{\"$schema\": \"own.json\",\n \"name\": 1,\n \"name\": \"x\"}",
                &[(SYNTAX, 3, 2, "`name`")],
            ),
            (
                "remote",
                r#"{"$schema": "https://e.test/t.json"}"#,
                &[(REMOTE, 1, 2, "https://e.test/t.json")],
            ),
            (
                "absolute",
                r#"{"$schema": "/etc/t.json"}"#,
                &[(REMOTE, 1, 2, "/etc/t.json")],
            ),
            (
                "in an npm package",
                r#"{"$schema": "./node_modules/tool/t.json"}"#,
                &[(REMOTE, 1, 2, "npm package")],
            ),
            (
                "in an installed Composer package",
                r#"{"$schema": "../vendor/acme/t.schema.json"}"#,
                &[(REMOTE, 1, 2, "`a/t.schema.json`")],
            ),
            (
                "outside the repository",
                r#"{"$schema": "../../t.json"}"#,
                &[(REMOTE, 1, 2, "../../t.json")],
            ),
            (
                "missing",
                r#"{"$schema": "../shared/gone.json"}"#,
                &[(MISSING, 1, 2, "shared/gone.json")],
            ),
            (
                "empty path",
                r#"{"$schema": ""}"#,
                &[(UNREAD, 1, 2, "schema file")],
            ),
            (
                "schema draft",
                r#"{"$schema": "https://json-schema.org/draft/2020-12/schema", "type": "string"}"#,
                &[],
            ),
            (
                "schema draft without its s",
                r#"{"$schema": "http://json-schema.org/draft/2019-09/schema#", "type": "string"}"#,
                &[],
            ),
            (
                "unknown schema draft",
                r#"{"$schema": "https://json-schema.org/draft/2099-01/schema", "type": 1}"#,
                &[(REMOTE, 1, 2, "https://json-schema.org/draft/2020-12/schema")],
            ),
            (
                "schema draft with a typing error",
                r#"{"$schema": "https://json-schema.org/draft/2020-12/shema"}"#,
                &[(REMOTE, 1, 2, "https://json-schema.org/draft/2020-12/schema")],
            ),
            (
                "another file at the host of the drafts",
                r#"{"$schema": "https://json-schema.org/learn/card.schema.json"}"#,
                &[(REMOTE, 1, 2, "`a/card.schema.json`")],
            ),
            (
                "schema that is a number",
                "{\n \"$schema\": 5}",
                &[(UNREAD, 2, 2, "`$schema` is 5")],
            ),
            (
                "schema that is an object",
                r#"{"$schema": {"a": 1}}"#,
                &[(UNREAD, 1, 2, "`$schema` is an object")],
            ),
            (
                "a $schema key below the top level",
                r#"{"properties": {"$schema": {"type": "string"}}}"#,
                &[],
            ),
            (
                "schema that breaks its draft",
                "{\"$schema\": \"http://json-schema.org/draft-07/schema#\",\n \"type\": \"text\"}",
                &[(MISMATCH, 2, 2, "/type: ")],
            ),
        ],
    );
    assert_found(
        "a/f.jsonc",
        &[(
            "wrong type",
            "// why\n{\"$schema\": \"own.json\", \"name\": 1}",
            &[(MISMATCH, 2, 25, "/name: ")],
        )],
    );
}

#[test]
fn toml_files_are_checked_against_the_schema_in_their_directive_or_root_key() {
    assert_found(
        "a/f.toml",
        &[
            ("clean", "# why\n\n#:schema ./own.json\nname = \"x\"\n", &[]),
            ("names no schema", "a = \n", &[]),
            (
                "root key",
                "\"$schema\" = \"own.json\"\nname = 1\n",
                &[(MISMATCH, 2, 1, "/name: ")],
            ),
            (
                "directive wins over the root key",
                "#:schema own.json\n\"$schema\" = \"gone.json\"\n",
                &[],
            ),
            (
                "tables, dotted keys and inline tables",
                "#:schema own.json\n[[deep]]\nn = 1\n[[deep]]\nn = 1979-05-27\n[[deep]]\nx.y = { z = 1 }\n",
                &[
                    (MISMATCH, 5, 1, "/deep/1/n: "),
                    (MISMATCH, 7, 1, "/deep/2/x: "),
                ],
            ),
            (
                "unknown table",
                "#:schema own.json\n\n[more]\na = 1\n",
                &[(MISMATCH, 3, 2, "/more: ")],
            ),
            (
                "number without a JSON form",
                "#:schema own.json\nname = nan\n",
                &[(UNREAD, 2, 8, "NaN")],
            ),
            (
                "syntax error",
                "#:schema own.json\nname = \n",
                &[(SYNTAX, 2, 8, "not validated")],
            ),
            (
                "directive below the header",
                "a = 1\n#:schema own.json\n",
                &[(UNREAD, 2, 1, "`#:schema own.json`")],
            ),
            (
                "directive after a value",
                "a = 1 #:schema own.json\n",
                &[(UNREAD, 1, 7, "`#:schema own.json`")],
            ),
            (
                "second directive",
                "#:schema own.json\n#:schema any.json\n",
                &[(UNREAD, 2, 1, "`#:schema any.json`")],
            ),
            (
                "directive without a path",
                "#:schema\na = 1\n",
                &[(UNREAD, 1, 1, "`#:schema`")],
            ),
            (
                "schema that is a number",
                "\"$schema\" = 5\n",
                &[(UNREAD, 1, 1, "`$schema` is 5")],
            ),
            (
                "directive in a string",
                "a = \"\"\"\n#:schema own.json\n\"\"\"\n",
                &[],
            ),
            (
                "remote",
                "#:schema https://e.test/t.json\n",
                &[(REMOTE, 1, 1, "https://e.test/t.json")],
            ),
            (
                "missing",
                "\n#:schema ../shared/gone.json\n",
                &[(MISSING, 2, 1, "shared/gone.json")],
            ),
        ],
    );
}

#[test]
fn yaml_documents_are_checked_against_the_schema_in_their_modeline_or_root_key() {
    assert_found(
        "a/f.yaml",
        &[
            (
                "clean",
                "# yaml-language-server: $schema=own.json\n---\nname: x\n",
                &[],
            ),
            ("names no schema", "a: [\n", &[]),
            (
                "root key",
                "$schema: own.json\nname: 1\n",
                &[(MISMATCH, 2, 1, "/name: ")],
            ),
            (
                "each document has its own schema",
                "# yaml-language-server: $schema=own.json\nname: 1\n---\nname: 2\n---\n# yaml-language-server: $schema=../shared/split.json\nname: 3\n",
                &[(MISMATCH, 2, 1, "/name: "), (MISMATCH, 7, 1, "/name: ")],
            ),
            (
                "modeline above the marker of a later document",
                "a: 1\n...\n# yaml-language-server: $schema=own.json\n---\nname: 1\n",
                &[(MISMATCH, 5, 1, "/name: ")],
            ),
            (
                "scalars that stay strings",
                "# yaml-language-server: $schema=own.json\nname: 'yes'\n---\n# yaml-language-server: $schema=own.json\nname: no\n---\n# yaml-language-server: $schema=own.json\nname: !!str 1\n---\n# yaml-language-server: $schema=own.json\nname: 1.2.3\n",
                &[],
            ),
            (
                "scalars that are integers",
                "# yaml-language-server: $schema=own.json\ndeep:\n  - n: 0x1F\n  - {n: 0o17}\n  - n: +5\n  - n: 1e3\n  - n: 0b1\n",
                &[(MISMATCH, 7, 5, "/deep/4/n: ")],
            ),
            (
                "aliases and merge keys",
                "# yaml-language-server: $schema=own.json\ndeep:\n  - &one {n: x}\n  - *one\n  - <<: *one\n    n: 1\n  - <<: [*one]\n",
                &[
                    (MISMATCH, 3, 11, "/deep/0/n: "),
                    (MISMATCH, 3, 11, "/deep/1/n: "),
                    (MISMATCH, 3, 11, "/deep/3/n: "),
                ],
            ),
            (
                "modeline text in scalars",
                "$schema: own.json\nname: |\n  # yaml-language-server: $schema=gone.json\n",
                &[],
            ),
            (
                "modeline text in a quoted scalar",
                "$schema: own.json\nname: \"a\n  # yaml-language-server: $schema=gone.json\"\n",
                &[],
            ),
            (
                "modeline after a value and after a block scalar",
                "name: |\n  x\n# yaml-language-server: $schema=own.json\n---\nname: 1 # yaml-language-server: $schema=own.json\n",
                &[(MISMATCH, 5, 1, "/name: ")],
            ),
            (
                "second modeline",
                "# yaml-language-server: $schema=own.json\n# yaml-language-server: $schema=any.json\na: 1\n",
                &[(UNREAD, 2, 1, "$schema=any.json")],
            ),
            (
                "modeline without a path",
                "# yaml-language-server: $schema=\na: 1\n",
                &[(UNREAD, 1, 1, "$schema=")],
            ),
            (
                "schema that is empty",
                "$schema:\na: 1\n",
                &[(UNREAD, 1, 1, "`$schema` is null")],
            ),
            (
                "the draft that the modeline names decides",
                "# yaml-language-server: $schema=http://json-schema.org/draft-04/schema#\nminimum: 1\nexclusiveMinimum: true\n---\n# yaml-language-server: $schema=http://json-schema.org/draft-07/schema#\nminimum: 1\nexclusiveMinimum: true\n",
                &[(MISMATCH, 7, 1, "/exclusiveMinimum: ")],
            ),
            (
                "number without a JSON form",
                "$schema: own.json\nname: .inf\n",
                &[(UNREAD, 2, 7, ".inf")],
            ),
            (
                "key without a JSON form",
                "$schema: own.json\ndeep: {[a]: 1}\n",
                &[(UNREAD, 2, 7, "a mapping key")],
            ),
            (
                "key set twice",
                "$schema: own.json\nname: 1\nname: x\n",
                &[(SYNTAX, 3, 1, "`name`")],
            ),
            (
                "syntax error",
                "$schema: own.json\nname: [\n",
                &[(SYNTAX, 3, 1, "not validated")],
            ),
            (
                "remote",
                "# yaml-language-server: $schema=https://e.test/t.json\na: 1\n",
                &[(REMOTE, 1, 1, "https://e.test/t.json")],
            ),
            (
                "missing",
                "# yaml-language-server: $schema=../shared/gone.json\na: 1\n",
                &[(MISSING, 1, 1, "shared/gone.json")],
            ),
        ],
    );
}

#[test]
fn a_template_is_read_as_json_or_as_yaml() {
    assert_found(
        "a/f.template",
        &[
            (
                "JSON",
                "\n{\"$schema\": \"own.json\",\n\t\"name\": 1}",
                &[(MISMATCH, 3, 2, "/name: ")],
            ),
            (
                "YAML",
                "# yaml-language-server: $schema=own.json\nname: 1\n",
                &[(MISMATCH, 2, 1, "/name: ")],
            ),
        ],
    );
}

#[test]
fn the_fix_that_a_remote_schema_names_works_in_one_step() {
    for (file, text, named) in [
        (
            "a/f.json",
            "{\n  \"$schema\": \"https://e.test/v1/unit.json\",\n  \"a\": 1\n}\n",
            "\"$schema\": \"https://e.test/v1/unit.json\"",
        ),
        (
            "f.jsonc",
            "{\"$schema\": \"https://e.test/unit.schema.json?v=1#\", \"a\": 1}",
            "\"$schema\": \"https://e.test/unit.schema.json?v=1#\"",
        ),
        (
            "a/b/f.template",
            "{\"$schema\": \"/etc/unit\", \"a\": 1}",
            "\"$schema\": \"/etc/unit\"",
        ),
        (
            "a/f.yaml",
            "# yaml-language-server: $schema=https://e.test/unit.json\na: 1\n",
            "# yaml-language-server: $schema=https://e.test/unit.json",
        ),
        (
            "a/f.yml",
            "$schema: https://e.test/a%20b/\na: 1\n",
            "$schema: https://e.test/a%20b/",
        ),
        (
            "a/f.toml",
            "#:schema https://e.test/unit.json\na = 1\n",
            "#:schema https://e.test/unit.json",
        ),
        (
            "a/f.toml",
            "\"$schema\" = \"../../unit.json\"\na = 1\n",
            "\"$schema\" = \"../../unit.json\"",
        ),
        (
            "a/f.json",
            "{\"$schema\": \"https://\", \"a\": 1}",
            "\"$schema\": \"https://\"",
        ),
    ] {
        let found = check(file, text.as_bytes());
        let [problem] = found.as_slice() else {
            panic!("{file}: {found:?}");
        };
        assert_eq!(problem.kind, REMOTE);
        for words in ["schemas of the target that owns", file, "no-typecheck"] {
            assert!(problem.message.contains(words), "{words}: {problem:?}");
        }
        let quoted: Vec<&str> = problem.message.split('`').skip(1).step_by(2).collect();
        let [copy, line] = *quoted.as_slice() else {
            panic!("{file}: {problem:?}");
        };
        let schema = br#"{"properties": {"a": {"type": "string"}}}"#.to_vec();
        let schemas = Schemas::new(&BTreeMap::from([(copy.to_owned(), schema)]));
        let edited = text.replace(named, line);
        assert_ne!(edited, text, "{file}");
        let checked = check_file(file, edited.as_bytes(), &schemas);
        assert!(
            matches!(checked.as_slice(), [only] if only.kind == MISMATCH && only.message.starts_with("/a: ")),
            "{copy}: {edited}: {checked:?}"
        );
    }
}

#[test]
fn a_schema_may_refer_to_every_listed_schema_and_to_nothing_else() {
    assert_found(
        "a/f.toml",
        &[
            (
                "another file",
                "#:schema ../shared/split.json\nname = 1\n",
                &[(MISMATCH, 2, 1, "/name: ")],
            ),
            (
                "another file by its $id, from a path with a space",
                "\"$schema\" = \"../shared/with id.json\"\nname = 1\n",
                &[(MISMATCH, 2, 1, "/name: ")],
            ),
            (
                "a dynamic reference",
                "#:schema ../shared/tree.json\n[[kids]]\nname = 1\n",
                &[(MISMATCH, 3, 1, "/kids/0/name: ")],
            ),
            (
                "a file that is not listed",
                "#:schema ../shared/gone_ref.json\n",
                &[(MISSING, 1, 1, "refers to shared/gone.json")],
            ),
            (
                "a file that is not JSON",
                "#:schema ../shared/broken_ref.json\n",
                &[(INVALID, 1, 1, "refers to shared/broken.json")],
            ),
            (
                "a URL",
                "#:schema ../shared/remote_ref.json\n",
                &[(REMOTE, 1, 1, "refers to https://e.test/x.json")],
            ),
            (
                "is not JSON itself",
                "#:schema ../shared/broken.json\n",
                &[(INVALID, 1, 1, "shared/broken.json")],
            ),
            (
                "is not a schema",
                "#:schema ../shared/no_schema.json\n",
                &[(INVALID, 1, 1, "shared/no_schema.json")],
            ),
        ],
    );
}

const DRAFT_4: &str = "http://json-schema.org/draft-04/schema#";
const DRAFT_6: &str = "http://json-schema.org/draft-06/schema#";
const DRAFT_7: &str = "http://json-schema.org/draft-07/schema#";
const DRAFT_2019: &str = "https://json-schema.org/draft/2019-09/schema";
const DRAFT_2020: &str = "https://json-schema.org/draft/2020-12/schema";

const ALL: &[Option<&str>] = &[
    None,
    Some(DRAFT_4),
    Some(DRAFT_6),
    Some(DRAFT_7),
    Some(DRAFT_2019),
    Some(DRAFT_2020),
];

const NOT_2020: &[Option<&str>] = &[
    None,
    Some(DRAFT_4),
    Some(DRAFT_6),
    Some(DRAFT_7),
    Some(DRAFT_2019),
];

const SINCE_7: &[Option<&str>] = &[None, Some(DRAFT_7), Some(DRAFT_2019), Some(DRAFT_2020)];

const SINCE_2019: &[Option<&str>] = &[None, Some(DRAFT_2019), Some(DRAFT_2020)];

#[test]
fn every_draft_checks_its_keywords_and_formats() {
    for (body, drafts, good, bad) in [
        (
            r#""format": "date""#,
            ALL,
            r#""2024-02-29""#,
            r#""notadate""#,
        ),
        (
            r#""format": "date-time""#,
            ALL,
            r#""2024-02-29T10:00:00Z""#,
            r#""2024-02-29""#,
        ),
        (r#""format": "email""#, ALL, r#""a@e.test""#, r#""a""#),
        (
            r#""format": "ipv4""#,
            ALL,
            r#""10.0.0.1""#,
            r#""10.0.0.256""#,
        ),
        (r#""format": "regex""#, ALL, r#""a+""#, r#""(""#),
        (
            r#""format": "uri""#,
            ALL,
            r#""https://e.test/a""#,
            r#""a b""#,
        ),
        (r#""format": "semver""#, ALL, r#""1.2.3-rc.1""#, r#""1.2""#),
        (
            r#""format": "semver-requirement""#,
            ALL,
            r#"">=1.2, <2""#,
            r#""latest""#,
        ),
        (
            r#""format": "uuid""#,
            SINCE_2019,
            r#""00000000-0000-0000-0000-000000000000""#,
            r#""0""#,
        ),
        (
            r#""format": "duration""#,
            SINCE_2019,
            r#""P1D""#,
            r#""1 day""#,
        ),
        (
            r#""type": "array", "items": [{"type": "string"}]"#,
            NOT_2020,
            r#"["a", 1]"#,
            "[1]",
        ),
        (
            r#""items": [{}], "additionalItems": false"#,
            NOT_2020,
            "[1]",
            "[1, 2]",
        ),
        (
            r#""prefixItems": [{"type": "string"}]"#,
            &[Some(DRAFT_2020)],
            r#"["a", 1]"#,
            "[1]",
        ),
        (
            r#""dependencies": {"a": ["b"]}"#,
            ALL,
            r#"{"a": 1, "b": 1}"#,
            r#"{"a": 1}"#,
        ),
        (
            r#""if": {"type": "string"}, "then": {"minLength": 2}"#,
            SINCE_7,
            r#""ab""#,
            r#""a""#,
        ),
        (
            r#""$ref": "text.json", "minLength": 2"#,
            SINCE_2019,
            r#""ab""#,
            r#""a""#,
        ),
        (
            r#""allOf": [{"properties": {"a": {}}}], "unevaluatedProperties": false"#,
            SINCE_2019,
            r#"{"a": 1}"#,
            r#"{"b": 1}"#,
        ),
    ] {
        for draft in drafts {
            let head = draft.map_or_else(String::new, |uri| format!("\"$schema\": \"{uri}\", "));
            let split = br#"{"properties": {"v": {"$ref": "s.json"}}}"#.to_vec();
            let schemas = Schemas::new(&BTreeMap::from([
                (
                    "s.json".to_owned(),
                    format!("{{{head}{body}}}").into_bytes(),
                ),
                ("split.json".to_owned(), split),
                ("text.json".to_owned(), br#"{"type": "string"}"#.to_vec()),
                (
                    "whole.json".to_owned(),
                    format!("{{{head}\"properties\": {{\"v\": {{{body}}}}}}}").into_bytes(),
                ),
            ]));
            for schema in ["split.json", "whole.json"] {
                for (value, wanted) in [(good, None), (bad, Some(MISMATCH))] {
                    let text = format!("{{\"$schema\": \"{schema}\", \"v\": {value}}}");
                    let found = check_file("f.json", text.as_bytes(), &schemas);
                    assert_eq!(
                        found.first().map(|problem| problem.kind),
                        wanted,
                        "{schema} {draft:?} {body} {value}: {found:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_schema_line_that_is_not_read_is_reported() {
    for (file, lines, body) in [
        (
            "a/f.toml",
            &[
                "#:schema=./own.json",
                "#:schema: ./own.json",
                "#:schema",
                "#:schema own.json any.json",
                "#:Schema ./own.json",
                "#: schema ./own.json",
                "# :schema ./own.json",
                "#:$schema ./own.json",
                "#:schemas ./own.json",
                "# $schema: ./own.json",
                "# \"$schema\" = \"own.json\"",
                "# yaml-language-server: $schema=own.json",
                "\"$Schema\" = \"own.json\"",
                "\"$schema=own.json\" = 1",
                "\"$schema\".path = \"own.json\"",
            ][..],
            "name = 1\n",
        ),
        (
            "a/f.yaml",
            &[
                "# yaml-language-server: $schema: ./own.json",
                "# yaml-language-server: $schema = ./own.json",
                "# yaml-language-server: $schema ./own.json",
                "# yaml-language-server: $schema=",
                "# yaml-language-server: $schema=own.json $schema=any.json",
                "# yaml-language-server: $Schema=own.json",
                "# yaml-language-server: schema=own.json",
                "# yaml-language-server $schema=own.json",
                "# YAML-Language-Server: $schema=own.json",
                "# yaml-lang-server: $schema=own.json",
                "# $schema: own.json",
                "#$schema=own.json",
                "#:schema own.json",
                "$Schema: own.json",
                "\"$schema=own.json\": 1",
                "$schema: [own.json]",
            ][..],
            "name: 1\n",
        ),
        (
            "a/f.yaml",
            &["$schema: 5", "$schema: {a: own.json}"][..],
            "? [a, b]\n: 1\n",
        ),
        (
            "a/f.jsonc",
            &[
                "// \"$schema\": \"own.json\",",
                "/* $schema: own.json */",
                "/* why */ // $schema: own.json",
                "//:schema own.json",
                "// yaml-language-server: $schema=own.json",
            ][..],
            "{\"name\": 1}\n",
        ),
    ] {
        for line in lines {
            let first = if body.starts_with('{') { "" } else { "# why\n" };
            let text = format!("{first}{line}\n{body}");
            let found = check(file, text.as_bytes());
            let at = first.lines().count() as u64 + 1;
            assert!(
                matches!(found.as_slice(), [only] if only.kind == UNREAD && only.at.line == at),
                "{line}: {found:?}"
            );
        }
    }
}

#[test]
fn text_that_only_mentions_a_schema_is_not_a_schema_line() {
    assert_found(
        "a/f.toml",
        &[(
            "comments and strings",
            "# schema: the shape of the table\n# The editor reads `$schema = x`.\n# See the $schema key: it names a file.\na = \"#:schema=own.json\"\n[b]\n\"$schema\" = 5\n",
            &[],
        )],
    );
    assert_found(
        "a/f.yaml",
        &[
            (
                "comments and scalars",
                "# schema: the shape\n# yaml-language-server reads the schema below\na: '# $schema: own.json'\nb: |\n  # $schema: own.json\nc:\n  $schema: 5\n",
                &[],
            ),
            (
                "no schema line in a broken file",
                "# the schema\na: [\n",
                &[],
            ),
        ],
    );
    assert_found(
        "a/f.jsonc",
        &[(
            "comments and strings",
            "// the $schema key is not set\n{\"a\": \"// $schema: own.json\"}",
            &[],
        )],
    );
}

#[test]
fn a_root_schema_key_beside_a_key_that_is_not_a_scalar_is_used() {
    assert_found(
        "a/f.yaml",
        &[
            (
                "list as key",
                "$schema: own.json\n? [a, b]\n: 1\n",
                &[(UNREAD, 1, 1, "a mapping key")],
            ),
            (
                "schema that is missing",
                "? {a: b}\n: 1\n$schema: gone.json\n",
                &[(MISSING, 3, 1, "a/gone.json")],
            ),
            ("no schema", "? [a, b]\n: 1\n# $schema\n", &[]),
        ],
    );
}

#[test]
fn a_byte_order_mark_is_skipped_and_other_encodings_are_reported() {
    let marked = check("a/f.json", "\u{feff}{\"$schema\": \"own.json\"}".as_bytes());
    assert!(marked.is_empty(), "{marked:?}");
    let latin = check(
        "a/f.json",
        b"{\"$schema\": \"own.json\", \"name\": \"\xe5\"}",
    );
    assert_eq!(latin.len(), 1);
    assert_eq!(latin[0].kind, SYNTAX);
}

#[test]
fn aliases_that_expand_without_end_are_refused() {
    let mut text = "$schema: own.json\nl0: &l0 [x, x, x, x, x, x, x, x, x, x]\n".to_owned();
    for level in 1..9 {
        let below = format!("*l{}", level - 1);
        let items = [below.as_str(); 10].join(", ");
        writeln!(text, "l{level}: &l{level} [{items}]").expect("text");
    }
    let found = check("a/f.yaml", text.as_bytes());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, UNREAD);
}

#[test]
fn every_schema_that_generation_lists_is_asked_for() {
    #[derive(serde::Deserialize)]
    struct Case {
        file: String,
        name: String,
        schemas: Vec<String>,
        text: String,
    }
    let cases: Vec<Case> = serde_json::from_str(include_str!(
        "../../../../gazelle/ownership/schema_testdata/cases.json"
    ))
    .expect("cases");
    for case in cases {
        let found = check_file(
            &case.file,
            case.text.as_bytes(),
            &Schemas::new(&BTreeMap::new()),
        );
        assert_eq!(found.len(), case.schemas.len(), "{}: {found:?}", case.name);
        for (problem, schema) in found.iter().zip(&case.schemas) {
            assert_eq!(problem.kind, MISSING, "{}", case.name);
            assert!(
                problem.message.contains(&format!("the schema {schema} is")),
                "{}: {problem:?}",
                case.name
            );
        }
    }
}

const ACTION: &str = "name: a\ndescription: b\nruns:\n  using: composite\n  steps:\n    - run: echo\n      shell: bash\n";
const DEPENDABOT: &str = "version: 2\nupdates:\n  - package-ecosystem: cargo\n    directory: /\n    schedule:\n      interval: weekly\n";
const COMPOSE: &str = "services:\n  web:\n    image: nginx\n";

#[test]
fn a_known_file_is_checked_against_its_pinned_schema_at_its_usual_path() {
    for (path, good, broken, pointer) in [
        (
            "action.yml",
            ACTION,
            ACTION.replace("      shell: bash\n", ""),
            "/runs/steps/0",
        ),
        (
            ".github/actions/x/action.yaml",
            ACTION,
            ACTION.replace("description: b\n", ""),
            "description",
        ),
        (
            ".github/dependabot.yml",
            DEPENDABOT,
            DEPENDABOT.replace("weekly", "sometimes"),
            "/updates/0/schedule/interval",
        ),
        (
            "compose.yaml",
            COMPOSE,
            COMPOSE.replace("image:", "imag:"),
            "/services/web/imag",
        ),
        (
            "deploy/docker-compose.override.yml",
            COMPOSE,
            "services:\n  web:\n    ports: 80\n".to_owned(),
            "/services/web/ports",
        ),
    ] {
        assert_eq!(check(path, good.as_bytes()), [], "{path}");
        let found = check(path, broken.as_bytes());
        assert!(
            found
                .iter()
                .any(|problem| problem.kind == MISMATCH && problem.message.contains(pointer)),
            "{path}: {found:?}"
        );
    }
}

#[test]
fn a_known_name_elsewhere_and_a_declared_schema_are_not_checked_against_the_pinned_copy() {
    for path in [
        "tools/action.yml",
        ".github/actionsx/action.yml",
        "dependabot.yml",
        "compose.json",
    ] {
        assert_eq!(check(path, b"nonsense: true\n"), [], "{path}");
    }
    let declared = b"# yaml-language-server: $schema=shared/any.json\nnonsense: true\n";
    assert_eq!(check("compose.yaml", declared), []);
}
