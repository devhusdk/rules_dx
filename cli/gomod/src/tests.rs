use super::*;

fn pairs(file: &GoModFile) -> Vec<(&str, &str)> {
    file.require
        .iter()
        .map(|requirement| (requirement.module.as_str(), requirement.version.as_str()))
        .collect()
}

#[test]
fn mod_reads_require_blocks_and_single_lines() {
    let text = "module rules_dx/third_party/go\n\ngo 1.24.12\n\nrequire (\n\tgithub.com/bazelbuild/buildtools v0.0.0-20250930140053-2eb4fccefb52 // indirect\n\tgithub.com/google/go-cmp v0.6.0\n\tgithub.com/pmezard/go-difflib v1.0.0\n)\n\nrequire example.com/single v1.2.3 // indirect\n";
    let file = parse_mod(text).expect("parses");
    assert_eq!(file.module, "rules_dx/third_party/go");
    assert_eq!(file.go.as_deref(), Some("1.24.12"));
    assert_eq!(
        pairs(&file),
        vec![
            (
                "github.com/bazelbuild/buildtools",
                "v0.0.0-20250930140053-2eb4fccefb52"
            ),
            ("github.com/google/go-cmp", "v0.6.0"),
            ("github.com/pmezard/go-difflib", "v1.0.0"),
            ("example.com/single", "v1.2.3"),
        ]
    );
    let indirect = file
        .require
        .iter()
        .map(|requirement| requirement.indirect)
        .collect::<Vec<_>>();
    assert_eq!(indirect, vec![true, false, false, true]);
}

#[test]
fn mod_reads_replace_targets_in_both_forms() {
    let text = "module example.com/root\n\ngo 1.24.12\n\nrequire (\n\texample.com/local v1.0.0\n\texample.com/forked v1.0.0\n)\n\nreplace example.com/local => ../local\n\nreplace (\n\texample.com/forked => example.com/upstream v1.1.0\n\texample.com/pinned v1.0.0 => example.com/pinned v1.2.0\n)\n";
    let file = parse_mod(text).expect("parses");
    let targets = file
        .replace
        .iter()
        .map(|replacement| (replacement.module.as_str(), &replacement.target))
        .collect::<Vec<_>>();
    assert_eq!(targets.len(), 3);
    assert_eq!(
        targets[0],
        (
            "example.com/local",
            &GoReplacementTarget::FilePath("../local".to_owned())
        )
    );
    assert_eq!(
        targets[1],
        (
            "example.com/forked",
            &GoReplacementTarget::Module {
                module: "example.com/upstream".to_owned(),
                version: "v1.1.0".to_owned(),
            }
        )
    );
    assert_eq!(file.replace[2].version.as_deref(), Some("v1.0.0"));
}

#[test]
fn mod_reports_directives_that_are_not_requirements_separately() {
    let text = "module example.com/root\n\ngo 1.24.12\n\ntoolchain go1.24.12\n\nignore ./vendor\n\nexclude example.com/bad v1.0.0\n\nexclude (\n\texample.com/worse v9.9.9\n)\n\nretract v1.0.0-bad\n\nretract [v1.1.0, v1.2.0]\n";
    let file = parse_mod(text).expect("parses");
    assert_eq!(file.require, Vec::<GoRequirement>::new());
    assert_eq!(file.replace, Vec::<GoReplacement>::new());
}

#[test]
fn mod_without_a_module_directive_reads_as_empty() {
    let file = parse_mod("go 1.24.12\n").expect("parses");
    assert_eq!(file.module, "");
    assert_eq!(parse_mod("").expect("parses"), GoModFile::default());
}

