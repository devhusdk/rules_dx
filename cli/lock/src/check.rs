use crate::marked::recorded;
use crate::{Error, Lock};
use alloc::collections::BTreeMap;
use dx_error::stdio;
use serde::Deserialize;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

pub const MAVEN_MARKER: &str = "__DX_INPUTS_SHA256";
pub const MAVEN_JUNIT_ENGINE: &str = "org.junit.jupiter:junit-jupiter-engine";
pub const MAVEN_JUNIT_LAUNCHER: &str = "org.junit.platform:junit-platform-launcher";
pub const MAVEN_KOTLIN_TEST_JUNIT4: &str = "org.jetbrains.kotlin:kotlin-test-junit";
pub const MAVEN_KOTLIN_TEST_JUPITER: &str = "org.jetbrains.kotlin:kotlin-test-junit5";
pub const MAVEN_ADDED_BY_DX: [&str; 4] = [
    MAVEN_JUNIT_ENGINE,
    MAVEN_JUNIT_LAUNCHER,
    MAVEN_KOTLIN_TEST_JUNIT4,
    MAVEN_KOTLIN_TEST_JUPITER,
];

const SUBCOMMAND: &str = "lock_check";

const USAGE: &str = "\
--set <name>        the dependency set the stale message names
--ecosystem <name>  the lock registry ecosystem of the set
--stamp <path>      the file written when the lock is current
--lock <path>       the lock; absent means stale
<input>...          the manifest, state, source and toolchain files the lock records";

#[must_use]
#[inline]
pub fn maven_recorded(lock: &[u8]) -> Option<String> {
    let parsed: serde_json::Value = serde_json::from_slice(lock).ok()?;
    parsed.get(MAVEN_MARKER)?.as_str().map(str::to_owned)
}

#[derive(Deserialize)]
struct JuliaEntry {
    urls: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckArgs {
    pub ecosystem: String,
    pub inputs: Vec<PathBuf>,
    pub lock: Option<PathBuf>,
    pub set: String,
    pub stamp: PathBuf,
}

impl CheckArgs {
    #[inline]
    pub fn parse<I>(args: I) -> Result<Self, Error>
    where
        I: IntoIterator<Item = String>,
    {
        let mut ecosystem = None;
        let mut lock = None;
        let mut set = None;
        let mut stamp = None;
        let mut inputs = Vec::new();
        for arg in args {
            let Some(flag) = arg.strip_prefix("--") else {
                inputs.push(PathBuf::from(arg));
                continue;
            };
            let Some((name, value)) = flag.split_once('=') else {
                return Err(Error::new(format!("unknown argument {arg}\n{USAGE}")));
            };
            let slot = match name {
                "ecosystem" => &mut ecosystem,
                "lock" => &mut lock,
                "set" => &mut set,
                "stamp" => &mut stamp,
                _ => return Err(Error::new(format!("unknown argument {arg}\n{USAGE}"))),
            };
            if slot.replace(value.to_owned()).is_some() {
                return Err(Error::new(format!("--{name} is given twice\n{USAGE}")));
            }
        }
        let required = |value: Option<String>, flag: &str| {
            value.ok_or_else(|| Error::new(format!("--{flag} is missing\n{USAGE}")))
        };
        Ok(Self {
            ecosystem: required(ecosystem, "ecosystem")?,
            inputs,
            lock: lock.map(PathBuf::from),
            set: required(set, "set")?,
            stamp: PathBuf::from(required(stamp, "stamp")?),
        })
    }
}

fn read(path: &Path) -> Result<Vec<u8>, Error> {
    fs::read(path).map_err(|error| Error::new(format!("{}: {error}", path.display())))
}

pub(crate) fn digests(inputs: &[PathBuf]) -> Result<BTreeMap<String, String>, Error> {
    let mut found = BTreeMap::new();
    for path in inputs {
        let name = path
            .file_name()
            .ok_or_else(|| Error::new(format!("{} names no file", path.display())))?
            .to_string_lossy()
            .into_owned();
        if found
            .insert(name, dx_digest::sha256_hex(&read(path)?))
            .is_some()
        {
            return Err(Error::new(format!("{} is given twice", path.display())));
        }
    }
    Ok(found)
}

fn sole_digest(ecosystem: &str, inputs: &BTreeMap<String, String>) -> Result<String, Error> {
    let mut values = inputs.values();
    match (values.next(), values.next()) {
        (Some(digest), None) => Ok(digest.clone()),
        _ => Err(Error::new(format!(
            "a {ecosystem} lock records one manifest, got {}",
            inputs.len()
        ))),
    }
}

fn named<'a>(inputs: &'a [PathBuf], name: Option<&str>) -> Option<&'a PathBuf> {
    inputs
        .iter()
        .find(|path| path.file_name().and_then(OsStr::to_str) == name)
}

