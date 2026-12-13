extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet};
    use core::cell::RefCell;
    use core::fmt::Write as _;
    use dx_test_scratch::tempdir;
    use std::fs;
    use std::path::Path;

    const REPO: &str = "devhusdk/rules_dx";
    const FINGERPRINT: &str = "f00d";
    const PINS: &str = "\"\"\"Pins.\"\"\"\n\nSCHEMA = 1\n\nDX_VERSION = \"1.2.3\"\n\nURL_TEMPLATE = \"https://github.com/devhusdk/rules_dx/releases/download/v{version}/{asset}\"\n\nPINS = {}\n";

    const MODULE: &str = "bazel_dep(name = \"llvm\", version = \"1.0\")\nsingle_version_override(\n    module_name = \"llvm\",\n    patches = [\"//patches/llvm:a.patch\"],\n    version = \"1.0\",\n)\n";

    const GMP_COMPANIONS: [&str; 4] = [
        "dx-haskell-gmp-LICENSE",
        "dx-haskell-gmp-source.tar.xz",
        "dx-haskell-gmp-source.patch",
        "dx-haskell-gmp-ghc-source.tar.xz",
    ];

    fn hash(n: usize) -> String {
        format!("{n:064x}")
    }

    fn pin(n: usize) -> String {
        hash(n.saturating_add(1))
    }

    fn line(hash: &str, asset: &str) -> String {
        format!("{hash}  {asset}\n")
    }

    fn without_first_line(text: &str) -> String {
        let mut out = String::new();
        for kept in text.lines().skip(1) {
            out.push_str(kept);
            out.push('\n');
        }
        out
    }

    fn registry() -> Vec<fill_pins::Entry> {
        fill_pins::parse_registry(fill_pins::REGISTRY).unwrap()
    }

    fn archives() -> Vec<fill_pins::Entry> {
        fill_pins::parse_registry(fill_pins::ARCHIVES).unwrap()
    }

    fn inputs() -> String {
        let fingerprints: BTreeMap<String, &str> = archives()
            .into_iter()
            .map(|entry| (entry.tool, FINGERPRINT))
            .collect();
        dx_atomic_fs::json::render_json(&fingerprints).unwrap()
    }

    fn of_tool<T>(tool: &str, field: fn(fill_pins::Entry) -> T) -> Vec<T> {
        registry()
            .into_iter()
            .filter(|entry| entry.tool == tool)
            .map(field)
            .collect()
    }

    fn release_platform(key: &str) -> String {
        key.replacen('_', "-", 1)
    }

    fn manifest_of(entry: &fill_pins::Entry) -> &'static str {
        if entry.tool == "gazelle" {
            fill_pins::GAZELLE_MANIFEST
        } else if entry.key == "any" {
            fill_pins::JAR_MANIFEST
        } else {
            fill_pins::MANIFEST
        }
    }

    fn registry_lines(manifest: &str) -> String {
        registry()
            .iter()
            .enumerate()
            .filter(|&(_, entry)| manifest_of(entry) == manifest)
            .map(|(n, entry)| line(&pin(n), &entry.asset))
            .collect()
    }

    fn manifest() -> String {
        let mut lines = Vec::new();
        for asset in of_tool("dx", |entry| entry.asset) {
            let archive = if asset.contains("windows") {
                lines.push(line(&hash(0), &format!("{asset}-pdb.zip")));
                format!("{asset}.zip")
            } else {
                format!("{asset}.tar.gz")
            };
            lines.push(line(&hash(0), &format!("{archive}.spdx.json")));
            lines.push(line(&hash(0), &archive));
        }
        lines.push(registry_lines(fill_pins::MANIFEST));
        lines.concat()
    }

    fn jar_manifest() -> String {
        registry_lines(fill_pins::JAR_MANIFEST)
    }

    fn gazelle_manifest() -> String {
        registry_lines(fill_pins::GAZELLE_MANIFEST)
    }

    fn haskell_manifest() -> String {
        GMP_COMPANIONS
            .iter()
            .map(|library| line(&hash(0), library))
            .collect()
    }

    fn tool_manifest() -> String {
        let companions: BTreeSet<String> = registry()
            .iter()
            .filter_map(|entry| {
                let at = entry
                    .asset
                    .find(&format!("-{}", release_platform(&entry.key)))?;
                entry.asset.get(..at).map(str::to_owned)
            })
            .flat_map(|stem| {
                ["-LICENSE", "-source.crate", "-source.tar.gz"]
                    .map(|suffix| format!("{stem}{suffix}"))
            })
            .collect();
        companions
            .iter()
            .map(|companion| line(&hash(0), companion))
            .collect()
    }

    fn runtimes_manifest() -> String {
        archives()
            .iter()
            .enumerate()
            .map(|(n, entry)| line(&pin(n), &entry.asset))
            .collect()
    }

    fn manifests(dx: &str, gazelle: &str) -> Vec<(String, String)> {
        manifests_with(dx, gazelle, &runtimes_manifest())
    }

    fn manifests_with(dx: &str, gazelle: &str, runtimes: &str) -> Vec<(String, String)> {
        vec![
            (fill_pins::MANIFEST.to_owned(), dx.to_owned()),
            (fill_pins::GAZELLE_MANIFEST.to_owned(), gazelle.to_owned()),
            (fill_pins::JAR_MANIFEST.to_owned(), jar_manifest()),
            (fill_pins::HASKELL_MANIFEST.to_owned(), haskell_manifest()),
            (fill_pins::TOOL_MANIFEST.to_owned(), tool_manifest()),
            (fill_pins::RUNTIMES_MANIFEST.to_owned(), runtimes.to_owned()),
        ]
    }

    fn release_dir(text: &str, bundle: bool) -> dx_test_scratch::TempDir {
        let dir = tempdir("fill_pins");
        for (name, manifest) in manifests(text, &gazelle_manifest()) {
            fs::write(dir.path().join(name), manifest).unwrap();
        }
        if bundle {
            fs::write(dir.path().join(fill_pins::BUNDLE), "{}").unwrap();
        }
        dir
    }

    const fn ok(_: &Path, _: &Path) -> Result<(), String> {
        Ok(())
    }

    const fn nothing() -> Result<(), String> {
        Ok(())
    }

    fn pinned() -> fill_pins::Pinned {
        let dir = release_dir(&manifest(), true);
        fill_pins::fill("v1.2.3", dir.path(), PINS, &inputs(), REPO, ok).unwrap()
    }

    fn filled() -> String {
        pinned().pins_bzl
    }

    #[test]
    fn the_registries_name_each_tool_platform_and_asset_once() {
        for (name, entries) in [("registry", registry()), ("archives", archives())] {
            assert_ne!(entries.len(), 0usize, "the {name} is empty");
            let pairs: BTreeSet<(&str, &str)> = entries
                .iter()
                .map(|entry| (entry.tool.as_str(), entry.key.as_str()))
                .collect();
            assert_eq!(
                pairs.len(),
                entries.len(),
                "a {name} tool claims a platform twice"
            );
            let assets: BTreeSet<&str> = entries.iter().map(|entry| entry.asset.as_str()).collect();
            assert_eq!(
                assets.len(),
                entries.len(),
                "two {name} entries share an asset"
            );
        }
    }

    #[test]
    fn every_host_tool_ships_for_the_dx_hosts_only() {
        let hosts = of_tool("dx", |entry| entry.key);
        assert_ne!(hosts.len(), 0usize, "dx ships for no host");
        let names: Vec<String> = hosts
            .iter()
            .map(|key| format!("dx-{}", release_platform(key)))
            .collect();
        assert_eq!(of_tool("dx", |entry| entry.asset), names);
        for tool in ["gazelle", "launcher"] {
            assert_eq!(
                of_tool(tool, |entry| entry.key),
                hosts,
                "{tool} misses a dx host"
            );
        }
        for entry in registry() {
            assert!(
                entry.key == "any" || hosts.contains(&entry.key),
                "{} claims {}, which no dx release ships for",
                entry.tool,
                entry.key
            );
        }
    }

    #[test]
    fn writes_one_pin_per_tool_and_platform_and_keeps_the_head() {
        let mut by_tool: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        for (n, entry) in registry().into_iter().enumerate() {
            drop(
                by_tool
                    .entry(entry.tool)
                    .or_default()
                    .insert(entry.key, pin(n)),
            );
        }
        let mut pins = String::from("PINS = {\n");
        for (tool, by_key) in by_tool {
            writeln!(pins, "    \"{tool}\": {{").unwrap_or_default();
            for (key, hash) in by_key {
                writeln!(pins, "        \"{key}\": \"{hash}\",").unwrap_or_default();
            }
            pins.push_str("    },\n");
        }
        pins.push_str("}\n");
        let head = PINS.strip_suffix("PINS = {}\n").unwrap();
        assert_eq!(filled(), format!("{head}{pins}"));
    }

    #[test]
    fn filling_twice_changes_nothing() {
        let once = filled();
        let twice = fill_pins::fill_from_manifests(
            "v1.2.3",
            &manifests(&manifest(), &gazelle_manifest()),
            &once,
            &inputs(),
            REPO,
        )
        .unwrap();
        assert_eq!(once, twice.pins_bzl);
    }

    #[test]
    fn verifies_every_manifest_with_the_one_bundle() {
        let dir = release_dir(&manifest(), true);
        let seen = RefCell::new(Vec::new());
        drop(
            fill_pins::fill(
                "v1.2.3",
                dir.path(),
                PINS,
                &inputs(),
                REPO,
                |manifest, bundle| {
                    assert!(bundle.ends_with(fill_pins::BUNDLE));
                    seen.borrow_mut()
                        .push(manifest.file_name().unwrap().to_string_lossy().into_owned());
                    Ok(())
                },
            )
            .unwrap(),
        );
        assert_eq!(seen.into_inner(), fill_pins::MANIFESTS);
    }

    #[test]
    fn refuses_a_missing_manifest_or_bundle() {
        let dir = release_dir(&manifest(), true);
        fs::remove_file(dir.path().join(fill_pins::GAZELLE_MANIFEST)).unwrap();
        let error = fill_pins::fill("v1.2.3", dir.path(), PINS, &inputs(), REPO, ok).unwrap_err();
        assert!(error.contains(fill_pins::GAZELLE_MANIFEST), "{error}");
        let no_bundle = release_dir(&manifest(), false);
        let bundle_error =
            fill_pins::fill("v1.2.3", no_bundle.path(), PINS, &inputs(), REPO, ok).unwrap_err();
        assert!(bundle_error.contains(fill_pins::BUNDLE), "{bundle_error}");
    }

    #[test]
    fn refuses_when_verification_fails() {
        let dir = release_dir(&manifest(), true);
        let error = fill_pins::fill("v1.2.3", dir.path(), PINS, &inputs(), REPO, |_, _| {
            Err("not attested".to_owned())
        })
        .unwrap_err();
        assert_eq!(error, "not attested");
    }

    #[test]
    fn refuses_an_asset_the_registry_does_not_know() {
        let dx = format!("{}{}  dx-nope-linux-x86_64\n", manifest(), hash(3));
        let error = fill_pins::fill_from_manifests(
            "v1.2.3",
            &manifests(&dx, &gazelle_manifest()),
            PINS,
            &inputs(),
            REPO,
        )
        .unwrap_err();
        assert!(
            error.contains("\"dx-nope-linux-x86_64\" is not in cli/prebuilt/tools.bzl"),
            "{error}"
        );
        let weed = format!("{}{}  dx-weed-LICENSE\n", manifest(), hash(3));
        let weed_error = fill_pins::fill_from_manifests(
            "v1.2.3",
            &manifests(&weed, &gazelle_manifest()),
            PINS,
            &inputs(),
            REPO,
        )
        .unwrap_err();
        assert!(
            weed_error.contains("\"dx-weed-LICENSE\" is not in cli/prebuilt/tools.bzl"),
            "{weed_error}"
        );
    }

    #[test]
    fn accepts_a_tool_source_archive_as_a_companion() {
        let companions = tool_manifest();
        let source = companions
            .lines()
            .find(|companion| companion.ends_with("-source.tar.gz"))
            .unwrap();
        let dx = format!("{}{source}\n", manifest());
        let out = fill_pins::fill_from_manifests(
            "v1.2.3",
            &manifests(&dx, &gazelle_manifest()),
            PINS,
            &inputs(),
            REPO,
        )
        .unwrap();
        assert_eq!(out.pins_bzl, filled());
    }

    #[test]
    fn refuses_a_source_of_an_unknown_tool() {
        for asset in [
            "dx-nope-source.crate",
            "dx-python-LICENSE",
            "dx-haskell-zlib-LICENSE",
            "dx-haskell-gmp-source.tar.gz",
            "dx-haskell-gmp-ghc-source.tar.gz",
        ] {
            let dx = format!("{}{}  {asset}\n", manifest(), hash(3));
            let error = fill_pins::fill_from_manifests(
                "v1.2.3",
                &manifests(&dx, &gazelle_manifest()),
                PINS,
                &inputs(),
                REPO,
            )
            .unwrap_err();
            assert!(
                error.contains(&format!("\"{asset}\" is not in cli/prebuilt/tools.bzl")),
                "{error}"
            );
        }
    }

    #[test]
    fn refuses_a_registry_entry_with_no_line() {
        let first = registry().swap_remove(0);
        let removed = line(&pin(0), &first.asset);
        let all: Vec<(String, String)> = manifests(&manifest(), &gazelle_manifest())
            .into_iter()
            .map(|(name, text)| (name, text.replace(&removed, "")))
            .collect();
        let error =
            fill_pins::fill_from_manifests("v1.2.3", &all, PINS, &inputs(), REPO).unwrap_err();
        assert_eq!(
            error,
            format!("{} has no line in the manifests", first.asset)
        );
    }

    #[test]
    fn refuses_an_asset_listed_twice_across_manifests() {
        let gazelle = format!(
            "{}{}",
            gazelle_manifest(),
            manifest().lines().last().unwrap()
        );
        let error = fill_pins::fill_from_manifests(
            "v1.2.3",
            &manifests(&manifest(), &gazelle),
            PINS,
            &inputs(),
            REPO,
        )
        .unwrap_err();
        assert!(error.contains("is listed twice"), "{error}");
    }

    #[test]
    fn refuses_malformed_lines_and_hashes() {
        let base = manifest();
        let (last_hash, _) = base.lines().last().unwrap().split_once("  ").unwrap();
        for dx in [
            format!("{base}garbage\n"),
            base.replace(last_hash, &"z".repeat(64)),
        ] {
            assert!(
                fill_pins::fill_from_manifests(
                    "v1.2.3",
                    &manifests(&dx, &gazelle_manifest()),
                    PINS,
                    &inputs(),
                    REPO
                )
                .is_err(),
                "{dx}"
            );
        }
    }

    #[test]
    fn refuses_a_tag_that_differs_from_dx_version_or_an_old_schema() {
        let all = manifests(&manifest(), &gazelle_manifest());
        let error =
            fill_pins::fill_from_manifests("v1.2.4", &all, PINS, &inputs(), REPO).unwrap_err();
        assert_eq!(error, "tag v1.2.4 differs from DX_VERSION 1.2.3");
        let old = PINS.replace("SCHEMA = 1\n", "");
        let schema_error =
            fill_pins::fill_from_manifests("v1.2.3", &all, &old, &inputs(), REPO).unwrap_err();
        assert_eq!(schema_error, "pins.bzl is not SCHEMA = 1");
    }

    #[test]
    fn manifest_mode_points_the_url_at_the_repo() {
        let all = manifests(&manifest(), &gazelle_manifest());
        let out = fill_pins::fill_from_manifests("v1.2.3", &all, PINS, &inputs(), "someone/fork")
            .unwrap();
        assert!(out.pins_bzl.contains(
        "URL_TEMPLATE = \"https://github.com/someone/fork/releases/download/v{version}/{asset}\""
    ));
        let slash_error =
            fill_pins::fill_from_manifests("v1.2.3", &all, PINS, &inputs(), "no-slash")
                .unwrap_err();
        assert!(slash_error.contains("must be OWNER/NAME"), "{slash_error}");
    }

    fn empty() -> fill_pins::Pinned {
        fill_pins::Pinned {
            pins_bzl: PINS.to_owned(),
            runtimes: "{}\n".to_owned(),
        }
    }

    #[test]
    fn check_passes_empty_pins_without_fetching_or_verifying() {
        let dir = release_dir("", false);
        let fetch = || Err("fetched".to_owned());
        let verify = |_: &Path, _: &Path| Err("verified".to_owned());
        fill_pins::check(
            fill_pins::Check {
                tag: "v1.2.3",
                dir: dir.path(),
                current: &empty(),
                inputs: &inputs(),
                repo: REPO,
                filled: false,
            },
            fetch,
            verify,
        )
        .unwrap();
    }

    #[test]
    fn check_filled_fails_on_empty_pins() {
        let dir = release_dir("", false);
        let error = fill_pins::check(
            fill_pins::Check {
                tag: "v1.2.3",
                dir: dir.path(),
                current: &empty(),
                inputs: &inputs(),
                repo: REPO,
                filled: true,
            },
            nothing,
            ok,
        )
        .unwrap_err();
        assert_eq!(error, "pins.bzl has empty pins");
    }

    #[test]
    fn check_passes_when_the_pins_equal_the_manifests() {
        let dir = release_dir(&manifest(), true);
        fill_pins::check(
            fill_pins::Check {
                tag: "v1.2.3",
                dir: dir.path(),
                current: &pinned(),
                inputs: &inputs(),
                repo: REPO,
                filled: true,
            },
            nothing,
            ok,
        )
        .unwrap();
    }

    #[test]
    fn check_fails_on_a_differing_pin_or_runtimes_index() {
        let dir = release_dir(&manifest(), true);
        let mut pins = pinned();
        pins.pins_bzl = pins.pins_bzl.replace(&pin(0), &hash(0));
        let error = fill_pins::check(
            fill_pins::Check {
                tag: "v1.2.3",
                dir: dir.path(),
                current: &pins,
                inputs: &inputs(),
                repo: REPO,
                filled: false,
            },
            nothing,
            ok,
        )
        .unwrap_err();
        assert!(
            error.contains("pins.bzl differs from the attested"),
            "{error}"
        );
        let mut runtime_pins = pinned();
        runtime_pins.runtimes = "{}\n".to_owned();
        let runtimes_error = fill_pins::check(
            fill_pins::Check {
                tag: "v1.2.3",
                dir: dir.path(),
                current: &runtime_pins,
                inputs: &inputs(),
                repo: REPO,
                filled: false,
            },
            nothing,
            ok,
        )
        .unwrap_err();
        assert!(
            runtimes_error.contains("runtimes_prebuilt.json differs from the attested"),
            "{runtimes_error}"
        );
    }

    #[test]
    fn check_fails_when_verification_fails() {
        let dir = release_dir(&manifest(), true);
        let error = fill_pins::check(
            fill_pins::Check {
                tag: "v1.2.3",
                dir: dir.path(),
                current: &pinned(),
                inputs: &inputs(),
                repo: REPO,
                filled: false,
            },
            nothing,
            |_, _| Err("not attested".to_owned()),
        )
        .unwrap_err();
        assert_eq!(error, "not attested");
    }

    #[test]
    fn check_uses_the_repo_in_the_expected_pins() {
        let dir = release_dir(&manifest(), true);
        let error = fill_pins::check(
            fill_pins::Check {
                tag: "v1.2.3",
                dir: dir.path(),
                current: &pinned(),
                inputs: &inputs(),
                repo: "someone/fork",
                filled: false,
            },
            nothing,
            ok,
        )
        .unwrap_err();
        assert!(error.contains("differs from the attested"), "{error}");
    }

    #[test]
    fn the_runtimes_manifest_fills_the_runtimes_index_with_release_urls() {
        let document: serde_json::Value = serde_json::from_str(&pinned().runtimes).unwrap();
        let index = document.as_object().unwrap();
        let entries = archives();
        assert_ne!(entries.len(), 0usize, "the archive registry is empty");
        assert_eq!(index.len(), entries.len());
        for (n, entry) in entries.iter().enumerate() {
            let archive = &index[&entry.key];
            assert_eq!(archive["sha256"], pin(n));
            assert_eq!(archive["inputs"], FINGERPRINT);
            assert_eq!(
                archive["url"],
                format!(
                    "https://github.com/devhusdk/rules_dx/releases/download/v1.2.3/{}",
                    entry.asset
                )
            );
        }
    }

    #[test]
    fn refuses_a_runtimes_manifest_with_an_unknown_or_missing_platform() {
        let unknown = format!(
            "{}{}  dx-llvm-runtimes-linux_riscv64_musl.tar.zst\n",
            runtimes_manifest(),
            hash(3)
        );
        let missing = without_first_line(&runtimes_manifest());
        for (runtimes, want) in [
            (unknown, "is not in cli/prebuilt/tools.bzl"),
            (missing, "has no line in the manifests"),
        ] {
            let all = manifests_with(&manifest(), &gazelle_manifest(), &runtimes);
            let error =
                fill_pins::fill_from_manifests("v1.2.3", &all, PINS, &inputs(), REPO).unwrap_err();
            assert!(error.contains(want), "{error}");
        }
    }

    #[test]
    fn refuses_inputs_without_the_archive_fingerprint() {
        let all = manifests(&manifest(), &gazelle_manifest());
        let error = fill_pins::fill_from_manifests("v1.2.3", &all, PINS, "{}", REPO).unwrap_err();
        assert!(
            error.contains("//cli/prebuilt:inputs_generated has no llvm_runtimes"),
            "{error}"
        );
    }

    fn input(path: &str, text: &str) -> fill_pins::Input {
        fill_pins::Input {
            path: path.to_owned(),
            bytes: text.as_bytes().to_vec(),
        }
    }

    #[test]
    fn the_fingerprint_follows_the_declared_inputs_and_nothing_else() {
        let files = [
            input("patches/llvm/a.patch", "a"),
            input("config/reset.bzl", "r"),
        ];
        let base = fill_pins::fingerprint(MODULE, "llvm", &["p1"], &files).unwrap();
        let reordered = [
            input("config/reset.bzl", "r"),
            input("patches/llvm/a.patch", "a"),
        ];
        assert_eq!(
            fill_pins::fingerprint(MODULE, "llvm", &["p1"], &reordered).unwrap(),
            base
        );
        let unrelated = format!("{MODULE}bazel_dep(name = \"other\", version = \"2\")\n");
        assert_eq!(
            fill_pins::fingerprint(&unrelated, "llvm", &["p1"], &files).unwrap(),
            base
        );
        let edited = [
            input("patches/llvm/a.patch", "b"),
            input("config/reset.bzl", "r"),
        ];
        let bumped = MODULE.replace("\"1.0\")", "\"1.1\")");
        for changed in [
            fill_pins::fingerprint(MODULE, "llvm", &["p1"], &edited),
            fill_pins::fingerprint(&bumped, "llvm", &["p1"], &files),
            fill_pins::fingerprint(MODULE, "llvm", &["p1", "p2"], &files),
            fill_pins::fingerprint(MODULE, "llvm", &["p1"], &files[..1]),
        ] {
            assert_ne!(changed.unwrap(), base);
        }
    }

    #[test]
    fn the_fingerprint_follows_the_tags_of_an_input_extension() {
        let files = [
            input("patches/llvm/a.patch", "a"),
            input("cc/windows.bzl", "w"),
        ];
        let module = |version: &str| {
            format!(
                "{MODULE}w = use_extension(\"//cc:windows.bzl\", \"w\")\nw.sdk(version = \"{version}\")\no = use_extension(\"//cc:other.bzl\", \"o\")\no.tag(version = \"{version}\")\n"
            )
        };
        let base = fill_pins::fingerprint(&module("1"), "llvm", &["p1"], &files).unwrap();
        assert_ne!(
            fill_pins::fingerprint(&module("2"), "llvm", &["p1"], &files).unwrap(),
            base
        );
        let unrelated = module("1").replace("o.tag(version = \"1\")", "o.tag(version = \"2\")");
        assert_eq!(
            fill_pins::fingerprint(&unrelated, "llvm", &["p1"], &files).unwrap(),
            base
        );
    }

    #[test]
    fn a_json_input_keeps_only_its_pointers() {
        let dir = tempdir("fill_pins");
        let path = dir.path().join("pins.json");
        let arg = format!("{}=/a,/b/c", dx_testing::path_text(&path));
        let read = |text: &str| {
            fs::write(&path, text).unwrap();
            fill_pins::read_input(&arg)
        };
        let base = read(r#"{"a": 1, "b": {"c": [2], "d": 3}, "e": 4}"#).unwrap();
        assert_eq!(base.path, arg);
        assert_eq!(
            read(r#"{"a": 1, "b": {"c": [2], "d": 5}, "e": 6}"#)
                .unwrap()
                .bytes,
            base.bytes
        );
        assert_ne!(
            read(r#"{"a": 1, "b": {"c": [7], "d": 3}, "e": 4}"#)
                .unwrap()
                .bytes,
            base.bytes
        );
        let error = read(r#"{"a": 1}"#).unwrap_err();
        assert!(error.ends_with("has no /b/c"), "{error}");
    }

    #[test]
    fn the_fingerprint_needs_every_override_patch_as_an_input() {
        let error =
            fill_pins::fingerprint(MODULE, "llvm", &["p1"], &[input("config/reset.bzl", "r")])
                .unwrap_err();
        assert_eq!(
            error,
            "//patches/llvm:a.patch of the llvm override is not an input"
        );
    }

    #[test]
    fn a_fresh_index_drops_stale_unknown_and_malformed_entries() {
        let index = serde_json::json!({
            "p1": {"inputs": "f00d", "sha256": "1", "url": "u1"},
            "p2": {"inputs": "beef", "sha256": "2", "url": "u2"},
            "p3": {"sha256": "3", "url": "u3"},
            "gone": {"inputs": "f00d", "sha256": "4", "url": "u4"},
        });
        let fresh =
            fill_pins::fresh_index(&index.to_string(), FINGERPRINT, &["p1", "p2", "p3"], true)
                .unwrap();
        assert_eq!(fresh.keys().collect::<Vec<_>>(), ["p1"]);
    }

    #[test]
    fn a_filled_runtimes_index_stays_fresh_until_the_fingerprint_changes() {
        let runtimes = pinned().runtimes;
        let entries = archives();
        let platforms: Vec<&str> = entries.iter().map(|entry| entry.key.as_str()).collect();
        let fresh = fill_pins::fresh_index(&runtimes, FINGERPRINT, &platforms, false).unwrap();
        assert_eq!(dx_atomic_fs::json::render_json(&fresh).unwrap(), runtimes);
        let stale = fill_pins::fresh_index(&runtimes, "beef", &platforms, true).unwrap();
        assert_eq!(dx_atomic_fs::json::render_json(&stale).unwrap(), "{}\n");
    }

    #[test]
    fn the_release_builds_every_runtimes_platform_of_the_registry() {
        let workflow: yaml_serde::Value = yaml_serde::from_str(&dx_testing::read_runfiles(
            ".github/workflows/release-tools.yml",
        ))
        .unwrap();
        let rows = workflow["jobs"]["llvm-runtimes"]["strategy"]["matrix"]["include"]
            .as_sequence()
            .unwrap();
        let mut built: Vec<&str> = rows
            .iter()
            .flat_map(|row| row["platforms"].as_str().unwrap().split_whitespace())
            .collect();
        built.sort_unstable();
        let entries = archives();
        let registered: Vec<&str> = entries
            .iter()
            .filter(|entry| entry.tool == "llvm_runtimes")
            .map(|entry| entry.key.as_str())
            .collect();
        assert_ne!(
            registered.len(),
            0usize,
            "no runtimes platform is registered"
        );
        assert_eq!(built, registered);
    }

    #[test]
    fn a_stale_index_fails_unless_dropping_is_explicit() {
        let index = serde_json::json!({
            "p1": {"inputs": "f00d", "sha256": "1", "url": "u1"},
            "p2": {"inputs": "beef", "sha256": "2", "url": "u2"},
            "gone": {"inputs": "f00d", "sha256": "3", "url": "u3"},
        })
        .to_string();
        let error = fill_pins::fresh_index(&index, FINGERPRINT, &["p1", "p2"], false).unwrap_err();
        assert_eq!(
            error,
            "the prebuilt runtimes of gone, p2 are stale and would drop to a source build"
        );
        let fresh = fill_pins::fresh_index(&index, FINGERPRINT, &["p1", "p2"], true).unwrap();
        assert_eq!(fresh.keys().collect::<Vec<_>>(), ["p1"]);
        let kept = fill_pins::fresh_index(
            &dx_atomic_fs::json::render_json(&fresh).unwrap(),
            FINGERPRINT,
            &["p1", "p2"],
            false,
        )
        .unwrap();
        assert_eq!(kept, fresh);
    }

    #[test]
    fn a_release_with_other_inputs_than_main_fails_to_fill() {
        let main = r#"{"llvm_runtimes": "f00d"}"#;
        fill_pins::same_inputs("v1.2.3", main, main).unwrap();
        let error =
            fill_pins::same_inputs("v1.2.3", r#"{"llvm_runtimes": "beef"}"#, main).unwrap_err();
        assert_eq!(
            error,
            "v1.2.3 built llvm_runtimes from other inputs than //cli/prebuilt:inputs_generated of the default branch, so its prebuilts do not apply; release from a commit with these inputs"
        );
        assert!(fill_pins::same_inputs("v1.2.3", "{}", main).is_err());
    }
}