#[test]
fn mod_malformed_lines_fail_instead_of_being_dropped() {
    for text in [
        "module example.com/root\nrequire (\nlone-entry\n)\n",
        "module example.com/root\nrequire onlyname\n",
        "module example.com/root\nreplace example.com/c =>\n",
        "module example.com/root\nreplace example.com/d\n",
        "module example.com/root\n)",
        "modulegithub.com/no-space\n",
        "module example.com/root\nreplace https://example.com/a => example.com/a v2.0.0\n",
        "module example.com/root\nreplace example.com/a => local\n",
        "module example.com/root\nreplace example.com/a => ../a v1.0.0\n",
        "module example.com/root\nmodule example.com/again\n",
        "module example.com/root /* note */\n",
        "module \"example.com/root\n",
        "module \"example.com/\\q\"\n",
        "module \"\"\n",
        "module exam\"ple.com\"\n",
        "go 1.24\ngo 1.25\n",
        "go (\n\t1.24\n)\n",
        "toolchain go1.24.1 go1.24.2\n",
        "godebug default\n",
        "retract [v1.0.0, v1.1.0\n",
        "retract [\n",
        "exclude example.com/a\n",
        "tool\n",
        "ignore ./a ./b\n",
        "require (\n\texample.com/a v1.0.0\n",
        "require (\n\texample.com/a v1.0.0\n) example.com/b v1.0.0\n",
        "require example.com/a (\n)\n",
        "vendor ()\n",
    ] {
        let err = parse_mod(text).expect_err(text);
        assert!(err.contains("invalid"), "{text}: {err}");
    }
    assert_eq!(
        parse_mod("module m\n\nrequire (\n\texample.com/a\n)\n").expect_err("rejects"),
        "invalid go.mod: line 4: invalid require directive"
    );
}

