#[cfg(test)]
mod tests {
    use core::fmt::Write as _;
    use dx_adopt::dependency_sets::Ecosystem;

    use super::*;

    const REGISTRY: &str = "registry+https://github.com/rust-lang/crates.io-index";

    fn manifest_of(ecosystem: Ecosystem) -> &'static str {
        ecosystem.manifest_name()
    }

    fn module() -> String {
        format!(
            r#"
module(name = "demo")
crate = use_extension("@rules_rust//crate_universe:extensions.bzl", "crate")
crate.from_cargo(
    cargo_lockfile = "//:{}",
    lockfile = "//:cargo-bazel-lock.json",
    manifests = ["//:{}"],
)
crate.from_cargo(
    name = "tools",
    cargo_lockfile = "//tools/rust:{}",
)
go = use_extension("@gazelle//:extensions.bzl", "go_deps")
go.from_cargo(name = "nope", cargo_lockfile = "//:other.lock")
"#,
            Ecosystem::Cargo.lockfile(),
            manifest_of(Ecosystem::Cargo),
            Ecosystem::Cargo.lockfile()
        )
    }

    fn lock(packages: &[(&str, &str, &[&str])]) -> String {
        let mut out = String::from("version = 3\n");
        for &(name, version, deps) in packages {
            writeln!(
                out,
                "\n[[package]]\nname = \"{name}\"\nversion = \"{version}\"\nsource = \"{REGISTRY}\""
            )
            .unwrap_or_default();
            if !deps.is_empty() {
                let list: Vec<String> = deps.iter().map(|dep| format!(" \"{dep}\",")).collect();
                writeln!(out, "dependencies = [\n{}\n]", list.join("\n")).unwrap_or_default();
            }
        }
        out
    }

    fn crates(entries: &[(&str, &[&str])]) -> ChangedCrates {
        entries
            .iter()
            .map(|&(name, versions)| {
                (
                    (*name).to_owned(),
                    versions.iter().map(ToString::to_string).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn maven_artifacts_diff_by_entry() {
        let base = r#"{"artifacts":{"com.a:b-c":{"version":"1","shasums":{"jar":"x"}},"d:e":{"version":"2"}}}"#;
        let head = r#"{"artifacts":{"com.a:b-c":{"version":"1","shasums":{"jar":"x"}},"d:e":{"version":"3"},"f:g":{"version":"1"}}}"#;
        let changed = changed_maven_artifacts(base, head).expect("diff");
        assert_eq!(changed.keys().cloned().collect::<Vec<_>>(), ["d_e", "f_g"]);
        let _unused = changed_maven_artifacts("{}", head).unwrap_err();
        let hub = dx_families::hub("maven")
            .expect("setup.hubs entry maven")
            .hub
            .as_str();
        let at = |label: &str| label.replace("{hub}", hub);
        let labels = [
            "@@//:x",
            "@@{hub}//:d_e",
            "@@{hub}//:other",
            "@@rules_jvm_external++maven+{hub}_f_g//jar:jar",
        ]
        .map(at);
        assert_eq!(
            maven_seeds(labels.iter().map(String::as_str), hub, &changed),
            [
                "@@{hub}//:d_e",
                "@@rules_jvm_external++maven+{hub}_f_g//jar:jar"
            ]
            .map(at)
        );
    }

    #[test]
    fn gem_hubs_and_changed_gems() {
        let ruby = dx_families::hub("ruby").expect("ruby hub");
        let module = format!(
            "ruby = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nruby.lock(name = \"gems\", lock = \"//third_party/ruby:{}\")\n",
            ruby.lock.as_deref().expect("ruby lock")
        );
        let hubs = gem_hubs(&module).expect("hubs");
        assert_eq!(
            classify(
                &format!(
                    "third_party/ruby/{}",
                    ruby.state.as_deref().expect("ruby state")
                ),
                &hubs
            ),
            LockKind::Ruby(vec!["gems".to_owned()])
        );
        assert_eq!(
            classify(Ecosystem::Cargo.lockfile(), &hubs),
            LockKind::Unknown
        );
        let lock = |rake: &str| {
            format!(
                "GEM\n  remote: https://rubygems.org/\n  specs:\n    rake ({rake})\n    racc (1.8.1)\n\nPLATFORMS\n  ruby\n"
            )
        };
        let change = changed_gems(&lock("13.0.0"), &lock("13.1.0")).expect("diff");
        assert_eq!(change.crates, crates(&[("rake", &["13.0.0", "13.1.0"])]));
        assert_eq!(
            changed_gems(&lock("1"), &lock("1"))
                .expect("same")
                .crates
                .len(),
            0
        );
    }

    #[test]
    fn crate_hubs_read_literal_from_cargo_calls() {
        let hubs = crate_hubs(&module()).expect("hubs");
        assert_eq!(
            hubs,
            [
                Hub {
                    name: "crates".to_owned(),
                    cargo_lockfile: Ecosystem::Cargo.lockfile().to_owned(),
                    lockfile: Some("cargo-bazel-lock.json".to_owned()),
                    pip: false,
                    maven: false,
                    go: false,
                    gems: false,
                    pnpm_lockfile: None,
                },
                Hub {
                    name: "tools".to_owned(),
                    cargo_lockfile: format!("tools/rust/{}", Ecosystem::Cargo.lockfile()),
                    lockfile: None,
                    pip: false,
                    maven: false,
                    go: false,
                    gems: false,
                    pnpm_lockfile: None,
                },
            ]
        );
        assert_eq!(crate_hubs("module(name = \"x\")\n"), Ok(Vec::new()));
        let computed = &format!(
            "crate = use_extension(\"@rules_rust//crate_universe:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = NAME, cargo_lockfile = \"//:{}\")\n",
            Ecosystem::Cargo.lockfile()
        );
        let _unused = crate_hubs(computed).unwrap_err();
        let other_repo = &format!(
            "crate = use_extension(\"@rules_rust//crate_universe:extensions.bzl\", \"crate\")\ncrate.from_cargo(cargo_lockfile = \"@other//:{}\")\n",
            Ecosystem::Cargo.lockfile()
        );
        drop(crate_hubs(other_repo).unwrap_err());
        drop(crate_hubs("crate.from_cargo(\n").unwrap_err());
    }

    #[test]
    fn go_hub_extension_files_classify() {
        let module = &format!(
            "go = use_extension(\"@rules_dx//go:extensions.bzl\", \"go\")\ngo.from_file(go_mod = \"//third_party/go:{}\")\n",
            manifest_of(Ecosystem::Go)
        );
        let hubs = crate_hubs(module).expect("hubs");
        let kind = LockKind::Go(vec!["go".to_owned()]);
        assert_eq!(
            classify(
                &format!("third_party/go/{}", manifest_of(Ecosystem::Go)),
                &hubs
            ),
            kind
        );
        assert_eq!(
            classify(
                &format!("third_party/go/{}", Ecosystem::Go.lockfile()),
                &hubs
            ),
            kind
        );
    }

    #[test]
    fn go_deps_files_classify_and_select_every_go_deps_repo() {
        let module = &format!(
            "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//third_party/go:{}\")\n",
            manifest_of(Ecosystem::Go)
        );
        let hubs = crate_hubs(module).expect("hubs");
        let kind = LockKind::Go(vec!["go_deps".to_owned()]);
        assert_eq!(
            classify(
                &format!("third_party/go/{}", manifest_of(Ecosystem::Go)),
                &hubs
            ),
            kind
        );
        assert_eq!(
            classify(
                &format!("third_party/go/{}", Ecosystem::Go.lockfile()),
                &hubs
            ),
            kind
        );
        assert_eq!(classify(Ecosystem::Go.lockfile(), &hubs), LockKind::Unknown);
        let every = LockChange {
            go: true,
            ..LockChange::default()
        };
        let base = "module x\n\ngo 1.22\n\nrequire (\n\tgithub.com/a/b v1.0.0\n\tgolang.org/x/net v0.1.0 // indirect\n)\n";
        let head = base.replace("v1.0.0", "v1.1.0");
        assert_eq!(
            changed_go(manifest_of(Ecosystem::Go), base, &head).ok(),
            Some(every.clone())
        );
        let toolchain = base.replace("go 1.22", "go 1.23");
        let _unused = changed_go(manifest_of(Ecosystem::Go), base, &toolchain).unwrap_err();
        let sum = &format!(
            "github.com/a/b v1.0.0 h1:x\ngithub.com/a/b v1.0.0/{} h1:y\n",
            manifest_of(Ecosystem::Go)
        );
        let sum_head = sum.replace("h1:x", "h1:w");
        assert_eq!(
            changed_go(Ecosystem::Go.lockfile(), sum, &sum_head).ok(),
            Some(every)
        );
        let labels = [
            "@@gazelle++go_deps+com_github_a_b//:b",
            "@@gazelle++go_deps+org_golang_x_net//:net",
            "@@rules_dx++go+com_github_c_d//:d",
            "@@+go_deps+com_github_e_f//:f",
            "@@rules_go++go_sdk+go_sdk//:sdk",
            "@@go_deps+//:x",
        ];
        assert_eq!(
            go_seeds(labels.iter().copied(), "go_deps"),
            [
                "@@+go_deps+com_github_e_f//:f",
                "@@gazelle++go_deps+com_github_a_b//:b",
                "@@gazelle++go_deps+org_golang_x_net//:net",
            ]
        );
        assert_eq!(
            go_seeds(labels.iter().copied(), "go"),
            ["@@rules_dx++go+com_github_c_d//:d"]
        );
    }

    #[test]
    fn classify_names_the_hubs_of_each_lock() {
        let hubs = crate_hubs(&module()).expect("hubs");
        assert_eq!(
            classify(Ecosystem::Cargo.lockfile(), &hubs),
            LockKind::Cargo(vec!["crates".to_owned()])
        );
        assert_eq!(
            classify("cargo-bazel-lock.json", &hubs),
            LockKind::CrateBazelLock(vec!["crates".to_owned()])
        );
        assert_eq!(
            classify(
                &format!("tools/rust/{}", Ecosystem::Cargo.lockfile()),
                &hubs
            ),
            LockKind::Cargo(vec!["tools".to_owned()])
        );
        assert_eq!(classify("other.lock", &hubs), LockKind::Unknown);
    }

    #[test]
    fn one_version_update_changes_only_that_crate() {
        let base = lock(&[("serde", "1.0.1", &[]), ("itoa", "1.0.0", &[])]);
        let head = lock(&[("serde", "1.0.2", &[]), ("itoa", "1.0.0", &[])]);
        assert_eq!(
            changed_crates(&base, &head),
            Ok(crates(&[("serde", &["1.0.1", "1.0.2"])]))
        );
        assert_eq!(changed_crates(&base, &base), Ok(ChangedCrates::new()));
        let _unused = changed_crates(&base, "not toml [[[").unwrap_err();
    }

    #[test]
    fn a_crate_from_two_sources_keeps_both_entries() {
        let entry = |source: &str| {
            format!("\n[[package]]\nname = \"foo\"\nversion = \"1.0.0\"\nsource = \"{source}\"\n")
        };
        let git = |rev: &str| entry(&format!("git+https://example.com/foo#{rev}"));
        let base = format!("version = 3\n{}{}", git("aaa"), entry(REGISTRY));
        let head = format!("version = 3\n{}{}", git("bbb"), entry(REGISTRY));
        assert_eq!(
            changed_crates(&base, &head),
            Ok(crates(&[("foo", &["1.0.0"])]))
        );
    }

    #[test]
    fn a_updated_dependency_selects_every_crate_that_reaches_it() {
        let base = lock(&[
            ("mio", "1.0.0", &[]),
            ("tokio", "1.40.0", &["mio"]),
            ("hyper", "1.0.0", &["tokio"]),
            ("serde", "1.0.0", &[]),
        ]);
        let head = lock(&[
            ("mio", "1.0.1", &[]),
            ("tokio", "1.40.0", &["mio"]),
            ("hyper", "1.0.0", &["tokio"]),
            ("serde", "1.0.0", &[]),
        ]);
        assert_eq!(
            changed_crates(&base, &head),
            Ok(crates(&[
                ("hyper", &["1.0.0"]),
                ("mio", &["1.0.0", "1.0.1"]),
                ("tokio", &["1.40.0"]),
            ]))
        );
    }

    fn bazel_lock_with(serde: &str, direct: &[&str], rename: Option<&str>) -> serde_json::Value {
        let mut dep = serde_json::json!({"id": format!("serde {serde}"), "target": "serde"});
        if let Some(alias) = rename {
            dep["alias"] = alias.into();
        }
        serde_json::json!({
            "checksum": format!("sum-{serde}"),
            "crates": {
                format!("serde {serde}"): {
                    "name": "serde",
                    "extra_aliased_targets": {"serde_extra": "x"},
                },
                "serde_json 1.0.0": {
                    "name": "serde_json",
                    "common_attrs": {"deps": [{"id": format!("serde {serde}"), "target": "serde"}]},
                },
                "app 0.1.0": {
                    "name": "app",
                    "common_attrs": {"deps": {"selects": {"cfg(unix)": [{"id": "serde_json 1.0.0", "target": "serde_json"}]}, "common": [dep]}},
                },
                "tool 0.2.0": {
                    "name": "tool",
                    "targets": [{"Binary": {"crate_name": "tool"}}],
                },
                "itoa 1.0.0": {"name": "itoa"},
            },
            "conditions": {"cfg(unix)": ["x86_64-unknown-linux-gnu"]},
            "direct_deps": direct,
            "direct_dev_deps": [],
            "workspace_members": {"app 0.1.0": "app"},
            "binary_crates": ["tool 0.2.0"],
        })
    }

    fn bazel_lock(serde: &str, extra: &str) -> String {
        bazel_lock_with(serde, &["serde_json 1.0.0", extra], None).to_string()
    }

    fn change(
        base: &serde_json::Value,
        head: &serde_json::Value,
    ) -> Result<LockChange, dx_error::DxError> {
        changed_crates_from_bazel_lock(&base.to_string(), &head.to_string())
    }

    fn names(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn bazel_lock_diffs_crates_and_their_dependents() {
        let change =
            changed_crates_from_bazel_lock(&bazel_lock("1.0.1", ""), &bazel_lock("1.0.2", ""))
                .expect("change");
        assert_eq!(
            change.crates,
            crates(&[("serde", &["1.0.1", "1.0.2"]), ("serde_json", &["1.0.0"])])
        );
        assert_eq!(change.aliases, names(&["serde_extra"]));
    }

    #[test]
    fn bazel_lock_direct_dep_update_narrows() {
        let base = bazel_lock_with("1.0.1", &["serde 1.0.1"], None);
        let head = bazel_lock_with("1.0.2", &["serde 1.0.2"], None);
        let change = change(&base, &head).expect("narrowed");
        assert!(change.crates.contains_key("serde"));
        assert!(!change.crates.contains_key("app"));
    }

    #[test]
    fn bazel_lock_changes_outside_crates_fail() {
        let base = bazel_lock_with("1.0.1", &[], None);
        let mut head = base.clone();
        head["direct_deps"] = serde_json::json!(["serde 1.0.1"]);
        head["workspace_members"] = serde_json::json!({});
        assert_eq!(change(&base, &head), Ok(LockChange::default()));
        let mut head_second = base.clone();
        head_second["conditions"] = serde_json::json!({});
        assert_eq!(
            change(&base, &head_second),
            Err(dx_error::DxError::failure(
                "crate_universe lockfile changed conditions"
            ))
        );
        let mut head_third = base.clone();
        head_third["mystery"] = serde_json::json!(1i32);
        let _unused = change(&base, &head_third).unwrap_err();
        drop(changed_crates_from_bazel_lock("[]", &bazel_lock("1.0.1", "")).unwrap_err());
        drop(changed_crates_from_bazel_lock("{", &bazel_lock("1.0.1", "")).unwrap_err());
    }

    #[test]
    fn bazel_lock_aliases_cover_renames_extras_and_binaries() {
        let base = bazel_lock_with("1.0.1", &[], Some("serde1"));
        let head = bazel_lock_with("1.0.2", &[], Some("serde1"));
        let aliases = change(&base, &head).expect("change").aliases;
        assert_eq!(
            aliases,
            names(&["serde1", "serde1-1.0.1", "serde1-1.0.2", "serde_extra"])
        );
        let dropped = bazel_lock_with("1.0.1", &[], None);
        let aliases_second = change(&base, &dropped).expect("change").aliases;
        assert_eq!(aliases_second, names(&["serde1", "serde1-1.0.1"]));
        let mut head_second = base.clone();
        head_second["crates"]["tool 0.2.0"]["version"] = "x".into();
        let aliases_third = change(&base, &head_second).expect("change").aliases;
        assert_eq!(aliases_third, names(&["tool__tool", "tool-0.2.0__tool"]));
    }

    #[test]
    fn seeds_match_hub_names_versioned_names_and_spoke_repos() {
        let hub = dx_families::hub("cargo")
            .expect("setup.hubs entry cargo")
            .hub
            .as_str();
        let at = |label: &str| label.replace("{hub}", hub);
        let labels = [
            "@@rules_rust++crate+{hub}//:serde",
            "@@rules_rust++crate+{hub}//:serde-1.0.2",
            "@@rules_rust++crate+{hub}//:serde_json",
            "@@rules_rust++crate+{hub}__serde-1.0.1//:serde",
            "@@rules_rust~~crate~{hub}__serde-1.0.3//:serde",
            "@@rules_rust++crate+{hub}__serde-1.0.2//:serde",
            "@@rules_rust++crate+my_{hub}//:serde",
            "@@{hub}//:serde",
            "@@my{hub}+//:serde",
            "@@{hub}+//:serde",
            "//a:serde",
            "@@rules_rust++crate+{hub}//:serde__bin",
            "@@rules_rust++crate+{hub}//:serde-1.0.2__bin",
            "@@rules_rust++crate+{hub}//serde:serde",
            "@@rules_rust++crate+{hub}//:serde1",
            "@@rules_rust++crate+{hub}//:serde_json__x",
            "@@rules_rust++crate+{hub}//:serdex",
            "@@rules_rust++crate+{hub}//:serde-1.0.3__x",
        ]
        .map(at);
        assert_eq!(
            seeds(
                labels.iter().map(String::as_str),
                hub,
                &crates(&[("serde", &["1.0.1", "1.0.2"])]),
                &names(&["serde1"])
            ),
            [
                "@@{hub}+//:serde",
                "@@{hub}//:serde",
                "@@rules_rust++crate+{hub}//:serde",
                "@@rules_rust++crate+{hub}//:serde-1.0.2",
                "@@rules_rust++crate+{hub}//:serde-1.0.2__bin",
                "@@rules_rust++crate+{hub}//:serde1",
                "@@rules_rust++crate+{hub}//:serde__bin",
                "@@rules_rust++crate+{hub}//serde:serde",
                "@@rules_rust++crate+{hub}__serde-1.0.1//:serde",
                "@@rules_rust++crate+{hub}__serde-1.0.2//:serde",
            ]
            .map(at)
        );
    }

    #[test]
    fn pip_requirements_diff_by_package() {
        let base = "requests==2.0 \\\n    --hash=sha256:a\nFoo_Bar==1\n# c\nnumpy==1\n";
        let head = "requests==2.1 \\\n    --hash=sha256:b\nfoo-bar==1\nflask==3\n";
        let changed = changed_requirements(base, head).expect("diff");
        let names: Vec<&str> = changed.keys().map(String::as_str).collect();
        assert_eq!(names, ["flask", "numpy", "requests"]);
    }

    #[test]
    fn pip_editable_rev_change_names_the_package() {
        let base =
            "-e git+https://x/foo@aaa#egg=Foo_Bar\n--editable=bar[extra] @ git+https://x/bar@aaa\n";
        let head =
            "-e git+https://x/foo@bbb#egg=Foo_Bar\n--editable=bar[extra] @ git+https://x/bar@bbb\n";
        let changed = changed_requirements(base, head).expect("diff");
        let names: Vec<&str> = changed.keys().map(String::as_str).collect();
        assert_eq!(names, ["bar", "foo-bar"]);
        assert!(changed_requirements(base, base).expect("diff").is_empty());
    }

    #[test]
    fn pip_unnamed_option_change_widens() {
        for (base, head) in [
            ("-r other.txt\nfoo==1\n", "-r another.txt\nfoo==1\n"),
            ("--index-url https://a\n", "--index-url https://b\n"),
            ("-e ./libs/foo\n", "-e ./libs/bar\n"),
        ] {
            assert!(changed_requirements(base, head).is_err(), "{head}");
        }
        assert!(
            changed_requirements("-r other.txt\nfoo==1\n", "-r other.txt\nfoo==2\n")
                .is_ok_and(|changed| changed.contains_key("foo"))
        );
    }

    #[test]
    fn pip_hubs_and_seeds() {
        let module = "pip = use_extension(\"@rules_python//python/extensions:pip.bzl\", \"pip\")\npip.parse(hub_name = \"pypi\", requirements_lock = \"//py:requirements_lock.txt\")\n";
        let hubs = pip_hubs(module);
        assert_eq!(
            classify("py/requirements_lock.txt", &hubs),
            LockKind::Pip(vec!["pypi".to_owned()])
        );
        let changed = changed_requirements("foo-bar==1\n", "foo-bar==2\n").expect("diff");
        let labels = [
            "@@rules_python++pip+pypi//foo_bar:pkg",
            "@@rules_python++pip+pypi_311_foo_bar//:pkg",
            "@@rules_python++pip+pypi//other:pkg",
            "@@rules_python++pip+pypi_311_other//:pkg",
        ];
        assert_eq!(
            pip_seeds(labels.iter().copied(), "pypi", &changed),
            [labels[0], labels[1]]
        );
    }

    fn npm_module() -> String {
        format!(
            r#"
npm = use_extension("@aspect_rules_js//npm:extensions.bzl", "npm")
npm.npm_translate_lock(name = "npm", pnpm_lock = "//web:{}")
"#,
            Ecosystem::Npm.lockfile()
        )
    }

    fn pnpm_lock(packages: &[(&str, &str)], settings: &str) -> String {
        let mut out = format!("lockfileVersion: '9.0'\n\nsettings:\n  {settings}\n\npackages:\n");
        for &(name, version) in packages {
            writeln!(
                out,
                "\n  {name}@{version}:\n    resolution: {{integrity: sha512-abc}}"
            )
            .unwrap_or_default();
        }
        out
    }

    #[test]
    fn rules_dx_hub_extensions_are_read_like_the_upstream_ones() {
        let upstream = format!("{}{}", module(), npm_module());
        let dx = upstream
            .replace(
                "use_extension(\"@rules_rust//crate_universe:extensions.bzl\", \"crate\")",
                "use_extension(\"@rules_dx//rust:extensions.bzl\", \"cargo\")",
            )
            .replace(
                "@aspect_rules_js//npm:extensions.bzl",
                "@rules_dx//javascript:extensions.bzl",
            );
        assert_ne!(dx, upstream);
        assert!(!dx.contains("@rules_rust//") && !dx.contains("@aspect_rules_js//"));
        let hubs = crate_hubs(&dx).expect("hubs");
        assert_ne!(hubs.len(), 0);
        assert_eq!(hubs, crate_hubs(&upstream).expect("hubs"));
        assert!(is_crate_extension("//rust:extensions.bzl", "cargo"));
        assert!(!is_crate_extension(
            "@rules_rust//rust:extensions.bzl",
            "rust"
        ));
    }

    #[test]
    fn npm_translate_lock_hubs_classify_pnpm_locks() {
        let hubs = crate_hubs(&npm_module()).expect("hubs");
        assert_eq!(
            classify(&format!("web/{}", Ecosystem::Npm.lockfile()), &hubs),
            LockKind::Pnpm(vec!["npm".to_owned()])
        );
        assert_eq!(
            classify(Ecosystem::Npm.lockfile(), &hubs),
            LockKind::Unknown
        );
        drop(
            crate_hubs(
                &npm_module().replace(&format!("\"//web:{}\"", Ecosystem::Npm.lockfile()), "LOCK"),
            )
            .unwrap_err(),
        );
    }

    #[test]
    fn pnpm_diff_names_changed_packages_only() {
        let base = pnpm_lock(&[("left-pad", "1.0.0"), ("lodash", "4.0.0")], "a: 1");
        let head = pnpm_lock(&[("left-pad", "1.0.0"), ("lodash", "4.1.0")], "a: 1");
        let change = changed_npm_packages(&base, &head).expect("diff");
        assert!(change.npm);
        assert_eq!(change.crates, crates(&[("lodash", &["4.0.0", "4.1.0"])]));
        let settings = pnpm_lock(&[("left-pad", "1.0.0"), ("lodash", "4.0.0")], "a: 2");
        let _unused = changed_npm_packages(&base, &settings).unwrap_err();
    }

    #[test]
    fn npm_seeds_match_hub_targets_and_version_spokes() {
        let labels = [
            "@@aspect_rules_js++npm+npm//lodash:pkg",
            "@@aspect_rules_js++npm+npm//left-pad:pkg",
            "@@aspect_rules_js++npm+npm__lodash__4.1.0//:pkg",
            "@@aspect_rules_js++npm+npm__lodash__3.0.0//:pkg",
            "@@aspect_rules_js++npm+npm__at_scope_a__1.0.0//:pkg",
        ];
        let changed = crates(&[("lodash", &["4.1.0"]), ("@scope/a", &["1.0.0"])]);
        assert_eq!(
            npm_seeds(labels.iter().copied(), "npm", &changed),
            [
                "@@aspect_rules_js++npm+npm//lodash:pkg",
                "@@aspect_rules_js++npm+npm__at_scope_a__1.0.0//:pkg",
                "@@aspect_rules_js++npm+npm__lodash__4.1.0//:pkg",
            ]
        );
    }
}
extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;

use dx_adopt::dependency_sets::Ecosystem;
use dx_module_bazel::{Call, ModuleFile};
use dx_path::label::{Label, Repo};

use super::extension_scope::Scope;
use super::rule_graph::apparent_repo_matches;
use dx_adopt::dependency_sets;
use dx_audit::locks;

const CRATE_EXTENSION_BZL: &str = "crate_universe:extensions.bzl";
const NPM_EXTENSION_BZL: &str = "npm:extensions.bzl";
const CARGO_HUB_BZL: &str = "//rust:extensions.bzl";
const NPM_HUB_BZL: &str = "//javascript:extensions.bzl";

const ID_LIST_KEYS: [&str; 4] = [
    "direct_deps",
    "direct_dev_deps",
    "workspace_members",
    "binary_crates",
];

const PIP_EXTENSION_BZL: &str = "python/extensions:pip.bzl";
const PIP_REQUIREMENT_ARGS: &[&str] = &[
    "requirements_lock",
    "requirements_linux",
    "requirements_darwin",
    "requirements_windows",
];

const MAVEN_EXTENSION: &str = "extensions.bzl";

pub(crate) type ChangedCrates = BTreeMap<String, BTreeSet<String>>;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct LockChange {
    pub aliases: BTreeSet<String>,
    pub crates: ChangedCrates,
    pub go: bool,
    pub maven: bool,
    pub npm: bool,
    pub pip: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Hub {
    pub cargo_lockfile: String,
    pub gems: bool,
    pub go: bool,
    pub lockfile: Option<String>,
    pub maven: bool,
    pub name: String,
    pub pip: bool,
    pub pnpm_lockfile: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum LockKind {
    Cargo(Vec<String>),
    CrateBazelLock(Vec<String>),
    Go(Vec<String>),
    Maven(Vec<String>),
    Pip(Vec<String>),
    Pnpm(Vec<String>),
    Ruby(Vec<String>),
    Unknown,
}

impl LockKind {
    pub(crate) fn changed(&self, base: &str, head: &str) -> Result<LockChange, dx_error::DxError> {
        match *self {
            Self::Cargo(_) => Ok(LockChange {
                crates: changed_crates(base, head)?,
                aliases: BTreeSet::new(),
                pip: false,
                maven: false,
                go: false,
                npm: false,
            }),
            Self::Pip(_) => Ok(LockChange {
                crates: changed_requirements(base, head)?,
                aliases: BTreeSet::new(),
                pip: true,
                maven: false,
                go: false,
                npm: false,
            }),
            Self::Maven(_) => Ok(LockChange {
                crates: changed_maven_artifacts(base, head)?,
                aliases: BTreeSet::new(),
                pip: false,
                maven: true,
                go: false,
                npm: false,
            }),
            Self::CrateBazelLock(_) => changed_crates_from_bazel_lock(base, head),
            Self::Go(_) => Err(dx_error::DxError::failure("use changed_go".to_owned())),
            Self::Pnpm(_) => changed_npm_packages(base, head),
            Self::Ruby(_) => changed_gems(base, head),
            Self::Unknown => Err(dx_error::DxError::failure("unknown lock format".to_owned())),
        }
    }
    pub(crate) fn hubs(&self) -> &[String] {
        match *self {
            Self::Cargo(ref hubs)
            | Self::CrateBazelLock(ref hubs)
            | Self::Pip(ref hubs)
            | Self::Maven(ref hubs)
            | Self::Go(ref hubs)
            | Self::Pnpm(ref hubs)
            | Self::Ruby(ref hubs) => hubs,
            Self::Unknown => &[],
        }
    }
}

type Key = (String, String);

#[derive(Debug, PartialEq, Eq)]
struct Node {
    content: String,
    deps: Vec<Key>,
}

type Nodes = BTreeMap<Key, Node>;

#[derive(Default)]
struct Requirements {
    named: BTreeMap<String, String>,
    options: BTreeSet<String>,
}

pub(crate) fn is_crate_extension(bzl: &str, name: &str) -> bool {
    (bzl.ends_with(CRATE_EXTENSION_BZL) && name == "crate")
        || (bzl.ends_with(CARGO_HUB_BZL) && name == "cargo")
}

fn is_npm_extension(bzl: &str, name: &str) -> bool {
    name == "npm" && (bzl.ends_with(NPM_EXTENSION_BZL) || bzl.ends_with(NPM_HUB_BZL))
}

fn literal(
    call: &Call,
    key: &str,
    index: Option<usize>,
) -> Result<Option<String>, dx_error::DxError> {
    let value = index
        .and_then(|position| call.positional.get(position))
        .or_else(|| call.arg(key));
    value.map_or(Ok(None), |other| {
        other
            .as_str_literal()
            .map(|literal| Some(literal.value.clone()))
            .ok_or_else(|| {
                dx_error::DxError::failure(format!(
                    "{} at MODULE.bazel line {} has a computed {key}",
                    call.name, call.line
                ))
            })
    })
}

fn workspace_path(label: &str) -> Result<String, dx_error::DxError> {
    let parsed = Label::parse(label).filter(|parsed| {
        matches!(
            parsed.repo,
            Repo::Local | Repo::Apparent("") | Repo::Canonical("")
        )
    });
    let Some(label_parsed) = parsed else {
        return Err(dx_error::DxError::failure(format!(
            "label {label} is not in the main repository"
        )));
    };
    if !label_parsed.relative && !label.contains(':') {
        return Err(dx_error::DxError::failure(format!(
            "label {label} names no file"
        )));
    }
    Ok(label_parsed.file_path())
}

pub(crate) fn crate_hubs(module_text: &str) -> Result<Vec<Hub>, dx_error::DxError> {
    let module = ModuleFile::parse(module_text)
        .map_err(|error| dx_error::DxError::failure(error.to_string()))?;
    let mut bindings: BTreeSet<&str> = BTreeSet::new();
    let mut npm_bindings: BTreeSet<&str> = BTreeSet::new();
    for call in module.calls_named("use_extension") {
        if call.unpacked {
            return Err(dx_error::DxError::failure(format!(
                "use_extension at MODULE.bazel line {} unpacks its arguments",
                call.line
            )));
        }
        let bzl = literal(call, "extension_bzl_file", Some(0))?.unwrap_or_default();
        let name = literal(call, "extension_name", Some(1))?.unwrap_or_default();
        if is_crate_extension(&bzl, &name)
            && let Some(ref binding) = call.binding
        {
            let _inserted = bindings.insert(binding);
        }
        if is_npm_extension(&bzl, &name)
            && let Some(ref binding) = call.binding
        {
            let _inserted = npm_bindings.insert(binding);
        }
    }
    let mut hubs = Vec::new();
    for call in module.calls() {
        if let Some((binding, "npm_translate_lock")) = call.name.split_once('.') {
            if npm_bindings.contains(binding) {
                if call.unpacked {
                    return Err(dx_error::DxError::failure(format!(
                        "{} at MODULE.bazel line {} unpacks its arguments",
                        call.name, call.line
                    )));
                }
                let name = literal(call, "name", Some(0))?.ok_or_else(|| {
                    dx_error::DxError::failure({
                        format!(
                            "{} at MODULE.bazel line {} has no name",
                            call.name, call.line
                        )
                    })
                })?;
                let pnpm_lock = literal(call, "pnpm_lock", None)?.ok_or_else(|| {
                    dx_error::DxError::failure({
                        format!(
                            "{} at MODULE.bazel line {} has no pnpm_lock",
                            call.name, call.line
                        )
                    })
                })?;
                hubs.push(Hub {
                    name,
                    cargo_lockfile: String::new(),
                    lockfile: None,
                    pip: false,
                    maven: false,
                    go: false,
                    gems: false,
                    pnpm_lockfile: Some(workspace_path(&pnpm_lock)?),
                });
            }
            continue;
        }
        let Some((binding, "from_cargo")) = call.name.split_once('.') else {
            continue;
        };
        if !bindings.contains(binding) {
            continue;
        }
        if call.unpacked {
            return Err(dx_error::DxError::failure(format!(
                "{} at MODULE.bazel line {} unpacks its arguments",
                call.name, call.line
            )));
        }
        let name = match literal(call, "name", None)? {
            Some(name) => name,
            None => dx_families::hub("cargo")
                .ok_or_else(|| {
                    dx_error::DxError::failure("cargo has no setup.hubs entry".to_owned())
                })?
                .hub
                .clone(),
        };
        let cargo_lockfile = literal(call, "cargo_lockfile", None)?.ok_or_else(|| {
            dx_error::DxError::failure({
                format!(
                    "{} at MODULE.bazel line {} has no cargo_lockfile",
                    call.name, call.line
                )
            })
        })?;
        let lockfile = literal(call, "lockfile", None)?
            .map(|label| workspace_path(&label))
            .transpose()?;
        hubs.push(Hub {
            name,
            cargo_lockfile: workspace_path(&cargo_lockfile)?,
            lockfile,
            pip: false,
            maven: false,
            go: false,
            gems: false,
            pnpm_lockfile: None,
        });
    }
    hubs.extend(go_hubs(&module));
    Ok(hubs)
}

fn go_hubs(module: &ModuleFile) -> Vec<Hub> {
    let mut bindings: BTreeMap<&str, String> = BTreeMap::new();
    for call in module.calls_named("use_extension") {
        let bzl = literal(call, "extension_bzl_file", Some(0)).ok().flatten();
        let name = literal(call, "extension_name", Some(1)).ok().flatten();
        let hub_extension = match name.as_deref() {
            Some("go_deps") => bzl.is_some_and(|file| file.ends_with("extensions.bzl")),
            Some("go") => bzl.is_some_and(|file| file.ends_with("//go:extensions.bzl")),
            _ => false,
        };
        if hub_extension && let (Some(binding), Some(extension)) = (call.binding.as_ref(), name) {
            drop(bindings.insert(binding, extension));
        }
    }
    let mut hubs = Vec::new();
    for call in module.calls() {
        let Some((binding, "from_file")) = call.name.split_once('.') else {
            continue;
        };
        let Some(extension) = bindings.get(binding).filter(|_| !call.unpacked) else {
            continue;
        };
        let Some(go_mod) = literal(call, "go_mod", None)
            .ok()
            .flatten()
            .and_then(|label| workspace_path(&label).ok())
        else {
            continue;
        };
        let manifest = Ecosystem::Go.manifest_name();
        let dir = go_mod.strip_suffix(manifest).unwrap_or("");
        if dir.len().saturating_add(manifest.len()) != go_mod.len() {
            continue;
        }
        hubs.push(Hub {
            name: extension.clone(),
            lockfile: Some(format!("{dir}{}", Ecosystem::Go.lockfile())),
            cargo_lockfile: go_mod,
            pip: false,
            maven: false,
            go: true,
            gems: false,
            pnpm_lockfile: None,
        });
    }
    hubs
}

fn go_mod_directives(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(|line| {
            let line_second = line.split("//").next().unwrap_or_default().trim();
            line_second.strip_prefix("require ").unwrap_or(line_second).trim()
        })
        .filter(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            let requirement = matches!(words.as_slice(), [module, version] if version.starts_with('v') && *module != "go");
            !requirement && !line.is_empty() && *line != "require (" && *line != ")"
        })
        .map(str::to_owned)
        .collect()
}

pub(crate) fn changed_go(
    path: &str,
    base: &str,
    head: &str,
) -> Result<LockChange, dx_error::DxError> {
    if path.ends_with(Ecosystem::Go.manifest_name())
        && go_mod_directives(base) != go_mod_directives(head)
    {
        return Err(dx_error::DxError::failure(format!(
            "{} changed beyond its requirements",
            Ecosystem::Go.manifest_name()
        )));
    }
    Ok(LockChange {
        go: true,
        ..LockChange::default()
    })
}

pub(crate) fn go_seeds<'src>(
    labels: impl Iterator<Item = &'src str>,
    extension: &str,
) -> Vec<String> {
    let in_extension = |repo: &str| {
        let base = repo
            .split_once("++")
            .map_or_else(String::new, |(module, _)| format!("{module}+"));
        Scope::extension(&base, extension).matches(repo)
    };
    let mut out: Vec<String> = labels
        .filter(|label| {
            label
                .strip_prefix("@@")
                .and_then(|rest| rest.split_once("//"))
                .is_some_and(|(repo, _)| in_extension(repo))
        })
        .map(str::to_owned)
        .collect();
    out.sort();
    out.dedup();
    out
}

fn closure(base: &Nodes, head: &Nodes) -> ChangedCrates {
    let mut changed: BTreeSet<&Key> = BTreeSet::new();
    for (key, node) in base {
        if head.get(key) != Some(node) {
            let _inserted = changed.insert(key);
        }
    }
    changed.extend(head.keys().filter(|key| !base.contains_key(*key)));
    loop {
        let before = changed.len();
        for nodes in [base, head] {
            for (key, node) in nodes {
                if !changed.contains(key) && node.deps.iter().any(|dep| changed.contains(dep)) {
                    let _inserted = changed.insert(key);
                }
            }
        }
        if changed.len() == before {
            break;
        }
    }
    let mut out = ChangedCrates::new();
    for entry in changed {
        let (name, version) = (&entry.0, &entry.1);
        let _inserted = out.entry(name.clone()).or_default().insert(version.clone());
    }
    out
}

fn cargo_nodes(text: &str) -> Result<Nodes, dx_error::DxError> {
    let mut nodes = Nodes::new();
    for entry in locks::cargo_lock_graph(text)? {
        let content = format!(
            "{:?} {:?} {:?}",
            entry.source, entry.checksum, entry.dependencies
        );
        let node = nodes.entry((entry.name, entry.version)).or_insert(Node {
            content: String::new(),
            deps: Vec::new(),
        });
        node.content.push_str(&content);
        node.deps.extend(entry.dependencies);
    }
    Ok(nodes)
}

pub(crate) fn changed_crates(base: &str, head: &str) -> Result<ChangedCrates, dx_error::DxError> {
    Ok(closure(&cargo_nodes(base)?, &cargo_nodes(head)?))
}

fn crate_key(id: &str) -> Result<Key, dx_error::DxError> {
    id.split_once(' ')
        .map(|(name, version)| (name.to_owned(), version.to_owned()))
        .ok_or_else(|| dx_error::DxError::failure(format!("crate id {id:?} has no version")))
}

fn collect_ids<'src>(value: &'src serde_json::Value, out: &mut Vec<&'src str>) {
    match *value {
        serde_json::Value::Object(ref map) => {
            for (key, item) in map {
                match (key.as_str(), item.as_str()) {
                    ("id", Some(id)) => out.push(id),
                    _ => collect_ids(item, out),
                }
            }
        }
        serde_json::Value::Array(ref items) => {
            for item in items {
                collect_ids(item, out);
            }
        }
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_) => {}
    }
}

fn bazel_lock_nodes(
    lock: &serde_json::Map<String, serde_json::Value>,
) -> Result<Nodes, dx_error::DxError> {
    let Some(crates) = lock.get("crates").and_then(serde_json::Value::as_object) else {
        return Err(dx_error::DxError::failure(
            "crate_universe lockfile has no crates object".to_owned(),
        ));
    };
    let mut nodes = Nodes::new();
    for (id, entry) in crates {
        let mut ids = Vec::new();
        collect_ids(entry, &mut ids);
        let mut deps = ids
            .into_iter()
            .map(crate_key)
            .collect::<Result<Vec<Key>, dx_error::DxError>>()?;
        deps.sort();
        deps.dedup();
        drop(nodes.insert(
            crate_key(id)?,
            Node {
                content: entry.to_string(),
                deps,
            },
        ));
    }
    Ok(nodes)
}

fn json_object(
    text: &str,
) -> Result<serde_json::Map<String, serde_json::Value>, dx_error::DxError> {
    match serde_json::from_str(text) {
        Ok(serde_json::Value::Object(map)) => Ok(map),
        Ok(_) => Err(dx_error::DxError::failure(
            "crate_universe lockfile is not a JSON object".to_owned(),
        )),
        Err(error) => Err(dx_error::DxError::failure(format!(
            "invalid crate_universe lockfile: {error}"
        ))),
    }
}

fn id_set(lock: &serde_json::Map<String, serde_json::Value>, key: &str) -> BTreeSet<String> {
    let value = lock.get(key);
    if let Some(map) = value.and_then(serde_json::Value::as_object) {
        return map.keys().cloned().collect();
    }
    value
        .and_then(serde_json::Value::as_array)
        .map_or_else(BTreeSet::new, |items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
}

fn collect_aliases<'src>(value: &'src serde_json::Value, out: &mut Vec<(&'src str, &'src str)>) {
    match *value {
        serde_json::Value::Object(ref map) => {
            if let (Some(id), Some(alias)) = (
                map.get("id").and_then(serde_json::Value::as_str),
                map.get("alias").and_then(serde_json::Value::as_str),
            ) {
                out.push((id, alias));
            }
            for item in map.values() {
                collect_aliases(item, out);
            }
        }
        serde_json::Value::Array(ref items) => {
            for item in items {
                collect_aliases(item, out);
            }
        }
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_) => {}
    }
}

fn hub_aliases(
    lock: &serde_json::Map<String, serde_json::Value>,
) -> Result<BTreeMap<String, BTreeSet<Key>>, dx_error::DxError> {
    let mut out: BTreeMap<String, BTreeSet<Key>> = BTreeMap::new();
    let Some(crates) = lock.get("crates").and_then(serde_json::Value::as_object) else {
        return Err(dx_error::DxError::failure(
            "crate_universe lockfile has no crates object".to_owned(),
        ));
    };
    let members = id_set(lock, "workspace_members");
    let binaries = id_set(lock, "binary_crates");
    for (id, entry) in crates {
        let key = crate_key(id)?;
        if members.contains(id) {
            let mut found = Vec::new();
            collect_aliases(entry, &mut found);
            for (dep, alias) in found {
                let dep_second = crate_key(dep)?;
                let _inserted = out
                    .entry(format!("{alias}-{}", dep_second.1))
                    .or_default()
                    .insert(dep_second.clone());
                let _inserted_second = out.entry(alias.to_owned()).or_default().insert(dep_second);
            }
        }
        if let Some(extra) = entry
            .get("extra_aliased_targets")
            .and_then(serde_json::Value::as_object)
        {
            for name in extra.keys() {
                let _inserted = out.entry(name.clone()).or_default().insert(key.clone());
            }
        }
        if binaries.contains(id)
            && let Some(targets) = entry.get("targets").and_then(serde_json::Value::as_array)
        {
            for bin in targets
                .iter()
                .filter_map(|target| target.get("Binary")?.get("crate_name")?.as_str())
            {
                let _inserted = out
                    .entry(format!("{}__{bin}", key.0))
                    .or_default()
                    .insert(key.clone());
                let _inserted_third = out
                    .entry(format!("{}-{}__{bin}", key.0, key.1))
                    .or_default()
                    .insert(key.clone());
            }
        }
    }
    Ok(out)
}

pub(crate) fn changed_crates_from_bazel_lock(
    base: &str,
    head: &str,
) -> Result<LockChange, dx_error::DxError> {
    let base_second = json_object(base)?;
    let head_second = json_object(head)?;
    let keys: BTreeSet<&String> = base_second.keys().chain(head_second.keys()).collect();
    for key in keys {
        if key != "checksum"
            && key != "crates"
            && !ID_LIST_KEYS.contains(&key.as_str())
            && base_second.get(key) != head_second.get(key)
        {
            return Err(dx_error::DxError::failure(format!(
                "crate_universe lockfile changed {key}"
            )));
        }
    }
    let mut crates = closure(
        &bazel_lock_nodes(&base_second)?,
        &bazel_lock_nodes(&head_second)?,
    );
    let (base_aliases, head_aliases) = (hub_aliases(&base_second)?, hub_aliases(&head_second)?);
    let in_closure = |key: &Key| {
        crates
            .get(&key.0)
            .is_some_and(|versions| versions.contains(&key.1))
    };
    let names: BTreeSet<&String> = base_aliases.keys().chain(head_aliases.keys()).collect();
    let aliases = names
        .into_iter()
        .filter(|name| {
            let (base_hub, head_hub) = (base_aliases.get(*name), head_aliases.get(*name));
            base_hub != head_hub
                || base_hub
                    .into_iter()
                    .chain(head_hub)
                    .flatten()
                    .any(in_closure)
        })
        .cloned()
        .collect();
    for member in id_set(&base_second, "workspace_members")
        .into_iter()
        .chain(id_set(&head_second, "workspace_members"))
    {
        let (name, version) = crate_key(&member)?;
        if let Some(versions) = crates.get_mut(&name) {
            let _inserted = versions.remove(&version);
            if versions.is_empty() {
                drop(crates.remove(&name));
            }
        }
    }
    Ok(LockChange {
        crates,
        aliases,
        pip: false,
        maven: false,
        go: false,
        npm: false,
    })
}

pub(crate) fn seeds<'src>(
    labels: impl Iterator<Item = &'src str>,
    hub: &str,
    crates: &ChangedCrates,
    aliases: &BTreeSet<String>,
) -> Vec<String> {
    let mut names: BTreeSet<String> = aliases.clone();
    let mut prefixes: Vec<String> = Vec::new();
    let mut spokes: BTreeSet<String> = BTreeSet::new();
    for (name, versions) in crates {
        let _inserted = names.insert(name.clone());
        prefixes.push(format!("{name}__"));
        for version in versions {
            let _inserted_second = names.insert(format!("{name}-{version}"));
            prefixes.push(format!("{name}-{version}__"));
            let _inserted_third = spokes.insert(format!("{hub}__{name}-{version}"));
        }
    }
    let mut out: Vec<String> = labels
        .filter(|label| {
            let Some(Label {
                repo: Repo::Canonical(repo),
                name,
                package: _package,
                relative: _relative,
            }) = Label::parse(label)
            else {
                return false;
            };
            if apparent_repo_matches(repo, hub) {
                return names.contains(name)
                    || prefixes.iter().any(|prefix| name.starts_with(prefix));
            }
            spokes
                .iter()
                .any(|spoke| apparent_repo_matches(repo, spoke))
        })
        .map(str::to_owned)
        .collect();
    out.sort();
    out.dedup();
    out
}

