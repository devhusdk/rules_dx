extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet};
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};

    use dx_archive::{Format, Limits};
    use dx_http::{Client, Settings};
    use serde_json::{self, Value, json};

    const MEMBER_ROOT: &str = "path+file:///rules_dx";

    const ADVISORIES_SWITCH: &str = "DX_CARGO_DENY_ADVISORIES";

    const ADVISORY_DB: &str = "https://github.com/RustSec/advisory-db";

    type Licenses = BTreeMap<(String, String), Value>;

    struct Package {
        dependencies: Vec<String>,
        name: String,
        source: Option<String>,
        version: String,
    }

    fn text(value: &Value, key: &str) -> String {
        value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("{key} is a string in {value}"))
            .to_owned()
    }

    fn packages(lock: &str) -> Vec<Package> {
        let value: Value = toml::from_str(lock).expect("Cargo.lock parses");
        value["package"]
            .as_array()
            .expect("Cargo.lock has packages")
            .iter()
            .map(|package| Package {
                dependencies: package
                    .get("dependencies")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|dep| dep.as_str().expect("dependency is a string").to_owned())
                    .collect(),
                name: text(package, "name"),
                source: package
                    .get("source")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                version: text(package, "version"),
            })
            .collect()
    }

    fn package_id(package: &Package) -> String {
        let Package {
            name,
            source,
            version,
            ..
        } = package;
        source.as_ref().map_or_else(
            || format!("{MEMBER_ROOT}/{name}#{name}@{version}"),
            |origin| format!("{origin}#{name}@{version}"),
        )
    }

    fn resolve<'lock>(packages: &'lock [Package], entry: &str) -> &'lock Package {
        let mut parts = entry.splitn(3, ' ');
        let name = parts.next().unwrap_or_default();
        let version = parts.next();
        let source = parts
            .next()
            .map(|origin| origin.trim_start_matches('(').trim_end_matches(')'));
        packages
            .iter()
            .find(|package| {
                package.name == name
                    && version.is_none_or(|want| package.version == want)
                    && source.is_none_or(|want| package.source.as_deref() == Some(want))
            })
            .unwrap_or_else(|| panic!("Cargo.lock dependency {entry} names no package"))
    }

    fn env_license(env: &str) -> Value {
        env.lines()
            .find_map(|line| line.strip_prefix("CARGO_PKG_LICENSE="))
            .map(str::trim)
            .filter(|license| !license.is_empty())
            .map_or(Value::Null, |license| Value::String(license.to_owned()))
    }

    fn crate_licenses() -> Licenses {
        let path = dx_testing::env_file("DX_CRATE_ENVS");
        let entries: Value = serde_json::from_str(&fs::read_to_string(&path).expect("crates"))
            .expect("crates parse");
        entries
            .as_array()
            .expect("crates is an array")
            .iter()
            .map(|entry| {
                let env = dx_testing::rlocation(&text(entry, "env"))
                    .unwrap_or_else(|error| panic!("crate env file: {error}"));
                let env = fs::read_to_string(&env)
                    .unwrap_or_else(|error| panic!("read {}: {error}", env.display()));
                (
                    (text(entry, "name"), text(entry, "version")),
                    env_license(&env),
                )
            })
            .collect()
    }

    fn license(licenses: &Licenses, package: &Package) -> Value {
        if package.source.is_none() {
            return Value::Null;
        }
        licenses
            .get(&(package.name.clone(), package.version.clone()))
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "{} {} has no entry in the crate licenses",
                    package.name, package.version
                )
            })
    }

    fn metadata(packages: &[Package], licenses: &Licenses, root: &Path) -> Value {
        let mut listed = Vec::new();
        let mut nodes = Vec::new();
        for package in packages {
            let deps: Vec<&Package> = package
                .dependencies
                .iter()
                .map(|entry| resolve(packages, entry))
                .collect();
            let package_dir = if package.source.is_none() {
                root.join("members").join(&package.name)
            } else {
                root.join("registry")
                    .join(format!("{}-{}", package.name, package.version))
            };
            let publish = if package.source.is_none() {
                json!([])
            } else {
                Value::Null
            };
            listed.push(json!({
                "name": package.name,
                "version": package.version,
                "id": package_id(package),
                "source": package.source,
                "license": license(licenses, package),
                "license_file": null,
                "dependencies": deps.iter().map(|dep| json!({
                    "name": dep.name,
                    "source": dep.source,
                    "req": format!("={}", dep.version),
                    "kind": null,
                    "optional": false,
                    "uses_default_features": true,
                    "features": [],
                    "target": null,
                    "rename": null,
                    "registry": null,
                })).collect::<Vec<_>>(),
                "targets": [{
                    "name": package.name.replace('-', "_"),
                    "kind": ["lib"],
                    "crate_types": ["lib"],
                    "src_path": package_dir.join("lib.rs"),
                    "edition": "2021",
                }],
                "features": {},
                "manifest_path": package_dir.join("Cargo.toml"),
                "edition": "2021",
                "publish": publish,
            }));
            nodes.push(json!({
                "id": package_id(package),
                "deps": deps.iter().map(|dep| json!({
                    "name": dep.name.replace('-', "_"),
                    "pkg": package_id(dep),
                    "dep_kinds": [{"kind": null, "target": null}],
                })).collect::<Vec<_>>(),
                "dependencies": deps.iter().map(|dep| package_id(dep)).collect::<Vec<_>>(),
                "features": [],
            }));
        }
        let workspace: Vec<String> = packages
            .iter()
            .filter(|package| package.source.is_none())
            .map(package_id)
            .collect();
        json!({
            "packages": listed,
            "workspace_members": workspace,
            "workspace_default_members": workspace,
            "resolve": {"nodes": nodes, "root": null},
            "workspace_root": root,
            "target_directory": root.join("target"),
            "version": 1i32,
            "metadata": null,
        })
    }

    fn unused_ignore(record: &Value) -> Option<String> {
        let fields = &record["fields"];
        if record["type"] != "diagnostic" {
            return None;
        }
        let entry = match fields["code"].as_str()? {
            "advisory-not-detected" => "advisory",
            "license-not-encountered" => "license",
            "license-exception-not-encountered" => "license exception",
            "unmatched-skip" | "unnecessary-skip" => "skip",
            _ => return None,
        };
        let span = fields["labels"][0]["span"].as_str()?;
        Some(format!("{entry} {span}"))
    }

    fn finding(record: &Value) -> Option<String> {
        let fields = &record["fields"];
        let severity = fields["severity"].as_str().unwrap_or_default();
        if record["type"] != "diagnostic" || !matches!(severity, "error" | "warning") {
            return None;
        }
        let crates: Vec<String> = fields["graphs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|graph| graph.get("Krate"))
            .map(|krate| format!("{}@{}", text(krate, "name"), text(krate, "version")))
            .collect();
        let code = fields["code"].as_str().unwrap_or_default();
        let advice = if code == "duplicate" {
            "; update the parent or add a skip in tools/ci/deny.toml"
        } else {
            ""
        };
        Some(format!(
            "{severity}[{code}]: {} {crates:?}{advice}",
            fields["message"].as_str().unwrap_or_default()
        ))
    }

    struct Report {
        findings: Vec<String>,
        finished: bool,
        unused: BTreeSet<String>,
    }

    fn report(stderr: &str) -> Report {
        let mut found = Vec::new();
        let mut finished = false;
        let mut unused = BTreeSet::new();
        for line in stderr.lines().filter(|line| !line.trim().is_empty()) {
            match serde_json::from_str::<Value>(line) {
                Ok(record) => {
                    finished |= record["type"] == "summary";
                    match unused_ignore(&record) {
                        Some(id) => {
                            let _inserted = unused.insert(id);
                        }
                        None => found.extend(finding(&record)),
                    }
                }
                Err(_) => found.push(line.to_owned()),
            }
        }
        Report {
            findings: found,
            finished,
            unused,
        }
    }

    struct Outcome {
        passed: bool,
        findings: Vec<String>,
        unused: BTreeSet<String>,
    }

    fn advisories_requested() -> bool {
        env::var_os(ADVISORIES_SWITCH).is_some_and(|value| !value.is_empty())
    }

    fn download_advisories(sandbox: &Path) -> PathBuf {
        let archive = Client::new(Settings {
            attempts: 1,
            ..Settings::default()
        })
        .expect("HTTP client")
        .bytes(&format!("{ADVISORY_DB}/archive/HEAD.tar.gz"), &[], 64 << 20)
        .unwrap_or_else(|error| panic!("download the advisory database: {error}"));
        let unpacked = sandbox.join("advisory-db");
        let limits = Limits {
            max_entries: 1 << 16,
            ..Limits::default()
        };
        let _members = dx_archive::extract_bytes(&archive, Format::TarGz, &unpacked, limits)
            .expect("advisory database unpacks");
        let repository = fs::read_dir(&unpacked)
            .expect("advisory database")
            .next()
            .expect("advisory database has a top directory")
            .expect("top directory")
            .path();
        dx_test_git::init_main(&repository, sandbox);
        dx_test_git::commit_all(&repository, sandbox, "advisories");
        repository
    }

    fn serve_advisories_from(repository: &Path, sandbox: &Path) {
        fs::create_dir_all(sandbox.join(".home")).expect("git home");
        let base = format!("url.{}.insteadOf", dx_testing::path_text(repository));
        let _output = dx_test_git::git_ok(
            sandbox,
            sandbox,
            &["config", "--global", &base, ADVISORY_DB],
        );
    }

    fn deny(packages: &[Package], licenses: &Licenses, advisories: Option<&Path>) -> Outcome {
        let scratch = dx_test_scratch::tempdir("cargo-deny");
        let root = scratch.path();
        let home = root.join("cargo-home");
        let temp = root.join("tmp");
        fs::create_dir_all(&home).expect("cargo home");
        fs::create_dir_all(&temp).expect("temp");
        let manifest = root.join("Cargo.toml");
        fs::write(&manifest, "[workspace]\n").expect("workspace manifest");
        for package in packages.iter().filter(|package| package.source.is_none()) {
            let member = root.join("members").join(&package.name);
            fs::create_dir_all(&member).expect("member directory");
            fs::write(member.join("Cargo.toml"), "[package]\n").expect("member manifest");
        }
        let metadata_path = root.join("metadata.json");
        dx_testing::write_json(&metadata_path, &metadata(packages, licenses, root))
            .expect("metadata");
        let config = dx_testing::env_file("DX_DENY_TOML");
        let mut args = vec![
            "--manifest-path".to_owned(),
            dx_testing::path_text(&manifest),
            "--metadata-path".to_owned(),
            dx_testing::path_text(&metadata_path),
            "--config".to_owned(),
            dx_testing::path_text(&config),
            "--format".to_owned(),
            "json".to_owned(),
            "--color".to_owned(),
            "never".to_owned(),
        ];
        match advisories {
            Some(repository) => serve_advisories_from(repository, root),
            None => args.push("--offline".to_owned()),
        }
        args.extend(["check", "--deny", "warnings"].map(str::to_owned));
        let checks: &[&str] = if advisories.is_some() {
            &["advisories"]
        } else {
            &["licenses", "bans", "sources"]
        };
        args.extend(checks.iter().map(|check| (*check).to_owned()));
        let home_text = dx_testing::path_text(&home);
        let temp_text = dx_testing::path_text(&temp);
        let absent_cargo = dx_testing::path_text(&root.join("cargo-absent"));
        let mut command = dx_testing::command_for(
            &dx_testing::env_file("DX_CARGO_DENY"),
            &[
                ("CARGO", absent_cargo.as_str()),
                ("CARGO_HOME", home_text.as_str()),
                ("TMPDIR", temp_text.as_str()),
                ("TMP", temp_text.as_str()),
                ("TEMP", temp_text.as_str()),
            ],
        )
        .expect("cargo-deny command");
        let _command = dx_test_git::isolate_git(&mut command, root)
            .env("PATH", dx_test_git::path_with_git([]))
            .args(&args);
        let run = dx_testing::run_command(&mut command).expect("cargo-deny runs");
        let Report {
            mut findings,
            finished,
            unused,
        } = report(&run.stderr);
        let explained = finished && !(findings.is_empty() && unused.is_empty());
        if !run.status.success() && !explained {
            findings.push(format!("cargo-deny {}:\n{}", run.status, run.combined()));
        }
        Outcome {
            passed: run.status.success() || (findings.is_empty() && !unused.is_empty()),
            findings,
            unused,
        }
    }

    fn locks() -> BTreeMap<String, String> {
        let e2e: BTreeMap<String, String> =
            serde_json::from_str(&dx_testing::read(&dx_testing::env_file("DX_E2E_JSON")))
                .expect("e2e.json parses");
        let mut locks: BTreeMap<String, String> = e2e
            .into_iter()
            .filter(|(path, _)| path.rsplit('/').next() == Some("Cargo.lock"))
            .map(|(path, lock)| (format!("e2e/{path}"), lock))
            .collect();
        assert!(!locks.is_empty(), "e2e.json holds no Cargo.lock");
        locks.extend(
            dx_testing::env_text("DX_CARGO_LOCKS")
                .split_whitespace()
                .map(|path| {
                    let lock = dx_testing::read(&dx_testing::resolve_runfiles(path));
                    (path.to_owned(), lock)
                }),
        );
        locks
    }

    #[test]
    fn dx_crates_pass_cargo_deny() {
        let licenses = crate_licenses();
        let download = dx_test_scratch::tempdir("advisory-db");
        let advisories = advisories_requested().then(|| download_advisories(download.path()));
        let mut unused: Option<BTreeSet<String>> = None;
        for (lock_path, lock) in locks() {
            let outcome = deny(&packages(&lock), &licenses, advisories.as_deref());
            assert!(
                outcome.passed && outcome.findings.is_empty(),
                "cargo-deny reports for {lock_path}:\n{}",
                outcome.findings.join("\n")
            );
            unused = Some(match unused {
                Some(shared) => shared.intersection(&outcome.unused).cloned().collect(),
                None => outcome.unused,
            });
        }
        let unused = unused.unwrap_or_default();
        assert!(
            unused.is_empty(),
            "no lock needs the tools/ci/deny.toml entries {unused:?}"
        );
    }

    #[test]
    fn a_failed_advisory_fetch_says_why() {
        let scratch = dx_test_scratch::tempdir("absent-advisory-db");
        let absent = scratch.path().join("absent-repository");
        let member = Package {
            dependencies: Vec::new(),
            name: "app".to_owned(),
            source: None,
            version: "0.0.0".to_owned(),
        };
        let Outcome {
            passed, findings, ..
        } = deny(&[member], &Licenses::new(), Some(&absent));
        assert!(!passed, "cargo-deny passes without advisories");
        let report = findings.join("\n");
        assert!(
            report.contains("failed to fetch advisory database"),
            "{report}"
        );
        assert!(report.contains("absent-repository"), "{report}");
    }

    #[test]
    fn foreign_sources_banned_and_duplicate_crates_and_copyleft_licenses_fail() {
        let lock = r#"version = 4

[[package]]
name = "app"
version = "0.0.0"
dependencies = ["copyleft", "forked", "mirrored", "openssl-sys", "repeated 1.0.0", "repeated 2.0.0"]

[[package]]
name = "copyleft"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "forked"
version = "1.0.0"
source = "git+https://example.com/forked.git?rev=0123456789abcdef#0123456789abcdef"

[[package]]
name = "mirrored"
version = "1.0.0"
source = "registry+https://mirror.example/index"

[[package]]
name = "openssl-sys"
version = "0.9.0"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "repeated"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "repeated"
version = "2.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
"#;
        let licenses: Licenses = [
            ("copyleft", "1.0.0", "GPL-3.0-only"),
            ("forked", "1.0.0", "MIT"),
            ("mirrored", "1.0.0", "MIT"),
            ("openssl-sys", "0.9.0", "MIT"),
            ("repeated", "1.0.0", "MIT"),
            ("repeated", "2.0.0", "MIT"),
        ]
        .into_iter()
        .map(|(name, version, license)| ((name.to_owned(), version.to_owned()), json!(license)))
        .collect();
        let Outcome {
            passed, findings, ..
        } = deny(&packages(lock), &licenses, None);
        let codes: Vec<&str> = findings
            .iter()
            .filter_map(|finding| {
                let (_, rest) = finding.split_once('[')?;
                rest.split_once(']')
            })
            .map(|(code, _)| code)
            .collect();
        assert!(!passed, "cargo-deny passes:\n{}", findings.join("\n"));
        assert!(codes.contains(&"banned"), "{findings:?}");
        assert!(codes.contains(&"duplicate"), "{findings:?}");
        assert!(codes.contains(&"source-not-allowed"), "{findings:?}");
        assert!(codes.contains(&"rejected"), "{findings:?}");
    }
}