#[test]
fn mod_reads_every_directive_with_comments_blocks_and_quotes() {
    let lines = [
        ("module", "example.com/app"),
        ("go", "1.24.12"),
        ("toolchain", "go1.24.12"),
        ("godebug", "default=go1.21"),
        ("tool", "example.com/cmd/tool"),
        ("ignore", "./web"),
        ("exclude", "example.com/a v1.1.0"),
        ("retract", "[v1.0.0, v1.1.0]"),
        ("retract", "v1.2.0"),
        ("require", "example.com/a v1.0.0"),
        ("replace", "example.com/a => ../a"),
        ("replace", "example.com/b v1.0.0 => example.com/c v1.2.0"),
        ("replace", r#""example.com/d" => "..\\d""#),
        ("replace", r#"example.com/e => "../with space""#),
    ];
    let replace = [
        (
            "example.com/a",
            None,
            GoReplacementTarget::FilePath("../a".to_owned()),
        ),
        (
            "example.com/b",
            Some("v1.0.0"),
            upstream("example.com/c", "v1.2.0"),
        ),
        (
            "example.com/d",
            None,
            GoReplacementTarget::FilePath(r"..\d".to_owned()),
        ),
        (
            "example.com/e",
            None,
            GoReplacementTarget::FilePath("../with space".to_owned()),
        ),
    ]
    .map(|(module, version, target)| GoReplacement {
        module: module.to_owned(),
        target,
        version: version.map(str::to_owned),
    });
    for (end, marker) in [
        ("\n", None),
        (" // local copy\n", Some("local copy")),
        ("// local copy\n", Some("local copy")),
        (" // local copy\r\n", Some("local copy")),
        (
            " // see https://example.com (now)\n",
            Some("see https://example.com (now)"),
        ),
    ] {
        let expected = GoModFile {
            go: Some("1.24.12".to_owned()),
            module: "example.com/app".to_owned(),
            replace: replace.to_vec(),
            require: vec![GoRequirement {
                indirect: false,
                marker: marker.map(str::to_owned),
                module: "example.com/a".to_owned(),
                version: "v1.0.0".to_owned(),
            }],
            tool: vec!["example.com/cmd/tool".to_owned()],
        };
        let single: Vec<String> = lines
            .iter()
            .map(|(verb, args)| format!("{verb} {args}{end}"))
            .collect();
        let blocks: Vec<String> = lines
            .iter()
            .map(|(verb, args)| match *verb {
                "go" | "toolchain" => format!("{verb} {args}{end}"),
                _ => format!("{verb} ({end}\n// above\n\t{args}{end}){end}{verb} (){end}"),
            })
            .collect();
        for text in [single.concat(), blocks.concat()] {
            assert_eq!(parse_mod(&text), Ok(expected.clone()), "{text}");
        }
    }
}

#[test]
fn mod_reads_indirect_the_way_go_does() {
    for (comment, indirect) in [
        ("// indirect", true),
        ("//indirect", true),
        ("// indirect; pinned", true),
        ("// indirectly used", false),
        ("// not indirect", false),
    ] {
        let file = parse_mod(&format!("require example.com/a v1.0.0 {comment}\n")).expect(comment);
        assert_eq!(file.require[0].indirect, indirect, "{comment}");
    }
}

#[test]
fn mod_attaches_each_marker_to_its_own_line() {
    let text = "module example.com/root\n\nrequire (\n\texample.com/greet v1.0.0\n\texample.com/dev v0.1.0 // depcheck:test\n\texample.com/opt v0.2.0 // optional\n\texample.com/winonly v0.3.0 // depcheck:platform\n\texample.com/old v0.4.0 // indirect\n)\n\nrequire example.com/single v1.2.3 // depcheck:test\n";
    let file = parse_mod(text).expect("parses");
    let markers = file
        .require
        .iter()
        .map(|requirement| (requirement.module.as_str(), requirement.marker.as_deref()))
        .collect::<Vec<_>>();
    assert_eq!(
        markers,
        vec![
            ("example.com/greet", None),
            ("example.com/dev", Some("depcheck:test")),
            ("example.com/opt", Some("optional")),
            ("example.com/winonly", Some("depcheck:platform")),
            ("example.com/old", Some("indirect")),
            ("example.com/single", Some("depcheck:test")),
        ]
    );
}

#[test]
fn mod_attaches_markers_to_quoted_module_paths() {
    let text = "module example.com/root\n\nrequire (\n\t\"example.com/dev\" v0.1.0 // depcheck:test\n\t`example.com/opt` v0.2.0 // optional\n)\n\nrequire \"example.com/single\" v1.2.3 // depcheck:platform\n";
    let file = parse_mod(text).expect("parses");
    let markers = file
        .require
        .iter()
        .map(|requirement| (requirement.module.as_str(), requirement.marker.as_deref()))
        .collect::<Vec<_>>();
    assert_eq!(
        markers,
        vec![
            ("example.com/dev", Some("depcheck:test")),
            ("example.com/opt", Some("optional")),
            ("example.com/single", Some("depcheck:platform")),
        ]
    );
}

#[test]
fn mod_ignores_comments_that_belong_to_other_directives() {
    let text = "module example.com/root\n\n// depcheck:test\n\ngodebug default=go1.21 // depcheck:optional\n\ntool example.com/cmd/tool // depcheck:platform\n\nrequire (\n\texample.com/a v1.0.0\n\texample.com/b v1.0.0 // depcheck:test\n)\n\nexclude (\n\texample.com/a v9.9.9 // depcheck:platform\n)\n";
    let file = parse_mod(text).expect("parses");
    let markers = file
        .require
        .iter()
        .map(|requirement| (requirement.module.as_str(), requirement.marker.as_deref()))
        .collect::<Vec<_>>();
    assert_eq!(
        markers,
        vec![
            ("example.com/a", None),
            ("example.com/b", Some("depcheck:test")),
        ]
    );
}

#[test]
fn sum_keeps_the_highest_hashed_version() {
    let text =
        "# header\n\nx v0.9.0/go.mod h1:a\nsolo-token\nx v1.0.0 h1:b\nx v1.0.0/go.mod h1:c\n";
    let packages = parse_sum(text).unwrap();
    assert_eq!(packages.len(), 1);
    assert_eq!(packages["x"], "v1.0.0");
    assert!(parse_sum("").unwrap().is_empty());
    let pick = |first: &str, second: &str| {
        parse_sum(&format!(
            "m {first} h1:x\nm {second} h1:y\nm {first} h1:x\n"
        ))
        .unwrap()["m"]
            .clone()
    };
    assert_eq!(pick("v1.9.0", "v1.10.0"), "v1.10.0");
    assert_eq!(pick("v1.10.0", "v1.9.0"), "v1.10.0");
    assert_eq!(pick("v1.0.0-rc.1", "v1.0.0"), "v1.0.0");
    assert_eq!(pick("v1.0.0-rc.2", "v1.0.0-rc.10"), "v1.0.0-rc.10");
    assert_eq!(pick("v1.0.0-1", "v1.0.0-alpha"), "v1.0.0-alpha");
    assert_eq!(
        pick(
            "v0.0.0-20240101000000-aaaaaaaaaaaa",
            "v0.0.0-20250101000000-bbbbbbbbbbbb"
        ),
        "v0.0.0-20250101000000-bbbbbbbbbbbb"
    );
    assert_eq!(
        pick("v2.0.0+incompatible", "v2.1.0+incompatible"),
        "v2.1.0+incompatible"
    );
    assert_eq!(pick("garbage", "v0.0.1"), "v0.0.1");
}

#[test]
fn sum_falls_back_to_go_mod_only_versions() {
    let text = "a v1.0.0/go.mod h1:a\na v1.2.0/go.mod h1:b\nb v1.0.0 h1:c\nb v3.0.0/go.mod h1:d\n";
    let packages = parse_sum(text).unwrap();
    assert_eq!(packages["a"], "v1.2.0");
    assert_eq!(packages["b"], "v1.0.0");
}

#[test]
fn set_keeps_a_comment_glued_to_the_version() {
    let line = "module m\nrequire example.com/a v1.0.0// indirect\n";
    assert_eq!(
        set(line, "example.com/a").unwrap(),
        "module m\nrequire example.com/a v1.2.0// indirect\n"
    );
    let block =
        "module m\nrequire (\n\texample.com/a v1.0.0// indirect\n\texample.com/b v1.0.0\n)\n";
    assert_eq!(
        set(block, "example.com/a").unwrap(),
        "module m\nrequire (\n\texample.com/a v1.2.0// indirect\n\texample.com/b v1.0.0\n)\n"
    );
}

#[test]
fn mod_reads_a_comment_glued_to_the_version() {
    let file = parse_mod("module m\nrequire example.com/a v1.0.0// indirect\n").unwrap();
    assert_eq!(file.require[0].version, "v1.0.0");
    assert!(file.require[0].indirect);
    assert_eq!(file.require[0].marker.as_deref(), Some("indirect"));
}

fn set(text: &str, module: &str) -> Result<String, GoEditError> {
    set_require_version(text, module, "v1.2.0")
}

#[test]
fn set_changes_the_requirement_and_not_the_comment() {
    let text = "module example.com/app\nrequire example.com/pkg v1.0.0 // pinned after v0.9.0\n";
    assert_eq!(
        set(text, "example.com/pkg").expect("edit"),
        "module example.com/app\nrequire example.com/pkg v1.2.0 // pinned after v0.9.0\n"
    );
}

#[test]
fn set_edits_block_entries_and_keeps_markers_order_and_other_directives() {
    let text = "module example.com/app\n\ngo 1.24\n\nrequire (\n\texample.com/a v1.0.0 // indirect\n\texample.com/pkg   v1.0.0   // v0.1.0 v0.2.0\n\texample.com/z v3.0.0\n)\n\nreplace example.com/pkg v1.0.0 => example.com/fork v1.0.0\nexclude example.com/pkg v1.1.0\nretract v1.0.0 // v1.0.0\n";
    let out = set(text, "example.com/pkg").expect("edit");
    assert_eq!(
        out,
        text.replace(
            "example.com/pkg   v1.0.0   // v0.1.0 v0.2.0",
            "example.com/pkg   v1.2.0   // v0.1.0 v0.2.0"
        )
    );
    let file = parse_mod(&out).expect("reparse");
    assert_eq!(file.replace.len(), 1);
    assert!(file.require[0].indirect);
}

#[test]
fn set_handles_quoted_paths_and_versions_and_crlf() {
    let text = "module example.com/app\r\nrequire \"example.com/pkg\" \"v1.0.0\" // x\r\nrequire (\r\n\t`example.com/b` v1.0.0\r\n)\r\n";
    let quoted = set(text, "example.com/pkg").expect("edit");
    assert!(
        quoted.contains("\"example.com/pkg\" \"v1.2.0\" // x\r\n"),
        "{quoted}"
    );
    let raw = set(text, "example.com/b").expect("edit");
    assert!(raw.contains("`example.com/b` v1.2.0\r\n"), "{raw}");
}

#[test]
fn set_ignores_other_directives_that_name_the_module() {
    let text = "module example.com/app\nrequire example.com/other v1.0.0\nreplace example.com/pkg => example.com/fork v1.0.0\nexclude example.com/pkg v1.0.0\n";
    assert_eq!(set(text, "example.com/pkg"), Err(GoEditError::NotFound));
}

#[test]
fn set_rejects_duplicate_requirements() {
    let text = "module example.com/app\nrequire example.com/pkg v1.0.0\nrequire (\n\texample.com/pkg v1.1.0\n)\n";
    assert_eq!(set(text, "example.com/pkg"), Err(GoEditError::Ambiguous(2)));
}

#[test]
fn set_rejects_malformed_files_and_versions() {
    assert!(matches!(
        set(
            "module example.com/app\nrequire example.com/pkg\n",
            "example.com/pkg"
        ),
        Err(GoEditError::Invalid(_))
    ));
    let text = "module example.com/app\nrequire example.com/pkg v1.0.0\n";
    assert!(matches!(
        set_require_version(text, "example.com/pkg", "v1 2"),
        Err(GoEditError::Invalid(_))
    ));
    assert!(matches!(
        set_require_version(text, "example.com/pkg", ""),
        Err(GoEditError::Invalid(_))
    ));
}

fn target_for<'file>(
    file: &'file GoModFile,
    module: &str,
    version: &str,
) -> Option<&'file GoReplacementTarget> {
    file.replacement_for(module, version)
        .map(|replacement| &replacement.target)
}

