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
        r##"{"$dynamicAnchor": "node", "properties": {"kids": {"items": {"$dynamicRef": "#node"}}, "name": {"type": "string"}}}"##,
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
                "unknown schema draft",
                r#"{"$schema": "https://json-schema.org/draft/2099-01/schema", "type": 1}"#,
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