fn holds_every_package(lock: &[u8], state: &str) -> bool {
    let Ok(packages) = dx_lockfiles::julia::packages(state) else {
        return false;
    };
    let Ok(locked) = serde_json::from_slice::<BTreeMap<String, JuliaEntry>>(lock) else {
        return false;
    };
    let fetched: BTreeMap<&str, &str> = packages
        .iter()
        .filter_map(|package| Some((package.name.as_str(), package.revision.as_deref()?)))
        .collect();
    fetched.len() == locked.len()
        && fetched.iter().all(|(name, tree)| {
            locked.get(*name).is_some_and(|entry| {
                entry
                    .urls
                    .iter()
                    .any(|url| url.rsplit('/').next() == Some(*tree))
            })
        })
}

fn julia_fresh(
    lock: &[u8],
    inputs: &[PathBuf],
    now: &BTreeMap<String, String>,
) -> Result<bool, Error> {
    let Some(hub) = dx_families::hub("julia") else {
        return Err(Error::new("julia has no registry entry"));
    };
    let Some(state) = named(inputs, hub.state.as_deref()) else {
        return Ok(false);
    };
    let bytes = read(state)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(
        recorded(&text) == now.get(&hub.manifest).map(String::as_str)
            && holds_every_package(lock, &text),
    )
}

#[inline]
pub fn fresh(ecosystem: &str, lock: Option<&[u8]>, inputs: &[PathBuf]) -> Result<bool, Error> {
    let now = digests(inputs)?;
    let Some(bytes) = lock else {
        return Ok(false);
    };
    Ok(match ecosystem {
        "pub" => {
            let text = String::from_utf8_lossy(bytes);
            recorded(&text) == Some(sole_digest(ecosystem, &now)?.as_str())
        }
        "julia" => julia_fresh(bytes, inputs, &now)?,
        "maven" => maven_recorded(bytes) == Some(sole_digest(ecosystem, &now)?),
        _ => core::str::from_utf8(bytes)
            .ok()
            .and_then(|text| Lock::from_json(text).ok())
            .is_some_and(|mut recorded| {
                recorded.inputs.retain(|name, _| !name.contains('/'));
                recorded.is_fresh(ecosystem, &now)
            }),
    })
}

