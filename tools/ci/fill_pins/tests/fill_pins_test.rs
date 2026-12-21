extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet};
    use core::cell::RefCell;
    use core::fmt::Write as _;
    use dx_test_scratch::tempdir;
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::path::Path;
    use std::process::{Command, Output};

    const REPO: &str = "devhusdk/rules_dx";
    const PINS: &str = "\"\"\"Pins.\"\"\"\n\nSCHEMA = 1\n\nDX_VERSION = \"1.2.3\"\n\nURL_TEMPLATE = \"https://github.com/devhusdk/rules_dx/releases/download/v{version}/{asset}\"\n\nPINS = {}\n";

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
        fill_pins::fill("v1.2.3", dir.path(), PINS, REPO, ok).unwrap()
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
        let indexed = archives();
        let platforms: BTreeSet<&str> = indexed.iter().map(|entry| entry.key.as_str()).collect();
        assert_eq!(
            platforms.len(),
            indexed.len(),
            "two archives name one platform of the index"
        );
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
            fill_pins::fill("v1.2.3", dir.path(), PINS, REPO, |manifest, bundle| {
                assert!(bundle.ends_with(fill_pins::BUNDLE));
                seen.borrow_mut()
                    .push(manifest.file_name().unwrap().to_string_lossy().into_owned());
                Ok(())
            })
            .unwrap(),
        );
        assert_eq!(seen.into_inner(), fill_pins::MANIFESTS);
    }

    #[test]
    fn refuses_a_missing_manifest_or_bundle() {
        let dir = release_dir(&manifest(), true);
        fs::remove_file(dir.path().join(fill_pins::GAZELLE_MANIFEST)).unwrap();
        let error = fill_pins::fill("v1.2.3", dir.path(), PINS, REPO, ok).unwrap_err();
        let no_bundle = release_dir(&manifest(), false);
        let bundle_error = fill_pins::fill("v1.2.3", no_bundle.path(), PINS, REPO, ok).unwrap_err();
        assert_eq!(
            [error, bundle_error],
            [
                format!(
                    "{} is missing",
                    dir.path().join(fill_pins::GAZELLE_MANIFEST).display()
                ),
                format!(
                    "{} is missing",
                    no_bundle.path().join(fill_pins::BUNDLE).display()
                ),
            ],
        );
    }

    #[test]
    fn refuses_when_verification_fails() {
        let dir = release_dir(&manifest(), true);
        let error = fill_pins::fill("v1.2.3", dir.path(), PINS, REPO, |_, _| {
            Err("not attested".to_owned())
        })
        .unwrap_err();
        assert_eq!(error, "not attested");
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
            REPO,
        )
        .unwrap();
        assert_eq!(out.pins_bzl, filled());
    }

    #[test]
    fn refuses_a_source_of_an_unknown_tool() {
        let assets = [
            "dx-nope-linux-x86_64",
            "dx-weed-LICENSE",
            "dx-nope-source.crate",
            "dx-python-LICENSE",
            "dx-haskell-zlib-LICENSE",
            "dx-haskell-gmp-source.tar.gz",
            "dx-haskell-gmp-ghc-source.tar.gz",
        ];
        let errors: Vec<String> = assets
            .iter()
            .map(|asset| {
                let dx = format!("{}{}  {asset}\n", manifest(), hash(3));
                fill_pins::fill_from_manifests(
                    "v1.2.3",
                    &manifests(&dx, &gazelle_manifest()),
                    PINS,
                    REPO,
                )
                .unwrap_err()
            })
            .collect();
        let expected: Vec<String> = assets
            .iter()
            .map(|asset| format!("dx-sha256sums.txt: {asset:?} is not in cli/prebuilt/tools.bzl"))
            .collect();
        assert_eq!(errors, expected);
    }

    #[test]
    fn refuses_a_registry_entry_with_no_line() {
        let first = registry().swap_remove(0);
        let removed = line(&pin(0), &first.asset);
        let all: Vec<(String, String)> = manifests(&manifest(), &gazelle_manifest())
            .into_iter()
            .map(|(name, text)| (name, text.replace(&removed, "")))
            .collect();
        let error = fill_pins::fill_from_manifests("v1.2.3", &all, PINS, REPO).unwrap_err();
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
        let error =
            fill_pins::fill_from_manifests("v1.2.3", &manifests(&manifest(), &gazelle), PINS, REPO)
                .unwrap_err();
        assert_eq!(
            error,
            "dx-gazelle-sha256sums.txt: dx-yamllint-windows-x86_64.tar.gz is listed twice"
        );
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
        let error = fill_pins::fill_from_manifests("v1.2.4", &all, PINS, REPO).unwrap_err();
        assert_eq!(error, "tag v1.2.4 differs from DX_VERSION 1.2.3");
        let old = PINS.replace("SCHEMA = 1\n", "");
        let schema_error = fill_pins::fill_from_manifests("v1.2.3", &all, &old, REPO).unwrap_err();
        assert_eq!(schema_error, "pins.bzl is not SCHEMA = 1");
        for broken in [
            PINS.replace("URL_TEMPLATE = \"", "URL_TEMPLATE = "),
            PINS.replace("URL_TEMPLATE", "TEMPLATE"),
        ] {
            let url_error =
                fill_pins::fill_from_manifests("v1.2.3", &all, &broken, REPO).unwrap_err();
            assert_eq!(url_error, "pins.bzl has no URL_TEMPLATE");
        }
    }

    #[test]
    fn a_registry_line_names_a_tool_a_platform_and_an_asset() {
        let error = fill_pins::parse_registry("dx linux_x86_64\n").unwrap_err();
        assert_eq!(error, "registry: bad line \"dx linux_x86_64\"");
    }

    fn run_bin(dir: &Path, gh_exit: i32, args: &[&str]) -> (Output, String) {
        let bin = tempdir("fill_pins_gh");
        let gh = dx_testing::sidecar_named(bin.path(), "gh", "", "gh refused\n", gh_exit);
        let output = Command::new(dx_testing::env_file("DX_FILL_PINS_BIN"))
            .args(args)
            .current_dir(dir)
            .env("PATH", dx_testing::path_prepended([bin.path()]))
            .run_output()
            .expect("run fill_pins_bin");
        let asked = fs::read_to_string(gh.with_extension("args")).unwrap_or_default();
        (output, asked)
    }

    fn write_pins(dir: &Path, pins: &fill_pins::Pinned) {
        fs::write(dir.join("pins.bzl"), &pins.pins_bzl).unwrap();
        fs::write(dir.join("runtimes.json"), &pins.runtimes).unwrap();
    }

    fn read_pins(dir: &Path) -> fill_pins::Pinned {
        fill_pins::Pinned {
            pins_bzl: dx_testing::read(&dir.join("pins.bzl")),
            runtimes: dx_testing::read(&dir.join("runtimes.json")),
        }
    }

    const PIN_FILES: [&str; 5] = [
        "v1.2.3",
        "--pins",
        "pins.bzl",
        "--runtimes",
        "runtimes.json",
    ];

    #[test]
    fn the_binary_refuses_a_bad_command_line() {
        let dir = tempdir("fill_pins_usage");
        for (args, says) in [
            (
                &[][..],
                "usage: fill_pins_bin <tag> [--check [--filled]] [--dir DIR] [--pins PATH] [--runtimes PATH] [--repo OWNER/NAME] [--manifest FILE]...",
            ),
            (&["v1.2.3", "--repo"], "--repo needs a value"),
            (&["v1.2.3", "--bogus", "x"], "unknown flag --bogus"),
            (&["v1.2.3", "--filled"], "--filled only works with --check"),
            (
                &["v1.2.3", "--check", "--manifest", "m"],
                "--manifest cannot be combined with --check or --dir",
            ),
        ] {
            let (output, _) = run_bin(dir.path(), 0, args);
            dx_testing::assert_exit_code(&output, 1);
            assert_eq!(
                String::from_utf8_lossy(&output.stderr),
                format!("dx-ci: {says}\n")
            );
        }
    }

    #[test]
    fn the_binary_works_in_the_directory_bazel_run_started_in() {
        let dir = tempdir("fill_pins_cwd");
        write_pins(dir.path(), &empty());
        let absent = dir.path().join("absent");
        for (cwd, code, says) in [
            (
                dir.path().to_path_buf(),
                0,
                "dx-ci: pins.bzl and runtimes.json match v1.2.3\n".to_owned(),
            ),
            (
                absent.clone(),
                1,
                format!(
                    "dx-ci: cannot enter {}: {}\n",
                    absent.display(),
                    fs::metadata(&absent).unwrap_err()
                ),
            ),
        ] {
            let output = Command::new(dx_testing::env_file("DX_FILL_PINS_BIN"))
                .args(PIN_FILES)
                .arg("--check")
                .env("BUILD_WORKING_DIRECTORY", cwd)
                .run_output()
                .expect("run fill_pins_bin");
            dx_testing::assert_exit_code(&output, code);
            let said = [output.stdout, output.stderr].concat();
            assert_eq!(String::from_utf8_lossy(&said), says);
        }
    }

    #[test]
    fn the_binary_fills_both_files_from_named_manifests_without_gh() {
        let dir = release_dir(&manifest(), false);
        write_pins(dir.path(), &empty());
        let mut args = PIN_FILES.to_vec();
        for name in fill_pins::MANIFESTS {
            args.extend(["--manifest", name]);
        }
        let (output, asked) = run_bin(dir.path(), 1, &args);
        dx_testing::assert_success(&output);
        assert_eq!(read_pins(dir.path()), pinned());
        assert_eq!(asked, "");
    }

    #[test]
    fn the_binary_fills_and_checks_only_attested_manifests() {
        let dir = release_dir(&manifest(), true);
        let mut fill = PIN_FILES.to_vec();
        fill.extend(["--repo", REPO, "--dir", "."]);
        write_pins(dir.path(), &empty());
        let (refused, _) = run_bin(dir.path(), 1, &fill);
        dx_testing::assert_exit_code(&refused, 1);
        assert_eq!(
            String::from_utf8_lossy(&refused.stderr),
            format!(
                "dx-ci: gh attestation verify ./dx-sha256sums.txt --bundle ./dx-sha256sums.txt.sigstore.json --repo {REPO} --cert-identity https://github.com/devhusdk/rules_dx/.github/workflows/release.yml@refs/tags/v1.2.3 --cert-oidc-issuer https://token.actions.githubusercontent.com --source-ref refs/tags/v1.2.3 --deny-self-hosted-runners failed: gh refused\n"
            )
        );
        assert_eq!(read_pins(dir.path()), empty());
        let (filled, asked) = run_bin(dir.path(), 0, &fill);
        dx_testing::assert_success(&filled);
        assert_eq!(read_pins(dir.path()), pinned());
        assert!(asked.starts_with("attestation\nverify\n"), "{asked}");
        assert!(
            asked.contains("--cert-identity\nhttps://github.com/devhusdk/rules_dx/.github/workflows/release.yml@refs/tags/v1.2.3\n"),
            "{asked}"
        );
        fill.extend(["--check", "--filled"]);
        let (checked, _) = run_bin(dir.path(), 0, &fill);
        dx_testing::assert_success(&checked);
        assert_eq!(
            String::from_utf8_lossy(&checked.stdout),
            "dx-ci: pins.bzl and runtimes.json match v1.2.3\n"
        );
    }

    #[test]
    fn the_binary_downloads_the_release_and_refuses_an_incomplete_one() {
        let dir = tempdir("fill_pins_download");
        write_pins(dir.path(), &pinned());
        let mut args = PIN_FILES.to_vec();
        args.push("--check");
        let (output, asked) = run_bin(dir.path(), 0, &args);
        dx_testing::assert_exit_code(&output, 1);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            stderr
                .strip_prefix("dx-ci: ")
                .and_then(|rest| rest.rsplit_once(['/', '\\']))
                .map(|(_, file)| file),
            Some("dx-sha256sums.txt is missing\n"),
            "{stderr}"
        );
        let words: Vec<&str> = asked.lines().collect();
        assert_eq!(
            words.get(..5),
            Some(&["release", "download", "v1.2.3", "--repo", REPO][..])
        );
        let patterns: Vec<&str> = words
            .iter()
            .zip(words.iter().skip(1))
            .filter(|&(flag, _)| *flag == "--pattern")
            .map(|(_, pattern)| *pattern)
            .collect();
        let mut wanted = fill_pins::MANIFESTS.to_vec();
        wanted.push(fill_pins::BUNDLE);
        assert_eq!(patterns, wanted);
    }

    #[test]
    fn manifest_mode_points_the_url_at_the_repo() {
        let all = manifests(&manifest(), &gazelle_manifest());
        let out = fill_pins::fill_from_manifests("v1.2.3", &all, PINS, "someone/fork").unwrap();
        assert!(out.pins_bzl.contains(
        "URL_TEMPLATE = \"https://github.com/someone/fork/releases/download/v{version}/{asset}\""
    ));
        let slash_error =
            fill_pins::fill_from_manifests("v1.2.3", &all, PINS, "no-slash").unwrap_err();
        assert_eq!(slash_error, "repo \"no-slash\" must be OWNER/NAME");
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
                repo: REPO,
                filled: false,
            },
            nothing,
            ok,
        )
        .unwrap_err();
        let mut runtime_pins = pinned();
        runtime_pins.runtimes = "{}\n".to_owned();
        let runtimes_error = fill_pins::check(
            fill_pins::Check {
                tag: "v1.2.3",
                dir: dir.path(),
                current: &runtime_pins,
                repo: REPO,
                filled: false,
            },
            nothing,
            ok,
        )
        .unwrap_err();
        assert_eq!(
            [error, runtimes_error],
            [
                format!(
                    "pins.bzl differs from the attested {} of v1.2.3",
                    fill_pins::MANIFESTS.join(" and ")
                ),
                format!(
                    "runtimes_prebuilt.json differs from the attested {} of v1.2.3",
                    fill_pins::RUNTIMES_MANIFEST
                ),
            ],
        );
    }

    #[test]
    fn check_names_runtimes_pinned_for_other_llvm_patches() {
        let dir = release_dir(&manifest(), true);
        let mut pins = pinned();
        let key = format!("\"{}\"", fill_pins::RUNTIMES_KEY);
        pins.runtimes = pins.runtimes.replace(&key, "\"other\"");
        assert_ne!(pins.runtimes, pinned().runtimes);
        let error = fill_pins::check(
            fill_pins::Check {
                tag: "v1.2.3",
                dir: dir.path(),
                current: &pins,
                repo: REPO,
                filled: true,
            },
            nothing,
            ok,
        )
        .unwrap_err();
        assert_eq!(
            error,
            "runtimes_prebuilt.json of v1.2.3 pins runtimes built with other llvm patches than this commit applies; release again to pin runtimes for them"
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
                repo: "someone/fork",
                filled: false,
            },
            nothing,
            ok,
        )
        .unwrap_err();
        assert_eq!(
            error,
            format!(
                "pins.bzl differs from the attested {} of v1.2.3",
                fill_pins::MANIFESTS.join(" and ")
            )
        );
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
            assert_eq!(archive["key"], fill_pins::RUNTIMES_KEY);
            assert_eq!(archive["sha256"], pin(n));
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
        let errors: Vec<String> = [unknown, missing]
            .iter()
            .map(|runtimes| {
                let all = manifests_with(&manifest(), &gazelle_manifest(), runtimes);
                fill_pins::fill_from_manifests("v1.2.3", &all, PINS, REPO).unwrap_err()
            })
            .collect();
        assert_eq!(
            errors,
            [
                "dx-runtimes-sha256sums.txt: \"dx-llvm-runtimes-linux_riscv64_musl.tar.zst\" is not in cli/prebuilt/tools.bzl",
                "dx-llvm-runtimes-linux_aarch64_gnu.2.28.tar.zst has no line in the manifests",
            ]
        );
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
        let mut layout: Vec<String> = dx_testing::env_text("DX_RUNTIMES_LAYOUT")
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        layout.sort_unstable();
        assert_eq!(layout, registered);
    }

    #[test]
    fn the_index_test_checks_each_archive_on_the_ci_host_that_builds_it_in_the_release() {
        let release: yaml_serde::Value = yaml_serde::from_str(&dx_testing::read_runfiles(
            ".github/workflows/release-tools.yml",
        ))
        .unwrap();
        let ci: yaml_serde::Value =
            yaml_serde::from_str(&dx_testing::read_runfiles(".github/workflows/ci.yml")).unwrap();
        let runs_on = ci["jobs"]["check"]["runs-on"].as_str().unwrap();
        let (_, runners) = runs_on.split_once("fromJSON('").unwrap();
        let (runners, _) = runners.split_once("')").unwrap();
        let ci_runners: BTreeMap<String, String> = serde_json::from_str(runners).unwrap();
        let checked_on: BTreeMap<String, String> = dx_testing::env_text("DX_RUNTIMES_BUILT_ON")
            .split_whitespace()
            .flat_map(|group| {
                let (host, platforms) = group.split_once('=').unwrap();
                platforms
                    .split(',')
                    .map(move |platform| (platform.to_owned(), host.to_owned()))
            })
            .collect();
        let built_on: BTreeMap<String, String> =
            release["jobs"]["llvm-runtimes"]["strategy"]["matrix"]["include"]
                .as_sequence()
                .unwrap()
                .iter()
                .flat_map(|row| {
                    let runner = row["runner"].as_str().unwrap();
                    let hosts: Vec<&String> = ci_runners
                        .iter()
                        .filter(|(_, ci_runner)| ci_runner.as_str() == runner)
                        .map(|(host, _)| host)
                        .collect();
                    let [host] = hosts.as_slice() else {
                        panic!(
                            "the release builds runtimes on {runner}, which CI runs as {hosts:?}"
                        );
                    };
                    let host = (*host).clone();
                    row["platforms"]
                        .as_str()
                        .unwrap()
                        .split_whitespace()
                        .map(move |platform| (platform.to_owned(), host.clone()))
                })
                .collect();
        assert_ne!(
            built_on.len(),
            0usize,
            "the release builds no runtimes archive"
        );
        assert_eq!(checked_on, built_on);
    }

    #[test]
    fn the_index_holds_while_each_pinned_archive_is_what_this_commit_builds() {
        let runtimes = pinned().runtimes;
        let built: BTreeMap<String, String> = archives()
            .into_iter()
            .enumerate()
            .map(|(n, entry)| (entry.key, pin(n)))
            .collect();
        let key = fill_pins::RUNTIMES_KEY;
        fill_pins::check_index(&runtimes, key, &built).unwrap();
        fill_pins::check_index("{}", key, &built).unwrap();
        let mut partial = built.clone();
        let (first, _) = partial.pop_first().unwrap();
        fill_pins::check_index(&runtimes, key, &partial).unwrap();
        let mut changed = built.clone();
        let _previous = changed.insert(first.clone(), hash(0));
        let error = fill_pins::check_index(&runtimes, key, &changed).unwrap_err();
        assert!(
            error.ends_with(&format!("{first} pins {} and builds {}", pin(0), hash(0))),
            "{error}"
        );
        fill_pins::check_index(&runtimes, &format!("{key}-other"), &changed).unwrap();
        assert!(fill_pins::check_index("[]", key, &built).is_err());
    }
}
