extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;
    use core::cell::{Cell, RefCell};
    use core::time::Duration;
    use std::env;
    use std::ffi::OsStr;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use dx_lock::{
        Archive, Args, Download, Error, Fetch, Lock, Outcome, Package, RESOLVER_TIMEOUT,
        Resolution, Resolver, Scratch, Spec, run,
    };
    use dx_lock_testing::{TempDir, args};
    use jsonschema::draft202012;
    use serde_json::json;

    const SET_ROOT: &str = if cfg!(windows) { "C:\\set" } else { "/set" };

    struct Registry {
        starts: Cell<usize>,
    }

    impl Resolver for Registry {
        fn resolve(
            &self,
            scratch: &Scratch,
            _: Option<&Lock>,
            _: Option<&Lock>,
        ) -> Result<Resolution, Error> {
            self.starts.set(self.starts.get().saturating_add(1));
            let mut command = scratch.command(dx_testing::env_file("FIXTURE_RESOLVER"));
            let _configured = command.arg(dx_testing::env_file("REGISTRY_INDEX"));
            Resolution::from_json(&Scratch::run(&mut command, RESOLVER_TIMEOUT)?)
        }

        fn sources(&self) -> Vec<String> {
            Vec::new()
        }
    }

    struct Fixed(Vec<Package>);

    impl Resolver for Fixed {
        fn resolve(
            &self,
            _: &Scratch,
            _: Option<&Lock>,
            _: Option<&Lock>,
        ) -> Result<Resolution, Error> {
            Ok(Resolution {
                packages: self.0.clone(),
            })
        }

        fn sources(&self) -> Vec<String> {
            Vec::new()
        }
    }

    struct Remembers {
        offered: RefCell<Vec<Option<Vec<String>>>>,
        resolution: Resolution,
    }

    impl Remembers {
        fn new(packages: Vec<Package>) -> Self {
            Self {
                offered: RefCell::default(),
                resolution: Resolution { packages },
            }
        }
    }

    impl Resolver for Remembers {
        fn resolve(
            &self,
            _: &Scratch,
            old: Option<&Lock>,
            _known: Option<&Lock>,
        ) -> Result<Resolution, Error> {
            let names = old.map(|lock| {
                lock.packages
                    .iter()
                    .map(|package| package.name.clone())
                    .collect()
            });
            self.offered.borrow_mut().push(names);
            Ok(self.resolution.clone())
        }

        fn sources(&self) -> Vec<String> {
            Vec::new()
        }
    }

    struct EditsMeanwhile(PathBuf);

    impl Resolver for EditsMeanwhile {
        fn resolve(
            &self,
            _: &Scratch,
            _: Option<&Lock>,
            _: Option<&Lock>,
        ) -> Result<Resolution, Error> {
            fs::write(&self.0, r#"{"require": ["delta"]}"#)
                .map_err(|error| Error::new(error.to_string()))?;
            Ok(Resolution {
                packages: Vec::new(),
            })
        }

        fn sources(&self) -> Vec<String> {
            Vec::new()
        }
    }

    struct DropsState;

    impl Resolver for DropsState {
        fn resolve(
            &self,
            scratch: &Scratch,
            _: Option<&Lock>,
            _: Option<&Lock>,
        ) -> Result<Resolution, Error> {
            fs::remove_file(scratch.set().join("fixture.state"))
                .map_err(|error| Error::new(error.to_string()))?;
            Ok(Resolution {
                packages: Vec::new(),
            })
        }
    }

    struct Toolchain {
        file: PathBuf,
        registry: Registry,
    }

    impl Resolver for Toolchain {
        fn resolve(
            &self,
            scratch: &Scratch,
            old: Option<&Lock>,
            known: Option<&Lock>,
        ) -> Result<Resolution, Error> {
            self.registry.resolve(scratch, old, known)
        }

        fn toolchain_inputs(&self) -> Vec<PathBuf> {
            vec![self.file.clone()]
        }
    }

    #[derive(Default)]
    struct Archives {
        asked: Mutex<Vec<String>>,
    }

    impl Fetch for Archives {
        fn sha256(&self, url: &str) -> Result<String, Error> {
            Ok(dx_digest::sha256_hex(&self.bytes(url)?))
        }
    }

    impl Download for Archives {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.asked
                .lock()
                .map_err(|poisoned| Error::new(format!("asked is poisoned: {poisoned}")))?
                .push(url.to_owned());
            let name = url
                .strip_prefix("https://registry.example/")
                .ok_or_else(|| Error::new("not the fixture registry"))?;
            let index = dx_testing::env_file("REGISTRY_INDEX");
            let path = index
                .parent()
                .ok_or_else(|| Error::new("the index has no directory"))?
                .join(name);
            fs::read(&path).ok().ok_or_else(|| Error::new("HTTP 404"))
        }
    }

    impl Archives {
        fn asked(&self) -> Vec<String> {
            let mut asked = self.asked.lock().expect("asked").clone();
            asked.sort();
            asked
        }
    }

    #[derive(Default)]
    struct Parts(RefCell<Vec<String>>);

    impl Resolver for Parts {
        fn resolve(
            &self,
            scratch: &Scratch,
            _: Option<&Lock>,
            _: Option<&Lock>,
        ) -> Result<Resolution, Error> {
            let mut names: Vec<String> = fs::read_dir(scratch.set())
                .map_err(|error| Error::new(error.to_string()))?
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            drop(self.0.replace(names));
            Ok(Resolution {
                packages: Vec::new(),
            })
        }

        fn sources(&self) -> Vec<String> {
            vec!["*.part".to_owned(), "fixture.json".to_owned()]
        }
    }

    #[derive(Default)]
    struct Members(RefCell<String>);

    impl Resolver for Members {
        fn members(&self, _: &Path) -> Result<Vec<String>, Error> {
            Ok(vec!["one/fixture.json".to_owned()])
        }

        fn resolve(
            &self,
            scratch: &Scratch,
            _: Option<&Lock>,
            _: Option<&Lock>,
        ) -> Result<Resolution, Error> {
            drop(
                self.0
                    .replace(text(&scratch.set().join("one/fixture.json"))),
            );
            Ok(Resolution {
                packages: Vec::new(),
            })
        }
    }

    fn text(path: &Path) -> String {
        fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    fn spec() -> Spec {
        Spec {
            ecosystem: "fixture".to_owned(),
            manifest: vec!["fixture.toml".to_owned(), "fixture.json".to_owned()],
            state: vec!["fixture.state".to_owned()],
        }
    }

    #[test]
    fn a_hanging_resolver_is_stopped_at_the_timeout() {
        let scratch = Scratch::new().expect("scratch");
        let mut command = scratch.command(dx_testing::env_file("FIXTURE_RESOLVER"));
        let _configured = command.arg("--hang");
        let error = Scratch::run(&mut command, Duration::from_secs(1)).expect_err("hang");
        assert!(error.to_string().contains("timed out after 1s"), "{error}");
    }

    #[test]
    fn a_resolver_downloads_through_the_proxy_of_the_caller() {
        let scratch = Scratch::new().expect("scratch");
        let command = scratch.command("resolver");
        let proxy = command
            .get_envs()
            .find_map(|(name, value)| (name == "HTTPS_PROXY").then_some(value))
            .flatten();
        assert_eq!(proxy, Some(OsStr::new("http://proxy.test:3128")));
    }

    #[test]
    fn a_resolver_finds_the_runfiles_of_the_caller() {
        let scratch = Scratch::new().expect("scratch");
        let command = scratch.command("resolver");
        let declared = ["RUNFILES_DIR", "RUNFILES_MANIFEST_FILE"].map(|name| {
            let passed = command
                .get_envs()
                .find_map(|(key, value)| (key == name).then_some(value))
                .flatten();
            assert_eq!(passed, env::var_os(name).as_deref(), "{name}");
            passed.is_some()
        });
        assert!(declared.contains(&true), "the test runs without runfiles");
    }

    #[test]
    fn a_failing_resolver_reports_its_exit_and_output() {
        let scratch = Scratch::new().expect("scratch");
        let mut command = scratch.command(dx_testing::env_file("FIXTURE_RESOLVER"));
        let _configured = command.arg(scratch.set().join("missing.json"));
        let error = Scratch::run(&mut command, RESOLVER_TIMEOUT)
            .expect_err("missing index")
            .to_string();
        assert!(error.contains("failed with exit 1"), "{error}");
        assert!(error.contains("fixture_resolver: "), "{error}");
    }

    fn set() -> TempDir {
        dx_lock_testing::dir_with(&[("fixture.json", &text(&dx_testing::env_file("MANIFEST")))])
    }

    const fn registry() -> Registry {
        Registry {
            starts: Cell::new(0),
        }
    }

    fn archive(name: &str) -> Archive {
        Archive {
            urls: vec![format!("https://registry.example/{name}")],
            ..Archive::default()
        }
    }

    fn package(name: &str, archive_name: &str) -> Package {
        Package {
            archives: vec![archive(archive_name)],
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
            ..Package::default()
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_lock_and_state_file_stay_links() {
        let (set, archives) = (set(), Archives::default());
        let real = set.path().join("real");
        fs::create_dir_all(&real).expect("real");
        for name in ["fixture.lock.json", "fixture.state"] {
            fs::write(real.join(name), "").expect("target");
            std::os::unix::fs::symlink(Path::new("real").join(name), set.path().join(name))
                .expect("link");
        }
        let mut upgraded = args(set.path(), false);
        upgraded.upgrade_all = true;
        let outcome = run(&spec(), &upgraded, &registry(), &archives);
        assert_eq!(outcome, Ok(Outcome::Written));
        for name in ["fixture.lock.json", "fixture.state"] {
            assert!(set.path().join(name).is_symlink(), "{name}");
            assert_ne!(text(&real.join(name)), "", "{name}");
        }
    }

    #[test]
    fn the_first_run_writes_the_golden_lock_and_the_state_file() {
        let (set, registry, archives) = (set(), registry(), Archives::default());
        let outcome = run(&spec(), &args(set.path(), false), &registry, &archives);
        assert_eq!(outcome, Ok(Outcome::Written));
        assert_eq!(
            text(&set.path().join("fixture.lock.json")),
            text(&dx_testing::env_file("GOLDEN"))
        );
        assert_eq!(
            text(&set.path().join("fixture.state")),
            "alpha 1.2.0\ngamma 3.0.0\nvendor/beta 0.4.1\n"
        );
        assert_eq!(
            archives.asked(),
            [
                "https://registry.example/alpha-1.2.0.pkg",
                "https://registry.example/beta-0.4.1.pkg"
            ],
            "gamma has a registry digest and is not downloaded"
        );
    }

    #[test]
    fn a_second_run_with_equal_inputs_starts_no_resolver_and_no_download() {
        let (set, registry, archives) = (set(), registry(), Archives::default());
        let _outcome =
            run(&spec(), &args(set.path(), false), &registry, &archives).expect("first run");
        let lock = set.path().join("fixture.lock.json");
        let written = fs::metadata(&lock)
            .and_then(|meta| meta.modified())
            .expect("mtime");
        let (fresh_registry, fresh_archives) = (self::registry(), Archives::default());
        assert_eq!(
            run(
                &spec(),
                &args(set.path(), false),
                &fresh_registry,
                &fresh_archives
            ),
            Ok(Outcome::Fresh)
        );
        assert_eq!(
            run(
                &spec(),
                &args(set.path(), true),
                &fresh_registry,
                &fresh_archives
            ),
            Ok(Outcome::Fresh)
        );
        assert_eq!(fresh_registry.starts.get(), 0);
        assert_eq!(fresh_archives.asked(), Vec::<String>::new());
        assert_eq!(
            fs::metadata(&lock)
                .and_then(|meta| meta.modified())
                .expect("mtime"),
            written
        );
    }

    #[test]
    fn check_fails_on_a_changed_manifest_and_writes_nothing() {
        let (set, registry, archives) = (set(), registry(), Archives::default());
        let lock = set.path().join("fixture.lock.json");
        assert_eq!(
            run(&spec(), &args(set.path(), true), &registry, &archives),
            Ok(Outcome::Stale)
        );
        assert!(!lock.exists(), "--check wrote a lock");
        let _outcome =
            run(&spec(), &args(set.path(), false), &registry, &archives).expect("first run");
        fs::write(
            set.path().join("fixture.json"),
            r#"{"require": ["alpha", "delta"]}"#,
        )
        .expect("manifest");
        let (fresh_registry, fresh_archives) = (self::registry(), Archives::default());
        assert_eq!(
            run(
                &spec(),
                &args(set.path(), true),
                &fresh_registry,
                &fresh_archives
            ),
            Ok(Outcome::Stale)
        );
        assert_eq!(text(&lock), text(&dx_testing::env_file("GOLDEN")));
        assert_eq!(fresh_registry.starts.get(), 0);
        assert_eq!(fresh_archives.asked(), Vec::<String>::new());
    }

    #[test]
    fn a_manifest_edited_while_the_resolver_runs_leaves_the_lock_stale() {
        let set = set();
        let editor = EditsMeanwhile(set.path().join("fixture.json"));
        let archives = Archives::default();
        assert_eq!(
            run(&spec(), &args(set.path(), false), &editor, &archives),
            Ok(Outcome::Written)
        );
        assert_eq!(
            run(&spec(), &args(set.path(), true), &editor, &archives),
            Ok(Outcome::Stale)
        );
    }

    #[test]
    fn a_lock_that_is_not_a_file_or_not_text_is_an_error_and_a_deleted_one_is_written() {
        let (set, registry, archives) = (set(), registry(), Archives::default());
        let lock = set.path().join("fixture.lock.json");
        fs::create_dir_all(&lock).expect("folder");
        for check in [true, false] {
            let error = run(&spec(), &args(set.path(), check), &registry, &archives)
                .expect_err("unreadable lock");
            assert!(
                error.to_string().starts_with("fixture.lock.json: "),
                "{error}"
            );
        }
        assert_eq!(registry.starts.get(), 0);
        fs::remove_dir(&lock).expect("remove");
        for broken in [b"{".as_slice(), b"caf\xe9"] {
            fs::write(&lock, broken).expect("broken");
            for check in [true, false] {
                let error = run(&spec(), &args(set.path(), check), &registry, &archives)
                    .expect_err("broken lock");
                assert!(
                    error.to_string().starts_with("fixture.lock.json: "),
                    "{error}"
                );
            }
            fs::remove_file(&lock).expect("remove");
            assert_eq!(
                run(&spec(), &args(set.path(), false), &registry, &archives),
                Ok(Outcome::Written)
            );
            assert_eq!(text(&lock), text(&dx_testing::env_file("GOLDEN")));
        }
    }

    #[test]
    fn check_fails_on_a_changed_state_file() {
        let (set, registry, archives) = (set(), registry(), Archives::default());
        let _outcome =
            run(&spec(), &args(set.path(), false), &registry, &archives).expect("first run");
        fs::write(set.path().join("fixture.state"), "alpha 9.9.9\n").expect("state");
        assert_eq!(
            run(&spec(), &args(set.path(), true), &registry, &archives),
            Ok(Outcome::Stale)
        );
    }

    #[test]
    fn check_accepts_a_clone_without_the_state_file() {
        let (set, registry, archives) = (set(), registry(), Archives::default());
        let _outcome =
            run(&spec(), &args(set.path(), false), &registry, &archives).expect("first run");
        fs::remove_file(set.path().join("fixture.state")).expect("remove");
        assert_eq!(
            run(&spec(), &args(set.path(), true), &registry, &archives),
            Ok(Outcome::Fresh)
        );
        assert_eq!(
            run(&spec(), &args(set.path(), false), &registry, &archives),
            Ok(Outcome::Written)
        );
        assert!(set.path().join("fixture.state").is_file());
    }

    #[test]
    fn a_changed_toolchain_input_makes_the_lock_stale() {
        let set = set();
        let toolchain = dx_lock_testing::dir_with(&[("ghc_version", "9.10.3\n")]);
        let resolver = Toolchain {
            file: toolchain.path().join("ghc_version"),
            registry: registry(),
        };
        let archives = Archives::default();
        assert_eq!(
            run(&spec(), &args(set.path(), false), &resolver, &archives),
            Ok(Outcome::Written)
        );
        let lock: serde_json::Value =
            serde_json::from_str(&text(&set.path().join("fixture.lock.json"))).expect("lock");
        assert_eq!(
            lock["inputs"]["ghc_version"],
            dx_digest::sha256_hex(b"9.10.3\n")
        );
        assert_eq!(
            run(&spec(), &args(set.path(), true), &resolver, &archives),
            Ok(Outcome::Fresh)
        );
        fs::write(&resolver.file, "9.12.5\n").expect("bump");
        assert_eq!(
            run(&spec(), &args(set.path(), true), &resolver, &archives),
            Ok(Outcome::Stale)
        );
        assert_eq!(resolver.registry.starts.get(), 1);
    }

    #[test]
    fn a_toolchain_input_named_like_a_set_file_fails() {
        let set = set();
        let toolchain = dx_lock_testing::dir_with(&[("fixture.json", "{}")]);
        let resolver = Toolchain {
            file: toolchain.path().join("fixture.json"),
            registry: registry(),
        };
        let error = run(
            &spec(),
            &args(set.path(), false),
            &resolver,
            &Archives::default(),
        )
        .expect_err("two fixture.json inputs");
        assert!(error.to_string().contains("is given twice"), "{error}");
    }

    #[test]
    fn a_state_file_the_resolver_deletes_leaves_the_set() {
        let (set, registry, archives) = (set(), registry(), Archives::default());
        let _outcome =
            run(&spec(), &args(set.path(), false), &registry, &archives).expect("first run");
        fs::write(set.path().join("fixture.json"), "{}").expect("manifest");
        assert_eq!(
            run(&spec(), &args(set.path(), false), &DropsState, &archives),
            Ok(Outcome::Written)
        );
        assert!(!set.path().join("fixture.state").exists());
        let lock = Lock::from_json(&text(&set.path().join("fixture.lock.json"))).expect("lock");
        assert_eq!(lock.inputs.keys().collect::<Vec<_>>(), ["fixture.json"]);
        assert_eq!(
            run(&spec(), &args(set.path(), true), &DropsState, &archives),
            Ok(Outcome::Fresh)
        );
    }

    #[test]
    fn a_state_file_the_lock_did_not_write_is_never_deleted() {
        let edited = set();
        let _outcome = run(
            &spec(),
            &args(edited.path(), false),
            &registry(),
            &Archives::default(),
        )
        .expect("first run");
        fs::write(edited.path().join("fixture.json"), "{}").expect("manifest");
        let unlocked = dx_lock_testing::dir_with(&[("fixture.json", "{}")]);
        for dir in [edited.path(), unlocked.path()] {
            fs::write(dir.join("fixture.state"), "mine\n").expect("state");
            let before = fs::read(dir.join("fixture.lock.json")).ok();
            let error = run(
                &spec(),
                &args(dir, false),
                &DropsState,
                &Archives::default(),
            )
            .expect_err("a copy the lock does not record stops the run")
            .to_string();
            assert!(
                error.contains("fixture.state: the resolver deleted this file")
                    && error.contains("delete it if the set no longer needs it"),
                "{error}"
            );
            assert_eq!(text(&dir.join("fixture.state")), "mine\n");
            assert_eq!(fs::read(dir.join("fixture.lock.json")).ok(), before);
        }
    }

    #[test]
    fn a_changed_manifest_downloads_only_the_new_package() {
        let (set, registry, archives) = (set(), registry(), Archives::default());
        let _outcome =
            run(&spec(), &args(set.path(), false), &registry, &archives).expect("first run");
        fs::write(
            set.path().join("fixture.json"),
            r#"{"require": ["alpha", "delta"]}"#,
        )
        .expect("manifest");
        let (fresh_registry, fresh_archives) = (self::registry(), Archives::default());
        assert_eq!(
            run(
                &spec(),
                &args(set.path(), false),
                &fresh_registry,
                &fresh_archives
            ),
            Ok(Outcome::Written)
        );
        assert_eq!(
            fresh_archives.asked(),
            ["https://registry.example/delta-2.0.0.pkg"]
        );
        let lock = Lock::from_json(&text(&set.path().join("fixture.lock.json"))).expect("lock");
        let names: Vec<&str> = lock
            .packages
            .iter()
            .map(|package| package.name.as_str())
            .collect();
        assert_eq!(names, ["alpha", "delta", "vendor/beta"]);
        assert_eq!(
            text(&set.path().join("fixture.state")),
            "alpha 1.2.0\ndelta 2.0.0\nvendor/beta 0.4.1\n"
        );
        assert_eq!(
            run(
                &spec(),
                &args(set.path(), true),
                &fresh_registry,
                &fresh_archives
            ),
            Ok(Outcome::Fresh)
        );
    }

    #[test]
    fn the_resolver_gets_the_previous_lock_only_after_a_first_run() {
        let set = set();
        let remembers = Remembers::new(vec![package("alpha", "alpha-1.2.0.pkg")]);
        let _outcome = run(
            &spec(),
            &args(set.path(), false),
            &remembers,
            &Archives::default(),
        )
        .expect("first run");
        fs::write(set.path().join("fixture.json"), "{}").expect("manifest");
        let _again = run(
            &spec(),
            &args(set.path(), false),
            &remembers,
            &Archives::default(),
        )
        .expect("second run");
        assert_eq!(
            *remembers.offered.borrow(),
            [None, Some(vec!["alpha".to_owned()])]
        );
    }

    #[test]
    fn an_upgrade_hides_the_named_packages_or_all_from_the_resolver() {
        let both = || {
            vec![
                package("alpha", "alpha-1.2.0.pkg"),
                package("delta", "delta-2.0.0.pkg"),
            ]
        };
        let remembers = Remembers::new(both());
        let set = set();
        let lock = |upgrade: &[&str]| {
            run(
                &spec(),
                &Args {
                    upgrade: upgrade.iter().map(|name| (*name).to_owned()).collect(),
                    ..args(set.path(), false)
                },
                &remembers,
                &Archives::default(),
            )
        };
        assert_eq!(lock(&[]), Ok(Outcome::Written));
        let written = text(&set.path().join("fixture.lock.json"));
        assert_eq!(lock(&["alpha"]), Ok(Outcome::Written));
        assert_eq!(lock(&["alpha", "delta"]), Ok(Outcome::Written));
        assert_eq!(lock(&[]), Ok(Outcome::Fresh));
        assert_eq!(
            run(
                &spec(),
                &Args {
                    upgrade_all: true,
                    ..args(set.path(), false)
                },
                &remembers,
                &Archives::default(),
            ),
            Ok(Outcome::Written)
        );
        assert_eq!(
            *remembers.offered.borrow(),
            [
                None,
                Some(vec!["delta".to_owned()]),
                Some(Vec::new()),
                Some(Vec::new())
            ]
        );
        assert_eq!(text(&set.path().join("fixture.lock.json")), written);
    }

    #[test]
    fn a_failed_download_leaves_the_set_as_it_was_and_a_later_run_recovers() {
        let set = set();
        let locked = |fetch: &dyn Fetch| run(&spec(), &args(set.path(), false), &registry(), fetch);
        let files = || {
            ["fixture.json", "fixture.lock.json", "fixture.state"]
                .map(|name| text(&set.path().join(name)))
        };
        assert_eq!(locked(&Archives::default()), Ok(Outcome::Written));
        fs::write(
            set.path().join("fixture.json"),
            r#"{"require": ["alpha", "delta"]}"#,
        )
        .expect("manifest");
        let before = files();
        let error = locked(&dx_lock_testing::NoFetch)
            .expect_err("no archive")
            .to_string();
        assert_eq!(
            error,
            "package delta 2.0.0 has no archive to read:\nhttps://registry.example/delta-2.0.0.pkg: unexpected download of https://registry.example/delta-2.0.0.pkg"
        );
        assert_eq!(files(), before);
        assert_eq!(locked(&Archives::default()), Ok(Outcome::Written));
        assert_ne!(files(), before);
        assert_eq!(locked(&dx_lock_testing::NoFetch), Ok(Outcome::Fresh));
    }

    #[test]
    fn a_run_that_changes_nothing_rewrites_no_state_file() {
        let set = set();
        let locked = || {
            run(
                &spec(),
                &args(set.path(), false),
                &registry(),
                &Archives::default(),
            )
        };
        assert_eq!(locked(), Ok(Outcome::Written));
        let state = set.path().join("fixture.state");
        let modified = || {
            fs::metadata(&state)
                .and_then(|meta| meta.modified())
                .expect("mtime")
        };
        let before = modified();
        let manifest = set.path().join("fixture.json");
        fs::write(&manifest, format!("{}\n", text(&manifest))).expect("manifest");
        assert_eq!(locked(), Ok(Outcome::Written));
        assert_eq!(modified(), before);
    }

    #[test]
    fn a_damaged_lock_is_named_and_a_foreign_one_counts_as_stale() {
        let set = set();
        let _outcome = run(
            &spec(),
            &args(set.path(), false),
            &registry(),
            &Archives::default(),
        )
        .expect("first run");
        let path = set.path().join("fixture.lock.json");
        let golden: serde_json::Value = serde_json::from_str(&text(&path)).expect("json");
        let check = || {
            run(
                &spec(),
                &args(set.path(), true),
                &registry(),
                &Archives::default(),
            )
        };
        for (pointer, value, want) in [
            ("/schema", json!(2i32), "schema is 2; want 1"),
            ("/inputs", json!({}), "inputs is empty"),
            (
                "/inputs/fixture.json",
                json!("abc"),
                "input fixture.json has no sha256",
            ),
            (
                "/packages/0/archives/0/sha256",
                json!(""),
                "package alpha has an archive with no sha256",
            ),
            (
                "/packages/0/version",
                json!(""),
                "package alpha has no version",
            ),
        ] {
            let mut damaged = golden.clone();
            *damaged.pointer_mut(pointer).expect(pointer) = value;
            let damaged = damaged.to_string();
            assert_eq!(
                Lock::from_json(&damaged).expect_err(pointer).to_string(),
                want
            );
            fs::write(&path, damaged).expect("damaged lock");
            let error = check().expect_err(pointer).to_string();
            assert!(error.contains(want), "{pointer}: {error}");
        }
        let mut foreign = golden.clone();
        foreign["ecosystem"] = json!("other");
        fs::write(&path, foreign.to_string()).expect("foreign lock");
        assert_eq!(check(), Ok(Outcome::Stale));
        fs::write(&path, golden.to_string()).expect("golden lock");
        assert_eq!(check(), Ok(Outcome::Fresh));
    }

    #[test]
    fn a_changed_url_or_version_downloads_the_archive_again() {
        let set = set();
        let archives = Archives::default();
        let first = Fixed(vec![
            package("alpha", "alpha-1.2.0.pkg"),
            package("delta", "delta-2.0.0.pkg"),
        ]);
        let _outcome =
            run(&spec(), &args(set.path(), false), &first, &archives).expect("first run");
        fs::write(set.path().join("fixture.json"), "{}").expect("manifest");
        let mut moved = package("alpha", "beta-0.4.1.pkg");
        moved.archives[0]
            .urls
            .push("https://mirror.example/alpha.pkg".to_owned());
        let mut bumped = package("delta", "delta-2.0.0.pkg");
        bumped.version = "2.0.1".to_owned();
        let second_archives = Archives::default();
        let _again = run(
            &spec(),
            &args(set.path(), false),
            &Fixed(vec![moved, bumped]),
            &second_archives,
        )
        .expect("second run");
        assert_eq!(
            second_archives.asked(),
            [
                "https://registry.example/beta-0.4.1.pkg",
                "https://registry.example/delta-2.0.0.pkg"
            ]
        );
    }

    #[test]
    fn the_bytes_do_not_depend_on_the_order_the_resolver_lists() {
        let mut alpha = package("alpha", "alpha-1.2.0.pkg");
        alpha.deps = vec!["delta".to_owned(), "beta".to_owned(), "delta".to_owned()];
        alpha.provides = vec!["b".to_owned(), "a".to_owned()];
        drop(
            alpha
                .extra
                .insert("zeta".to_owned(), serde_json::json!({"b": 1i32, "a": 2i32})),
        );
        drop(alpha.extra.insert("eta".to_owned(), serde_json::json!("x")));
        alpha.archives = vec![
            Archive {
                platform: "macos_arm64".to_owned(),
                ..archive("delta-2.0.0.pkg")
            },
            Archive {
                platform: "linux_x86_64".to_owned(),
                strip_prefix: "alpha-1.2.0".to_owned(),
                ..archive("alpha-1.2.0.pkg")
            },
        ];
        let listed = vec![
            package("delta", "delta-2.0.0.pkg"),
            alpha,
            package("beta", "beta-0.4.1.pkg"),
        ];
        let mut reversed = listed.clone();
        reversed.reverse();
        reversed[1].archives.reverse();
        let (one, two) = (set(), set());
        let _outcome = run(
            &spec(),
            &args(one.path(), false),
            &Fixed(listed),
            &Archives::default(),
        )
        .expect("listed");
        let _again = run(
            &spec(),
            &args(two.path(), false),
            &Fixed(reversed),
            &Archives::default(),
        )
        .expect("reversed");
        let bytes = text(&one.path().join("fixture.lock.json"));
        assert_eq!(bytes, text(&two.path().join("fixture.lock.json")));
        let lock = Lock::from_json(&bytes).expect("lock");
        assert_eq!(lock.to_bytes(), bytes);
        assert_eq!(lock.packages[0].deps, ["beta", "delta"]);
        assert_eq!(lock.packages[0].archives[0].platform, "linux_x86_64");
        let keys = |needle: &str| {
            bytes
                .find(needle)
                .unwrap_or_else(|| panic!("{needle} is in the lock"))
        };
        assert!(keys("\"eta\"") < keys("\"zeta\""));
        assert!(keys("\"a\": 2") < keys("\"b\": 1"));
        assert!(bytes.ends_with("}\n") && !bytes.contains('\r'));
    }

    #[test]
    fn a_mirror_is_read_when_the_first_url_fails() {
        let set = set();
        let mut alpha = package("alpha", "missing.pkg");
        alpha.archives[0]
            .urls
            .push("https://registry.example/alpha-1.2.0.pkg".to_owned());
        let _outcome = run(
            &spec(),
            &args(set.path(), false),
            &Fixed(vec![alpha]),
            &Archives::default(),
        )
        .expect("run");
        let lock = Lock::from_json(&text(&set.path().join("fixture.lock.json"))).expect("lock");
        assert_eq!(
            lock.packages[0].archives[0].sha256,
            "acf33cfbc5442b1565bc6d1ed0cfde327f3480a1f18416fdcced13de8c1e0433"
        );
    }

    fn failure(packages: Vec<Package>) -> String {
        let set = set();
        let error = run(
            &spec(),
            &args(set.path(), false),
            &Fixed(packages),
            &Archives::default(),
        )
        .expect_err("the lock step fails");
        assert!(
            !set.path().join("fixture.lock.json").exists(),
            "a failed step wrote a lock"
        );
        error.to_string()
    }

    #[test]
    fn an_unusable_closure_writes_no_lock() {
        let mut needs = package("alpha", "alpha-1.2.0.pkg");
        needs.deps = vec!["omega".to_owned()];
        let mut plain = package("alpha", "alpha-1.2.0.pkg");
        plain.archives[0].urls = vec!["http://registry.example/alpha-1.2.0.pkg".to_owned()];
        let mut bare = package("alpha", "alpha-1.2.0.pkg");
        bare.archives.clear();
        let mut twice = package("alpha", "alpha-1.2.0.pkg");
        twice.archives.push(archive("beta-0.4.1.pkg"));
        let mut short = package("alpha", "alpha-1.2.0.pkg");
        short.archives[0].sha256 = "abc".to_owned();
        let mut unversioned = package("alpha", "alpha-1.2.0.pkg");
        unversioned.version.clear();
        let mut unnamed_import = package("alpha", "alpha-1.2.0.pkg");
        unnamed_import.provides = vec!["alpha".to_owned(), String::new()];
        let mut nowhere = package("alpha", "alpha-1.2.0.pkg");
        nowhere.archives[0].urls.clear();
        let mut odd = package("alpha", "alpha-1.2.0.pkg");
        odd.archives[0].platform = "plan9".to_owned();
        for (packages, want) in [
            (
                vec![needs],
                "package alpha needs omega, which is not locked",
            ),
            (vec![plain], "want https"),
            (vec![bare], "package alpha has no archive"),
            (
                vec![twice],
                "package alpha has two archives for every platform",
            ),
            (vec![short], "want 64 hex characters"),
            (vec![odd], "unknown platform plan9"),
            (vec![unversioned], "package alpha has no version"),
            (
                vec![unnamed_import],
                "package alpha provides an empty import name",
            ),
            (vec![nowhere], "package alpha has an archive with no URL"),
            (
                vec![package("alpha", "alpha 1.2.0.pkg")],
                "\"https://registry.example/alpha 1.2.0.pkg\"; want https",
            ),
            (
                vec![
                    package("alpha", "alpha-1.2.0.pkg"),
                    package("alpha", "beta-0.4.1.pkg"),
                ],
                "package alpha is listed twice",
            ),
            (
                vec![package("alpha", "missing.pkg")],
                "package alpha 1.0.0 has no archive to read:\nhttps://registry.example/missing.pkg: HTTP 404",
            ),
        ] {
            let error = failure(packages);
            assert!(error.contains(want), "{error:?} does not hold {want:?}");
        }
    }

    #[test]
    fn package_names_stay_path_safe() {
        let problems = |name: &str| {
            let lock = Lock {
                ecosystem: "fixture".to_owned(),
                inputs: BTreeMap::new(),
                packages: vec![package(name, "alpha-1.2.0.pkg")],
                schema: 1,
            };
            lock.shape_problems()
        };
        for name in ["alpha", "@scope/a_b", "c++/d-e.f"] {
            assert_eq!(problems(name), Vec::<String>::new());
        }
        for name in [
            "", "/alpha", "alpha/", "a//b", ".", "a/./b", "../a", "a b", "a\\b",
        ] {
            assert_eq!(
                problems(name),
                [format!(
                    "package {name:?} has a name outside letters, digits, `@`, `_`, `+`, `.`, `-` and `/`"
                )]
            );
        }
    }

    #[test]
    fn a_set_without_a_manifest_fails() {
        let dir = dx_lock_testing::dir_with(&[]);
        let error = run(
            &spec(),
            &args(dir.path(), false),
            &registry(),
            &Archives::default(),
        )
        .expect_err("no manifest");
        assert!(
            error
                .to_string()
                .ends_with("has no fixture.toml or fixture.json"),
            "{error}"
        );
    }

    #[test]
    fn a_manifest_pattern_takes_every_matching_file() {
        let dir = dx_lock_testing::dir_with(&[
            ("b.fixture", "b.fixture"),
            ("a.fixture", "a.fixture"),
            ("other.txt", "other.txt"),
        ]);
        let spec = Spec {
            ecosystem: "fixture".to_owned(),
            manifest: vec!["*.fixture".to_owned()],
            state: Vec::new(),
        };
        let _outcome = run(
            &spec,
            &args(dir.path(), false),
            &Fixed(Vec::new()),
            &Archives::default(),
        )
        .expect("run");
        let lock = Lock::from_json(&text(&dir.path().join("fixture.lock.json"))).expect("lock");
        assert_eq!(
            lock.inputs.keys().collect::<Vec<_>>(),
            ["a.fixture", "b.fixture"]
        );
    }

    #[test]
    fn a_member_keeps_its_folder_and_makes_the_lock_stale() {
        let dir =
            dx_lock_testing::dir_with(&[("fixture.json", "root"), ("one/fixture.json", "member")]);
        let members = Members::default();
        let ran = |check: bool| {
            run(
                &spec(),
                &args(dir.path(), check),
                &members,
                &Archives::default(),
            )
            .expect("run")
        };
        assert_eq!(ran(false), Outcome::Written);
        assert_eq!(*members.0.borrow(), "member");
        let lock = Lock::from_json(&text(&dir.path().join("fixture.lock.json"))).expect("lock");
        assert_eq!(
            lock.inputs.keys().collect::<Vec<_>>(),
            ["fixture.json", "one/fixture.json"]
        );
        assert_eq!(ran(true), Outcome::Fresh);
        fs::write(dir.path().join("one/fixture.json"), "changed").expect("file");
        assert_eq!(ran(true), Outcome::Stale);
    }

    #[test]
    fn every_source_file_is_copied_and_digested() {
        let dir = dx_lock_testing::dir_with(&[
            ("fixture.json", "fixture.json"),
            ("b.part", "b.part"),
            ("a.part", "a.part"),
            ("other.txt", "other.txt"),
        ]);
        fs::create_dir_all(dir.path().join("d.part")).expect("directory");
        let parts = Parts::default();
        let _outcome = run(
            &spec(),
            &args(dir.path(), false),
            &parts,
            &Archives::default(),
        )
        .expect("run");
        assert_eq!(*parts.0.borrow(), ["a.part", "b.part", "fixture.json"]);
        let lock = Lock::from_json(&text(&dir.path().join("fixture.lock.json"))).expect("lock");
        assert_eq!(
            lock.inputs.keys().collect::<Vec<_>>(),
            ["a.part", "b.part", "fixture.json"]
        );
        fs::write(dir.path().join("b.part"), "changed").expect("file");
        assert_eq!(
            run(
                &spec(),
                &args(dir.path(), true),
                &parts,
                &Archives::default()
            )
            .expect("check"),
            Outcome::Stale
        );
    }

    #[test]
    fn the_flags_are_dir_and_check() {
        let parse = |args: &[&str]| Args::parse(args.iter().map(|arg| (*arg).to_owned()));
        assert_eq!(
            parse(&["--dir", SET_ROOT]),
            Ok(Args {
                check: false,
                dir: PathBuf::from(SET_ROOT),
                upgrade: Vec::new(),
                upgrade_all: false,
            })
        );
        assert_eq!(
            parse(&["--check", &format!("--dir={SET_ROOT}")]),
            Ok(Args {
                check: true,
                dir: PathBuf::from(SET_ROOT),
                upgrade: Vec::new(),
                upgrade_all: false,
            })
        );
        for (args, want) in [
            (vec!["--check"], "--dir is missing"),
            (vec!["--dir", "set"], "--dir set is not absolute"),
            (
                vec!["--dir", SET_ROOT, "--update"],
                "unknown argument --update",
            ),
            (
                vec!["--dir", SET_ROOT, "--upgrade-all", "--upgrade", "http"],
                "--upgrade-all and --upgrade cannot be combined",
            ),
        ] {
            let error = parse(&args).expect_err("rejected").to_string();
            assert!(error.starts_with(want), "{error}");
        }
    }

    fn schema_errors(lock: &serde_json::Value) -> Vec<String> {
        let schema: serde_json::Value =
            serde_json::from_str(&text(&dx_testing::env_file("LOCK_SCHEMA")))
                .expect("schema is JSON");
        let validator = draft202012::new(&schema).expect("schema compiles");
        validator
            .iter_errors(lock)
            .map(|error| format!("{}: {error}", error.instance_path()))
            .collect()
    }

    #[test]
    fn the_golden_lock_matches_the_schema() {
        let golden: serde_json::Value =
            serde_json::from_str(&text(&dx_testing::env_file("GOLDEN"))).expect("golden is JSON");
        assert_eq!(schema_errors(&golden), Vec::<String>::new());
        assert_eq!(
            Lock::from_json(&text(&dx_testing::env_file("GOLDEN")))
                .expect("golden")
                .to_bytes(),
            text(&dx_testing::env_file("GOLDEN"))
        );
    }

    #[test]
    fn the_schema_rejects_what_the_design_bans() {
        type Edit = (&'static str, fn(&mut serde_json::Value));
        let golden: serde_json::Value =
            serde_json::from_str(&text(&dx_testing::env_file("GOLDEN"))).expect("golden is JSON");
        let edits: [Edit; 11] = [
            ("no digest", |lock| {
                drop(
                    lock["packages"][0]["archives"][0]
                        .as_object_mut()
                        .expect("archive")
                        .remove("sha256"),
                );
            }),
            ("short digest", |lock| {
                lock["packages"][0]["archives"][0]["sha256"] = "abc".into();
            }),
            ("no archive", |lock| {
                lock["packages"][0]["archives"] = serde_json::json!([]);
            }),
            ("plain http", |lock| {
                lock["packages"][0]["archives"][0]["urls"][0] = "http://registry.example/a".into();
            }),
            ("unknown platform", |lock| {
                lock["packages"][0]["archives"][0]["platform"] = "plan9".into();
            }),
            ("unknown package key", |lock| {
                lock["packages"][0]["integrity"] = "sha512-x".into();
            }),
            ("unlisted extra key", |lock| {
                lock["packages"][0]["extra"] = serde_json::json!({"main": "a"});
            }),
            ("swift target without a module", |lock| {
                lock["packages"][0]["extra"] = serde_json::json!({"swift_targets": {"A": {"deps": [], "path": "p", "product_deps": [], "srcs": []}}});
            }),
            ("swift target with an unknown key", |lock| {
                lock["packages"][0]["extra"] = serde_json::json!({"swift_targets": {"A": {"deps": [], "flags": [], "module": "A", "path": "p", "product_deps": [], "srcs": []}}});
            }),
            ("no inputs", |lock| lock["inputs"] = serde_json::json!({})),
            ("another schema", |lock| lock["schema"] = 2i32.into()),
        ];
        for (name, edit) in edits {
            let mut lock = golden.clone();
            edit(&mut lock);
            assert!(
                !schema_errors(&lock).is_empty(),
                "the schema accepts a lock with {name}"
            );
        }
    }

    #[test]
    fn a_broken_lock_stops_the_run_unless_everything_is_upgraded() {
        let lock = "fixture.lock.json";
        for (bytes, reason) in [
            (
                &b"<<<<<<< HEAD\n{}\n"[..],
                "has a merge conflict marker on line 1; resolve the conflict first",
            ),
            (&b"{\"ecosystem\": "[..], "cannot read the lock"),
            (&b"\xff\xfe"[..], "cannot read the lock"),
        ] {
            for check in [false, true] {
                let set = dx_lock_testing::dir_with(&[("fixture.json", "{}")]);
                fs::write(set.path().join(lock), bytes).expect(lock);
                let parts = Parts::default();
                let error = run(
                    &spec(),
                    &args(set.path(), check),
                    &parts,
                    &Archives::default(),
                )
                .expect_err("an unreadable lock")
                .to_string();
                assert!(error.starts_with(lock), "{error}");
                assert!(error.contains(reason), "{error}");
                assert!(error.matches(reason).count() == 1, "{error}");
                assert!(!error.contains("first; resolve"), "{error}");
                assert_eq!(*parts.0.borrow(), Vec::<String>::new(), "resolved");
                assert_eq!(fs::read(set.path().join(lock)).expect(lock), bytes);
            }
            let set = dx_lock_testing::dir_with(&[("fixture.json", "{}")]);
            fs::write(set.path().join(lock), bytes).expect(lock);
            let everything = Args {
                upgrade_all: true,
                ..args(set.path(), false)
            };
            assert_eq!(
                run(
                    &spec(),
                    &everything,
                    &Parts::default(),
                    &Archives::default()
                ),
                Ok(Outcome::Written)
            );
        }
    }

    #[test]
    fn a_conflicted_input_stops_the_run_before_the_resolver() {
        let pods = "PODS:\n  - Alamofire (5.9.1)\n\n";
        let gems = "GEM\r\n  specs:\r\n    rake (13.0.6)\r\n";
        for (name, before, marker, line) in [
            ("fixture.json", "", "<<<<<<< HEAD\n{}\n", 1),
            ("fixture.part", pods, "||||||| 1a2b3c4\n", 4),
            ("fixture.state", gems, "<<<<<<<\r\n", 4),
            ("fixture.state", "=======\n", ">>>>>>> branch", 2),
        ] {
            let set = dx_lock_testing::dir_with(&[
                ("fixture.json", "{}"),
                ("fixture.part", pods),
                ("fixture.state", gems),
            ]);
            fs::write(set.path().join(name), format!("{before}{marker}")).expect(name);
            let parts = Parts::default();
            assert_eq!(
                run(
                    &spec(),
                    &args(set.path(), false),
                    &parts,
                    &Archives::default()
                ),
                Err(Error::new(format!(
                    "{name} has a merge conflict marker on line {line}; resolve the conflict first"
                )))
            );
            assert_eq!(*parts.0.borrow(), Vec::<String>::new(), "{name}: resolved");
            assert!(!set.path().join("fixture.lock.json").exists(), "{name}");
        }
        let titled = dx_lock_testing::dir_with(&[("fixture.json", "Title\n=======\n")]);
        assert_eq!(
            run(
                &spec(),
                &args(titled.path(), false),
                &Parts::default(),
                &Archives::default()
            ),
            Ok(Outcome::Written)
        );
    }

    #[test]
    fn the_schema_accepts_each_extra() {
        let golden: serde_json::Value =
            serde_json::from_str(&text(&dx_testing::env_file("GOLDEN"))).expect("golden is JSON");
        for extra in [
            serde_json::json!({
                "composer_duplicate_classes": ["Both"],
                "composer_functions": [],
                "composer_manifest": {"name": "acme/one", "type": "library"},
            }),
            serde_json::json!({
                "fpm_branch": "main",
                "fpm_defines": ["MAXRANK=7"],
                "fpm_include_dirs": ["include", "extra/include"],
                "fpm_libs": ["blas"],
                "fpm_preprocess": true,
                "fpm_source_dir": "src",
            }),
            serde_json::json!({
                "swift_c_standard": null,
                "swift_cxx_standard": "c++20",
                "swift_declared_traits": {"Quiet": [], "default": ["Quiet"]},
                "swift_requests": {"b": [{"name": "Quiet", "traits": ["Fast"]}]},
                "swift_resources": {"A": {"resources": ["Sources/A/a.json"], "copied_resources": ["Sources/A/b"]}},
                "swift_products": {"A": ["A"]},
                "swift_targets": {"A": {"deps": [], "module": "A", "path": "Sources/A", "product_deps": ["b:B"], "srcs": ["Sources/A/a.swift"]}},
            }),
        ] {
            let mut lock = golden.clone();
            lock["packages"][0]["extra"] = extra;
            assert_eq!(schema_errors(&lock), Vec::<String>::new());
        }
    }

    #[test]
    fn upgrade_flags_collect_package_names() {
        let parse = |args: &[&str]| Args::parse(args.iter().map(|arg| (*arg).to_owned()));
        let args = parse(&["--dir", SET_ROOT, "--upgrade", "a/b", "--upgrade=c/d"]).expect("args");
        assert_eq!(args.upgrade, ["a/b", "c/d"]);
    }
}