fn upstream(module: &str, version: &str) -> GoReplacementTarget {
    GoReplacementTarget::Module {
        module: module.to_owned(),
        version: version.to_owned(),
    }
}

#[test]
fn replacement_for_matches_version_qualified_directives_only_on_that_version() {
    let text = "module example.com/app\nrequire example.com/lib v1.2.0\nreplace example.com/lib v1.0.0 => example.com/lib v1.3.0\n";
    let file = parse_mod(text).expect("parses");
    assert_eq!(target_for(&file, "example.com/lib", "v1.2.0"), None);
    assert_eq!(
        target_for(&file, "example.com/lib", "v1.0.0"),
        Some(&upstream("example.com/lib", "v1.3.0"))
    );
    let local =
        parse_mod("module a\nreplace example.com/lib v1.0.0 => ../local\n").expect("parses");
    assert_eq!(target_for(&local, "example.com/lib", "v1.2.0"), None);
    assert_eq!(
        target_for(&local, "example.com/lib", "v1.0.0"),
        Some(&GoReplacementTarget::FilePath("../local".to_owned()))
    );
}

#[test]
fn replacement_for_prefers_specific_version_over_wildcard_in_any_order() {
    for text in [
        "module a\nreplace (\n\texample.com/lib => example.com/wild v1.0.0\n\texample.com/lib v1.2.0 => example.com/exact v2.0.0 // pin\n)\n",
        "module a\nreplace (\n\texample.com/lib v1.2.0 => example.com/exact v2.0.0\n\t// comment\n\texample.com/lib => example.com/wild v1.0.0\n)\n",
    ] {
        let file = parse_mod(text).expect("parses");
        assert_eq!(
            target_for(&file, "example.com/lib", "v1.2.0"),
            Some(&upstream("example.com/exact", "v2.0.0"))
        );
        assert_eq!(
            target_for(&file, "example.com/lib", "v1.5.0"),
            Some(&upstream("example.com/wild", "v1.0.0"))
        );
        assert_eq!(target_for(&file, "example.com/other", "v1.2.0"), None);
    }
}

