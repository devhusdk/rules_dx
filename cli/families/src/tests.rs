use super::*;

#[test]
fn quality_entries_merge_by_aspect_file() {
    let merged = parse_quality(&[
        r#"{"platforms": ["macos_arm64", "linux_x86_64"], "quality": {"bzl": "core/quality:families/a.bzl", "file_extensions": [".y"]}}"#,
        r#"{"platforms": ["linux_x86_64"], "quality": {"bzl": "core/quality:families/a.bzl", "file_extensions": [".x"], "aspects": {"lint": ["a_lint"]}}}"#,
        r#"{"name": "no quality"}"#,
    ])
    .expect("parse");
    assert_eq!(
        merged,
        vec![QualityFiles {
            aspect_rule_kinds: Vec::new(),
            aspect_yaml_keys: Vec::new(),
            bzl: "core/quality:families/a.bzl".to_owned(),
            file_extensions: vec![".x".to_owned(), ".y".to_owned()],
            file_names: Vec::new(),
            licenses: Vec::new(),
            tools: Vec::new(),
            aspects: BTreeMap::from([("lint".to_owned(), vec!["a_lint".to_owned()])]),
            platforms: vec!["linux_x86_64".to_owned(), "macos_arm64".to_owned()],
        }]
    );
}

#[test]
fn file_name_entry_is_wanted_by_its_file_name() {
    let merged = parse_quality(&[
        r#"{"quality": {"bzl": "a:a.bzl", "file_extensions": [".x"], "file_names": ["Xfile", "Xfile"]}}"#,
    ])
    .expect("parse");
    assert_eq!(merged[0].file_names, vec!["Xfile".to_owned()]);
    let named = BTreeSet::from(["Xfile".to_owned()]);
    assert!(merged[0].wanted(&named));
    assert!(!merged[0].wanted(&BTreeSet::new()));
}

#[test]
fn tool_entry_is_wanted_only_with_its_files_and_its_selected_tool() {
    let merged = parse_quality(&[r#"{"quality": {"bzl": "a:a.bzl", "file_extensions": [".x"]}}"#])
        .expect("parse");
    let mut entry = merged[0].clone();
    entry.tools = vec!["xlint".to_owned()];
    let marks = |names: &[&str]| -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    };
    assert!(!entry.wanted(&marks(&[".x"])));
    assert!(!entry.wanted(&marks(&[&tool_mark("xlint")])));
    assert!(entry.wanted(&marks(&[".x", &tool_mark("xlint")])));
    assert!(merged[0].wanted(&marks(&[".x"])));
}

#[test]
fn yaml_keys_entry_is_wanted_by_its_content_mark_not_its_extensions() {
    let merged = parse_quality(&[
        r#"{"quality": {"bzl": "a:a.bzl", "file_extensions": [".yaml"], "aspect_yaml_keys": ["kind", "apiVersion"]}}"#,
        r#"{"quality": {"bzl": "a:a.bzl", "file_names": ["Chart.yaml"]}}"#,
    ])
    .expect("parse");
    let marks = |names: &[&str]| -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    };
    let content = yaml_keys_mark(&["apiVersion".to_owned(), "kind".to_owned()]);
    assert_eq!(merged[0].yaml_keys_mark(), Some(content.clone()));
    assert!(!merged[0].wanted(&marks(&[".yaml"])));
    assert!(merged[0].wanted(&marks(&[".yaml", &content])));
    assert!(merged[0].wanted(&marks(&["Chart.yaml"])));
}

#[test]
fn license_entry_is_wanted_by_its_accepted_license() {
    let merged = parse_quality(&[
        r#"{"quality": {"bzl": "a:a.bzl", "file_extensions": [], "licenses": ["some-eula"]}}"#,
    ])
    .expect("parse");
    let accepted = BTreeSet::from([license_mark("some-eula")]);
    assert!(merged[0].wanted(&accepted));
    let other = BTreeSet::from([license_mark("other-eula"), "some-eula".to_owned()]);
    assert!(!merged[0].wanted(&other));
}

#[test]
fn every_quality_language_is_wanted_by_a_file() {
    let mut owners: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for language in quality_languages() {
        assert!(
            !language.file_extensions.is_empty() || !language.licenses.is_empty(),
            "{}",
            language.bzl
        );
        for ext in &language.file_extensions {
            owners.entry(ext).or_default().push(&language.bzl);
        }
    }
    let yaml = owners.get(".yaml").cloned().unwrap_or_default();
    for (ext, files) in &owners {
        assert!(
            files.len() == 1 || files.iter().all(|file| yaml.contains(file)),
            "{ext} is in {files:?}"
        );
    }
    assert_ne!(quality_languages().len(), 0usize);
}

#[test]
fn every_language_aspect_label_is_listed_once() {
    let mut seen = BTreeSet::new();
    for language in core_quality().iter().chain(quality_languages()) {
        for command in ["format", "lint", "typecheck"] {
            for label in language
                .labels(command)
                .into_iter()
                .filter(|label| label.contains("%real_"))
            {
                assert!(seen.insert(label.clone()), "{label} is listed twice");
            }
        }
    }
    assert!(!seen.is_empty());
}