pub(crate) fn pip_hubs(module_text: &str) -> Vec<Hub> {
    let Ok(module) = ModuleFile::parse(module_text) else {
        return Vec::new();
    };
    let mut bindings: BTreeSet<&str> = BTreeSet::new();
    for call in module.calls_named("use_extension") {
        if call.unpacked {
            continue;
        }
        let bzl = literal(call, "extension_bzl_file", Some(0))
            .ok()
            .flatten()
            .unwrap_or_default();
        let name = literal(call, "extension_name", Some(1))
            .ok()
            .flatten()
            .unwrap_or_default();
        if bzl.ends_with(PIP_EXTENSION_BZL)
            && name == "pip"
            && let Some(ref binding) = call.binding
        {
            let _inserted = bindings.insert(binding);
        }
    }
    let mut hubs = Vec::new();
    for call in module.calls() {
        let Some((binding, "parse")) = call.name.split_once('.') else {
            continue;
        };
        if !bindings.contains(binding) || call.unpacked {
            continue;
        }
        let Ok(Some(name)) = literal(call, "hub_name", None) else {
            continue;
        };
        for arg in PIP_REQUIREMENT_ARGS {
            let Ok(Some(label)) = literal(call, arg, None) else {
                continue;
            };
            if let Ok(path) = workspace_path(&label) {
                hubs.push(Hub {
                    name: name.clone(),
                    cargo_lockfile: path,
                    lockfile: None,
                    pip: true,
                    maven: false,
                    go: false,
                    gems: false,
                    pnpm_lockfile: None,
                });
            }
        }
    }
    hubs
}