#[test]
fn duplicate_replacements_for_one_module_version_are_errors() {
    let wildcard =
        "module a\nreplace example.com/lib => ../one\nreplace example.com/lib => ../two\n";
    assert!(
        parse_mod(wildcard)
            .expect_err("rejects")
            .contains("multiple replacements")
    );
    let exact = "module a\nreplace (\n\texample.com/lib v1.0.0 => ../one\n\texample.com/lib v1.0.0 => ../two\n)\n";
    let _rejected = parse_mod(exact).expect_err("rejects");
    let mixed =
        "module a\nreplace example.com/lib v1.0.0 => ../one\nreplace example.com/lib => ../two\n";
    let _parsed = parse_mod(mixed).expect("parses");
}

#[test]
fn insert_require_lands_sorted_in_the_first_direct_block() {
    let head = "module example.com/root\n\ngo 1.24.12\n\n";
    for (before, after) in [
        (
            "require (\n\texample.com/a v1.0.0\n\texample.com/z v1.0.0\n)\n",
            "require (\n\texample.com/a v1.0.0\n\texample.com/new v1.2.3\n\texample.com/z v1.0.0\n)\n",
        ),
        (
            "require (\n\texample.com/a v1.0.0 // indirect\n)\n\nrequire (\n    example.com/b v1.0.0 // pinned\n)\n",
            "require (\n\texample.com/a v1.0.0 // indirect\n)\n\nrequire (\n    example.com/b v1.0.0 // pinned\n    example.com/new v1.2.3\n)\n",
        ),
        (
            "require (\r\n\texample.com/a v1.0.0\r\n)\r\n",
            "require (\r\n\texample.com/a v1.0.0\r\n\texample.com/new v1.2.3\r\n)\r\n",
        ),
        (
            "require example.com/a v1.0.0\n",
            "require (\n\texample.com/a v1.0.0\n\texample.com/new v1.2.3\n)\n",
        ),
        (
            "require example.com/z v1.0.0 // pinned\r\n\r\ntool example.com/z\r\n",
            "require (\r\n\texample.com/new v1.2.3\r\n\texample.com/z v1.0.0 // pinned\r\n)\r\n\r\ntool example.com/z\r\n",
        ),
        (
            "require \"example.com/a\" v1.0.0",
            "require (\n\t\"example.com/a\" v1.0.0\n\texample.com/new v1.2.3\n)\n",
        ),
        (
            "require example.com/a v1.0.0 // indirect\n",
            "require example.com/a v1.0.0 // indirect\n\nrequire (\n\texample.com/new v1.2.3\n)\n",
        ),
        (
            "require ()\n\nexclude (\n\texample.com/x v1.0.0\n)\n",
            "require ()\n\nexclude (\n\texample.com/x v1.0.0\n)\n\nrequire (\n\texample.com/new v1.2.3\n)\n",
        ),
        (
            "replace (\n\texample.com/x => ../x\n)\n",
            "replace (\n\texample.com/x => ../x\n)\n\nrequire (\n\texample.com/new v1.2.3\n)\n",
        ),
    ] {
        let got = insert_require(&format!("{head}{before}"), "example.com/new", "v1.2.3");
        assert_eq!(got, Ok(format!("{head}{after}")), "{before:?}");
    }
}