#[test]
fn core_entries_ship_apart_from_the_languages() {
    let core = core_quality();
    assert_eq!(
        core.first().map(|files| files.bzl.as_str()),
        Some("core/quality:families/core.bzl")
    );
    let families = core_families().len();
    let aspectless = core.iter().filter(|files| files.aspects.is_empty()).count();
    assert!(
        aspectless > 0 && aspectless < families,
        "{aspectless} of {families}"
    );
    for files in core {
        assert!(
            quality_languages()
                .iter()
                .all(|language| language.bzl != files.bzl || language.aspects.is_empty()),
            "{} names aspects in core_aspects.json and in a lang.json",
            files.bzl
        );
    }
    assert_eq!(
        core_docs()
            .iter()
            .flat_map(DocsFiles::labels)
            .collect::<Vec<_>>(),
        vec!["tools/docs:aspect.bzl%real_docs_aspect".to_owned()]
    );
}

#[test]
fn scoped_core_rows_are_the_tool_shards_with_their_marks() {
    let scoped = core_scoped_quality();
    let biome = scoped
        .iter()
        .find(|row| {
            row.labels("lint")
                .iter()
                .any(|label| label.ends_with("%real_biome_lint_aspect"))
        })
        .expect("a biome row");
    assert!(
        biome.file_extensions.iter().any(|ext| ext == ".json"),
        "{biome:?}"
    );
    assert!(
        !biome.file_extensions.iter().any(|ext| ext == ".rs"),
        "{biome:?}"
    );
    assert_eq!(biome.tools, ["biome"]);
    for row in scoped {
        assert!(
            !row.file_extensions.is_empty()
                || !row.file_names.is_empty()
                || !row.aspect_rule_kinds.is_empty(),
            "{row:?}"
        );
        assert!(row.tools.len() <= 1, "{row:?}");
        assert!(
            core_quality()
                .iter()
                .any(|core| core.bzl == row.bzl && core.aspects == row.aspects),
            "{row:?} is a core row"
        );
    }
    assert!(core_quality().first().is_some_and(
        |core| core.labels("lint") == ["core/quality:families/core.bzl%real_lint_aspect"]
    ));
}

#[test]
fn core_family_aspects_are_scoped_by_the_files_they_check() {
    let scoped = |bzl: &str| {
        core_scoped_quality()
            .iter()
            .find(|row| row.bzl == bzl)
            .cloned()
    };
    let cue = scoped("core/quality:families/cue.bzl").expect("a cue row");
    assert_eq!(cue.file_extensions, [".cue"]);
    assert!(cue.tools.is_empty(), "{cue:?}");
    assert_eq!(
        cue.labels("typecheck"),
        ["core/quality:families/cue.bzl%real_cue_typecheck_aspect"]
    );
    let shell = scoped("core/quality:families/shell.bzl").expect("a shell row");
    assert_eq!(shell.file_extensions, [".bash", ".sh"]);
    assert!(scoped("core/quality:families/text.bzl").is_none());
    assert!(
        core_families()
            .iter()
            .any(|family| family.family == "cue" && family.marks.is_empty())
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
fn cc_toolchains_follow_the_named_languages() {
    assert!(!cc_toolchains_off(["python", "cc"]));
    assert!(!cc_toolchains_off(["rust"]));
    assert!(cc_toolchains_off(["go", "java", "python", "core"]));
    assert!(!cc_toolchains_off(["core", "json", "markdown"]));
    assert!(!cc_toolchains_off([]));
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
    let manifests = shipped();
    let licensed = |language: &str| {
        manifests.iter().any(|manifest| {
            manifest.name == language
                && manifest
                    .quality
                    .as_ref()
                    .is_some_and(|quality| !quality.files.licenses.is_empty())
        })
    };
    let unmarked: Vec<&str> = marks
        .iter()
        .filter(|entry| entry.marks.is_empty() && !licensed(&entry.language))
        .map(|entry| entry.language.as_str())
        .collect();
    let bzl_of = |language: &str| {
        manifests
            .iter()
            .find(|manifest| manifest.name == language)
            .and_then(|manifest| manifest.quality.as_ref())
            .map(|quality| quality.files.bzl.clone())
    };
    for language in unmarked {
        let bzl = bzl_of(language);
        assert!(
            marks
                .iter()
                .any(|entry| !entry.marks.is_empty() && bzl_of(&entry.language) == bzl),
            "{language} shares no quality.bzl with a language that has files"
        );
    }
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
fn installed_lists_every_family_id_of_the_aspect_files() {
    let ids = installed([
        "core/quality:families/core.bzl%real_lint_aspect",
        "rust/private/quality:rust.bzl%real_rust_lint_aspect",
    ]);
    for id in ["core", "json", "rust", "toml"] {
        assert!(ids.contains(&id.to_owned()), "{id}: {ids:?}");
    }
    assert!(!ids.contains(&"go".to_owned()), "{ids:?}");
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);
    assert_eq!(installed(["nope.bzl%real_nope_lint_aspect"]).len(), 0usize);
}

#[test]
fn a_core_tool_runs_only_with_one_of_its_aspects() {
    let core = installed(["core/quality:families/core.bzl%real_lint_aspect"]);
    for tool in [
        "asciidoctor",
        "biome",
        "docstrfmt",
        "modfmt",
        "pkl_lsp",
        "ruff",
        "ty",
        "vale",
    ] {
        assert!(!core.contains(&tool.to_owned()), "{tool}: {core:?}");
    }
    let biome = installed(["core/quality:families/core.bzl%real_biome_lint_aspect"]);
    assert!(biome.contains(&"biome".to_owned()), "{biome:?}");
    assert!(!biome.contains(&"vale".to_owned()), "{biome:?}");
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

fn parse_quality(texts: &[&str]) -> Result<Vec<QualityFiles>, serde_json::Error> {
    Ok(merge_quality(parse_manifests(texts)?))
}

#[test]
fn the_shipped_language_table_parses() {
    assert!(shipped_table().is_some_and(|table| !table.languages.is_empty()));
}