fn leading_name(text: &str) -> (String, &str) {
    let end = text
        .find(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.')))
        .unwrap_or(text.len());
    (
        dx_ecosystems::pep503_name(text.get(..end).unwrap_or_default()),
        text.get(end..).unwrap_or_default(),
    )
}

fn editable_name(target: &str) -> Option<String> {
    if let Some((_, fragment)) = target.split_once("#egg=") {
        let (name, _) = leading_name(fragment);
        return (!name.is_empty()).then_some(name);
    }
    let (name, rest) = leading_name(target);
    let rest_second = rest.trim_start();
    let rest_third = rest_second.strip_prefix('[').map_or(rest_second, |extras| {
        extras.split_once(']').map_or("", |(_, after)| after)
    });
    (!name.is_empty() && rest_third.trim_start().starts_with('@')).then_some(name)
}

fn editable_target(line: &str) -> Option<&str> {
    ["--editable", "-e"].iter().find_map(|flag| {
        let rest = line.strip_prefix(flag)?;
        rest.strip_prefix('=')
            .or_else(|| rest.strip_prefix(' '))
            .or_else(|| (*flag == "-e" && !rest.is_empty()).then_some(rest))
    })
}

fn requirement_lines(text: &str) -> Requirements {
    let mut out = Requirements::default();
    let mut logical = String::new();
    let mut flush = |buffer: &mut String| {
        let line = buffer.split_whitespace().collect::<Vec<_>>().join(" ");
        buffer.clear();
        if line.is_empty() {
            return;
        }
        if line.starts_with('-') {
            match editable_target(&line).and_then(editable_name) {
                Some(name) => {
                    let entry = out.named.entry(name).or_default();
                    writeln!(entry, "{line}").unwrap_or_default();
                }
                None => {
                    let _inserted = out.options.insert(line);
                }
            }
            return;
        }
        let (name, rest) = leading_name(&line);
        if !name.is_empty() {
            let entry = out.named.entry(name.clone()).or_default();
            writeln!(entry, "{name}{rest}").unwrap_or_default();
        }
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_suffix('\\') {
            logical.push_str(rest);
            logical.push(' ');
        } else {
            logical.push_str(line);
            flush(&mut logical);
        }
    }
    flush(&mut logical);
    out
}

pub(crate) fn changed_requirements(
    base: &str,
    head: &str,
) -> Result<ChangedCrates, dx_error::DxError> {
    let (base_parsed, head_parsed) = (requirement_lines(base), requirement_lines(head));
    if let Some(line) = base_parsed
        .options
        .symmetric_difference(&head_parsed.options)
        .next()
    {
        return Err(dx_error::DxError::failure(format!(
            "changed option line names no package: {line}"
        )));
    }
    let mut out = ChangedCrates::new();
    for name in base_parsed.named.keys().chain(head_parsed.named.keys()) {
        if base_parsed.named.get(name) != head_parsed.named.get(name) {
            let _entry = out.entry(name.clone()).or_default();
        }
    }
    Ok(out)
}

pub(crate) fn pip_seeds<'src>(
    labels: impl Iterator<Item = &'src str>,
    hub: &str,
    packages: &ChangedCrates,
) -> Vec<String> {
    let forms: BTreeSet<String> = packages
        .keys()
        .flat_map(|name| [name.clone(), name.replace('-', "_")])
        .collect();
    let mut out: Vec<String> = labels
        .filter(|label| {
            let Some(Label {
                repo: Repo::Canonical(repo),
                package,
                name: _name,
                relative: _relative,
            }) = Label::parse(label)
            else {
                return false;
            };
            if apparent_repo_matches(repo, hub) {
                let top = package.split('/').next().unwrap_or_default();
                return forms.contains(&dx_ecosystems::pep503_name(top)) || forms.contains(top);
            }
            let last = repo.rsplit('+').next().unwrap_or(repo);
            last.strip_prefix(&format!("{hub}_")).is_some_and(|rest| {
                forms
                    .iter()
                    .any(|form| rest.ends_with(&format!("_{form}")) || rest == form)
            })
        })
        .map(str::to_owned)
        .collect();
    out.sort();
    out.dedup();
    out
}