#[must_use]
#[inline]
pub fn run_check_process(args: &[String]) -> i32 {
    let parsed = match CheckArgs::parse(args.iter().cloned()) {
        Ok(parsed) => parsed,
        Err(error) => {
            stdio::eprint_line(format_args!("{SUBCOMMAND}: {error}"));
            return 2;
        }
    };
    let checked = parsed
        .lock
        .as_deref()
        .map(read)
        .transpose()
        .and_then(|lock| fresh(&parsed.ecosystem, lock.as_deref(), &parsed.inputs));
    match checked {
        Ok(true) => match dx_atomic_fs::write_scratch(&parsed.stamp, b"") {
            Ok(()) => 0,
            Err(error) => {
                stdio::eprint_line(format_args!(
                    "{SUBCOMMAND}: {}: {error}",
                    parsed.stamp.display()
                ));
                2
            }
        },
        Ok(false) => {
            stdio::eprint_line(format_args!(
                "lock of {} is stale; run dx generate --apply",
                parsed.set
            ));
            1
        }
        Err(error) => {
            stdio::eprint_line(format_args!("lock of {} not checked: {error}", parsed.set));
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::INPUTS_MARKER;
    use dx_testing::cli::strings;

    fn write(dir: &Path, name: &str, body: &[u8]) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, body).expect("write");
        path
    }

    fn json_lock(ecosystem: &str, inputs: &[(&str, &[u8])]) -> Vec<u8> {
        let recorded: BTreeMap<String, String> = inputs
            .iter()
            .map(|(name, body)| ((*name).to_owned(), dx_digest::sha256_hex(body)))
            .collect();
        serde_json::to_vec(&serde_json::json!({
            "ecosystem": ecosystem,
            "inputs": recorded,
            "packages": [],
            "schema": crate::SCHEMA,
        }))
        .expect("json")
    }

    #[test]
    fn a_json_lock_is_fresh_only_with_the_recorded_inputs() {
        let dir = dx_test_scratch::tempdir("lock-check-");
        let manifest = write(dir.path(), "composer.json", b"{}");
        let state = write(dir.path(), "composer.lock", b"state");
        let lock = json_lock(
            "composer",
            &[("composer.json", b"{}"), ("composer.lock", b"state")],
        );
        let state_path = state.clone();
        let both = [manifest.clone(), state];
        assert_eq!(fresh("composer", Some(&lock), &both), Ok(true));
        assert_eq!(
            fresh("composer", Some(&lock), core::slice::from_ref(&manifest)),
            Ok(false)
        );
        assert_eq!(fresh("cpan", Some(&lock), &both), Ok(false));
        let edited = write(dir.path(), "composer.json", b"{\"a\":1}");
        assert_eq!(
            fresh("composer", Some(&lock), &[edited, state_path]),
            Ok(false)
        );
        assert_eq!(fresh("composer", Some(b"not json"), &[manifest]), Ok(false));
    }

    #[test]
    fn a_member_in_a_folder_is_left_to_the_lock_tool() {
        let dir = dx_test_scratch::tempdir("lock-check-");
        let manifest = write(dir.path(), "cabal.project", b"packages: hs");
        let lock = json_lock(
            "cabal",
            &[
                ("cabal.project", b"packages: hs"),
                ("hs/demo.cabal", b"demo"),
            ],
        );
        assert_eq!(fresh("cabal", Some(&lock), &[manifest]), Ok(true));
    }

    #[test]
    fn a_lock_is_stale_until_each_package_records_the_required_extra() {
        let dir = dx_test_scratch::tempdir("lock-check-");
        for (ecosystem, manifest, extra, want) in [
            ("fpm", "fpm.toml", serde_json::json!({}), false),
            (
                "fpm",
                "fpm.toml",
                serde_json::json!({"fpm_source_dir": "src"}),
                true,
            ),
            ("swiftpm", "Package.swift", serde_json::json!({}), false),
            (
                "swiftpm",
                "Package.swift",
                serde_json::json!({"swift_cxx_standard": "c++20"}),
                false,
            ),
            (
                "swiftpm",
                "Package.swift",
                serde_json::json!({"swift_c_standard": null, "swift_cxx_standard": "c++20"}),
                false,
            ),
            (
                "swiftpm",
                "Package.swift",
                serde_json::json!({"swift_c_standard": null, "swift_cxx_standard": "c++20", "swift_requests": {}}),
                true,
            ),
        ] {
            let inputs = [write(dir.path(), manifest, b"manifest")];
            let mut lock: serde_json::Value =
                serde_json::from_slice(&json_lock(ecosystem, &[(manifest, b"manifest")]))
                    .expect("json");
            lock["packages"] = serde_json::json!([{
                "archives": [{"sha256": "a".repeat(64), "urls": ["https://example.com/a.tar.gz"]}],
                "extra": extra,
                "name": "a",
                "version": "1.0.0",
            }]);
            let bytes = serde_json::to_vec(&lock).expect("json");
            assert_eq!(
                fresh(ecosystem, Some(&bytes), &inputs),
                Ok(want),
                "{ecosystem} {extra}"
            );
        }
    }

    #[test]
    fn a_cabal_lock_is_stale_once_the_ghc_version_moves() {
        let set = dx_test_scratch::tempdir("lock-check-");
        let toolchain = dx_test_scratch::tempdir("lock-check-");
        let project = write(set.path(), "cabal.project", b"packages: .\n");
        let ghc = write(toolchain.path(), "ghc_version", b"9.10.3\n");
        let lock = json_lock(
            "cabal",
            &[
                ("cabal.project", b"packages: .\n"),
                ("ghc_version", b"9.10.3\n"),
            ],
        );
        let inputs = [project, ghc];
        assert_eq!(fresh("cabal", Some(&lock), &inputs), Ok(true));
        let _bumped = write(toolchain.path(), "ghc_version", b"9.12.5\n");
        assert_eq!(fresh("cabal", Some(&lock), &inputs), Ok(false));
    }

    #[test]
    fn a_missing_lock_is_stale() {
        let dir = dx_test_scratch::tempdir("lock-check-");
        let manifest = write(dir.path(), "pubspec.yaml", b"name: app\n");
        assert_eq!(
            fresh("composer", None, core::slice::from_ref(&manifest)),
            Ok(false)
        );
        assert_eq!(fresh("pub", None, &[manifest]), Ok(false));
    }

    #[test]
    fn marker_locks_compare_the_manifest_digest() {
        let dir = dx_test_scratch::tempdir("lock-check-");
        let manifest = write(dir.path(), "pubspec.yaml", b"name: app\n");
        let digest = dx_digest::sha256_hex(b"name: app\n");
        let pub_lock = format!("# Generated\n{INPUTS_MARKER}{digest}\npackages: {{}}\n");
        assert_eq!(
            fresh(
                "pub",
                Some(pub_lock.as_bytes()),
                core::slice::from_ref(&manifest)
            ),
            Ok(true)
        );
        assert_eq!(
            fresh(
                "pub",
                Some(b"packages: {}\n"),
                core::slice::from_ref(&manifest)
            ),
            Ok(false)
        );
        let maven_lock = format!("{{\n  \"{MAVEN_MARKER}\": \"{digest}\"\n}}\n");
        assert_eq!(
            fresh(
                "maven",
                Some(maven_lock.as_bytes()),
                core::slice::from_ref(&manifest)
            ),
            Ok(true)
        );
        assert_eq!(
            fresh(
                "maven",
                Some(b"{\"__INPUT_ARTIFACTS_HASH\": 1}"),
                &[manifest]
            ),
            Ok(false)
        );
        let error = fresh("maven", Some(maven_lock.as_bytes()), &[]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "a maven lock records one manifest, got 0"
        );
    }

    #[test]
    fn a_julia_lock_holds_every_package_of_a_marked_manifest() {
        let dir = dx_test_scratch::tempdir("lock-check-");
        let project = b"[deps]\n";
        let manifest = write(dir.path(), "Project.toml", project);
        let digest = dx_digest::sha256_hex(project);
        let state = |marker: &str, tree: &str| {
            let body = format!(
                "# Generated\n{marker}\nmanifest_format = \"2.1\"\n[[deps.Dates]]\nuuid = \"d\"\n[[deps.JSON]]\ngit-tree-sha1 = \"{tree}\"\nuuid = \"j\"\nversion = \"1.0.0\"\n"
            );
            write(dir.path(), "Manifest.toml", body.as_bytes())
        };
        let marker = format!("{INPUTS_MARKER}{digest}");
        let lock = br#"{"JSON": {"urls": ["https://pkg.example/package/j/abc"]}}"#;
        for (line, tree, bytes, want) in [
            (marker.as_str(), "abc", &lock[..], true),
            (marker.as_str(), "def", lock, false),
            (marker.as_str(), "abc", b"{}", false),
            (marker.as_str(), "abc", b"not json", false),
            ("# no marker", "abc", lock, false),
        ] {
            let inputs = [manifest.clone(), state(line, tree)];
            assert_eq!(
                fresh("julia", Some(bytes), &inputs),
                Ok(want),
                "{line} {tree}"
            );
        }
        assert_eq!(fresh("julia", Some(lock), &[manifest]), Ok(false));
    }

    #[test]
    fn a_missing_input_is_an_error() {
        let dir = dx_test_scratch::tempdir("lock-check-");
        let error = fresh("composer", None, &[dir.path().join("gone.json")]).unwrap_err();
        assert!(error.to_string().contains("gone.json"), "{error}");
    }

    #[test]
    fn the_process_writes_the_stamp_only_when_fresh() {
        let dir = dx_test_scratch::tempdir("lock-check-");
        let manifest = write(dir.path(), "composer.json", b"{}");
        let lock = write(
            dir.path(),
            "composer.lock.json",
            &json_lock("composer", &[("composer.json", b"{}")]),
        );
        let stamp = dir.path().join("ok");
        let args = |path: &Path| {
            strings(&[
                "--set=web",
                "--ecosystem=composer",
                &format!("--stamp={}", stamp.display()),
                &format!("--lock={}", path.display()),
                &manifest.display().to_string(),
            ])
        };
        assert_eq!(run_check_process(&args(&lock)), 0i32);
        assert!(stamp.is_file());
        fs::remove_file(&stamp).expect("remove");
        let stale = write(dir.path(), "stale.lock.json", &json_lock("composer", &[]));
        assert_eq!(run_check_process(&args(&stale)), 1i32);
        assert!(!stamp.exists());
        assert_eq!(run_check_process(&strings(&["--set=web"])), 2i32);
    }

    #[test]
    fn arguments_parse_flags_and_inputs() {
        let parsed = CheckArgs::parse(strings(&[
            "--set=web",
            "--ecosystem=composer",
            "--stamp=out/ok",
            "pkg/composer.json",
        ]))
        .expect("parse");
        assert_eq!(
            parsed,
            CheckArgs {
                ecosystem: "composer".to_owned(),
                inputs: vec![PathBuf::from("pkg/composer.json")],
                lock: None,
                set: "web".to_owned(),
                stamp: PathBuf::from("out/ok"),
            }
        );
        for (bad, want) in [
            (&["--set=a", "--set=b"][..], "--set is given twice"),
            (&["--bogus=1"], "unknown argument --bogus=1"),
            (&["--set"], "unknown argument --set"),
            (&["--set=a", "--stamp=ok"], "--ecosystem is missing"),
        ] {
            let error = CheckArgs::parse(strings(bad)).unwrap_err().to_string();
            assert_eq!(error.lines().next(), Some(want));
        }
    }
}
