use super::*;
use dx_manifest_testing::{Change::*, Edit, edits, reads, refuses, survives_broken_input};

const APP: &str = r#"requires 'perl', '5.036';
requires 'Plack', '1.0'; # 0.9970
requires 'JSON::PP' => '>= 2.00, < 2.80';
requires("Moo");
recommends 'JSON::XS', 2.0;
conflicts 'JSON', '< 1.0';
requires 'Local', '1', dist => 'ME/Local-1.tar.gz';

on 'test' => sub {
  requires 'Test::More', '>= 0.96, < 2.0';
  suggests 'Test::TCP';
};

on develop => sub {
    requires 'Perl::Tidy'
};

feature 'sqlite', 'SQLite support' => sub {
  requires 'DBD::SQLite';
};
test_requires 'Test::Deep';
"#;

#[test]
fn reads_every_way_to_write_a_module() {
    reads(
        &Cpanfile,
        APP,
        &[
            ("Plack", "1.0", "", &[], 2),
            ("JSON::PP", ">= 2.00, < 2.80", "", &[], 3),
            ("Moo", "", "", &[], 4),
            ("JSON::XS", "2.0", "", &["recommends"], 5),
            ("Local", "1", "", &["dist => 'ME/Local-1.tar.gz'"], 7),
            ("Test::More", ">= 0.96, < 2.0", "test", &[], 10),
            ("Test::TCP", "", "test", &["suggests"], 11),
            ("Perl::Tidy", "", "dev", &[], 15),
            (
                "DBD::SQLite",
                "",
                "",
                &["feature 'sqlite', 'SQLite support'"],
                19,
            ),
            ("Test::Deep", "", "test", &[], 21),
        ],
    );
}

#[test]
fn logic_names_the_line_and_what_to_write() {
    refuses(
        &Cpanfile,
        &[
            (
                "requires 'A';\nmy $v = 1;\n",
                Some(2),
                "can't use `my`. Write each module",
            ),
            ("requires 'A', $v;\n", Some(1), "`$`"),
            ("requires \"A\", \"$v\";\n", Some(1), "`\"$v\"`"),
            ("requires 'A' if $] < 5;\n", Some(1), "`;` is missing"),
            ("requires 'A'\nrequires 'B';\n", Some(2), "`;` is missing"),
            ("if ($x) { requires 'A'; }\n", Some(1), "`if`"),
            ("requires;\n", Some(1), "can't use `;`"),
            (
                "requires ['A'];\n",
                Some(1),
                "`requires` has no module name",
            ),
            ("requires 'A', ['1'];\n", Some(1), "`['1']`"),
            (
                "on 'test' => sub {\n  requires 'A';\n",
                Some(2),
                "ends too early",
            ),
            ("requires 'A;\n", Some(1), "the text is not closed"),
            ("}\n", Some(1), "`}`"),
            ("<<<<<<< HEAD\n", None, "merge conflict marker on line 1"),
        ],
    );
}

#[test]
fn edits_keep_everything_else() {
    edits(
        &Cpanfile,
        &[
            Edit {
                before: "",
                change: Add("Moo", "== 2", ""),
                after: Ok("requires 'Moo', '== 2';\n"),
            },
            Edit {
                before: "requires 'A'; # why\n\non 'test' => sub {\n  requires 'B';\n};\n",
                change: Add("C", "", ""),
                after: Ok(
                    "requires 'A'; # why\nrequires 'C';\n\non 'test' => sub {\n  requires 'B';\n};\n",
                ),
            },
            Edit {
                before: "requires 'A';\non 'test' => sub {\n  requires 'B';\n};\n",
                change: Add("C", "1", "test"),
                after: Ok(
                    "requires 'A';\non 'test' => sub {\n  requires 'B';\n  requires 'C', '1';\n};\n",
                ),
            },
            Edit {
                before: "requires 'A';\n",
                change: Add("C", "1", "dev"),
                after: Ok("requires 'A';\n\non 'develop' => sub {\n    requires 'C', '1';\n};\n"),
            },
            Edit {
                before: "requires 'A' => 1;\ntest_requires 'A';\n",
                change: Add("A", "== 2", "test"),
                after: Ok("requires 'A' => 1;\ntest_requires 'A', '== 2';\n"),
            },
            Edit {
                before: "requires 'A' => 1;\ntest_requires 'A';\n",
                change: Require("A", "== 2"),
                after: Ok("requires 'A' => '== 2';\ntest_requires 'A', '== 2';\n"),
            },
            Edit {
                before: "requires 'A' => 1;\n",
                change: Require("A", ""),
                after: Ok("requires 'A';\n"),
            },
            Edit {
                before: "requires 'A',\n  1; # gone\nrequires 'B'; requires 'A';\n",
                change: Remove("A"),
                after: Ok("requires 'B'; \n"),
            },
            Edit {
                before: "requires 'A';\n\non 'test' => sub {\n  requires 'B';\n};\n",
                change: Remove("B"),
                after: Ok("requires 'A';\n"),
            },
            Edit {
                before: "requires 'A';\n\nrequires 'B';\n\nrequires 'C';\n",
                change: Remove("B"),
                after: Ok("requires 'A';\n\nrequires 'C';\n"),
            },
            Edit {
                before: "requires 'B';\n",
                change: Remove("A"),
                after: Err("\"A\" is not in the manifest"),
            },
            Edit {
                before: "",
                change: Add("A", "1'; system 'x", ""),
                after: Err("dx can't write `A` to the cpanfile"),
            },
        ],
    );
}

#[test]
fn a_new_cpanfile_takes_modules() {
    reads(&Cpanfile, Cpanfile::TEMPLATE, &[]);
}

#[test]
fn broken_input_never_panics() {
    survives_broken_input(&Cpanfile, APP, "new");
}
