use super::parse;
use super::tag;
use crate::Arg;
use crate::ModuleError;
use crate::ModuleFile;
use crate::{ExtensionUse, RepoImport};

const NPM_BZL: &str = "@aspect_rules_js//npm:extensions.bzl";

const fn shared<'use_a>(
    binding: &'use_a str,
    bzl: &'use_a str,
    name: &'use_a str,
) -> ExtensionUse<'use_a> {
    ExtensionUse {
        binding,
        bzl,
        isolate: false,
        name,
    }
}

fn insert_dep(source: &str) -> Result<String, ModuleError> {
    ModuleFile::parse(source)?.insert_bazel_dep("demo", "1.2.3")
}

#[test]
fn insert_bazel_dep_lands_after_the_last_dep_and_keeps_other_bytes() {
    for (before, after) in [
        (
            "module(name = \"m\")\n\nbazel_dep(name = \"a\", version = \"1.0\")\nbazel_dep(name = \"b\", version = \"1.0\")  # pinned\n\nuse_repo(x, \"y\")\n",
            "module(name = \"m\")\n\nbazel_dep(name = \"a\", version = \"1.0\")\nbazel_dep(name = \"b\", version = \"1.0\")  # pinned\nbazel_dep(name = \"demo\", version = \"1.2.3\")\n\nuse_repo(x, \"y\")\n",
        ),
        (
            "bazel_dep(\r\n    name = \"a\",\r\n    version = \"1.0\",\r\n)\r\n",
            "bazel_dep(\r\n    name = \"a\",\r\n    version = \"1.0\",\r\n)\r\nbazel_dep(name = \"demo\", version = \"1.2.3\")\r\n",
        ),
        (
            "module(\n    name = \"m\",\n)\n\nregister_toolchains(\"//x\")\n",
            "module(\n    name = \"m\",\n)\n\nbazel_dep(name = \"demo\", version = \"1.2.3\")\n\nregister_toolchains(\"//x\")\n",
        ),
        (
            "bazel_dep(name = \"a\", version = \"1.0\")",
            "bazel_dep(name = \"a\", version = \"1.0\")\nbazel_dep(name = \"demo\", version = \"1.2.3\")\n",
        ),
        ("", "bazel_dep(name = \"demo\", version = \"1.2.3\")\n"),
        (
            "# root\n",
            "# root\n\nbazel_dep(name = \"demo\", version = \"1.2.3\")\n",
        ),
    ] {
        assert_eq!(insert_dep(before).as_deref(), Ok(after), "{before:?}");
    }
}

#[test]
fn insert_bazel_dep_rejects_declared_and_unsafe_names() {
    assert_eq!(
        insert_dep("bazel_dep(name = \"demo\", version = \"1.0.0\")\n"),
        Err(ModuleError::AlreadyDeclared {
            name: "demo".to_owned()
        })
    );
    assert_eq!(
        insert_dep(
            "bazel_dep(name = \"demo\", version = \"1.0.0\")\nbazel_dep(name = \"demo\", version = \"1.0.0\")\n"
        ),
        Err(ModuleError::AlreadyDeclared {
            name: "demo".to_owned()
        })
    );
    assert!(matches!(
        insert_dep("bazel_dep(name = NAME, version = \"1.0.0\")\n"),
        Err(ModuleError::ComputedName { line: _line })
    ));
    assert!(matches!(
        parse("").insert_bazel_dep("de\"mo", "1.0.0"),
        Err(ModuleError::UnsafeString { value: _value })
    ));
}

#[test]
fn insert_extension_block_appends_and_keeps_other_bytes() {
    let before = "bazel_dep(name = \"a\", version = \"1.0\")  # keep\n";
    let file = ModuleFile::parse(before).expect("parse");
    let mut item = tag("npm_translate_lock", "name", "npm");
    item.args.push((
        "list".to_owned(),
        Arg::List(vec!["x".to_owned(), "y".to_owned()]),
    ));
    let out = file
        .insert_extension_block(
            shared("npm", NPM_BZL, "npm"),
            &[item],
            &[RepoImport::unrenamed("npm")],
        )
        .expect("insert");
    assert_eq!(
        out,
        format!(
            "{before}\nnpm = use_extension(\"{NPM_BZL}\", \"npm\")\nnpm.npm_translate_lock(\n    name = \"npm\",\n    list = [\n        \"x\",\n        \"y\",\n    ],\n)\nuse_repo(npm, \"npm\")\n"
        )
    );
}

#[test]
fn insert_extension_block_renders_a_dict_argument() {
    let file = ModuleFile::parse("").expect("parse");
    let mut item = tag("annotation", "crate", "*");
    item.args.push((
        "env".to_owned(),
        Arg::Dict(vec![
            ("A".to_owned(), "$(X)".to_owned()),
            ("B".to_owned(), "y".to_owned()),
        ]),
    ));
    let out = file
        .insert_extension_block(shared("npm", NPM_BZL, "npm"), &[item], &[])
        .expect("insert");
    assert!(
        out.contains("npm.annotation(\n    crate = \"*\",\n    env = {\n        \"A\": \"$(X)\",\n        \"B\": \"y\",\n    },\n)\n"),
        "{out}"
    );
    let mut bad = tag("annotation", "crate", "*");
    bad.args.push((
        "env".to_owned(),
        Arg::Dict(vec![("A".to_owned(), "\"".to_owned())]),
    ));
    let _unused = file
        .insert_extension_block(shared("npm", NPM_BZL, "npm"), &[bad], &[])
        .unwrap_err();
}