#[test]
fn insert_require_rejects_declared_and_malformed_input() {
    let text = "module example.com/root\n\nrequire example.com/new v1.0.0 // indirect\n";
    assert_eq!(
        insert_require(text, "example.com/new", "v1.2.3"),
        Err(GoEditError::Ambiguous(1))
    );
    assert!(matches!(
        insert_require(
            "module example.com/root\nrequire (\n",
            "example.com/new",
            "v1.2.3"
        ),
        Err(GoEditError::Invalid(_))
    ));
    assert!(matches!(
        insert_require("module example.com/root\n", "example.com/new", "v1 2"),
        Err(GoEditError::Invalid(_))
    ));
}

#[test]
fn edits_change_only_the_target_entry() {
    let inputs = [
        "module m\nrequire \"example.com/a\" v1.0.0 // indirect\nrequire example.com/b v1.0.0\n",
        "module m\nrequire (\n\texample.com/a v1.0.0// indirect\n\texample.com/b v1.0.0 // pinned\n)\n",
        "module m\r\nrequire (\r\n\texample.com/a v1.0.0\r\n\texample.com/b v1.0.0 // indirect\r\n)\r\n",
        "module m\nrequire example.com/a v1.0.0\nrequire (\n\texample.com/b v1.0.0\n)\n",
    ];
    for text in inputs {
        let before = parse_mod(text).expect("parses");
        let edited = set(text, "example.com/a").expect("edit");
        let after = parse_mod(&edited).expect("reparses");
        assert_eq!(before.require.len(), after.require.len(), "{text:?}");
        for (old, new) in before.require.iter().zip(&after.require) {
            assert_eq!(old.module, new.module, "{text:?}");
            assert_eq!(old.marker, new.marker, "{text:?}");
            assert_eq!(old.indirect, new.indirect, "{text:?}");
            if old.module == "example.com/a" {
                assert_eq!(new.version, "v1.2.0", "{text:?}");
            } else {
                assert_eq!(old.version, new.version, "{text:?}");
            }
        }
        let inserted = insert_require(text, "example.com/new", "v1.2.3").expect("insert");
        let reinserted = parse_mod(&inserted).expect("reparses");
        assert_eq!(
            reinserted.require.len(),
            before.require.len() + 1,
            "{text:?}"
        );
        for old in &before.require {
            let kept = reinserted
                .require
                .iter()
                .find(|req| req.module == old.module)
                .unwrap();
            assert_eq!(
                (&kept.version, &kept.marker, kept.indirect),
                (&old.version, &old.marker, old.indirect),
                "{text:?}"
            );
        }
    }
}

