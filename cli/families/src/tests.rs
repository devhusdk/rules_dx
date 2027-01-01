use super::*;

#[test]
fn core_ships_the_general_docs_aspect() {
    assert_eq!(
        core_docs()
            .iter()
            .flat_map(DocsFiles::labels)
            .collect::<Vec<_>>(),
        vec!["tools/docs:aspect.bzl%real_docs_aspect".to_owned()]
    );
}

#[test]
fn docs_entries_merge_by_aspect_file() {
    let docs = parse_docs(&[
        r#"{"name": "y", "docs": {"bzl": "d:a.bzl", "aspects": ["a_docs"]}}"#,
        r#"{"name": "x", "docs": {"bzl": "d:a.bzl", "aspects": ["a_docs"]}}"#,
        r#"{"name": "none"}"#,
    ])
    .expect("parses");
    assert_eq!(
        docs,
        vec![DocsFiles {
            bzl: "d:a.bzl".to_owned(),
            languages: vec!["x".to_owned(), "y".to_owned()],
            aspects: vec!["a_docs".to_owned()],
        }]
    );
}

#[test]
fn source_extensions_join_the_languages_of_one_ecosystem() {
    for (language, want) in [
        ("script", &[".component", ".script"][..]),
        ("component", &[".component", ".script"]),
        ("other", &[".other"]),
        ("alone", &[".alone"]),
        ("unknown", &[]),
    ] {
        let manifests = parse_manifests(&[
            r#"{"name": "script", "ecosystems": ["one"], "quality": {"file_extensions": [".script"]}}"#,
            r#"{"name": "component", "ecosystems": ["one"], "quality": {"file_extensions": [".component"]}}"#,
            r#"{"name": "bare", "ecosystems": ["one"]}"#,
            r#"{"name": "other", "ecosystems": ["two"], "quality": {"file_extensions": [".other"]}}"#,
            r#"{"name": "alone", "quality": {"file_extensions": [".alone"]}}"#,
            r#"{"name": "neighbor", "quality": {"file_extensions": [".neighbor"]}}"#,
        ])
        .expect("parse");
        let found = extensions_sharing_ecosystem(manifests, language);
        assert!(
            found.iter().map(String::as_str).eq(want.iter().copied()),
            "{language}: {found:?}"
        );
    }
}

#[test]
fn every_docs_language_has_one_aspect_file() {
    let mut owners: BTreeMap<&str, &str> = BTreeMap::new();
    for files in docs_languages() {
        assert!(!files.aspects.is_empty(), "{}", files.bzl);
        for language in &files.languages {
            let seen = owners.insert(language, &files.bzl);
            assert!(seen.is_none(), "{language}: {seen:?} and {}", files.bzl);
        }
    }
    assert_ne!(docs_languages().len(), 0usize);
}

#[test]
fn a_rule_belongs_to_the_language_of_its_file_and_to_those_that_share_it() {
    let manifests = parse_manifests(&[
        r#"{"name": "one", "rule_files": ["@rules_one//one:lib.bzl", "//two/private:one.bzl"]}"#,
        r#"{"name": "two"}"#,
        r#"{"name": "three", "shared_rule_files": ["@rules_one//one:lib.bzl", "@rules_two//:all.bzl"],
            "quality": {"bzl": "three:three.bzl", "file_extensions": [".three", ".3"]}}"#,
    ])
    .expect("parse");
    let inert = InertRules {
        kinds: BTreeSet::new(),
        rule_files: ["//two/private:inert.bzl".to_owned()].into(),
    };
    let none: &[&str] = &[];
    for (file, sources, want) in [
        ("@rules_one//one:lib.bzl", none, &["one"][..]),
        (
            "@rules_one//one:lib.bzl",
            &["//a:a.one", "//a:three"],
            &["one"],
        ),
        (
            "@rules_one//one:lib.bzl",
            &["//a:a.one", "//a:b.3"],
            &["one", "three"],
        ),
        ("@rules_two//:all.bzl", &["//a:a.three"], &["three"]),
        ("@rules_two//:all.bzl", &["//a:a.one"], none),
        ("@rules_one//one:other.bzl", &["//a:a.three"], none),
        ("@one//one:lib.bzl", none, none),
        ("//two/private:one.bzl", none, &["one"]),
        ("//two/private:defs.bzl", none, &["two"]),
        ("//two:defs.bzl", none, &["two"]),
        ("//two/private:inert.bzl", none, none),
        ("//core/private:defs.bzl", none, none),
    ] {
        let sources: Vec<String> = sources.iter().map(|&source| source.to_owned()).collect();
        assert_eq!(
            owners_of(&manifests, &inert, file).languages(&sources),
            want,
            "{file} with {sources:?}"
        );
    }
}