pub(crate) fn maven_hubs(module_text: &str) -> Vec<Hub> {
    let Ok(module) = ModuleFile::parse(module_text) else {
        return Vec::new();
    };
    let mut bindings: BTreeSet<&str> = BTreeSet::new();
    for call in module.calls_named("use_extension") {
        if call.unpacked {
            continue;
        }
        let bzl = literal(call, "extension_bzl_file", Some(0))
            .ok()
            .flatten()
            .unwrap_or_default();
        let name = literal(call, "extension_name", Some(1))
            .ok()
            .flatten()
            .unwrap_or_default();
        if bzl.contains("rules_jvm_external")
            && bzl.ends_with(MAVEN_EXTENSION)
            && name == "maven"
            && let Some(ref binding) = call.binding
        {
            let _inserted = bindings.insert(binding);
        }
    }
    let mut hubs = Vec::new();
    for call in module.calls() {
        let Some((binding, "install")) = call.name.split_once('.') else {
            continue;
        };
        if !bindings.contains(binding) || call.unpacked {
            continue;
        }
        let Ok(name) = literal(call, "name", None) else {
            continue;
        };
        let Ok(Some(label)) = literal(call, "lock_file", None) else {
            continue;
        };
        if let Ok(path) = workspace_path(&label) {
            hubs.push(Hub {
                name: name.unwrap_or_else(|| "maven".to_owned()),
                cargo_lockfile: path,
                lockfile: None,
                pip: false,
                maven: true,
                go: false,
                gems: false,
                pnpm_lockfile: None,
            });
        }
    }
    hubs
}