#[test]
fn setting_the_current_version_is_a_byte_identical_no_op() {
    let text = "module m\nrequire (\n\texample.com/a v1.2.0// indirect\r\n\t\"example.com/b\" v1.0.0 // x\n)\n";
    assert_eq!(set(text, "example.com/a").unwrap(), text);
}

#[test]
fn proxy_escape_marks_each_capital() {
    for (module, want) in [
        ("example.com/lib", "example.com/lib"),
        ("github.com/Azure/SDK", "github.com/!azure/!s!d!k"),
        ("example.com/\u{c6}", "example.com/\u{c6}"),
    ] {
        assert_eq!(proxy_escape(module), want);
    }
}

#[test]
fn a_repository_is_named_the_way_gazelle_names_it() {
    for (module, name) in [
        ("github.com/pkg/errors", "com_github_pkg_errors"),
        (
            "github.com/Azure/go-autorest",
            "com_github_azure_go_autorest",
        ),
        ("gopkg.in/yaml.v3", "in_gopkg_yaml_v3"),
        ("golang.org/x/text", "org_golang_x_text"),
        ("example.com", "com_example"),
    ] {
        assert_eq!(repository_name(module), name, "{module}");
    }
}

#[test]
fn an_override_replaces_only_the_name_of_its_own_module() {
    let overrides = BTreeMap::from([("example.com/lib", "renamed")]);
    for (module, name) in [
        ("example.com/lib", "renamed"),
        ("example.com/lib/v2", "com_example_lib_v2"),
    ] {
        assert_eq!(
            imported_repository_name(module, &overrides),
            name,
            "{module}"
        );
    }
}

#[test]
fn a_module_is_direct_when_a_package_or_a_tool_uses_it() {
    let file = parse_mod(
        "module example.com/app\n\nrequire (\n\texample.com/a v1.0.0\n\texample.com/b v1.0.0 // indirect\n\texample.com/tool v1.0.0 // indirect\n\texample.com/tools v1.0.0 // indirect\n)\n\ntool example.com/tool/cmd/x\n",
    )
    .expect("parses");
    assert_eq!(
        file.direct_modules().collect::<Vec<_>>(),
        ["example.com/a", "example.com/tool"]
    );
}

#[test]
fn work_lists_the_folders_it_uses() {
    assert_eq!(
        parse_work(
            "go 1.24\n\ntoolchain go1.24.1\n\ngodebug default=go1.21\n\nuse ./app // the app\nuse (\n\t.\n\t\"../with space\"\n)\n\nreplace example.com/a => ./a\n"
        ),
        Ok(["./app", ".", "../with space"].map(str::to_owned).to_vec())
    );
    assert_eq!(
        parse_work("use ./app ./svc\n"),
        Err("line 1: invalid use directive".to_owned())
    );
}

#[test]
fn removing_a_requirement_leaves_no_empty_block() {
    let base = "module example.com/app\n\nrequire example.com/a v1.0.0\n";
    let added = insert_require(base, "example.com/b", "v1.0.0").expect("inserted");
    assert_eq!(
        remove_require(&added, "example.com/b"),
        Ok("module example.com/app\n\nrequire (\n\texample.com/a v1.0.0\n)\n".to_owned())
    );
    for (before, after) in [
        (
            "module m\n\nrequire (\n\texample.com/b v1.0.0\n)\n\nrequire example.com/a v1.0.0\n",
            "module m\n\nrequire example.com/a v1.0.0\n",
        ),
        (
            "module m\nrequire (\n\t// kept\n\texample.com/b v1.0.0\n)\n",
            "module m\nrequire (\n\t// kept\n)\n",
        ),
        (
            "module m\r\n\r\nrequire (\r\n\texample.com/b v1.0.0\r\n)\r\n",
            "module m\r\n",
        ),
    ] {
        assert_eq!(
            remove_require(before, "example.com/b"),
            Ok(after.to_owned()),
            "{before:?}"
        );
    }
}