#[test]
fn a_listed_rule_file_has_one_language_and_a_shared_one_needs_a_source() {
    let mut owners: BTreeMap<String, String> = BTreeMap::new();
    for manifest in shipped() {
        let name = manifest.name.as_str();
        for file in manifest.rule_files {
            assert_eq!(rule_owners(&file).languages(&[]), [name], "{file}");
            let seen = owners.insert(file, name.to_owned());
            assert_eq!(seen, None, "{name}");
        }
        let extensions = manifest
            .quality
            .map(|quality| quality.files.file_extensions)
            .unwrap_or_default();
        for file in manifest.shared_rule_files {
            let shared = rule_owners(&file);
            assert!(!shared.languages(&[]).contains(&name), "{name}: {file}");
            assert_ne!(extensions.len(), 0usize, "{name}");
            for extension in &extensions {
                let found = shared.languages(&[format!("//a:a{extension}")]);
                assert!(found.contains(&name), "{name}: {file} with {extension}");
            }
        }
    }
    assert_ne!(owners.len(), 0usize);
}

#[test]
fn licenses_list_the_setup_ids_with_the_quality_marks() {
    let cc = licenses()
        .iter()
        .find(|entry| entry.language == "cc")
        .expect("cc lists a license");
    assert!(cc.marks.iter().any(|mark| mark == ".cc"), "{cc:?}");
    assert!(
        cc.licenses
            .iter()
            .any(|license| license.id == "visual-studio-build-tools"
                && license
                    .platforms
                    .iter()
                    .any(|platform| platform == "windows_x86_64")),
        "{cc:?}"
    );
    assert!(licenses().iter().all(|entry| !entry.licenses.is_empty()));
}

#[test]
fn source_edges_merge_the_rule_kinds_of_one_attribute() {
    let manifests = [
        r#"{"quality": {"bzl": "a:a.bzl", "source_edges": {"embed": ["x_test"], "crate": ["y_test"]}}}"#,
        r#"{"quality": {"bzl": "b:b.bzl", "source_edges": {"embed": ["z_test", "x_test"]}}}"#,
        r#"{"quality": {"bzl": "c:c.bzl"}}"#,
        r#"{"name": "no quality"}"#,
    ]
    .map(|text| serde_json::from_str(text).expect("manifest"));
    let kinds = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    assert_eq!(
        merge_source_edges(manifests.into()),
        BTreeMap::from([
            ("crate".to_owned(), kinds(&["y_test"])),
            ("embed".to_owned(), kinds(&["x_test", "z_test"])),
        ])
    );
}

#[test]
fn setup_flags_follow_the_named_languages() {
    let manifests = shipped();
    let expected = |names: &[&str]| -> Vec<(String, Vec<String>)> {
        let mut found: Vec<(String, Vec<String>)> = manifests
            .iter()
            .filter(|manifest| names.contains(&manifest.name.as_str()))
            .filter_map(|manifest| Some((manifest.name.clone(), manifest.setup.clone()?.flags)))
            .filter(|entry| !entry.1.is_empty())
            .collect();
        found.sort_by(|left, right| left.0.cmp(&right.0));
        found
    };
    let with_flags: Vec<String> = expected(&names_of(&manifests))
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert!(with_flags.len() > 1, "need two languages to order");
    let names: Vec<&str> = with_flags.iter().map(String::as_str).collect();
    let reversed: Vec<&str> = names.iter().rev().copied().collect();
    for asked in [names.clone(), reversed] {
        let found = setup_flags(asked.iter().copied());
        assert_eq!(found, expected(&names));
        assert!(
            found.is_sorted_by(|left, right| left.0 < right.0),
            "grouped by language, in name order: {found:?}"
        );
    }
    for name in &names {
        let alone = setup_flags([*name]);
        assert_eq!(alone.len(), 1, "{name}");
        assert_eq!(alone, expected(&[name]));
    }
    let silent: Vec<&str> = names_of(&manifests)
        .into_iter()
        .filter(|name| !names.contains(name))
        .collect();
    assert_eq!(setup_flags(silent.iter().copied()).len(), 0usize);
}