fn maven_name(coordinate: &str) -> String {
    coordinate.replace(['.', '-', ':'], "_")
}

fn maven_artifacts(text: &str) -> Result<BTreeMap<String, String>, dx_error::DxError> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| dx_error::DxError::failure(format!("invalid JSON: {error}")))?;
    let artifacts = value
        .get("artifacts")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| dx_error::DxError::failure("no artifacts table".to_owned()))?;
    Ok(artifacts
        .iter()
        .map(|(key, entry)| (maven_name(key), entry.to_string()))
        .collect())
}

pub(crate) fn changed_maven_artifacts(
    base: &str,
    head: &str,
) -> Result<ChangedCrates, dx_error::DxError> {
    let (base_parsed, head_parsed) = (maven_artifacts(base)?, maven_artifacts(head)?);
    let mut out = ChangedCrates::new();
    for name in base_parsed.keys().chain(head_parsed.keys()) {
        if base_parsed.get(name) != head_parsed.get(name) {
            let _entry = out.entry(name.clone()).or_default();
        }
    }
    Ok(out)
}

pub(crate) fn maven_seeds<'src>(
    labels: impl Iterator<Item = &'src str>,
    hub: &str,
    artifacts: &ChangedCrates,
) -> Vec<String> {
    let mut out: Vec<String> = labels
        .filter(|label| {
            let Some(Label {
                repo: Repo::Canonical(repo),
                name,
                package: _package,
                relative: _relative,
            }) = Label::parse(label)
            else {
                return false;
            };
            if apparent_repo_matches(repo, hub) {
                return artifacts.contains_key(name);
            }
            let last = repo.rsplit('+').next().unwrap_or(repo);
            last.strip_prefix(&format!("{hub}_"))
                .is_some_and(|rest| artifacts.contains_key(rest))
        })
        .map(str::to_owned)
        .collect();
    out.sort();
    out.dedup();
    out
}