#[test]
fn insert_extension_block_reuses_a_binding_and_skips_imported_repos() {
    let before = format!("npm = use_extension(\"{NPM_BZL}\", \"npm\")\nuse_repo(npm, \"old\")\n");
    let file = ModuleFile::parse(&before).expect("parse");
    let out = file
        .insert_extension_block(
            shared("npm", NPM_BZL, "npm"),
            &[tag("npm_translate_lock", "name", "npm")],
            &[RepoImport::unrenamed("old"), RepoImport::unrenamed("npm")],
        )
        .expect("insert");
    assert_eq!(
        out,
        format!(
            "{before}\nnpm.npm_translate_lock(\n    name = \"npm\",\n)\nuse_repo(npm, \"npm\")\n"
        )
    );
}

#[test]
fn insert_extension_block_refuses_a_binding_bound_to_another_extension() {
    let before = "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n";
    let file = ModuleFile::parse(before).expect("parse");
    let err = file
        .insert_extension_block(
            shared("npm", "@rules_dx//javascript:extensions.bzl", "npm"),
            &[],
            &[RepoImport::unrenamed("npm")],
        )
        .expect_err("binding taken");
    assert!(matches!(err, ModuleError::NoInsertPoint { .. }), "{err:?}");
}

#[test]
fn insert_extension_block_refuses_a_repository_name_in_use() {
    let file = ModuleFile::parse("bazel_dep(name = \"npm\", version = \"1\")\n").expect("parse");
    let err = file
        .insert_extension_block(
            shared("js", NPM_BZL, "npm"),
            &[],
            &[RepoImport::unrenamed("npm")],
        )
        .expect_err("repository name taken");
    assert!(matches!(err, ModuleError::NoInsertPoint { .. }), "{err:?}");
}

#[test]
fn insert_extension_block_follows_crlf() {
    let file = ModuleFile::parse("module(name = \"m\")\r\n").expect("parse");
    let out = file
        .insert_extension_block(shared("npm", NPM_BZL, "npm"), &[tag("t", "name", "n")], &[])
        .expect("insert");
    assert!(!out.replace("\r\n", "").contains('\n'), "{out:?}");
}

#[test]
fn insert_extension_block_refuses_unsafe_values() {
    let file = ModuleFile::parse("").expect("parse");
    for bad in ["a\"b", "a\\b", "a\nb"] {
        let result = file.insert_extension_block(
            shared("npm", NPM_BZL, "npm"),
            &[tag("t", "name", bad)],
            &[],
        );
        assert!(
            matches!(result, Err(ModuleError::UnsafeString { value: _value })),
            "{bad:?}"
        );
        let list_result = file.insert_extension_block(
            shared("npm", NPM_BZL, "npm"),
            &[],
            &[RepoImport::unrenamed(bad)],
        );
        assert!(
            matches!(
                list_result,
                Err(ModuleError::UnsafeString { value: _value })
            ),
            "{bad:?}"
        );
    }
}

#[test]
fn insert_extension_block_writes_an_isolated_use_and_renamed_repositories() {
    let app = ExtensionUse {
        binding: "npm_app",
        isolate: true,
        ..shared("npm_app", NPM_BZL, "npm")
    };
    let renamed = |repo: &str| RepoImport {
        alias: format!("{repo}_app"),
        repo: repo.to_owned(),
    };
    let head = format!("npm = use_extension(\"{NPM_BZL}\", \"npm\")\nuse_repo(npm, \"one\")\n");
    let first = ModuleFile::parse(&head)
        .expect("parse")
        .insert_extension_block(
            app,
            &[tag("t", "name", "n")],
            &[renamed("one"), RepoImport::unrenamed("two")],
        )
        .expect("insert");
    assert_eq!(
        first,
        format!(
            "{head}\nnpm_app = use_extension(\"{NPM_BZL}\", \"npm\", isolate = True)\nnpm_app.t(\n    name = \"n\",\n)\nuse_repo(npm_app, \"two\", one_app = \"one\")\n"
        )
    );
    let again = ModuleFile::parse(&first)
        .expect("parse")
        .insert_extension_block(
            app,
            &[],
            &[
                RepoImport::unrenamed("one"),
                renamed("two"),
                renamed("three"),
            ],
        )
        .expect("insert");
    assert_eq!(
        again,
        format!("{first}\nuse_repo(npm_app, three_app = \"three\")\n")
    );
    assert!(matches!(
        ModuleFile::parse(&first)
            .expect("parse")
            .insert_extension_block(shared("npm_app", NPM_BZL, "npm"), &[], &[]),
        Err(ModuleError::NoInsertPoint { .. })
    ));
}

#[test]
fn move_bazel_dep_above_only_moves_a_later_dep() {
    let cc = "bazel_dep(name = \"rules_cc\", version = \"1\")\n";
    let dx = "bazel_dep(name = \"rules_dx\", version = \"2\")\n";
    let moved = |source: &str| {
        ModuleFile::parse(source)
            .expect("module")
            .move_bazel_dep_above("rules_dx", "rules_cc")
    };
    for (before, after) in [
        (
            format!("module(name = \"m\")\n\n{cc}{dx}"),
            Some(format!("module(name = \"m\")\n\n{dx}{cc}")),
        ),
        (
            format!("{cc}# mine\n{}", dx.trim_end()),
            Some(format!("{dx}{cc}# mine\n")),
        ),
        (format!("{dx}{cc}"), None),
        (cc.to_owned(), None),
        (dx.to_owned(), None),
    ] {
        assert_eq!(moved(&before), Ok(after), "{before}");
    }
}
