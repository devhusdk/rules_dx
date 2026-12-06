//! Behaviour of the pin filler against fixture workspaces.

extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;
    use core::cell::RefCell;
    use core::fmt::Write as _;
    use dx_test_scratch::scratch;
    use std::fs;
    use std::path::Path;
    use tempfile::TempDir;

    const RELEASE_ASSETS: [&str; 6] = [
        "dx-linux-x86_64",
        "dx-linux-arm64",
        "dx-macos-arm64",
        "dx-macos-x86_64",
        "dx-windows-x86_64",
        "dx-windows-arm64",
    ];

    const PLATFORM_TOOLS: [&str; 8] = [
        "capnp",
        "flatc",
        "go",
        "gopackagesdriver",
        "ldoc_main",
        "oapi_codegen",
        "runtime",
        "thrift",
    ];

    const WINDOWS_TOOLS: [&str; 1] = ["msvc_link"];

    const LIBRARY_TOOLS: [&str; 4] = ["julia_internal", "pcov", "tree_sitter", "tree_sitter_pkl"];

    const REPO: &str = "devhusdk/rules_dx";
    const NATIVE_TOOLS: [&str; 2] = ["progenitor", "topiary"];
    const HASKELL_TOOLS: [&str; 4] = ["hpc_lcov", "weeder", "hlint", "ormolu"];
    const RELEASE_TOOLS: [&str; 4] = ["deadnix", "kcov", "nixfmt", "selene"];
    const PYTHON_TOOLS: [&str; 8] = [
        "ansible_lint_tool",
        "cfn_lint",
        "cmakelint",
        "djlint",
        "docstrfmt",
        "mbake",
        "sqlfluff",
        "yamllint",
    ];
    const FINGERPRINT: &str = "f00d";
    const INPUTS: &str = "{\"llvm_runtimes\": \"f00d\"}";
    const PINS: &str = "\"\"\"Pins.\"\"\"\n\nSCHEMA = 1\n\nDX_VERSION = \"1.2.3\"\n\nURL_TEMPLATE = \"https://github.com/devhusdk/rules_dx/releases/download/v{version}/{asset}\"\n\nPINS = {}\n";

    const MODULE: &str = "bazel_dep(name = \"llvm\", version = \"1.0\")\nsingle_version_override(\n    module_name = \"llvm\",\n    patches = [\"//patches/llvm:a.patch\"],\n    version = \"1.0\",\n)\n";

    fn hash(n: usize) -> String {
        format!("{n:x}")
            .repeat(64)
            .get(..64)
            .expect("string slice within bounds")
            .to_owned()
    }

    fn gazelle_hash(n: usize) -> String {
        hash(11usize.saturating_add(n))
    }

    fn launcher_hash(n: usize) -> String {
        hash(
            11usize
                .saturating_add(RELEASE_ASSETS.len())
                .saturating_add(n),
        )
    }

    fn platform_hash(tool_index: usize, n: usize) -> String {
        let rows = RELEASE_ASSETS
            .len()
            .saturating_mul(2usize.saturating_add(tool_index));
        hash(11usize.saturating_add(rows).saturating_add(n))
    }

    fn without_first_line(text: &str) -> String {
        let mut out = String::new();
        for line in text.lines().skip(1) {
            out.push_str(line);
            out.push('\n');
        }
        out
    }

    fn registry() -> Vec<fill_pins::Entry> {
        fill_pins::parse_registry(fill_pins::REGISTRY).unwrap()
    }

    fn assets(tool: &str) -> Vec<String> {
        registry()
            .into_iter()
            .filter(|entry| entry.tool == tool)
            .map(|entry| entry.asset)
            .collect()
    }

    fn manifest() -> String {
        let mut lines = vec![
            format!("{}  dx-capnp-LICENSE\n", hash(9)),
            format!("{}  dx-flatc-LICENSE\n", hash(9)),
            format!("{}  dx-gopackagesdriver-LICENSE\n", hash(9)),
            format!("{}  dx-julia-internal-LICENSE\n", hash(9)),
            format!("{}  dx-ldoc-main-LICENSE\n", hash(9)),
            format!("{}  dx-oapi-codegen-LICENSE\n", hash(9)),
            format!("{}  dx-pcov-LICENSE\n", hash(9)),
            format!("{}  dx-thrift-LICENSE\n", hash(9)),
            format!("{}  dx-tree-sitter-LICENSE\n", hash(9)),
            format!("{}  dx-tree-sitter-pkl-LICENSE\n", hash(9)),
        ];
        for (n, asset) in assets("dx").iter().enumerate() {
            let archive = if asset.contains("windows") {
                lines.push(format!("{}  {asset}-pdb.zip\n", hash(n.saturating_add(6))));
                format!("{asset}.zip")
            } else {
                format!("{asset}.tar.gz")
            };
            lines.push(format!("{}  {archive}\n", hash(n.saturating_add(6))));
            lines.push(format!(
                "{}  {archive}.spdx.json\n",
                hash(n.saturating_add(6))
            ));
            lines.push(format!("{}  {asset}\n", hash(n.saturating_add(1))));
        }
        for (n, asset) in assets("launcher").iter().enumerate() {
            lines.push(format!("{}  {asset}\n", launcher_hash(n)));
        }
        for tool in NATIVE_TOOLS {
            for asset in assets(tool) {
                lines.push(format!("{}  {asset}\n", hash(4)));
            }
        }
        for (tool_index, tool) in PLATFORM_TOOLS.iter().enumerate() {
            for (n, asset) in assets(tool).iter().enumerate() {
                lines.push(format!("{}  {asset}\n", platform_hash(tool_index, n)));
            }
        }
        for tool in LIBRARY_TOOLS {
            for asset in assets(tool) {
                lines.push(format!("{}  {asset}\n", hash(5)));
            }
        }
        for tool in WINDOWS_TOOLS {
            for asset in assets(tool) {
                lines.push(format!("{}  {asset}\n", hash(6)));
            }
        }
        lines.concat()
    }

    fn jar_manifest() -> String {
        registry()
            .into_iter()
            .filter(|entry| entry.key == "any")
            .map(|entry| format!("{}  {}\n", hash(3), entry.asset))
            .collect::<Vec<String>>()
            .concat()
    }

    fn gazelle_manifest() -> String {
        assets("gazelle")
            .iter()
            .enumerate()
            .map(|(n, asset)| format!("{}  {asset}\n", gazelle_hash(n)))
            .collect::<Vec<String>>()
            .concat()
    }

    fn haskell_manifest() -> String {
        HASKELL_TOOLS
            .iter()
            .flat_map(|tool| assets(tool))
            .map(|asset| format!("{}  {asset}\n", hash(4)))
            .chain(["weeder", "hlint"].map(|tool| format!("{}  dx-{tool}-LICENSE\n", hash(5))))
            .chain(
                [
                    "dx-haskell-gmp-LICENSE",
                    "dx-haskell-gmp-source.tar.xz",
                    "dx-haskell-gmp-source.patch",
                    "dx-haskell-gmp-ghc-source.tar.xz",
                ]
                .map(|library| format!("{}  {library}\n", hash(6))),
            )
            .collect::<Vec<String>>()
            .concat()
    }

    fn tool_manifest() -> String {
        let companions = [
            "dx-deadnix-LICENSE",
            "dx-selene-LICENSE",
            "dx-nixfmt-LICENSE",
            "dx-kcov-LICENSE",
            "dx-deadnix-source.crate",
            "dx-kcov-source.tar.gz",
        ];
        let mut lines: Vec<String> = RELEASE_TOOLS
            .iter()
            .flat_map(|tool| assets(tool))
            .map(|asset| format!("{}  {asset}\n", hash(7)))
            .collect();
        for companion in companions {
            lines.push(format!("{}  {companion}\n", hash(9)));
        }
        for asset in PYTHON_TOOLS.iter().flat_map(|tool| assets(tool)) {
            lines.push(format!("{}  {asset}\n", hash(8)));
        }
        let pinned = registry()
            .iter()
            .filter(|entry| {
                RELEASE_TOOLS.contains(&entry.tool.as_str())
                    || PYTHON_TOOLS.contains(&entry.tool.as_str())
            })
            .count();
        assert_eq!(
            lines.len(),
            pinned.saturating_add(companions.len()),
            "every companion and pinned asset has one line"
        );
        lines.concat()
    }

    fn archives() -> Vec<fill_pins::Entry> {
        fill_pins::parse_registry(fill_pins::ARCHIVES).unwrap()
    }

    fn runtimes_manifest() -> String {
        archives()
            .iter()
            .enumerate()
            .map(|(n, entry)| format!("{}  {}\n", hash(n.saturating_add(1)), entry.asset))
            .collect::<Vec<String>>()
            .concat()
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

    fn release_dir(text: &str, bundle: bool) -> TempDir {
        let dir = scratch("fill_pins").unwrap();
        fs::write(dir.path().join(fill_pins::MANIFEST), text).unwrap();
        fs::write(
            dir.path().join(fill_pins::GAZELLE_MANIFEST),
            gazelle_manifest(),
        )
        .unwrap();
        fs::write(dir.path().join(fill_pins::JAR_MANIFEST), jar_manifest()).unwrap();
        fs::write(
            dir.path().join(fill_pins::HASKELL_MANIFEST),
            haskell_manifest(),
        )
        .unwrap();
        fs::write(dir.path().join(fill_pins::TOOL_MANIFEST), tool_manifest()).unwrap();
        fs::write(
            dir.path().join(fill_pins::RUNTIMES_MANIFEST),
            runtimes_manifest(),
        )
        .unwrap();
        if bundle {
            fs::write(dir.path().join(fill_pins::BUNDLE), "{}").unwrap();
        }
        dir
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "fill_pins::fill takes a fallible verifier"
    )]
    const fn ok(_: &Path, _: &Path) -> Result<(), String> {
        Ok(())
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "fill_pins::check takes a fallible fetch"
    )]
    const fn nothing() -> Result<(), String> {
        Ok(())
    }

    fn pinned() -> fill_pins::Pinned {
        let dir = release_dir(&manifest(), true);
        fill_pins::fill("v1.2.3", dir.path(), PINS, INPUTS, REPO, ok).unwrap()
    }

    fn filled() -> String {
        pinned().pins_bzl
    }

    #[test]
    fn the_registry_names_every_dx_release_asset() {
        let mut want: Vec<String> = RELEASE_ASSETS
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        want.sort();
        assert_eq!(assets("dx"), want);
        assert_eq!(assets("gazelle").len(), want.len());
        assert_eq!(assets("launcher").len(), want.len());
        for tool in PLATFORM_TOOLS {
            assert_eq!(assets(tool).len(), want.len());
        }
    }

    #[test]
    fn writes_one_pin_per_tool_and_platform_and_keeps_the_head() {
        let out = filled();
        let head = PINS.strip_suffix("PINS = {}\n").unwrap();
        let mut by_tool = BTreeMap::new();
        let dx_keys: Vec<String> = registry()
            .into_iter()
            .filter(|entry| entry.tool == "dx")
            .map(|entry| entry.key)
            .collect();
        for (n, key) in dx_keys.iter().enumerate() {
            let asset = format!("dx-{}", key.replacen('_', "-", 1));
            let index = assets("dx").iter().position(|name| *name == asset).unwrap();
            assert_eq!(index, n);
            by_tool
                .entry("dx".to_owned())
                .or_insert_with(Vec::new)
                .push((key.clone(), hash(n.saturating_add(1))));
            by_tool
                .entry("gazelle".to_owned())
                .or_insert_with(Vec::new)
                .push((key.clone(), gazelle_hash(n)));
            by_tool
                .entry("launcher".to_owned())
                .or_insert_with(Vec::new)
                .push((key.clone(), launcher_hash(n)));
            for (tool_index, tool) in PLATFORM_TOOLS.iter().enumerate() {
                by_tool
                    .entry((*tool).to_owned())
                    .or_insert_with(Vec::new)
                    .push((key.clone(), platform_hash(tool_index, n)));
            }
        }
        for entry in registry().into_iter().filter(|entry| entry.key == "any") {
            drop(by_tool.insert(entry.tool, vec![("any".to_owned(), hash(3))]));
        }
        for tool in NATIVE_TOOLS {
            let keys: Vec<(String, String)> = registry()
                .into_iter()
                .filter(|entry| entry.tool == tool)
                .map(|entry| (entry.key, hash(4)))
                .collect();
            drop(by_tool.insert(tool.to_owned(), keys));
        }
        for tool in LIBRARY_TOOLS {
            let keys: Vec<(String, String)> = registry()
                .into_iter()
                .filter(|entry| entry.tool == tool)
                .map(|entry| (entry.key, hash(5)))
                .collect();
            drop(by_tool.insert(tool.to_owned(), keys));
        }
        for tool in WINDOWS_TOOLS {
            let keys: Vec<(String, String)> = registry()
                .into_iter()
                .filter(|entry| entry.tool == tool)
                .map(|entry| (entry.key, hash(6)))
                .collect();
            drop(by_tool.insert(tool.to_owned(), keys));
        }
        assert!(by_tool.contains_key("javac_check"));
        for entry in registry()
            .into_iter()
            .filter(|entry| HASKELL_TOOLS.contains(&entry.tool.as_str()))
        {
            by_tool
                .entry(entry.tool)
                .or_insert_with(Vec::new)
                .push((entry.key, hash(4)));
        }
        for entry in registry().into_iter().filter(|entry| {
            RELEASE_TOOLS.contains(&entry.tool.as_str())
                || PYTHON_TOOLS.contains(&entry.tool.as_str())
        }) {
            let n = if PYTHON_TOOLS.contains(&entry.tool.as_str()) {
                8
            } else {
                7
            };
            by_tool
                .entry(entry.tool)
                .or_insert_with(Vec::new)
                .push((entry.key, hash(n)));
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
        assert_eq!(out, format!("{head}{pins}"));
    }

    #[test]
    fn filling_twice_changes_nothing() {
        let once = filled();
        let twice = fill_pins::fill_from_manifests(
            "v1.2.3",
            &manifests(&manifest(), &gazelle_manifest()),
            &once,
            INPUTS,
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
                INPUTS,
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
        let error = fill_pins::fill("v1.2.3", dir.path(), PINS, INPUTS, REPO, ok).unwrap_err();
        assert!(error.contains(fill_pins::GAZELLE_MANIFEST), "{error}");
        let no_bundle = release_dir(&manifest(), false);
        let bundle_error =
            fill_pins::fill("v1.2.3", no_bundle.path(), PINS, INPUTS, REPO, ok).unwrap_err();
        assert!(bundle_error.contains(fill_pins::BUNDLE), "{bundle_error}");
    }

    #[test]
    fn refuses_when_verification_fails() {
        let dir = release_dir(&manifest(), true);
        let error = fill_pins::fill("v1.2.3", dir.path(), PINS, INPUTS, REPO, |_, _| {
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
            INPUTS,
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
            INPUTS,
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
        let dx = format!("{}{}  dx-kcov-source.tar.gz\n", manifest(), hash(3));
        let out = fill_pins::fill_from_manifests(
            "v1.2.3",
            &manifests(&dx, &gazelle_manifest()),
            PINS,
            INPUTS,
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
                INPUTS,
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
        let gazelle = without_first_line(&gazelle_manifest());
        let error = fill_pins::fill_from_manifests(
            "v1.2.3",
            &manifests(&manifest(), &gazelle),
            PINS,
            INPUTS,
            REPO,
        )
        .unwrap_err();
        assert!(error.contains("has no line in the manifests"), "{error}");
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
            INPUTS,
            REPO,
        )
        .unwrap_err();
        assert!(error.contains("is listed twice"), "{error}");
    }

    #[test]
    fn refuses_malformed_lines_and_hashes() {
        for dx in [
            format!("{}garbage\n", manifest()),
            manifest().replace(&hash(1), &"z".repeat(64)),
        ] {
            assert!(
                fill_pins::fill_from_manifests(
                    "v1.2.3",
                    &manifests(&dx, &gazelle_manifest()),
                    PINS,
                    INPUTS,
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
        let error = fill_pins::fill_from_manifests("v1.2.4", &all, PINS, INPUTS, REPO).unwrap_err();
        assert_eq!(error, "tag v1.2.4 differs from DX_VERSION 1.2.3");
        let old = PINS.replace("SCHEMA = 1\n", "");
        let schema_error =
            fill_pins::fill_from_manifests("v1.2.3", &all, &old, INPUTS, REPO).unwrap_err();
        assert_eq!(schema_error, "pins.bzl is not SCHEMA = 1");
    }

    #[test]
    fn manifest_mode_points_the_url_at_the_repo() {
        let all = manifests(&manifest(), &gazelle_manifest());
        let out =
            fill_pins::fill_from_manifests("v1.2.3", &all, PINS, INPUTS, "someone/fork").unwrap();
        assert!(out.pins_bzl.contains(
        "URL_TEMPLATE = \"https://github.com/someone/fork/releases/download/v{version}/{asset}\""
    ));
        let slash_error =
            fill_pins::fill_from_manifests("v1.2.3", &all, PINS, INPUTS, "no-slash").unwrap_err();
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
            "v1.2.3",
            dir.path(),
            &empty(),
            INPUTS,
            REPO,
            false,
            fetch,
            verify,
        )
        .unwrap();
    }

    #[test]
    fn check_filled_fails_on_empty_pins() {
        let dir = release_dir("", false);
        let error = fill_pins::check(
            "v1.2.3",
            dir.path(),
            &empty(),
            INPUTS,
            REPO,
            true,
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
            "v1.2.3",
            dir.path(),
            &pinned(),
            INPUTS,
            REPO,
            true,
            nothing,
            ok,
        )
        .unwrap();
    }

    #[test]
    fn check_fails_on_a_differing_pin_or_runtimes_index() {
        let dir = release_dir(&manifest(), true);
        let mut pins = pinned();
        pins.pins_bzl = pins.pins_bzl.replace(&hash(11), &hash(9));
        let error = fill_pins::check(
            "v1.2.3",
            dir.path(),
            &pins,
            INPUTS,
            REPO,
            false,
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
            "v1.2.3",
            dir.path(),
            &runtime_pins,
            INPUTS,
            REPO,
            false,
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
            "v1.2.3",
            dir.path(),
            &pinned(),
            INPUTS,
            REPO,
            false,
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
            "v1.2.3",
            dir.path(),
            &pinned(),
            INPUTS,
            "someone/fork",
            false,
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
            assert_eq!(archive["sha256"], hash(n.saturating_add(1)));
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
                fill_pins::fill_from_manifests("v1.2.3", &all, PINS, INPUTS, REPO).unwrap_err();
            assert!(error.contains(want), "{error}");
        }
    }

    #[test]
    fn refuses_inputs_without_the_archive_fingerprint() {
        let all = manifests(&manifest(), &gazelle_manifest());
        let error = fill_pins::fill_from_manifests("v1.2.3", &all, PINS, "{}", REPO).unwrap_err();
        assert!(
            error.contains("run dx run //cli/prebuilt:update_inputs"),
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
        assert_eq!(fill_pins::render_json(&fresh).unwrap(), runtimes);
        let stale = fill_pins::fresh_index(&runtimes, "beef", &platforms, true).unwrap();
        assert_eq!(fill_pins::render_json(&stale).unwrap(), "{}\n");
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
            &fill_pins::render_json(&fresh).unwrap(),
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
        fill_pins::same_inputs("v1.2.3", INPUTS, main).unwrap();
        let error =
            fill_pins::same_inputs("v1.2.3", r#"{"llvm_runtimes": "beef"}"#, main).unwrap_err();
        assert_eq!(
            error,
            "v1.2.3 built llvm_runtimes from other inputs than cli/prebuilt/inputs.json, so its prebuilts do not apply; release from a commit with these inputs"
        );
        assert!(fill_pins::same_inputs("v1.2.3", "{}", main).is_err());
    }
}