pub(crate) fn classify(path: &str, hubs: &[Hub]) -> LockKind {
    let gems: Vec<String> = hubs
        .iter()
        .filter(|hub| hub.gems && hub.cargo_lockfile == path)
        .map(|hub| hub.name.clone())
        .collect();
    if !gems.is_empty() {
        return LockKind::Ruby(gems);
    }
    let maven: Vec<String> = hubs
        .iter()
        .filter(|hub| hub.maven && hub.cargo_lockfile == path)
        .map(|hub| hub.name.clone())
        .collect();
    if !maven.is_empty() {
        return LockKind::Maven(maven);
    }
    let pip: Vec<String> = hubs
        .iter()
        .filter(|hub| hub.pip && hub.cargo_lockfile == path)
        .map(|hub| hub.name.clone())
        .collect();
    if !pip.is_empty() {
        return LockKind::Pip(pip);
    }
    let go: Vec<String> = hubs
        .iter()
        .filter(|hub| {
            hub.go && (hub.cargo_lockfile == path || hub.lockfile.as_deref() == Some(path))
        })
        .map(|hub| hub.name.clone())
        .collect();
    if !go.is_empty() {
        return LockKind::Go(go);
    }
    let hubs_second: Vec<Hub> = hubs.iter().filter(|hub| !hub.go).cloned().collect();
    let cargo: Vec<String> = hubs_second
        .iter()
        .filter(|hub| !hub.pip && !hub.maven && hub.cargo_lockfile == path)
        .map(|hub| hub.name.clone())
        .collect();
    if !cargo.is_empty() {
        return LockKind::Cargo(cargo);
    }
    let bazel: Vec<String> = hubs_second
        .iter()
        .filter(|hub| !hub.pip && !hub.maven && hub.lockfile.as_deref() == Some(path))
        .map(|hub| hub.name.clone())
        .collect();
    if !bazel.is_empty() {
        return LockKind::CrateBazelLock(bazel);
    }
    let pnpm: Vec<String> = hubs_second
        .iter()
        .filter(|hub| hub.pnpm_lockfile.as_deref() == Some(path))
        .map(|hub| hub.name.clone())
        .collect();
    if !pnpm.is_empty() {
        return LockKind::Pnpm(pnpm);
    }
    LockKind::Unknown
}