fn names_of(manifests: &[Manifest]) -> Vec<&str> {
    manifests
        .iter()
        .map(|manifest| manifest.name.as_str())
        .collect()
}

#[test]
fn setup_flags_set_only_rules_dx_settings() {
    let names: Vec<String> = shipped()
        .into_iter()
        .map(|manifest| manifest.name)
        .collect();
    let foreign: Vec<String> = setup_flags(names.iter().map(String::as_str))
        .into_iter()
        .flat_map(|(_, flags)| flags)
        .filter(|flag| {
            flag.split_whitespace()
                .filter_map(|word| word.strip_prefix("--@"))
                .any(|label| !label.starts_with("rules_dx//"))
        })
        .collect();
    assert_eq!(foreign, Vec::<String>::new());
}

#[test]
fn build_settings_follow_the_named_languages() {
    assert_eq!(build_settings_off(["python", "rust"]), ["go", "scala"]);
    assert_eq!(
        build_settings_off(["cc", "core", "yaml"]),
        ["go", "python", "rust", "scala"]
    );
    assert_eq!(
        build_settings_off(["go", "python", "rust", "scala"]),
        Vec::<String>::new()
    );
    assert_eq!(build_settings_off(["not_a_language"]), Vec::<String>::new());
    assert_eq!(build_settings_off([]), Vec::<String>::new());
}

#[test]
fn quality_marks_list_each_quality_language_with_its_files() {
    let marks = quality_marks();
    assert_eq!(marks.len(), quality_languages_by_name());
    let dockerfile = marks
        .iter()
        .find(|entry| entry.language == "dockerfile")
        .expect("dockerfile has a quality entry");
    assert!(dockerfile.marks.iter().any(|mark| mark == ".dockerfile"));
    assert!(dockerfile.marks.iter().any(|mark| mark == "Dockerfile"));
}

fn quality_languages_by_name() -> usize {
    shipped()
        .iter()
        .filter(|manifest| manifest.quality.is_some())
        .count()
}

#[test]
fn every_command_is_a_rules_dx_label() {
    let all: Vec<&str> = COMMAND_TARGETS
        .iter()
        .copied()
        .chain(
            commands()
                .values()
                .flat_map(|table| table.values().map(String::as_str)),
        )
        .collect();
    assert!(all.len() > COMMAND_TARGETS.len(), "{all:?}");
    for label in all {
        assert!(label.starts_with("@rules_dx//"), "{label}");
    }
}

#[test]
fn command_looks_up_a_tool_of_a_language() {
    assert_eq!(command("go", "go"), Some("@rules_dx//go/private/tools:go"));
    assert_eq!(command("go", "mix"), None);
    assert_eq!(command("nope", "go"), None);
    assert_eq!(
        language_commands("elixir"),
        ["@rules_dx//elixir/private/tools:mix"]
    );
    let rust = language_commands("rust");
    for label in [
        "@rules_dx//rust:cargo",
        "@rules_dx//rust/private/ide:discover",
        "@rules_dx//rust/private/ide:flycheck",
    ] {
        assert!(rust.contains(&label), "{label}: {rust:?}");
    }
    assert_eq!(language_commands("haskell").len(), 0usize);
}

#[test]
fn repo_relative_drops_the_rules_dx_repo() {
    assert_eq!(repo_relative(GENERATE), "dx:generate");
    assert_eq!(repo_relative(DX), "dx/launch:dx");
}

#[test]
fn resolvers_name_the_setup_hub_resolver_labels() {
    assert_eq!(resolvers("zig"), ["@rules_dx//zig/private/tools/lock"]);
    assert_eq!(resolvers("go").len(), 0usize);
    assert_eq!(resolvers("kotlin").len(), 0usize);
}