pub(crate) fn gem_hubs(module_text: &str) -> Result<Vec<Hub>, dx_error::DxError> {
    let module = ModuleFile::parse(module_text)
        .map_err(|error| dx_error::DxError::failure(error.to_string()))?;
    let mut bindings: BTreeSet<&str> = BTreeSet::new();
    for call in module.calls_named("use_extension") {
        if call.unpacked {
            return Err(dx_error::DxError::failure(format!(
                "use_extension at MODULE.bazel line {} unpacks its arguments",
                call.line
            )));
        }
        let bzl = literal(call, "extension_bzl_file", Some(0))?.unwrap_or_default();
        let name = literal(call, "extension_name", Some(1))?.unwrap_or_default();
        if bzl.contains("rules_dx")
            && name == "ruby"
            && let Some(ref binding) = call.binding
        {
            let _inserted = bindings.insert(binding);
        }
    }
    let mut hubs = Vec::new();
    for call in module.calls() {
        let Some((binding, "lock")) = call.name.split_once('.') else {
            continue;
        };
        if !bindings.contains(binding) {
            continue;
        }
        if call.unpacked {
            return Err(dx_error::DxError::failure(format!(
                "{} at MODULE.bazel line {} unpacks its arguments",
                call.name, call.line
            )));
        }
        let name = literal(call, "name", None)?.ok_or_else(|| {
            dx_error::DxError::failure({
                format!(
                    "{} at MODULE.bazel line {} has no name",
                    call.name, call.line
                )
            })
        })?;
        let lock = literal(call, "lock", None)?.ok_or_else(|| {
            dx_error::DxError::failure({
                format!(
                    "{} at MODULE.bazel line {} has no lock",
                    call.name, call.line
                )
            })
        })?;
        let lock_second = workspace_path(&lock)?;
        let state = dependency_sets::gemfile_lock()
            .map_err(|error| dx_error::DxError::failure(error.to_string()))?;
        let gemfile_lock = match lock_second.rsplit_once('/') {
            Some((dir, _)) => format!("{dir}/{state}"),
            None => state.to_owned(),
        };
        hubs.push(Hub {
            name,
            cargo_lockfile: gemfile_lock,
            lockfile: None,
            pip: false,
            maven: false,
            go: false,
            pnpm_lockfile: None,
            gems: true,
        });
    }
    Ok(hubs)
}

fn changed_gems(base: &str, head: &str) -> Result<LockChange, dx_error::DxError> {
    let gems = |text: &str| -> Result<BTreeSet<(String, String)>, dx_error::DxError> {
        Ok(locks::parse_gemfile_lock(text)?
            .into_iter()
            .map(|package| {
                let version = match package.platform {
                    Some(platform) => format!("{}-{platform}", package.version),
                    None => package.version,
                };
                (package.name, version)
            })
            .collect())
    };
    let (base_parsed, head_parsed) = (gems(base)?, gems(head)?);
    let mut crates = ChangedCrates::new();
    for entry in base_parsed.symmetric_difference(&head_parsed) {
        let (name, version) = (&entry.0, &entry.1);
        let _inserted = crates
            .entry(name.clone())
            .or_default()
            .insert(version.clone());
    }
    Ok(LockChange {
        crates,
        aliases: BTreeSet::new(),
        pip: false,
        maven: false,
        go: false,
        npm: false,
    })
}

pub(crate) fn gem_seeds<'src>(labels: impl Iterator<Item = &'src str>, hub: &str) -> Vec<String> {
    let mut out: Vec<String> = labels
        .filter(|label| {
            label
                .strip_prefix("@@")
                .and_then(|rest| rest.split_once("//"))
                .is_some_and(|(repo, _)| apparent_repo_matches(repo, hub))
        })
        .map(str::to_owned)
        .collect();
    out.sort();
    out.dedup();
    out
}

fn pnpm_settings(text: &str) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut key: Option<String> = None;
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') && !line.starts_with('-') {
            let name = line.split(':').next().unwrap_or(line).to_owned();
            key = Some(name);
        }
        if let Some(ref section) = key
            && !matches!(section.as_str(), "importers" | "packages" | "snapshots")
        {
            let entry = out.entry(section.clone()).or_default();
            entry.push_str(line);
            entry.push('\n');
        }
    }
    out
}

pub(crate) fn changed_npm_packages(
    base: &str,
    head: &str,
) -> Result<LockChange, dx_error::DxError> {
    if pnpm_settings(base) != pnpm_settings(head) {
        return Err(dx_error::DxError::failure(
            "pnpm lock settings changed".to_owned(),
        ));
    }
    let packages = |text: &str| -> Result<BTreeSet<(String, String)>, dx_error::DxError> {
        Ok(locks::parse_pnpm_lock(text)?
            .into_iter()
            .map(|package| (package.name, package.version))
            .collect())
    };
    let (base_parsed, head_parsed) = (packages(base)?, packages(head)?);
    let mut crates = ChangedCrates::new();
    for entry in base_parsed.symmetric_difference(&head_parsed) {
        let (name, version) = (&entry.0, &entry.1);
        let _inserted = crates
            .entry(name.clone())
            .or_default()
            .insert(version.clone());
    }
    Ok(LockChange {
        crates,
        aliases: BTreeSet::new(),
        pip: false,
        maven: false,
        go: false,
        npm: true,
    })
}

fn npm_repo_name(name: &str) -> String {
    name.strip_prefix('@').map_or_else(
        || name.to_owned(),
        |scoped| format!("at_{}", scoped.replace('/', "_")),
    )
}

pub(crate) fn npm_seeds<'src>(
    labels: impl Iterator<Item = &'src str>,
    hub: &str,
    packages: &ChangedCrates,
) -> Vec<String> {
    let mut packages_dirs: BTreeSet<&str> = BTreeSet::new();
    let mut prefixes: Vec<String> = Vec::new();
    for (name, versions) in packages {
        let _inserted = packages_dirs.insert(name);
        let repo = npm_repo_name(name);
        for version in versions {
            prefixes.push(format!("{hub}__{repo}__{version}"));
        }
    }
    let mut out: Vec<String> = labels
        .filter(|label| {
            let Some(Label {
                repo: Repo::Canonical(repo),
                package,
                name: _name,
                relative: _relative,
            }) = Label::parse(label)
            else {
                return false;
            };
            if apparent_repo_matches(repo, hub) {
                let package_second = package.strip_prefix("node_modules/").unwrap_or(package);
                return packages_dirs.contains(package_second);
            }
            prefixes.iter().any(|prefix| {
                let local = repo.rsplit('+').next().unwrap_or(repo);
                local.starts_with(prefix.as_str())
            })
        })
        .map(str::to_owned)
        .collect();
    out.sort();
    out.dedup();
    out
}