#[test]
fn only_linguist_ts_files_are_qt_translations() {
    let scratch = dx_test_scratch::tempdir("dx-families-");
    std::fs::create_dir_all(scratch.path().join("module.ts")).expect("directory");
    for (name, text, want) in [
        (
            "xml.ts",
            "<?xml version=\"1.0\"?>\n<!DOCTYPE TS>\n<TS/>\n",
            true,
        ),
        ("doctype.ts", "<!DOCTYPE TS><TS/>", true),
        ("UPPER.TS", "<!DOCTYPE TS>\n", true),
        ("bom.ts", "\u{feff}\r\n\t <?xml version=\"1.0\"?>\n", true),
        ("form_feed.ts", "\u{c}<?xml version=\"1.0\"?>\n", true),
        ("app.ts", "const x = `<?xml version=\"1.0\"?>`;\n", false),
        ("empty.ts", "", false),
        ("app.tsx", "<?xml version=\"1.0\"?>\n", false),
        ("pom.xml", "<?xml version=\"1.0\"?>\n", false),
    ] {
        let path = scratch.path().join(name);
        std::fs::write(&path, text).expect("write");
        let found = is_qt_translation_file(&path).expect("read");
        assert_eq!(found, Some(want), "{name}");
    }
    for name in ["missing.ts", "app.ts/child.ts", "module.ts"] {
        let found = is_qt_translation_file(&scratch.path().join(name));
        assert_eq!(found.expect("no file"), None, "{name}");
    }
}

fn parse_docs(texts: &[&str]) -> Result<Vec<DocsFiles>, serde_json::Error> {
    Ok(merge_docs(parse_manifests(texts)?))
}

fn parse_manifests(texts: &[&str]) -> Result<Vec<Manifest>, serde_json::Error> {
    texts
        .iter()
        .map(|text| serde_json::from_str(text))
        .collect()
}

#[test]
fn the_shipped_language_table_parses() {
    assert!(shipped_table().is_some_and(|table| !table.languages.is_empty()));
}

#[test]
fn a_rule_file_names_the_setting_that_allows_all_warnings_of_its_language() {
    for (file, rule, mnemonic, attribute) in [
        ("//cc:defs.bzl", "cc_library", None, Some("copts")),
        (
            "//kotlin:defs.bzl",
            "kotlin_test",
            None,
            Some("kotlinc_opts"),
        ),
        (
            "//erlang:defs.bzl",
            "erlang_app",
            None,
            Some("warnings_as_errors"),
        ),
        ("//lua:defs.bzl", "lua_library", None, None),
        ("//app:own.bzl", "own_rule", Some("Javac"), None),
        (
            "//scala:defs.bzl",
            "scala_library",
            Some("Scalac"),
            Some("scalacopts"),
        ),
        (
            "//scala:defs.bzl",
            "scala_library",
            Some("Javac"),
            Some("javacopts"),
        ),
        (
            "//scala:defs.bzl",
            "scala_library",
            Some("Unknown"),
            Some("scalacopts"),
        ),
        (
            "//kotlin:defs.bzl",
            "kotlin_library",
            Some("Javac"),
            Some("kotlinc_opts"),
        ),
        (
            "//cuda:defs.bzl",
            "cuda_library",
            Some("CudaCompile"),
            Some("copts"),
        ),
        (
            "//cuda:defs.bzl",
            "cuda_binary",
            Some("CudaCompile"),
            Some("cuda_copts"),
        ),
        (
            "//cuda:defs.bzl",
            "cuda_test",
            Some("CudaCompile"),
            Some("cuda_copts"),
        ),
        (
            "//cuda:defs.bzl",
            "cuda_bench",
            Some("CudaCompile"),
            Some("cuda_copts"),
        ),
        (
            "//cuda:defs.bzl",
            "cuda_binary",
            Some("CppCompile"),
            Some("copts"),
        ),
    ] {
        assert_eq!(
            allow_warnings(file, mnemonic).map(|allow| allow.attribute_of(rule)),
            attribute,
            "{rule} {mnemonic:?}"
        );
    }
}

#[test]
fn the_warning_rows_of_a_language_share_its_setting_for_all_warnings() {
    let allow = AllowWarnings {
        attribute: "opts".to_owned(),
        rule_attributes: BTreeMap::new(),
        value: AllowValue::Flags(vec!["-w".to_owned()]),
    };
    let manifests = parse_manifests(&[
        r#"{"name": "a", "allow_warnings": {"attribute": "opts", "value": ["-w"]}, "warnings": [{"actions": ["A"]}, {"actions": ["B"]}]}"#,
        r#"{"name": "b", "warnings": [{"actions": ["C"]}]}"#,
    ])
    .expect("manifests");
    let allows: Vec<_> = rows_of(manifests)
        .into_iter()
        .map(|row| row.allow)
        .collect();
    assert_eq!(allows, [Some(allow.clone()), Some(allow), None]);
}
