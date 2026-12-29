#[cfg(test)]
mod tests {
    use core::cell::RefCell;
    use core::iter;
    use dx_version_order as _;
    use md5 as _;
    use serde_json::{Value, json};
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::io;
    use std::path::Path;

    use dx_lock::{Args, Download, Error, Lock, Outcome, Resolver as _, Scratch, Spec};
    use dx_lock_testing::NoFetch;
    use php_lock::Php;

    const FACTORY_ZIP: &str = "https://example.com/zipball/factory.zip";
    const MESSAGE_ZIP: &str = "https://example.com/zipball/message.zip";

    const PHP: &str = "8.4.2";

    const MANIFEST: &str = "{\n    \"name\": \"rules-dx/app\",\n    \"require\": {\n        \"php\": \">=8.1\",\n        \"psr/http-factory\": \"^1.1\"\n    }\n}\n";

    struct Remote(RefCell<Vec<String>>);

    impl Download for Remote {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.0.borrow_mut().push(url.to_owned());
            match url {
                "https://repo.packagist.org/p2/psr/http-factory.json" => Ok(factory().into_bytes()),
                "https://repo.packagist.org/p2/psr/http-message.json" => Ok(message().into_bytes()),
                FACTORY_ZIP => read("FACTORY"),
                MESSAGE_ZIP => read("MESSAGE"),
                other => Err(Error::new(format!("unexpected download of {other}"))),
            }
        }
    }

    struct Catalog<'files>(&'files [(&'files str, Value)]);

    impl Download for Catalog<'_> {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            if url.starts_with("https://example.com/") {
                let failed = |error: io::Error| Error::new(error.to_string());
                let mut writer = dx_archive_testing::RawZip::new();
                writer.add_file("src/A.php", b"<?php").map_err(failed)?;
                return writer.finish().map_err(failed);
            }
            let name = url
                .strip_prefix("https://repo.packagist.org/p2/")
                .and_then(|rest| rest.strip_suffix(".json"))
                .ok_or_else(|| Error::new(format!("unexpected download of {url}")))?;
            let releases = self
                .0
                .iter()
                .find(|entry| entry.0 == name)
                .map(|entry| &entry.1)
                .ok_or_else(|| Error::missing("not found"))?;
            if releases.is_null() {
                return Err(Error::new("timed out"));
            }
            Ok(json!({"packages": {name: releases}})
                .to_string()
                .into_bytes())
        }
    }

    struct Archives<'files> {
        catalog: Catalog<'files>,
        fetched: RefCell<Vec<String>>,
        members: &'files [(&'files str, &'files [(&'files str, &'files str)])],
    }

    impl Download for Archives<'_> {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            let Some(name) = url
                .strip_prefix("https://example.com/")
                .and_then(|rest| rest.strip_suffix(".zip"))
            else {
                return self.catalog.bytes(url);
            };
            self.fetched.borrow_mut().push(name.to_owned());
            let (_, members) = self
                .members
                .iter()
                .find(|entry| entry.0 == name)
                .ok_or_else(|| Error::missing("not found"))?;
            let failed = |error: io::Error| Error::new(error.to_string());
            let mut writer = dx_archive_testing::RawZip::new();
            for (member, source) in *members {
                writer.add_file(member, source.as_bytes()).map_err(failed)?;
            }
            writer.finish().map_err(failed)
        }
    }

    struct UnsafeArchive;

    impl Download for UnsafeArchive {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            match url {
                FACTORY_ZIP | MESSAGE_ZIP => {
                    let failed = |error: io::Error| Error::new(error.to_string());
                    let mut writer = dx_archive_testing::RawZip::new();
                    writer.add_file("../composer.json", b"{}").map_err(failed)?;
                    writer.finish().map_err(failed)
                }
                other => Remote(RefCell::default()).bytes(other),
            }
        }
    }

    fn factory() -> String {
        format!(
            "{{\"minified\":\"composer/2.0\",\"packages\":{{\"psr/http-factory\":[\
         {{\"name\":\"psr/http-factory\",\"version\":\"2.0.0-beta1\",\"version_normalized\":\"2.0.0.0-beta1\",\"require\":{{\"psr/http-message\":\"^2.0\"}},\"dist\":{{\"url\":\"{FACTORY_ZIP}\",\"type\":\"zip\"}}}},\
         {{\"version\":\"1.1.0\",\"version_normalized\":\"1.1.0.0\",\"require\":{{\"php\":\">=7.1\",\"psr/http-message\":\"^1.0 || ^2.0\"}},\"autoload\":{{\"psr-4\":{{\"Psr\\\\Http\\\\Message\\\\\":\"src/\"}}}}}},\
         {{\"version\":\"1.0.2\",\"version_normalized\":\"1.0.2.0\",\"autoload\":\"__unset\"}}]}}}}"
        )
    }

    fn message() -> String {
        format!(
            "{{\"minified\":\"composer/2.0\",\"packages\":{{\"psr/http-message\":[\
         {{\"name\":\"psr/http-message\",\"version\":\"2.0\",\"version_normalized\":\"2.0.0.0\",\"dist\":{{\"url\":\"{MESSAGE_ZIP}\",\"type\":\"zip\"}}}},\
         {{\"version\":\"1.1\",\"version_normalized\":\"1.1.0.0\"}}]}}}}"
        )
    }

    fn read(name: &str) -> Result<Vec<u8>, Error> {
        fs::read(dx_testing::env_file(name)).map_err(|error| Error::new(error.to_string()))
    }

    fn set(manifest: &str) -> dx_lock_testing::TempDir {
        let hub = dx_families::hub("composer").expect("composer is registered");
        dx_lock_testing::dir_with(&[(&hub.manifest, manifest)])
    }

    fn lock(dir: &Path, remote: &dyn Download) -> Result<Outcome, Error> {
        let hub = dx_families::hub("composer").expect("composer is registered");
        let spec = Spec::from(hub);
        let php = pinned(PHP);
        let resolver = Php::new(&spec, php.path().join("php_version"), remote);
        dx_lock_testing::lock(&spec, dir, &resolver, &NoFetch)
    }

    fn pinned(version: &str) -> dx_lock_testing::TempDir {
        dx_lock_testing::dir_with(&[("php_version", version)])
    }

    fn archives(remote: &Remote) -> Vec<String> {
        remote
            .0
            .borrow()
            .iter()
            .filter(|url| url.contains("/zipball/"))
            .cloned()
            .collect()
    }

    #[test]
    fn a_manifest_writes_the_golden_lock_and_state() {
        let dir = set(MANIFEST);
        let remote = Remote(RefCell::default());
        assert_eq!(lock(dir.path(), &remote), Ok(Outcome::Written));
        assert_eq!(archives(&remote), [FACTORY_ZIP, MESSAGE_ZIP]);
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &dir.path().join("composer.lock.json"),
            "php/private/tools/lock/testdata/golden.lock.json",
        );
        dx_lock_testing::assert_golden(
            "GOLDEN_STATE",
            &dir.path().join("composer.lock"),
            "php/private/tools/lock/testdata/golden.composer.lock",
        );
    }

    #[test]
    fn the_content_hash_is_the_one_composer_computes() {
        for (manifest, hash) in [
            (
                r#"{"require": {"psr/http-message": "^2.0", "php": ">=8.1", "psr/http-factory": "^1.1"}}"#,
                "4693a6bd46ce1573caab5aace369e637",
            ),
            (
                r#"{"version": "1.0", "name": "acme/app", "require": {"psr/http-factory": "^1.1"}, "extra": {"z": {}, "a": [1, true, null, 1.5, []], "text": "Blåbær 🫐 a/b \"q\" \n"}}"#,
                "2290c70befe6d2d6f2b7d6a8613af294",
            ),
            (
                r#"{"type": "project", "config": {"sort-packages": true, "platform": {"php": "8.4.2", "ext-intl": "1"}}, "prefer-stable": true, "require": {"psr/http-factory": "^1.1"}}"#,
                "20be3fe466d3a3e8c881a6cfd8c574ef",
            ),
        ] {
            let dir = set(manifest);
            let _outcome = lock(dir.path(), &Remote(RefCell::default())).expect("lock");
            let state = fs::read(dir.path().join("composer.lock")).expect("composer.lock");
            let state: Value = serde_json::from_slice(&state).expect("json");
            assert_eq!(state["content-hash"], hash, "{manifest}");
        }
    }

    #[test]
    fn an_unchanged_package_is_not_downloaded_again() {
        let dir = set(MANIFEST);
        let _outcome = lock(dir.path(), &Remote(RefCell::default())).expect("first lock");
        fs::write(
            dir.path().join("composer.json"),
            MANIFEST.replace("    ", "  "),
        )
        .expect("edit");
        let remote = Remote(RefCell::default());
        assert_eq!(lock(dir.path(), &remote), Ok(Outcome::Written));
        assert_eq!(archives(&remote), Vec::<String>::new());
    }

    #[test]
    fn an_upgrade_that_moves_nothing_downloads_no_package() {
        let dir = set(MANIFEST);
        let _outcome = lock(dir.path(), &Remote(RefCell::default())).expect("first lock");
        let files = ["composer.lock", "composer.lock.json"].map(|name| dir.path().join(name));
        let before = files.each_ref().map(|path| fs::read(path).expect("locked"));
        let spec = Spec::from(dx_families::hub("composer").expect("composer is registered"));
        let php = pinned(PHP);
        let remote = Remote(RefCell::default());
        let args = Args {
            upgrade_all: true,
            ..dx_lock_testing::args(dir.path(), false)
        };
        let resolver = Php::new(&spec, php.path().join("php_version"), &remote);
        assert_eq!(
            dx_lock::run(&spec, &args, &resolver, &NoFetch),
            Ok(Outcome::Written)
        );
        assert_eq!(archives(&remote), Vec::<String>::new());
        let after = files.each_ref().map(|path| fs::read(path).expect("locked"));
        assert_eq!(after, before);
    }

    #[test]
    fn the_first_lock_keeps_the_versions_of_a_composer_lock() {
        let release = |version: &str| {
            json!({
                "version": version,
                "dist": {"type": "zip", "url": format!("https://example.com/{version}.zip")},
            })
        };
        let releases = json!([release("2.1.0"), release("2.0.0"), release("1.0.0")]);
        let files = ["a/one", "a/two", "a/three", "a/new"].map(|name| (name, releases.clone()));
        let manifest = json!({
            "require": {"a/one": "*", "a/two": "^2.0", "a/new": "*"},
            "require-dev": {"a/three": "*"},
        });
        let state = json!({
            "packages": [
                {"name": "A/One", "version": "v1.0.0"},
                {"name": "a/two", "version": "1.0.0"},
            ],
            "packages-dev": [{"name": "a/three", "version": "2.0.0"}],
        });
        let hub = dx_families::hub("composer").expect("composer is registered");
        let spec = Spec::from(hub);
        let php = pinned(PHP);
        let remote = Catalog(&files);
        let resolver = Php::new(&spec, php.path().join("php_version"), &remote);
        for (upgrade_all, upgrade, want) in [
            (false, vec![], ["2.1.0", "1.0.0", "2.0.0", "2.1.0"]),
            (
                false,
                vec!["a/one".to_owned()],
                ["2.1.0", "2.1.0", "2.0.0", "2.1.0"],
            ),
            (true, vec![], ["2.1.0"; 4]),
        ] {
            let dir = set(&manifest.to_string());
            fs::write(dir.path().join("composer.lock"), state.to_string()).expect("composer.lock");
            let args = Args {
                upgrade,
                upgrade_all,
                ..dx_lock_testing::args(dir.path(), false)
            };
            assert_eq!(
                dx_lock::run(&spec, &args, &resolver, &NoFetch),
                Ok(Outcome::Written)
            );
            let text = fs::read_to_string(dir.path().join("composer.lock.json")).expect("lock");
            let versions: Vec<String> = Lock::from_json(&text)
                .expect("json")
                .packages
                .into_iter()
                .map(|package| package.version)
                .collect();
            assert_eq!(versions, want, "{args:?}");
        }
    }

    struct Published<'text>(&'text str);

    impl Download for Published<'_> {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            if url.ends_with("/acme/kit.json") {
                Ok(self.0.as_bytes().to_vec())
            } else if url.ends_with("/acme/base.json") {
                Ok(BASE.as_bytes().to_vec())
            } else {
                Catalog(&[]).bytes(url)
            }
        }
    }

    const BASE: &str = r#"{"packages": {"acme/base": [{"dist": {"shasum": "", "type": "zip", "reference": "b1", "url": "https://example.com/base.zip"}, "version": "1.0.0", "uid": 7, "version_normalized": "1.0.0.0", "name": "acme/base", "type": "library", "published-time": "2026-02-02T00:00:00+00:00", "time": "2026-02-01T00:00:00+00:00"}]}}"#;

    const KIT: &str = r#"{"minified": "composer/2.0", "packages": {"acme/kit": [
        {"version": "1.1.0", "name": "acme/kit", "abandoned": "acme/new", "homepage": "",
         "keywords": ["web", "Kit", "api"], "description": "Blåbær 🫐 a/b\u2028\"q\"",
         "source": {"url": "https://example.com/kit.git", "type": "git", "reference": "k2"},
         "dist": {"url": "https://example.com/kit-2.zip", "type": "zip", "shasum": "", "reference": "k2"},
         "type": "library", "support": {"source": "https://example.com/kit", "issues": "https://example.com/issues"},
         "autoload": {"psr-4": {"Kit\\": "src/"}, "files": ["b.php", "a.php"]},
         "extra": {"z": {}, "a": [], "depth": {"y": 1, "b": [true, null]}},
         "require": {"php": ">=8.1", "acme/base": "^1.0"}, "require-dev": {"dev/z": "*", "Dev/A": "*"}, "suggest": {"b/b": "Two", "a/a": "One"},
         "time": "2026-03-01T00:00:00+00:00", "published-time": "2026-03-02T00:00:00+00:00", "funding": []},
        {"version": "1.0.0", "abandoned": "__unset", "source": "__unset",
         "dist": {"url": "https://example.com/kit-1.zip", "type": "zip", "shasum": "", "reference": "k1"},
         "time": "2026-01-01T00:00:00+00:00", "published-time": "2026-01-02T00:00:00+00:00"}
    ]}}"#;

    const COMPOSER_LOCK: &str = r#"{
    "_readme": [
        "This file locks the dependencies of your project to a known state",
        "Read more about it at https://getcomposer.org/doc/01-basic-usage.md#installing-dependencies",
        "This file is @generated automatically"
    ],
    "content-hash": "HASH",
    "packages": [
        {
            "name": "acme/base",
            "version": "1.0.0",
            "dist": {
                "type": "zip",
                "url": "https://example.com/base.zip",
                "reference": "b1",
                "shasum": ""
            },
            "type": "library",
            "notification-url": "https://packagist.org/downloads/",
            "time": "2026-02-01T00:00:00+00:00"
        },
        {
            "name": "acme/kit",
            "version": "1.0.0",
            "dist": {
                "type": "zip",
                "url": "https://example.com/kit-1.zip",
                "reference": "k1",
                "shasum": ""
            },
            "require": {
                "acme/base": "^1.0",
                "php": ">=8.1"
            },
            "require-dev": {
                "dev/a": "*",
                "dev/z": "*"
            },
            "suggest": {
                "a/a": "One",
                "b/b": "Two"
            },
            "type": "library",
            "extra": {
                "z": [],
                "a": [],
                "depth": {
                    "y": 1,
                    "b": [
                        true,
                        null
                    ]
                }
            },
            "autoload": {
                "psr-4": {
                    "Kit\\": "src/"
                },
                "files": [
                    "b.php",
                    "a.php"
                ]
            },
            "notification-url": "https://packagist.org/downloads/",
            "description": "Blåbær 🫐 a/b\u2028\"q\"",
            "keywords": [
                "Kit",
                "api",
                "web"
            ],
            "support": {
                "source": "https://example.com/kit",
                "issues": "https://example.com/issues"
            },
            "time": "2026-01-01T00:00:00+00:00"
        }
    ],
    "packages-dev": [],
    "aliases": [],
    "minimum-stability": "stable",
    "stability-flags": {},
    "prefer-stable": true,
    "prefer-lowest": false,
    "platform": {
        "php": ">=8.2",
        "ext-ctype": "*"
    },
    "platform-dev": {},
    "platform-overrides": {
        "php": "8.4.1",
        "ext-intl": "1"
    },
    "plugin-api-version": "2.9.0"
}
"#;

    fn replaced(text: &str, changes: &[(&str, &str)]) -> String {
        changes.iter().fold(text.to_owned(), |text, (old, new)| {
            assert!(text.contains(old), "{old}");
            text.replace(old, new)
        })
    }

    #[test]
    fn a_lock_that_composer_wrote_changes_only_where_a_version_does() {
        let manifest = r#"{"prefer-stable": true, "config": {"platform": {"php": "8.4.1", "ext-intl": "1"}}, "require": {"php": ">=8.2", "ext-ctype": "*", "acme/kit": "^1.0"}}"#;
        let hub = dx_families::hub("composer").expect("composer is registered");
        let spec = Spec::from(hub);
        let php = pinned(PHP);
        let remote = Published(KIT);
        let resolver = Php::new(&spec, php.path().join("php_version"), &remote);
        let dir = set(manifest);
        let state = dir.path().join("composer.lock");
        let _outcome = lock(dir.path(), &remote).expect("lock");
        let first: Value =
            serde_json::from_slice(&fs::read(&state).expect("composer.lock")).expect("json");
        let hash = first["content-hash"].as_str().expect("hash");
        let written = replaced(COMPOSER_LOCK, &[("HASH", hash)]);
        let dated = [
            ("\"2.9.0\"", "\"2.11.0\""),
            (
                "\"time\": \"2026-02-01T00:00:00+00:00\"",
                "\"time\": \"2026-02-01T00:00:00+00:00\",\n            \"published-time\": \"2026-02-02T00:00:00+00:00\"",
            ),
            (
                "\"time\": \"2026-01-01T00:00:00+00:00\"",
                "\"time\": \"2026-01-01T00:00:00+00:00\",\n            \"published-time\": \"2026-01-02T00:00:00+00:00\"",
            ),
        ];
        let newer = [
            (
                "\"acme/kit\",\n            \"version\": \"1.0.0\",",
                "\"acme/kit\",\n            \"version\": \"1.1.0\",\n            \"source\": {\n                \"type\": \"git\",\n                \"url\": \"https://example.com/kit.git\",\n                \"reference\": \"k2\"\n            },",
            ),
            ("kit-1.zip", "kit-2.zip"),
            ("\"k1\"", "\"k2\""),
            (
                "\"time\": \"2026-01-01T00:00:00+00:00\"",
                "\"abandoned\": \"acme/new\",\n            \"time\": \"2026-03-01T00:00:00+00:00\"",
            ),
        ];
        let dated = replaced(&written, &dated);
        for (before, upgrade, want) in [
            (&written, vec![], written.clone()),
            (&dated, vec![], dated.clone()),
            (
                &written,
                vec!["acme/kit".to_owned()],
                replaced(&written, &newer),
            ),
        ] {
            fs::remove_file(dir.path().join("composer.lock.json")).expect("no older lock");
            fs::write(&state, before).expect("composer.lock");
            let args = Args {
                upgrade,
                ..dx_lock_testing::args(dir.path(), false)
            };
            assert_eq!(
                dx_lock::run(&spec, &args, &resolver, &NoFetch),
                Ok(Outcome::Written)
            );
            let after = fs::read_to_string(&state).expect("composer.lock");
            assert_eq!(after, want, "{args:?}");
        }
    }

    fn provides(dir: &Path) -> BTreeMap<String, Vec<String>> {
        let text = fs::read_to_string(dir.join("composer.lock.json")).expect("lock");
        Lock::from_json(&text)
            .expect("json")
            .packages
            .into_iter()
            .map(|package| (package.name, package.provides))
            .collect()
    }

    #[test]
    fn a_shared_namespace_is_locked_as_the_classes_of_each_package() {
        let package = |file: &str, psr4: Value| {
            json!([{
                "version": "1.0.0",
                "dist": {"type": "zip", "url": format!("https://example.com/{file}.zip")},
                "autoload": {"psr-4": psr4},
            }])
        };
        let files = [
            (
                "a/one",
                package(
                    "one",
                    json!({"Shared\\": ["src/", "./more"], "One\\": "own"}),
                ),
            ),
            ("a/two", package("two", json!({"Shared\\": ""}))),
            ("a/three", package("three", json!({"Three\\": "src"}))),
        ];
        let remote = Archives {
            catalog: Catalog(&files),
            fetched: RefCell::default(),
            members: &[
                (
                    "one",
                    &[
                        ("top/src/A.php", "<?php"),
                        ("top/src/Deep/B.php", "<?php"),
                        ("top/src/notes.txt", "<?php"),
                        ("top/src/not-a-class.php", "<?php"),
                        ("top/more/C.php", "<?php"),
                        ("top/own/D.php", "<?php"),
                        ("top/srcs/E.php", "<?php"),
                    ],
                ),
                ("two", &[("F.php", "<?php"), ("lib/G.php", "<?php")]),
                ("three", &[("src/H.php", "<?php")]),
            ],
        };
        let manifest = |names: &[&str]| {
            let require: BTreeMap<&str, &str> = names.iter().map(|name| (*name, "^1.0")).collect();
            json!({"require": require}).to_string()
        };
        let one = ["One", "Shared\\A", "Shared\\C", "Shared\\Deep\\B"].as_slice();
        let two = ["Shared\\F", "Shared\\lib\\G"].as_slice();
        let dir = set("{}");
        for (names, want, fetched) in [
            (
                ["a/one", "a/three"].as_slice(),
                [["One", "Shared"].as_slice(), &["Three"]].as_slice(),
                ["one", "three"].as_slice(),
            ),
            (
                &["a/one", "a/two", "a/three"],
                &[one, &["Three"], two],
                &["one", "two"],
            ),
            (&["a/one", "a/two"], &[one, two], &[]),
            (&["a/two"], &[&["Shared"]], &[]),
        ] {
            fs::write(dir.path().join("composer.json"), manifest(names)).expect("edit");
            remote.fetched.borrow_mut().clear();
            assert_eq!(lock(dir.path(), &remote), Ok(Outcome::Written), "{names:?}");
            assert_eq!(
                provides(dir.path()).into_values().collect::<Vec<_>>(),
                want,
                "{names:?}"
            );
            assert_eq!(*remote.fetched.borrow(), fetched, "{names:?}");
        }
    }

    fn autoloading(name: &str, autoload: &Value, require: &Value) -> Value {
        json!([{
            "version": "1.0.0",
            "dist": {"type": "zip", "url": format!("https://example.com/{name}.zip")},
            "autoload": autoload,
            "require": require,
        }])
    }

    fn classmap_of(autoload: &Value, members: &[(&str, &str)]) -> Vec<String> {
        let remote = Archives {
            catalog: Catalog(&[("a/one", autoloading("one", autoload, &json!({})))]),
            fetched: RefCell::default(),
            members: &[("one", members)],
        };
        let dir = set(r#"{"require": {"a/one": "^1.0"}}"#);
        assert_eq!(lock(dir.path(), &remote), Ok(Outcome::Written));
        provides(dir.path()).remove("a/one").expect("a/one")
    }

    #[test]
    fn a_classmap_is_locked_as_the_classes_its_files_declare() {
        for (source, want) in [
            (
                "<?php final class A {} interface B extends C {} trait D {} enum E: int {} abstract class F extends G {} readonly class H implements I {}",
                ["A", "B", "D", "E", "F", "H"].as_slice(),
            ),
            (
                "<?php namespace X\\Y; class A {} namespace Z { CLASS B {} } namespace { class C {} }",
                &["C", "X\\Y\\A", "Z\\B"],
            ),
            (
                "<?php if (\\PHP_VERSION_ID < 80600) {\n    enum SortDirection\n    {\n        case Ascending;\n    }\n}",
                &["SortDirection"],
            ),
            (
                "<?php // class A {}\n# class B {}\n/* class C {} */ #[Attr] class D {} // ?> class E {} <?php class F {}",
                &["D", "F"],
            ),
            ("<?php class /* the */ A // name\n{}", &["A"]),
            (
                r#"<?php $a = 'class A {} \' class B {}'; $b = "class C {} \" class D {}"; $c = `class E {}`; class F {}"#,
                &["F"],
            ),
            (
                r#"<?php $a = "{$b["class A {}"]} class B {} ${c["}"]} class C {}"; class D {}"#,
                &["D"],
            ),
            (
                "<?php $a = <<<EOT\nclass A {} {$b['EOT']}\n  EOTS class B {}\n  EOT . 'x'; class C {}",
                &["C"],
            ),
            (
                "<?php f(<<<'EOT'\n{$ class A {} \\\nEOT, <<<\"END\"\nEND); class B {}",
                &["B"],
            ),
            (
                "<?php echo A::class; $b->class; $class = 1; new class extends C {}; new class {}; function enum(): D {} f(class: 1); class E { function trait() {} }",
                &["E"],
            ),
            (
                "class A {} <?xml class B {} ?> <?= 1 ?> class C {} <?php class D {}",
                &["D"],
            ),
            (
                "<?php namespace\\f(); class A {} __halt_compiler(); class B {}",
                &["A"],
            ),
            (
                "<?php class Enum {} enum Class_: string {}",
                &["Class_", "Enum"],
            ),
            ("<?php $a = 'class A {}", &[]),
            ("", &[]),
        ] {
            assert_eq!(
                classmap_of(&json!({"classmap": ["src"]}), &[("top/src/a.php", source)]),
                want,
                "{source}"
            );
        }
    }

    #[test]
    fn the_functions_of_files_that_composer_always_loads_are_locked() {
        let members: &[(&str, &[(&str, &str)])] = &[
            (
                "one",
                &[
                    (
                        "top/lib/functions.php",
                        "<?php namespace { if (!function_exists('dump')) { function dump(): void {} } function &reference() {} } namespace One { use function strlen; function named() { return function () {}; } }",
                    ),
                    (
                        "top/lib/classes.php",
                        "<?php class A { function a() { $this->function(1); } } new class(function () { return 1; }) extends B { function b() {} }; $c = A::class; interface I { function c(); } FUNCTION last($f = fn() => 1) {}",
                    ),
                    ("top/lib/other.php", "<?php function other() {}"),
                ],
            ),
            ("two", &[("top/a.php", "<?php function unused() {}")]),
        ];
        let files = json!({"files": ["lib/functions.php", "./lib/classes.php"]});
        let remote = Archives {
            catalog: Catalog(&[
                ("a/one", autoloading("one", &files, &json!({}))),
                (
                    "a/two",
                    autoloading("two", &json!({"classmap": ["a.php"]}), &json!({})),
                ),
            ]),
            fetched: RefCell::default(),
            members,
        };
        let dir = set(r#"{"require": {"a/one": "^1.0", "a/two": "^1.0"}}"#);
        assert_eq!(lock(dir.path(), &remote), Ok(Outcome::Written));
        let text = fs::read_to_string(dir.path().join("composer.lock.json")).expect("lock");
        let functions: Vec<Value> = Lock::from_json(&text)
            .expect("json")
            .packages
            .iter()
            .map(|package| package.extra["composer_functions"].clone())
            .collect();
        assert_eq!(
            functions,
            [
                json!(["One\\named", "dump", "last", "reference"]),
                json!([])
            ]
        );
    }

    #[test]
    fn a_classmap_reads_its_own_files_and_folders() {
        let files = [
            ("top/One.php", "<?php class One {}"),
            ("top/One.phpt", "<?php class Phpt {}"),
            ("top/lib/Two.inc", "<?php class Two {}"),
            ("top/lib/deep/Three.php", "<?php class Three {}"),
            ("top/lib/deep/.hidden/Four.php", "<?php class Four {}"),
            ("top/library/Five.php", "<?php class Five {}"),
            ("top/addons/a/lib/Six.php", "<?php class Six {}"),
        ];
        for (autoload, want) in [
            (json!({"classmap": ["lib/"]}), ["Three", "Two"].as_slice()),
            (
                json!({"classmap": ["./One.php", "lib/deep"]}),
                &["One", "Three"],
            ),
            (json!({"classmap": ["addons/*/lib/"]}), &["Six"]),
            (
                json!({"classmap": [""]}),
                &["Five", "One", "Six", "Three", "Two"],
            ),
            (
                json!({"classmap": ["."], "exclude-from-classmap": ["/lib/", "One.ph"]}),
                &["Five", "One", "Six"],
            ),
            (
                json!({"classmap": ["."], "exclude-from-classmap": ["**/deep", "*/a", "lib*/Five.php"]}),
                &["One", "Two"],
            ),
            (
                json!({"classmap": ["."], "exclude-from-classmap": ["*/Three.php"]}),
                &["Five", "One", "Six", "Three", "Two"],
            ),
            (json!({"exclude-from-classmap": ["lib"]}), &[]),
        ] {
            assert_eq!(classmap_of(&autoload, &files), want, "{autoload}");
        }
    }

    #[test]
    fn a_class_below_a_namespace_of_its_package_is_not_listed() {
        assert_eq!(
            classmap_of(
                &json!({"psr-4": {"Own\\": ""}, "classmap": ["stubs"]}),
                &[(
                    "top/stubs/a.php",
                    "<?php namespace Own { class A {} } namespace Owner { class B {} } namespace { class Own {} class C {} }"
                )],
            ),
            ["C", "Own", "Owner\\B"]
        );
    }

    #[test]
    fn a_class_of_several_packages_is_locked_for_one() {
        let classmap =
            |name: &str, require: &Value| autoloading(name, &json!({"classmap": ["src"]}), require);
        let files = [
            ("a/base", classmap("base", &json!({}))),
            ("a/user", classmap("user", &json!({"a/base": "^1.0"}))),
            ("a/peer", classmap("peer", &json!({}))),
            (
                "a/psr",
                autoloading("psr", &json!({"psr-4": {"Psr\\": "src"}}), &json!({})),
            ),
        ];
        let remote = Archives {
            catalog: Catalog(&files),
            fetched: RefCell::default(),
            members: &[
                (
                    "base",
                    &[(
                        "top/src/a.php",
                        "<?php namespace { class Both {} class Base {} } namespace Psr { class A {} class B {} }",
                    )],
                ),
                ("user", &[("top/src/a.php", "<?php class Both {}")]),
                (
                    "peer",
                    &[("top/src/a.php", "<?php class Both {} class Psr {}")],
                ),
                ("psr", &[("top/src/A.php", "<?php")]),
            ],
        };
        let dir = set("{}");
        let base = ["Base", "Psr\\A", "Psr\\B"].as_slice();
        for (names, want, fetched) in [
            (
                ["a/base"].as_slice(),
                [["Base", "Both", "Psr\\A", "Psr\\B"].as_slice()].as_slice(),
                ["base"].as_slice(),
            ),
            (&["a/user"], &[base, &["Both"]], &["user"]),
            (
                &["a/peer", "a/user"],
                &[base, &["Psr"], &["Both"]],
                &["peer"],
            ),
            (&["a/peer", "a/base"], &[base, &["Both", "Psr"]], &[]),
            (&["a/base"], &[&["Base", "Both", "Psr\\A", "Psr\\B"]], &[]),
            (
                &["a/base", "a/psr"],
                &[&["Base", "Both", "Psr\\B"], &["Psr"]],
                &["psr"],
            ),
            (
                &["a/base", "a/peer", "a/psr"],
                &[&["Base", "Psr\\B"], &["Both", "Psr"], &["Psr\\A"]],
                &["peer", "psr"],
            ),
            (&["a/base"], &[&["Base", "Both", "Psr\\A", "Psr\\B"]], &[]),
        ] {
            let require: BTreeMap<&str, &str> = names.iter().map(|name| (*name, "^1.0")).collect();
            let manifest = json!({"require": require}).to_string();
            fs::write(dir.path().join("composer.json"), &manifest).expect("edit");
            remote.fetched.borrow_mut().clear();
            assert_eq!(lock(dir.path(), &remote), Ok(Outcome::Written), "{names:?}");
            let kept = provides(dir.path());
            assert_eq!(kept.values().collect::<Vec<_>>(), want, "{names:?}");
            assert_eq!(*remote.fetched.borrow(), fetched, "{names:?}");
            let fresh = set(&manifest);
            assert_eq!(lock(fresh.path(), &remote), Ok(Outcome::Written));
            assert_eq!(provides(fresh.path()), kept, "{names:?}");
        }
    }

    #[test]
    fn a_branch_or_prerelease_in_the_manifest_names_the_requirement() {
        for (range, why) in [
            (
                "dev-main",
                "\"dev-main\" is a branch, and only stable releases lock",
            ),
            (
                "^1.1@dev",
                "\"^1.1@dev\" asks for dev versions, and only stable releases lock",
            ),
            (
                "^1.0.x-dev",
                "\"^1.0.x-dev\" asks for dev versions, and only stable releases lock",
            ),
            (
                "^1.1@alpha",
                "\"^1.1@alpha\" asks for alpha versions, and only stable releases lock",
            ),
            (
                "^1.1@beta",
                "\"^1.1@beta\" asks for beta versions, and only stable releases lock",
            ),
            (
                "^1.1@RC",
                "\"^1.1@RC\" asks for RC versions, and only stable releases lock",
            ),
            (
                "^1.1-beta1",
                "\"^1.1-beta1\" asks for beta versions, and only stable releases lock",
            ),
            (
                "^1.0 || 2.0.0-RC1",
                "\"^1.0 || 2.0.0-RC1\" asks for RC versions, and only stable releases lock",
            ),
        ] {
            let dir = set(&MANIFEST.replace("^1.1", range));
            let error = lock(dir.path(), &Remote(RefCell::default())).expect_err(range);
            assert_eq!(
                error.to_string(),
                format!("the root requires psr/http-factory: {why}")
            );
        }
    }

    fn release(version: &str, more: Value) -> Value {
        let mut entry = json!({
            "version": version,
            "dist": {"type": "zip", "url": format!("https://example.com/{version}.zip")},
        });
        if let (Some(all), Value::Object(fields)) = (entry.as_object_mut(), more) {
            all.extend(fields);
        }
        entry
    }

    fn locked(dir: &Path) -> Vec<(String, String, bool)> {
        let text = fs::read_to_string(dir.join("composer.lock.json")).expect("lock");
        Lock::from_json(&text)
            .expect("json")
            .packages
            .into_iter()
            .map(|package| (package.name, package.version, package.dev))
            .collect()
    }

    #[test]
    fn a_vendor_that_starts_like_a_platform_package_is_locked() {
        let releases = ["composer-unused/contracts", "ext-tools/a", "lib-tools/b"]
            .map(|name| (name, json!([release("1.0.0", json!({}))])));
        for &(name, _) in &releases {
            let dir = set(&json!({"require": {name: "^1.0", "ext-json": "*"}}).to_string());
            assert_eq!(
                lock(dir.path(), &Catalog(&releases)),
                Ok(Outcome::Written),
                "{name}"
            );
            assert_eq!(
                locked(dir.path()),
                [(name.to_owned(), "1.0.0".to_owned(), false)]
            );
        }
    }

    #[test]
    fn only_packages_that_production_does_not_reach_are_dev() {
        let catalog = Catalog(&[
            (
                "acme/app",
                json!([release(
                    "1.0.0",
                    json!({"require": {"acme/shared": "^1.0"}})
                )]),
            ),
            ("acme/shared", json!([release("1.0.0", json!({}))])),
            (
                "acme/check",
                json!([release(
                    "1.0.0",
                    json!({"require": {"acme/shared": "^1.0", "acme/diff": "^1.0"}})
                )]),
            ),
            ("acme/diff", json!([release("1.0.0", json!({}))])),
        ]);
        let dir = set(
            &json!({"require": {"acme/app": "^1.0"}, "require-dev": {"acme/check": "^1.0"}})
                .to_string(),
        );
        assert_eq!(lock(dir.path(), &catalog), Ok(Outcome::Written));
        assert_eq!(
            locked(dir.path()),
            [
                ("acme/app", false),
                ("acme/check", true),
                ("acme/diff", true),
                ("acme/shared", false),
            ]
            .map(|(name, dev)| (name.to_owned(), "1.0.0".to_owned(), dev))
        );
        let state: Value =
            serde_json::from_slice(&fs::read(dir.path().join("composer.lock")).expect("state"))
                .expect("json");
        for key in ["packages", "packages-dev"] {
            assert_eq!(state[key].as_array().map(Vec::len), Some(2), "{key}");
        }
    }

    fn deps(dir: &Path, name: &str) -> Vec<String> {
        let text = fs::read_to_string(dir.join("composer.lock.json")).expect("lock");
        Lock::from_json(&text)
            .expect("json")
            .packages
            .into_iter()
            .find(|package| package.name == name)
            .expect(name)
            .deps
    }

    #[test]
    fn a_requirement_is_met_by_a_package_that_offers_a_matching_version() {
        for (key, offered, wanted, met) in [
            ("provide", "1.0.0", "*", true),
            ("provide", "*", "^2.0", true),
            ("provide", "1.0 || 2.0", "^2.0", true),
            ("provide", "^1.5", "^1.0", true),
            ("provide", "<=2.0", ">=2.0", true),
            ("provide", "!=2.0", "^2.0", true),
            ("provide", "self.version", "^3.0", true),
            ("replace", "self.version", "^3.0", true),
            ("replace", "self.version", "^1.0", false),
            ("provide", "1.0.0", "^2.0", false),
            ("provide", "<2.0", ">=2.0", false),
            ("provide", ">=2.0", "<2.0", false),
            ("provide", "!=2.0", "2.0", false),
            ("provide", "<1.0 || >=3.0", "^2.0", false),
        ] {
            let catalog = Catalog(&[
                (
                    "acme/app",
                    json!([release(
                        "1.0.0",
                        json!({"require": {"psr/log-implementation": wanted}})
                    )]),
                ),
                (
                    "acme/log",
                    json!([release(
                        "3.1.0",
                        json!({key: {"psr/log-implementation": offered}})
                    )]),
                ),
            ]);
            let dir = set(&json!({"require": {"acme/app": "*", "acme/log": "*"}}).to_string());
            let outcome = lock(dir.path(), &catalog);
            let case = format!("{key} {offered} for {wanted}");
            if met {
                assert_eq!(outcome, Ok(Outcome::Written), "{case}");
                assert_eq!(
                    locked(dir.path()),
                    [("acme/app", "1.0.0"), ("acme/log", "3.1.0")].map(|(name, version)| (
                        name.to_owned(),
                        version.to_owned(),
                        false
                    )),
                    "{case}"
                );
                assert_eq!(deps(dir.path(), "acme/app"), ["acme/log"], "{case}");
            } else {
                let want = if key == "replace" {
                    Error::new(
                        "acme/log 3.1.0 replaces psr/log-implementation 3.1.0, but acme/app 1.0.0 requires psr/log-implementation ^1.0",
                    )
                } else {
                    Error::missing(
                        "psr/log-implementation: not found on Packagist, the only repository the lock reads; it is required by acme/app. If another package provides it, require that package in composer.json",
                    )
                };
                assert_eq!(outcome, Err(want), "{case}");
            }
        }
    }

    #[test]
    fn self_version_in_a_requirement_is_the_version_of_the_requirer() {
        let forms = ["3.4.0", "3.3.0", "3.2.0"].map(|version| release(version, json!({})));
        let panel = ["3.3.0", "3.2.0"]
            .map(|version| release(version, json!({"require": {"acme/forms": "self.version"}})));
        let catalog = Catalog(&[("acme/forms", json!(forms)), ("acme/panel", json!(panel))]);
        for (manifest, want) in [
            (
                json!({"require": {"acme/panel": "^3.2"}}),
                &[("acme/forms", "3.3.0"), ("acme/panel", "3.3.0")][..],
            ),
            (
                json!({"require": {"acme/panel": "3.2.0"}}),
                &[("acme/forms", "3.2.0"), ("acme/panel", "3.2.0")],
            ),
            (
                json!({"require": {"acme/forms": "self.version"}, "version": "3.3.0"}),
                &[("acme/forms", "3.3.0")],
            ),
        ] {
            let dir = set(&manifest.to_string());
            assert_eq!(
                lock(dir.path(), &catalog),
                Ok(Outcome::Written),
                "{manifest}"
            );
            let want: Vec<(String, String, bool)> = want
                .iter()
                .map(|(name, version)| ((*name).to_owned(), (*version).to_owned(), false))
                .collect();
            assert_eq!(locked(dir.path()), want, "{manifest}");
            if want.len() > 1 {
                assert_eq!(deps(dir.path(), "acme/panel"), ["acme/forms"], "{manifest}");
            }
        }
    }

    #[test]
    fn an_offered_package_that_exists_is_locked_only_when_composer_allows_both() {
        let catalog = |key: &str| {
            [
                (
                    "acme/app",
                    json!([release("1.0.0", json!({"require": {"acme/part": "^1.0"}}))]),
                ),
                ("acme/part", json!([release("1.0.0", json!({}))])),
                (
                    "acme/whole",
                    json!([release(
                        "1.0.0",
                        json!({key: {"acme/part": "self.version"}})
                    )]),
                ),
            ]
        };
        for (key, manifest, want) in [
            (
                "replace",
                json!({"require": {"acme/app": "*", "acme/whole": "*"}}),
                &["acme/app", "acme/whole"][..],
            ),
            (
                "provide",
                json!({"require": {"acme/app": "*", "acme/whole": "*"}}),
                &["acme/app", "acme/whole"],
            ),
            (
                "replace",
                json!({"require": {"acme/part": "*", "acme/whole": "*"}}),
                &["acme/whole"],
            ),
            (
                "provide",
                json!({"require": {"acme/part": "*", "acme/whole": "*"}}),
                &["acme/part", "acme/whole"],
            ),
            (
                "provide",
                json!({"replace": {"acme/part": "*"}, "require": {"acme/app": "*"}}),
                &["acme/app"],
            ),
            (
                "provide",
                json!({"replace": {"acme/part": "2.0.0"}, "require": {"acme/whole": "*"}}),
                &["acme/whole"],
            ),
        ] {
            let dir = set(&manifest.to_string());
            assert_eq!(
                lock(dir.path(), &Catalog(&catalog(key))),
                Ok(Outcome::Written),
                "{key} {manifest}"
            );
            let names: Vec<String> = locked(dir.path())
                .into_iter()
                .map(|package| package.0)
                .collect();
            assert_eq!(names, want, "{key} {manifest}");
        }
    }

    #[test]
    fn an_older_release_is_locked_when_the_newest_conflicts_with_a_replacement() {
        let whole =
            |version: &str| release(version, json!({"replace": {"acme/part": "self.version"}}));
        let addon =
            |version: &str, part: &str| release(version, json!({"require": {"acme/part": part}}));
        let suite =
            |version: &str| release(version, json!({"require": {"acme/addon": "self.version"}}));
        let catalog = Catalog(&[
            (
                "acme/addon",
                json!([
                    addon("4.2.0", "^12.0 || ^13.0"),
                    addon("4.1.0", "^12.0"),
                    addon("4.0.1", "^11.0"),
                    addon("4.0.0", "^11.0"),
                ]),
            ),
            ("acme/one", json!([addon("1.0.0", "^12.0")])),
            (
                "acme/part",
                json!([release("12.0.0", json!({"require": {"acme/gone": "*"}}))]),
            ),
            (
                "acme/suite",
                json!([suite("4.2.0"), suite("4.1.0"), suite("4.0.1")]),
            ),
            (
                "acme/two",
                json!([addon("4.1.0", "^11.0"), addon("4.0.0", "^12.0")]),
            ),
            (
                "acme/whole",
                json!([
                    whole("14.0.0"),
                    whole("12.1.0"),
                    whole("11.5.0"),
                    whole("11.0.0")
                ]),
            ),
        ]);
        let dir = set("{}");
        for (require, want) in [
            (
                json!({"acme/addon": "^4.0", "acme/whole": "11.0.0"}),
                &[("acme/addon", "4.0.1"), ("acme/whole", "11.0.0")][..],
            ),
            (
                json!({"acme/addon": "^4.0", "acme/part": "^11.5", "acme/whole": "^11.0"}),
                &[("acme/addon", "4.0.1"), ("acme/whole", "11.5.0")],
            ),
            (
                json!({"acme/suite": "^4.0", "acme/whole": "^11.0"}),
                &[
                    ("acme/addon", "4.0.1"),
                    ("acme/suite", "4.0.1"),
                    ("acme/whole", "11.5.0"),
                ],
            ),
            (
                json!({"acme/addon": "4.2.0", "acme/whole": ">=11.0"}),
                &[("acme/addon", "4.2.0"), ("acme/whole", "12.1.0")],
            ),
            (
                json!({"acme/one": "*", "acme/two": "^4.0", "acme/whole": ">=11.0"}),
                &[
                    ("acme/one", "1.0.0"),
                    ("acme/two", "4.0.0"),
                    ("acme/whole", "12.1.0"),
                ],
            ),
        ] {
            let manifest = json!({"require": require}).to_string();
            fs::write(dir.path().join("composer.json"), &manifest).expect("manifest");
            assert_eq!(
                lock(dir.path(), &catalog),
                Ok(Outcome::Written),
                "{manifest}"
            );
            let want: Vec<(String, String, bool)> = want
                .iter()
                .map(|(name, version)| ((*name).to_owned(), (*version).to_owned(), false))
                .collect();
            assert_eq!(locked(dir.path()), want, "{manifest}");
        }
    }

    #[test]
    fn an_older_release_is_locked_when_the_newest_fits_no_set() {
        let needs = |version: &str, name: &str, range: &str| {
            release(version, json!({"require": {name: range}}))
        };
        let fork = |version: &str, name: &str| release(version, json!({"replace": {name: "*"}}));
        let catalog = Catalog(&[
            (
                "acme/base",
                json!([release("2.0.0", json!({})), release("1.0.0", json!({}))]),
            ),
            (
                "acme/branch",
                json!([
                    needs("1.1.0", "acme/base", "dev-main"),
                    needs("1.0.0", "acme/base", "^1.0"),
                ]),
            ),
            (
                "acme/fork",
                json!([fork("1.1.0", "acme/part"), fork("1.0.0", "acme/other")]),
            ),
            (
                "acme/left",
                json!([
                    needs("1.1.0", "acme/base", "^2.0"),
                    needs("1.0.0", "acme/base", "^1.0"),
                ]),
            ),
            (
                "acme/loop",
                json!([
                    needs("1.1.0", "acme/loop-b", "*"),
                    needs("1.0.0", "acme/loop-c", "*"),
                ]),
            ),
            (
                "acme/loop-b",
                json!([
                    needs("1.1.0", "acme/loop", "1.0.0"),
                    release("1.0.0", json!({}))
                ]),
            ),
            ("acme/loop-c", json!([needs("1.0.0", "acme/loop", "1.1.0")])),
            (
                "acme/client",
                json!([
                    needs("1.1.0", "acme/base", "^1.0"),
                    needs("1.0.0", "acme/base", "^2.0"),
                ]),
            ),
            (
                "acme/moved",
                json!([
                    needs("1.1.0", "acme/base", "^2.0"),
                    needs("1.0.0", "acme/gone", "*"),
                ]),
            ),
            (
                "acme/logger",
                json!([
                    needs("1.1.0", "acme/base", "^1.0"),
                    release("1.0.0", json!({})),
                ]),
            ),
            (
                "acme/core",
                json!([
                    needs("1.1.0", "acme/gone", "*"),
                    needs("1.0.0", "acme/core-addon", "*"),
                ]),
            ),
            (
                "acme/core-addon",
                json!([
                    needs("2.0.0", "acme/core", "^1.1"),
                    release("1.0.0", json!({})),
                ]),
            ),
            ("acme/ring", json!([needs("1.0.0", "acme/ring-fork", "*")])),
            ("acme/ring-fork", json!([fork("1.0.0", "acme/ring")])),
            ("acme/facade", json!([needs("1.0.0", "acme/tool", "*")])),
            (
                "acme/tool",
                json!([
                    needs("1.1.0", "acme/base", "^2.0"),
                    needs("1.0.0", "acme/base", "^1.0"),
                ]),
            ),
            (
                "acme/uses-virtual",
                json!([needs("1.0.0", "acme/virtual", "^1.0")]),
            ),
            (
                "acme/provider",
                json!([
                    release("1.1.0", json!({})),
                    release("1.0.0", json!({"provide": {"acme/virtual": "1.0.0"}})),
                ]),
            ),
            (
                "acme/sdk",
                (0..=1200i32)
                    .rev()
                    .map(|minor| {
                        let range = if minor == 0i32 { "^1.0" } else { "^2.0" };
                        needs(&format!("1.{minor}.0"), "acme/base", range)
                    })
                    .collect(),
            ),
            ("acme/right", json!([needs("1.0.0", "acme/base", "^1.0")])),
            ("acme/whole", json!([fork("1.0.0", "acme/part")])),
        ]);
        for (names, want) in [
            (
                &["acme/left", "acme/right"][..],
                &[
                    ("acme/base", "1.0.0"),
                    ("acme/left", "1.0.0"),
                    ("acme/right", "1.0.0"),
                ][..],
            ),
            (
                &["acme/branch"],
                &[("acme/base", "1.0.0"), ("acme/branch", "1.0.0")],
            ),
            (
                &["acme/fork", "acme/whole"],
                &[("acme/fork", "1.0.0"), ("acme/whole", "1.0.0")],
            ),
            (
                &["acme/loop"],
                &[("acme/loop", "1.1.0"), ("acme/loop-b", "1.0.0")],
            ),
            (
                &["acme/client", "acme/moved"],
                &[
                    ("acme/base", "2.0.0"),
                    ("acme/client", "1.0.0"),
                    ("acme/moved", "1.1.0"),
                ],
            ),
            (
                &["acme/facade", "acme/logger"],
                &[
                    ("acme/base", "1.0.0"),
                    ("acme/facade", "1.0.0"),
                    ("acme/logger", "1.1.0"),
                    ("acme/tool", "1.0.0"),
                ],
            ),
            (
                &["acme/provider", "acme/uses-virtual"],
                &[("acme/provider", "1.0.0"), ("acme/uses-virtual", "1.0.0")],
            ),
            (
                &["acme/core"],
                &[("acme/core", "1.0.0"), ("acme/core-addon", "1.0.0")],
            ),
            (&["acme/ring"], &[("acme/ring-fork", "1.0.0")]),
            (
                &["acme/right", "acme/sdk"],
                &[
                    ("acme/base", "1.0.0"),
                    ("acme/right", "1.0.0"),
                    ("acme/sdk", "1.0.0"),
                ],
            ),
        ] {
            let require: Value = names.iter().map(|name| (*name, "^1.0")).collect();
            let dir = set(&json!({"require": require}).to_string());
            assert_eq!(
                lock(dir.path(), &catalog),
                Ok(Outcome::Written),
                "{names:?}"
            );
            let want: Vec<(String, String, bool)> = want
                .iter()
                .map(|(name, version)| ((*name).to_owned(), (*version).to_owned(), false))
                .collect();
            assert_eq!(locked(dir.path()), want, "{names:?}");
        }
    }

    fn more_pigeons_than_holes() -> Vec<(String, Value)> {
        let holes = 1..=7i32;
        let mut releases: Vec<(String, Value)> = holes
            .clone()
            .map(|hole| {
                let versions =
                    (1..=8i32).map(|pigeon| release(&format!("{pigeon}.0.0"), json!({})));
                (format!("acme/hole-{hole}"), versions.collect())
            })
            .collect();
        for pigeon in 1..=8i32 {
            let versions = holes.clone().map(|hole| {
                release(
                    &format!("{hole}.0.0"),
                    json!({"require": {format!("acme/hole-{hole}"): format!("{pigeon}.0.0")}}),
                )
            });
            releases.push((format!("acme/pigeon-{pigeon}"), versions.collect()));
        }
        releases
    }

    fn every_pigeon() -> Value {
        (1..=8i32)
            .map(|pigeon| (format!("acme/pigeon-{pigeon}"), "*"))
            .collect()
    }

    fn entries(releases: &[(String, Value)]) -> Vec<(&str, Value)> {
        releases
            .iter()
            .map(|(name, versions)| (name.as_str(), versions.clone()))
            .collect()
    }

    #[test]
    fn a_search_that_takes_too_long_says_that_it_stopped() {
        let dir = set(&json!({"require": every_pigeon()}).to_string());
        let error = lock(dir.path(), &Catalog(&entries(&more_pigeons_than_holes())))
            .expect_err("no set fits");
        let text = error.to_string();
        assert!(
            text.starts_with("acme/hole-7: no stable release satisfies acme/pigeon-"),
            "{text}"
        );
        assert!(
            text.ends_with("; the search stopped before it tried every older release"),
            "{text}"
        );
    }

    #[test]
    fn a_set_is_not_locked_when_the_search_stops_before_it_tried_every_newer_release() {
        let mut releases = more_pigeons_than_holes();
        for (name, versions) in [
            (
                "acme/app",
                json!([release("1.0.0", json!({"require": {"acme/extra": "*"}}))]),
            ),
            (
                "acme/extra",
                json!([
                    release(
                        "2.0.0",
                        json!({"require": {"acme/gate": "*", "acme/wall": "1.0.0"}})
                    ),
                    release("1.0.0", json!({})),
                ]),
            ),
            (
                "acme/gate",
                json!([
                    release("2.0.0", json!({"require": {"acme/wall": "2.0.0"}})),
                    release("1.0.0", json!({"require": every_pigeon()})),
                ]),
            ),
            (
                "acme/wall",
                json!([release("2.0.0", json!({})), release("1.0.0", json!({}))]),
            ),
        ] {
            releases.push((name.to_owned(), versions));
        }
        let entries = entries(&releases);
        for (require, want) in [
            (
                json!({"acme/app": "*"}),
                Err(Error::new(
                    "a set fits, but the search stopped before it tried every newer release; stricter requirements in composer.json shorten the search",
                )),
            ),
            (
                json!({"acme/app": "*", "acme/extra": "^1.0"}),
                Ok(Outcome::Written),
            ),
        ] {
            let dir = set(&json!({"require": require}).to_string());
            assert_eq!(lock(dir.path(), &Catalog(&entries)), want, "{require}");
        }
    }

    #[test]
    fn a_release_is_locked_only_when_it_runs_on_the_pinned_php() {
        let php = |version: &str, range: &str| {
            release(version, json!({"require": {"php": range, "ext-json": "*"}}))
        };
        let catalog = Catalog(&[
            (
                "acme/lib",
                json!([
                    php("1.4.0", "^8.5"),
                    release("1.3.0", json!({"require": {"php-64bit": "<8.4"}})),
                    php("1.2.0", ">=7.4 <8.4.2"),
                    php("1.1.0", "^7.4 || ^8.0"),
                    release("1.0.0", json!({})),
                ]),
            ),
            ("acme/old", json!([php("1.0.0", ">=5.3.0-dev")])),
            ("acme/odd", json!([php("1.0.0", "five")])),
            (
                "acme/branch",
                json!([
                    php("3.0.0", "^7.4 | 8.4.x-dev"),
                    php("2.0.0", "8.4.x-dev"),
                    php("1.0.0", "^8.3.x-dev"),
                ]),
            ),
            (
                "acme/app",
                json!([
                    release("1.1.0", json!({"require": {"acme/lib": "^1.2"}})),
                    release("1.0.0", json!({"require": {"acme/lib": "^1.0"}})),
                ]),
            ),
        ]);
        for (require, want) in [
            (
                json!({"acme/lib": "^1.0"}),
                Ok(&[("acme/lib", "1.1.0")][..]),
            ),
            (
                json!({"acme/app": "^1.0", "php": "^8.4"}),
                Ok(&[("acme/app", "1.0.0"), ("acme/lib", "1.1.0")]),
            ),
            (json!({"acme/old": "*"}), Ok(&[("acme/old", "1.0.0")])),
            (json!({"acme/branch": "*"}), Ok(&[("acme/branch", "1.0.0")])),
            (
                json!({"acme/branch": ">=2.0"}),
                Err("acme/branch: no release that satisfies the root runs on the pinned PHP 8.4.2"),
            ),
            (
                json!({"acme/odd": "*"}),
                Err("acme/odd requires php: \"five\" is not a release version"),
            ),
            (
                json!({"acme/lib": "^1.2"}),
                Err("acme/lib: no release that satisfies the root runs on the pinned PHP 8.4.2"),
            ),
            (
                json!({"acme/lib": "^1.0", "php": "^8.5"}),
                Err("the root requires php ^8.5, but the pinned PHP is 8.4.2"),
            ),
        ] {
            let dir = set(&json!({"require": require}).to_string());
            let outcome = lock(dir.path(), &catalog);
            match want {
                Ok(packages) => {
                    assert_eq!(outcome, Ok(Outcome::Written), "{require}");
                    let packages: Vec<(String, String, bool)> = packages
                        .iter()
                        .map(|(name, version)| ((*name).to_owned(), (*version).to_owned(), false))
                        .collect();
                    assert_eq!(locked(dir.path()), packages, "{require}");
                }
                Err(text) => assert_eq!(outcome, Err(Error::new(text)), "{require}"),
            }
        }
    }

    #[test]
    fn packages_that_conflict_are_never_locked_together() {
        let conflicts = |version: &str, name: &str, range: &str| {
            release(version, json!({"conflict": {name: range}}))
        };
        let plain = |version: &str| release(version, json!({}));
        let catalog = Catalog(&[
            (
                "acme/app",
                json!([conflicts("1.1.0", "acme/base", "<2.0"), plain("1.0.0")]),
            ),
            ("acme/base", json!([plain("2.0.0"), plain("1.0.0")])),
            (
                "acme/fork",
                json!([release(
                    "1.0.0",
                    json!({"replace": {"acme/base": "1.5.0"}, "conflict": {"acme/base": "*"}})
                )]),
            ),
            (
                "acme/newest",
                json!([conflicts("1.0.0", "acme/base", "^2.0")]),
            ),
            ("acme/odd", json!([conflicts("1.0.0", "acme/base", "^two")])),
            (
                "acme/php",
                json!([
                    conflicts("1.1.0", "php", ">=8.4"),
                    release(
                        "1.0.0",
                        json!({"conflict": {"php": "<8.0", "ext-json": "two"}})
                    ),
                ]),
            ),
            (
                "acme/provider",
                json!([release(
                    "1.0.0",
                    json!({"provide": {"acme/virtual": "1.0.0"}})
                )]),
            ),
            (
                "acme/strict",
                json!([conflicts("1.0.0", "acme/base", "<2.0")]),
            ),
            (
                "acme/virtual-foe",
                json!([conflicts("1.0.0", "acme/virtual", "*")]),
            ),
        ]);
        for (manifest, want) in [
            (
                json!({"require": {"acme/app": "^1.0", "acme/base": "^1.0"}}),
                Ok(&[("acme/app", "1.0.0"), ("acme/base", "1.0.0")][..]),
            ),
            (
                json!({"require": {"acme/app": "^1.0", "acme/base": "*"}}),
                Ok(&[("acme/app", "1.1.0"), ("acme/base", "2.0.0")]),
            ),
            (
                json!({"require": {"acme/base": "*", "acme/newest": "*"}}),
                Ok(&[("acme/base", "1.0.0"), ("acme/newest", "1.0.0")]),
            ),
            (
                json!({"require": {"acme/app": "^1.0", "acme/fork": "*"}}),
                Ok(&[("acme/app", "1.0.0"), ("acme/fork", "1.0.0")]),
            ),
            (
                json!({"require": {"acme/base": "*"}, "conflict": {"acme/base": "^2.0"}}),
                Ok(&[("acme/base", "1.0.0")]),
            ),
            (
                json!({"require": {"acme/php": "^1.0"}, "conflict": {"php": "<8.4"}}),
                Ok(&[("acme/php", "1.0.0")]),
            ),
            (
                json!({"require": {"acme/provider": "*", "acme/virtual-foe": "*"}}),
                Ok(&[("acme/provider", "1.0.0"), ("acme/virtual-foe", "1.0.0")]),
            ),
            (
                json!({"require": {"acme/base": "^1.0", "acme/strict": "*"}}),
                Err(
                    "acme/strict 1.0.0 conflicts with acme/base <2.0, so acme/base 1.0.0 cannot be locked with it",
                ),
            ),
            (
                json!({"require": {"acme/fork": "*", "acme/strict": "*"}}),
                Err(
                    "acme/strict 1.0.0 conflicts with acme/base <2.0, so acme/fork 1.0.0, which replaces acme/base 1.5.0, cannot be locked with it",
                ),
            ),
            (
                json!({"require": {"acme/base": "^2.0"}, "conflict": {"acme/base": "^2.0"}}),
                Err(
                    "the root conflicts with acme/base ^2.0, so acme/base 2.0.0 cannot be locked with it",
                ),
            ),
            (
                json!({"require": {"acme/base": "*"}, "conflict": {"php": "^8.4"}}),
                Err("the root conflicts with php ^8.4, but the pinned PHP is 8.4.2"),
            ),
            (
                json!({"require": {"acme/odd": "*"}}),
                Err("acme/odd conflicts with acme/base: \"two\" is not a release version"),
            ),
            (
                json!({"require": {"acme/base": "*"}, "conflict": {"acme/base": "^two"}}),
                Err("the root conflicts with acme/base: \"two\" is not a release version"),
            ),
        ] {
            let dir = set(&manifest.to_string());
            let outcome = lock(dir.path(), &catalog);
            match want {
                Ok(packages) => {
                    assert_eq!(outcome, Ok(Outcome::Written), "{manifest}");
                    let packages: Vec<(String, String, bool)> = packages
                        .iter()
                        .map(|(name, version)| ((*name).to_owned(), (*version).to_owned(), false))
                        .collect();
                    assert_eq!(locked(dir.path()), packages, "{manifest}");
                }
                Err(text) => assert_eq!(outcome, Err(Error::new(text)), "{manifest}"),
            }
        }
    }

    #[test]
    fn production_uses_its_own_provider_before_a_dev_one() {
        let log = || {
            json!([release(
                "1.0.0",
                json!({"provide": {"psr/log-implementation": "1.0.0"}})
            )])
        };
        let catalog = Catalog(&[
            (
                "acme/app",
                json!([release(
                    "1.0.0",
                    json!({"require": {"psr/log-implementation": "*"}})
                )]),
            ),
            ("acme/a-log", log()),
            ("acme/z-log", log()),
        ]);
        for (manifest, want) in [
            (
                json!({
                    "require": {"acme/app": "*", "acme/z-log": "*"},
                    "require-dev": {"acme/a-log": "*"},
                }),
                &[
                    ("acme/a-log", true),
                    ("acme/app", false),
                    ("acme/z-log", false),
                ][..],
            ),
            (
                json!({
                    "require": {"psr/log-implementation": "*"},
                    "require-dev": {"acme/z-log": "*"},
                }),
                &[("acme/z-log", false)],
            ),
        ] {
            let dir = set(&manifest.to_string());
            assert_eq!(
                lock(dir.path(), &catalog),
                Ok(Outcome::Written),
                "{manifest}"
            );
            let packages = locked(dir.path());
            let found: Vec<(&str, bool)> = packages
                .iter()
                .map(|package| (package.0.as_str(), package.2))
                .collect();
            assert_eq!(found, want, "{manifest}");
            if packages.iter().any(|package| package.0 == "acme/app") {
                assert_eq!(deps(dir.path(), "acme/app"), ["acme/z-log"]);
            }
        }
    }

    #[test]
    fn a_locked_release_stays_until_the_manifest_refuses_it() {
        let old = json!([release("1.0.0", json!({}))]);
        let new = json!([
            release("1.0.0", json!({})),
            release("1.1.0", json!({})),
            release("2.0.0-RC1", json!({})),
        ]);
        let manifest = |range: &str| json!({"require": {"acme/lib": range}}).to_string();
        let dir = set(&manifest("^1.0"));
        for (range, releases, want) in [
            ("^1.0", &old, "1.0.0"),
            (">=1.0", &new, "1.0.0"),
            ("^1.1", &new, "1.1.0"),
        ] {
            fs::write(dir.path().join("composer.json"), manifest(range)).expect("manifest");
            let catalog = Catalog(&[("acme/lib", releases.clone())]);
            let outcome = lock(dir.path(), &catalog).expect(range);
            assert_eq!(outcome, Outcome::Written, "{range}");
            assert_eq!(
                locked(dir.path()),
                [("acme/lib".to_owned(), want.to_owned(), false)],
                "{range}"
            );
        }
    }

    #[test]
    fn a_patch_release_locks_as_stable_and_a_prerelease_does_not() {
        let releases = [
            "2.5.0-alpha1",
            "2.4.6",
            "2.5.0-RC1",
            "2.4.6-p10",
            "2.4.6-p2",
            "2.5.0-beta1",
            "2.4.5-p3",
        ]
        .map(|version| release(version, json!({})));
        let catalog = Catalog(&[("acme/lib", json!(releases))]);
        for (range, want) in [
            ("^2.4", "2.4.6-p10"),
            (">2.4.6 <2.5", "2.4.6-p10"),
            ("^2.4.6-beta1@stable", "2.4.6-p10"),
            ("^2.4 <2.4.6-p10", "2.4.6-p2"),
            ("^2.4 <=2.4.6", "2.4.6"),
            ("2.4.6", "2.4.6"),
            ("2.4.6-p2", "2.4.6-p2"),
            ("~2.4.5 <2.4.6", "2.4.5-p3"),
        ] {
            let dir = set(&json!({"require": {"acme/lib": range}}).to_string());
            let outcome = lock(dir.path(), &catalog).expect(range);
            assert_eq!(outcome, Outcome::Written, "{range}");
            assert_eq!(
                locked(dir.path()),
                [("acme/lib".to_owned(), want.to_owned(), false)],
                "{range}"
            );
        }
        let dir = set(&json!({"require": {"acme/lib": "^2.5"}}).to_string());
        let error = lock(dir.path(), &catalog).expect_err("only prereleases match");
        assert_eq!(
            error.to_string(),
            "acme/lib: no stable release satisfies the root"
        );
    }

    #[test]
    fn a_release_with_an_unreadable_requirement_does_not_stop_an_older_one_from_being_required() {
        let needs =
            |version: &str, range: &str| release(version, json!({"require": {"acme/base": range}}));
        let catalog = Catalog(&[
            ("acme/base", json!([release("1.0.0", json!({}))])),
            (
                "acme/lib",
                json!([needs("1.1.0", "^two"), needs("1.0.0", "^1.0")]),
            ),
        ]);
        let dir = set(&json!({"require": {"acme/lib": "1.0.*"}}).to_string());
        assert_eq!(lock(dir.path(), &catalog), Ok(Outcome::Written));
        assert_eq!(
            locked(dir.path()),
            [("acme/base", "1.0.0"), ("acme/lib", "1.0.0")].map(|(name, version)| (
                name.to_owned(),
                version.to_owned(),
                false
            ))
        );
    }

    #[test]
    fn an_unreadable_requirement_that_no_set_needs_does_not_stop_the_lock() {
        for [a, lib, z] in [
            ["acme/a", "acme/lib", "acme/z"],
            ["acme/a", "acme/lib", "acme/c"],
            ["acme/z", "acme/lib", "acme/a"],
            ["acme/m", "acme/a", "acme/z"],
            ["acme/a", "acme/z", "acme/m"],
        ] {
            let catalog = [
                (
                    a,
                    json!([
                        release("2.0.0", json!({"require": {lib: "^1.0", z: "^2.0"}})),
                        release("1.0.0", json!({})),
                    ]),
                ),
                (
                    lib,
                    json!([
                        release("1.1.0", json!({"require": {"acme/base": "^two"}})),
                        release("1.0.0", json!({})),
                    ]),
                ),
                (
                    z,
                    json!([release("2.0.0", json!({})), release("1.0.0", json!({}))]),
                ),
            ];
            let dir = set(&json!({"require": {a: "*", z: "^1.0"}}).to_string());
            assert_eq!(
                lock(dir.path(), &Catalog(&catalog)),
                Ok(Outcome::Written),
                "{a} {lib} {z}"
            );
            let mut want = [a, z].map(|name| (name.to_owned(), "1.0.0".to_owned(), false));
            want.sort();
            assert_eq!(locked(dir.path()), want, "{a} {lib} {z}");
        }
    }

    #[test]
    fn a_locked_release_stays_when_a_newer_one_has_an_unreadable_requirement() {
        let old = json!([release("1.0.0", json!({}))]);
        let new = json!([
            release("1.1.0", json!({"require": {"acme/base": "^two"}})),
            release("1.0.0", json!({})),
        ]);
        let dir = set(&json!({"require": {"acme/lib": "*"}}).to_string());
        assert_eq!(
            lock(dir.path(), &Catalog(&[("acme/lib", old.clone())])),
            Ok(Outcome::Written)
        );
        let manifest = json!({"require": {"acme/lib": "*", "acme/more": "*"}});
        fs::write(dir.path().join("composer.json"), manifest.to_string()).expect("manifest");
        assert_eq!(
            lock(
                dir.path(),
                &Catalog(&[("acme/lib", new), ("acme/more", old)])
            ),
            Ok(Outcome::Written)
        );
        assert_eq!(
            locked(dir.path()),
            ["acme/lib", "acme/more"].map(|name| (name.to_owned(), "1.0.0".to_owned(), false))
        );
    }

    #[test]
    fn a_package_may_require_a_dev_version_or_a_branch_beside_a_stable_release() {
        for range in [
            "^1.0 | 2.0.*@dev",
            "2.0.*@dev || ^1.0",
            "^1.0 || dev-main",
            "^1.0 | 2.0.x-dev",
            "^1.0 | dev-main#0a1b2c",
            "^1.0 | 2.0.x-dev as 2.0.0",
            "dev-main ^2.0 | ^1.0",
            "^1.0@dev",
            "@dev",
            "^1.0@beta",
            "^1.0-beta1",
        ] {
            let catalog = Catalog(&[
                (
                    "acme/base",
                    json!([
                        release("2.1.0-beta1", json!({})),
                        release("1.0.0", json!({}))
                    ]),
                ),
                (
                    "acme/lib",
                    json!([
                        release("1.1.0", json!({"require": {"acme/base": range}})),
                        release("1.0.0", json!({})),
                    ]),
                ),
            ]);
            let dir = set(&json!({"require": {"acme/lib": "*"}}).to_string());
            assert_eq!(lock(dir.path(), &catalog), Ok(Outcome::Written), "{range}");
            assert_eq!(
                locked(dir.path()),
                [("acme/base", "1.0.0"), ("acme/lib", "1.1.0")].map(|(name, version)| (
                    name.to_owned(),
                    version.to_owned(),
                    false
                )),
                "{range}"
            );
        }
    }

    #[test]
    fn a_package_may_require_a_range_that_names_a_branch() {
        for (range, want) in [
            ("^7.3.8 || 7.4.1 || ^8.0.x-dev", "8.2.1"),
            (">=7.4.1,<8.0.x-dev", "8.0.3"),
            ("^8.0.x-dev", "8.2.1"),
            ("7.4.1 || <8.0.x-dev", "8.0.3"),
        ] {
            let bases = ["8.2.1", "8.0.3", "7.4.1"].map(|version| release(version, json!({})));
            let catalog = Catalog(&[
                ("acme/base", json!(bases)),
                (
                    "acme/lib",
                    json!([release("1.0.0", json!({"require": {"acme/base": range}}))]),
                ),
            ]);
            let dir = set(&json!({"require": {"acme/lib": "*"}}).to_string());
            assert_eq!(lock(dir.path(), &catalog), Ok(Outcome::Written), "{range}");
            assert_eq!(
                locked(dir.path()),
                [("acme/base", want), ("acme/lib", "1.0.0")].map(|(name, version)| (
                    name.to_owned(),
                    version.to_owned(),
                    false
                )),
                "{range}"
            );
        }
    }

    #[test]
    fn a_plugin_that_autoloads_code_locks_as_a_library() {
        for (autoload, locks) in [
            (json!({"psr-4": {"Acme\\": "src/"}}), true),
            (json!({"psr-0": {"Acme_": "src/"}}), true),
            (json!({"classmap": ["src/"]}), true),
            (json!({"files": ["src/A.php"]}), true),
            (json!({"psr-4": {}}), false),
            (json!({"exclude-from-classmap": ["src/"]}), false),
        ] {
            let plugin = json!({
                "type": "composer-plugin",
                "autoload": autoload,
                "extra": {"class": "Acme\\Plugin"},
                "require": {"composer-plugin-api": "^2.0"},
            });
            let catalog = Catalog(&[("acme/lib", json!([release("1.1.0", plugin)]))]);
            let dir = set(&json!({"require": {"acme/lib": "*"}}).to_string());
            let outcome = lock(dir.path(), &catalog);
            assert_eq!(outcome.is_ok(), locks, "{autoload}: {outcome:?}");
            if locks {
                let text = fs::read_to_string(dir.path().join("composer.lock.json")).expect("lock");
                let lock = Lock::from_json(&text).expect("json");
                let manifest = &lock.packages[0].extra["composer_manifest"];
                assert_eq!(manifest["autoload"], autoload);
                assert_eq!(manifest.get("extra"), None);
            }
        }
    }

    #[test]
    fn a_plugin_without_code_or_an_unreadable_offer_stops_the_lock_only_when_every_other_set_is_older()
     {
        let plugin = json!({"type": "composer-plugin"});
        let offers = |key: &str| json!({key: {"acme/part": "dev-main"}});
        let with_part = json!({"acme/lib": "*", "acme/part": "*"});
        let alone = json!({"acme/lib": "*"});
        for (require, more, want) in [
            (
                &alone,
                plugin.clone(),
                Err("acme/lib 1.1.0 is a composer-plugin package that autoloads no code"),
            ),
            (
                &with_part,
                offers("replace"),
                Err(
                    "acme/lib 1.1.0 replaces acme/part: \"dev-main\" is a branch, and only stable releases lock",
                ),
            ),
            (
                &with_part,
                offers("provide"),
                Ok(&[("acme/lib", "1.1.0"), ("acme/part", "1.0.0")][..]),
            ),
            (
                &json!({"acme/lib": "*", "acme/part": "^2.0"}),
                offers("provide"),
                Err(
                    "acme/lib 1.1.0 provides acme/part: \"dev-main\" is a branch, and only stable releases lock",
                ),
            ),
            (&alone, offers("replace"), Ok(&[("acme/lib", "1.1.0")])),
            (&alone, offers("provide"), Ok(&[("acme/lib", "1.1.0")])),
            (
                &json!({"acme/lib": "1.0.0"}),
                plugin,
                Ok(&[("acme/lib", "1.0.0")]),
            ),
        ] {
            let catalog = Catalog(&[
                (
                    "acme/lib",
                    json!([release("1.1.0", more.clone()), release("1.0.0", json!({}))]),
                ),
                ("acme/part", json!([release("1.0.0", json!({}))])),
            ]);
            let dir = set(&json!({"require": require}).to_string());
            let outcome = lock(dir.path(), &catalog);
            match want {
                Ok(packages) => {
                    assert_eq!(outcome, Ok(Outcome::Written), "{require} {more}");
                    let packages: Vec<(String, String, bool)> = packages
                        .iter()
                        .map(|(name, version)| ((*name).to_owned(), (*version).to_owned(), false))
                        .collect();
                    assert_eq!(locked(dir.path()), packages, "{require} {more}");
                }
                Err(text) => {
                    let error = outcome.expect_err(text).to_string();
                    assert!(error.starts_with(text), "{require} {more}: {error}");
                }
            }
        }
    }

    #[test]
    fn a_set_that_does_not_need_an_unreadable_offer_locks_when_it_is_not_older() {
        for key in ["replace", "provide"] {
            let app = |version: &str, needs: Value| release(version, json!({"require": needs}));
            let catalog = Catalog(&[
                (
                    "acme/app",
                    json!([
                        app("2.0.0", json!({"acme/base": "^1.0", "acme/part": "*"})),
                        app("1.0.0", json!({"acme/base": "^2.0"})),
                    ]),
                ),
                (
                    "acme/base",
                    json!([release("2.0.0", json!({})), release("1.0.0", json!({}))]),
                ),
                (
                    "acme/lib",
                    json!([release("1.0.0", json!({key: {"acme/part": "dev-main"}}))]),
                ),
            ]);
            let dir = set(&json!({"require": {"acme/app": "*", "acme/lib": "*"}}).to_string());
            assert_eq!(lock(dir.path(), &catalog), Ok(Outcome::Written), "{key}");
            assert_eq!(
                locked(dir.path()),
                [
                    ("acme/app", "1.0.0"),
                    ("acme/base", "2.0.0"),
                    ("acme/lib", "1.0.0")
                ]
                .map(|(name, version)| (
                    name.to_owned(),
                    version.to_owned(),
                    false
                )),
                "{key}"
            );
        }
    }

    #[test]
    fn a_release_without_the_unreadable_offer_locks_when_its_set_is_not_older() {
        let lib = |version: &str, base: &str, more: Value| {
            let mut entry = release(version, json!({"require": {"acme/base": base}}));
            entry["replace"] = more;
            entry
        };
        let releases = || json!([release("2.0.0", json!({})), release("1.0.0", json!({}))]);
        let catalog = Catalog(&[
            ("acme/base", releases()),
            (
                "acme/lib",
                json!([
                    lib("1.1.0", "^1.0", json!({"acme/part": "dev-main"})),
                    lib("1.0.0", "^2.0", json!({})),
                ]),
            ),
            ("acme/part", releases()),
        ]);
        let dir = set(&json!({"require": {"acme/lib": "*", "acme/part": "*"}}).to_string());
        assert_eq!(lock(dir.path(), &catalog), Ok(Outcome::Written));
        assert_eq!(
            locked(dir.path()),
            [
                ("acme/base", "2.0.0"),
                ("acme/lib", "1.0.0"),
                ("acme/part", "2.0.0")
            ]
            .map(|(name, version)| (name.to_owned(), version.to_owned(), false))
        );
    }

    #[test]
    fn a_readable_offer_meets_a_requirement_beside_an_unreadable_one() {
        for key in ["replace", "provide"] {
            let part = |range: &str| json!([release("1.0.0", json!({key: {"acme/part": range}}))]);
            let app = json!([release("1.0.0", json!({"require": {"acme/part": "^1.0"}}))]);
            let catalog = Catalog(&[
                ("acme/app", app),
                ("acme/first", part("dev-main")),
                ("acme/second", part("1.0.0")),
            ]);
            let require = json!({"acme/app": "*", "acme/first": "*", "acme/second": "*"});
            let dir = set(&json!({"require": require}).to_string());
            let want = if key == "provide" {
                Ok(Outcome::Written)
            } else {
                Err(Error::new(
                    "acme/first and acme/second both replace acme/part, so both cannot be locked",
                ))
            };
            assert_eq!(lock(dir.path(), &catalog), want, "{key}");
        }
    }

    #[test]
    fn a_package_that_needs_an_extension_the_pinned_php_lacks_gets_a_warning() {
        let hub = dx_families::hub("composer").expect("composer is registered");
        let spec = Spec::from(hub);
        let needs = json!({"require": {"ext-Json": "*", "ext-mongodb": "*", "ext-zip": "*"}});
        let catalog = Catalog(&[("acme/db", json!([release("1.0.0", needs)]))]);
        let dir = set(&json!({"require-dev": {"acme/db": "^1.0"}}).to_string());
        let php = dx_lock_testing::dir_with(&[("php_version", PHP), ("loaded", "json\nZIP\n")]);
        let resolver = Php::new(&spec, php.path().join("php_version"), &catalog)
            .checking_extensions(php.path().join("loaded"));
        assert_eq!(
            dx_lock_testing::lock(&spec, dir.path(), &resolver, &NoFetch),
            Ok(Outcome::Written)
        );
        let text = fs::read_to_string(dir.path().join("composer.lock.json")).expect("lock");
        let lock = Lock::from_json(&text).expect("json");
        let warnings = resolver.warnings(&lock);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].starts_with("acme/db 1.0.0 requires PHP extensions")
                && warnings[0].contains("provide: mongodb."),
            "{warnings:?}"
        );
    }

    #[test]
    fn a_new_pinned_php_locks_again() {
        let hub = dx_families::hub("composer").expect("composer is registered");
        let spec = Spec::from(hub);
        let php = |version: &str, range: &str| release(version, json!({"require": {"php": range}}));
        let catalog = Catalog(&[(
            "acme/lib",
            json!([php("1.1.0", "~8.4.0"), php("1.0.0", "^8.0")]),
        )]);
        let dir = set(&json!({"require": {"acme/lib": "^1.0"}}).to_string());
        for (version, outcome, want) in [
            ("8.4.2", Outcome::Written, "1.1.0"),
            ("8.4.2", Outcome::Fresh, "1.1.0"),
            ("8.5.0", Outcome::Written, "1.0.0"),
        ] {
            let toolchain = pinned(version);
            let resolver = Php::new(&spec, toolchain.path().join("php_version"), &catalog);
            assert_eq!(
                dx_lock_testing::lock(&spec, dir.path(), &resolver, &NoFetch),
                Ok(outcome),
                "{version}"
            );
            assert_eq!(
                locked(dir.path()),
                [("acme/lib".to_owned(), want.to_owned(), false)],
                "{version}"
            );
        }
    }

    #[test]
    fn a_package_in_require_and_require_dev_satisfies_both() {
        let catalog = Catalog(&[(
            "acme/part",
            json!(["2.0.0", "1.1.0", "1.0.0"].map(|version| release(version, json!({})))),
        )]);
        for (require, dev, want) in [
            ("*", "^1.0", Some("1.1.0")),
            ("^1.0", "*", Some("1.1.0")),
            ("^2.0", "^1.0", None),
        ] {
            let manifest =
                json!({"require": {"acme/part": require}, "require-dev": {"acme/part": dev}});
            let dir = set(&manifest.to_string());
            let outcome = lock(dir.path(), &catalog);
            if let Some(version) = want {
                assert_eq!(outcome, Ok(Outcome::Written), "{manifest}");
                assert_eq!(
                    locked(dir.path()),
                    [("acme/part".to_owned(), version.to_owned(), false)],
                    "{manifest}"
                );
            } else {
                assert_eq!(
                    outcome,
                    Err(Error::new(
                        "acme/part: no stable release satisfies the root"
                    )),
                    "{manifest}"
                );
            }
        }
    }

    #[test]
    fn a_set_that_cannot_be_locked_says_why() {
        let needs = |name: &str, range: &str| json!({"require": {name: range}});
        let replaces =
            |range: &str| json!([release("1.0.0", json!({"replace": {"acme/part": range}}))]);
        for (releases, want) in [
            (
                vec![("acme/lib", json!([release("2.0.0", json!({}))]))],
                "acme/lib: no stable release satisfies the root",
            ),
            (
                vec![
                    (
                        "acme/lib",
                        json!([release("1.0.0", needs("acme/base", "^2.0"))]),
                    ),
                    ("acme/base", json!([release("1.0.0", json!({}))])),
                ],
                "acme/base: no stable release satisfies acme/lib",
            ),
            (
                vec![(
                    "acme/lib",
                    json!([release("1.0.0", needs("acme/base", "dev-main"))]),
                )],
                "acme/lib requires acme/base dev-main, which allows no stable release",
            ),
            (
                vec![],
                "acme/lib: not found on Packagist, the only repository the lock reads",
            ),
            (
                vec![
                    (
                        "acme/lib",
                        json!([
                            release("1.1.0", needs("acme/base", "^two")),
                            release("1.0.0", needs("acme/base", "^1.0")),
                        ]),
                    ),
                    ("acme/base", json!([release("1.0.0", json!({}))])),
                ],
                "acme/lib requires acme/base: \"two\" is not a release version; to lock acme/lib 1.0.0 instead, require that in composer.json",
            ),
            (
                vec![
                    (
                        "acme/lib",
                        json!([
                            release("1.1.0", needs("acme/down", "*")),
                            release("1.0.0", json!({})),
                        ]),
                    ),
                    ("acme/down", Value::Null),
                ],
                "acme/down: timed out",
            ),
            (
                vec![
                    (
                        "acme/lib",
                        json!([release(
                            "1.0.0",
                            json!({"require": {"acme/part": "^2.0", "acme/whole": "*"}})
                        )]),
                    ),
                    ("acme/part", json!([release("2.0.0", json!({}))])),
                    ("acme/whole", replaces("1.0.0")),
                ],
                "acme/whole 1.0.0 replaces acme/part 1.0.0, but acme/lib 1.0.0 requires acme/part ^2.0",
            ),
            (
                vec![
                    (
                        "acme/lib",
                        json!([release(
                            "1.0.0",
                            json!({"require": {"acme/addon": "^4.0", "acme/whole": "*"}})
                        )]),
                    ),
                    (
                        "acme/addon",
                        json!([
                            release("4.1.0", needs("acme/part", "^3.0")),
                            release("4.0.0", needs("acme/part", "^2.0")),
                        ]),
                    ),
                    ("acme/whole", replaces("1.0.0")),
                ],
                "acme/whole 1.0.0 replaces acme/part 1.0.0, but acme/addon 4.1.0 requires acme/part ^3.0",
            ),
            (
                vec![
                    (
                        "acme/lib",
                        json!([release(
                            "1.0.0",
                            json!({"require": {"acme/fork": "*", "acme/whole": "*"}})
                        )]),
                    ),
                    ("acme/fork", replaces("2.0.0")),
                    ("acme/whole", replaces("1.0.0")),
                ],
                "acme/fork and acme/whole both replace acme/part, so both cannot be locked",
            ),
            (
                vec![
                    (
                        "acme/lib",
                        json!([release(
                            "1.0.0",
                            json!({"require": {"acme/part": "*", "acme/whole": "*"}})
                        )]),
                    ),
                    ("acme/whole", replaces("dev-main")),
                ],
                "acme/whole 1.0.0 replaces acme/part: \"dev-main\" is a branch, and only stable releases lock",
            ),
            (
                vec![
                    (
                        "acme/lib",
                        json!([release(
                            "1.0.0",
                            json!({"require": {"acme/part": "^2.0", "acme/whole": "*"}})
                        )]),
                    ),
                    (
                        "acme/whole",
                        json!([
                            release("1.1.0", json!({"replace": {"acme/part": "1.0.0"}})),
                            release("1.0.0", json!({"replace": {"acme/part": "dev-main"}})),
                        ]),
                    ),
                ],
                "acme/whole 1.0.0 replaces acme/part: \"dev-main\" is a branch, and only stable releases lock",
            ),
            (
                vec![("acme/lib", json!({}))],
                "acme/lib: metadata lists no versions",
            ),
            (
                vec![("acme/lib", json!(["1.0.0"]))],
                "acme/lib: metadata has a bad version",
            ),
            (
                vec![(
                    "acme/lib",
                    json!([release("1.0.0", json!({"type": "composer-plugin"}))]),
                )],
                "acme/lib 1.0.0 is a composer-plugin package that autoloads no code, and Composer plugins never run here",
            ),
            (
                vec![("acme/lib", json!([{"version": "1.0.0"}]))],
                "acme/lib has no dist",
            ),
            (
                vec![(
                    "acme/lib",
                    json!([release(
                        "1.0.0",
                        json!({"dist": {"type": "git", "url": "https://example.com/lib"}})
                    )]),
                )],
                "acme/lib has no https zip dist; source-only packages are not supported",
            ),
            (
                vec![(
                    "acme/lib",
                    json!([release(
                        "1.0.0",
                        json!({"dist": {"type": "zip", "url": "http://example.com/lib.zip"}})
                    )]),
                )],
                "acme/lib has no https zip dist; source-only packages are not supported",
            ),
            (
                vec![
                    (
                        "acme/lib",
                        json!([
                            release("1.0.0", needs("acme/c", "*")),
                            release("1.1.0", needs("acme/b", "*")),
                        ]),
                    ),
                    (
                        "acme/b",
                        json!([release("1.0.0", needs("acme/lib", "1.0.0"))]),
                    ),
                    (
                        "acme/c",
                        json!([release("1.0.0", needs("acme/lib", "1.1.0"))]),
                    ),
                ],
                "acme/lib does not settle on one version: acme/b requires acme/lib 1.0.0, which refuses 1.1.0",
            ),
        ] {
            let dir = set(&json!({"require": {"acme/lib": "^1.0"}}).to_string());
            let error = lock(dir.path(), &Catalog(&releases)).expect_err(want);
            assert_eq!(error.to_string(), want);
            assert!(!dir.path().join("composer.lock").exists(), "{want}");
        }
    }

    #[test]
    fn a_missing_root_package_is_named_before_any_conflict() {
        let addon =
            |version: &str, part: &str| release(version, json!({"require": {"acme/part": part}}));
        let catalog = Catalog(&[
            (
                "acme/addon",
                json!([addon("4.1.0", "^12.0"), addon("4.0.0", "^11.0")]),
            ),
            (
                "acme/loop",
                json!([
                    release("1.1.0", json!({"require": {"acme/loop-b": "*"}})),
                    release("1.0.0", json!({"require": {"acme/loop-c": "*"}})),
                ]),
            ),
            (
                "acme/loop-b",
                json!([release("1.0.0", json!({"require": {"acme/loop": "1.0.0"}}))]),
            ),
            (
                "acme/loop-c",
                json!([release("1.0.0", json!({"require": {"acme/loop": "1.1.0"}}))]),
            ),
            (
                "acme/whole",
                json!([release(
                    "11.0.0",
                    json!({"replace": {"acme/part": "self.version"}})
                )]),
            ),
        ]);
        for require in [
            json!({"acme/addon": "^4.0", "acme/typo": "^1.0", "acme/whole": "^11.0"}),
            json!({"acme/loop": "^1.0", "acme/typo": "^1.0"}),
        ] {
            let dir = set(&json!({"require": require}).to_string());
            assert_eq!(
                lock(dir.path(), &catalog),
                Err(Error::missing(
                    "acme/typo: not found on Packagist, the only repository the lock reads"
                )),
                "{require}"
            );
        }
    }

    const SETS: usize = 300;

    const VERSIONS: [&str; 3] = ["2.0.0", "1.1.0", "1.0.0"];

    const RANGES: [(&str, &[&str]); 6] = [
        ("*", &VERSIONS),
        ("^1.0", &["1.1.0", "1.0.0"]),
        ("^1.1", &["1.1.0"]),
        ("^2.0", &["2.0.0"]),
        (">=1.1", &["2.0.0", "1.1.0"]),
        ("1.0.0", &["1.0.0"]),
    ];

    type Needs = Vec<(String, usize)>;
    type Picks<'set> = BTreeMap<&'set str, &'set Candidate>;

    struct Random(u64);

    impl Random {
        fn below(&mut self, limit: usize) -> usize {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut mixed = self.0;
            mixed = (mixed ^ (mixed >> 30u32)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            mixed = (mixed ^ (mixed >> 27u32)).wrapping_mul(0x94D0_49BB_1331_11EB);
            let limit = u64::try_from(limit).expect("limit");
            usize::try_from((mixed ^ (mixed >> 31u32)) % limit).expect("below the limit")
        }

        fn needs(&mut self, names: &[&str]) -> Needs {
            let count = self.below(3);
            iter::repeat_with(|| {
                let name = names[self.below(names.len())].to_owned();
                (name, self.below(RANGES.len()))
            })
            .take(count)
            .collect::<BTreeMap<_, _>>()
            .into_iter()
            .collect()
        }
    }

    #[derive(Debug)]
    struct Candidate {
        conflicts: Needs,
        needs: Needs,
        offer: Option<(&'static str, String, &'static str)>,
        readable: bool,
        version: &'static str,
    }

    impl Candidate {
        fn entry(&self) -> Value {
            let mut more =
                json!({"conflict": require(&self.conflicts), "require": require(&self.needs)});
            if let Some((key, name, version)) = &self.offer {
                more[key] = json!({name: version});
            }
            release(self.version, more)
        }

        fn offers(&self, name: &str, range: usize) -> bool {
            self.offer
                .as_ref()
                .is_some_and(|offer| offer.1 == name && RANGES[range].1.contains(&offer.2))
        }
    }

    fn require(needs: &Needs) -> Value {
        needs
            .iter()
            .map(|(name, range)| (name.clone(), RANGES[*range].0))
            .collect()
    }

    fn conflicting(picks: &Picks<'_>) -> bool {
        picks.iter().any(|(from, pick)| {
            pick.conflicts.iter().any(|(name, range)| {
                picks
                    .iter()
                    .filter(|other| other.0 != from)
                    .any(|(other, found)| {
                        let replaces = found.offer.as_ref().is_some_and(|offer| {
                            offer.0 == "replace" && found.offers(name, *range)
                        });
                        replaces || (other == name && RANGES[*range].1.contains(&found.version))
                    })
            })
        })
    }

    fn fits(root: &Needs, picks: &Picks<'_>) -> bool {
        if conflicting(picks) {
            return false;
        }
        let mut replaced = BTreeSet::new();
        let once = picks
            .values()
            .filter_map(|pick| pick.offer.as_ref())
            .filter(|offer| offer.0 == "replace")
            .all(|offer| !picks.contains_key(offer.1.as_str()) && replaced.insert(&offer.1));
        once && picks
            .values()
            .flat_map(|pick| &pick.needs)
            .chain(root)
            .all(|(name, range)| {
                picks
                    .get(name.as_str())
                    .is_some_and(|pick| RANGES[*range].1.contains(&pick.version))
                    || picks.values().any(|pick| pick.offers(name, *range))
            })
    }

    fn any_fits<'set>(
        root: &Needs,
        packages: &'set [(&'set str, Vec<Candidate>)],
        picks: &mut Picks<'set>,
    ) -> bool {
        let Some(((name, candidates), rest)) = packages.split_first() else {
            let asked = picks.keys().all(|name| {
                root.iter()
                    .chain(
                        picks
                            .iter()
                            .filter(|pick| pick.0 != name)
                            .flat_map(|pick| &pick.1.needs),
                    )
                    .any(|need| need.0 == *name)
            });
            return asked && fits(root, picks);
        };
        if any_fits(root, rest, picks) {
            return true;
        }
        for candidate in candidates {
            let _old = picks.insert(name, candidate);
            if any_fits(root, rest, picks) {
                return true;
            }
        }
        let _last = picks.remove(name);
        false
    }

    fn needed(root: &Needs, picks: &Picks<'_>) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut open = root.clone();
        while let Some((name, range)) = open.pop() {
            for (package, pick) in picks {
                if (*package == name || pick.offers(&name, range))
                    && found.insert((*package).to_owned())
                {
                    open.extend(pick.needs.clone());
                }
            }
        }
        found
    }

    fn compare_with_every_set(seed: u64, with_offers: bool, with_conflicts: bool) {
        let hub = dx_families::hub("composer").expect("composer is registered");
        let spec = Spec::from(hub);
        let php = pinned(PHP);
        let mut random = Random(seed);
        let names = ["acme/a", "acme/b", "acme/c", "acme/d", "acme/e"];
        let mut required_names = names.to_vec();
        required_names.push("acme/gone");
        let mut outcomes = BTreeSet::new();
        for case in 0..SETS {
            let packages: Vec<(&str, Vec<Candidate>)> = names
                .iter()
                .map(|name| {
                    let candidates = VERSIONS
                        .iter()
                        .filter_map(|version| {
                            let kept = random.below(4) > 0;
                            let needs = random.needs(&required_names);
                            let key = ["replace", "provide"][random.below(2)];
                            let other = required_names[random.below(required_names.len())];
                            let offer = (with_offers && random.below(2) == 0 && other != *name)
                                .then(|| (key, other.to_owned(), VERSIONS[random.below(3)]));
                            let conflicts = if with_conflicts {
                                random.needs(&names)
                            } else {
                                Needs::new()
                            };
                            kept.then_some(Candidate {
                                conflicts,
                                needs,
                                offer,
                                readable: true,
                                version,
                            })
                        })
                        .collect();
                    (*name, candidates)
                })
                .collect();
            let mut root = random.needs(&names);
            root.extend(random.needs(&names));
            let root: Needs = root
                .into_iter()
                .collect::<BTreeMap<_, _>>()
                .into_iter()
                .collect();
            let entries: Vec<(&str, Value)> = packages
                .iter()
                .map(|(name, candidates)| {
                    (*name, candidates.iter().map(Candidate::entry).collect())
                })
                .collect();
            let solvable = any_fits(&root, &packages, &mut Picks::new());

            let manifest = json!({"require": require(&root)}).to_string();
            let scratch = Scratch::new().expect("scratch");
            fs::write(scratch.set().join(&hub.manifest), manifest).expect("manifest");
            let catalog = Catalog(&entries);
            let outcome = Php::new(&spec, php.path().join("php_version"), &catalog)
                .resolve(&scratch, None, None)
                .map(|resolution| -> Vec<(String, String)> {
                    resolution
                        .packages
                        .into_iter()
                        .map(|package| (package.name, package.version))
                        .collect()
                });
            let text = || format!("set {case}: root {root:?}, packages {packages:?}, {outcome:?}");
            if let Ok(locked) = &outcome {
                let picks: Picks<'_> = locked
                    .iter()
                    .map(|(name, version)| {
                        let (found, candidates) = packages
                            .iter()
                            .find(|package| package.0 == name)
                            .expect("a package of the set");
                        let pick = candidates
                            .iter()
                            .find(|candidate| candidate.version == version)
                            .expect("a release of the package");
                        (*found, pick)
                    })
                    .collect();
                assert!(fits(&root, &picks), "{}", text());
                assert_eq!(
                    needed(&root, &picks),
                    picks.keys().map(|name| (*name).to_owned()).collect(),
                    "{}",
                    text()
                );
            } else {
                assert!(with_offers || !solvable, "{}", text());
            }
            let _new = outcomes.insert(outcome.is_ok());
        }
        assert_eq!(outcomes, BTreeSet::from([false, true]));
    }

    #[test]
    fn a_set_is_locked_exactly_when_some_set_fits() {
        compare_with_every_set(1, false, false);
    }

    #[test]
    fn a_set_with_conflicts_is_locked_exactly_when_some_set_fits() {
        compare_with_every_set(3, false, true);
    }

    #[test]
    fn a_set_with_conflicts_and_replaced_packages_is_locked_only_when_it_fits() {
        compare_with_every_set(4, true, true);
    }

    #[test]
    fn a_set_with_replaced_and_provided_packages_is_locked_only_when_it_fits() {
        compare_with_every_set(2, true, false);
    }

    fn is_older(set: &Picks<'_>, better: &Picks<'_>) -> bool {
        let age = |version: &str| VERSIONS.iter().position(|known| *known == version);
        let both: Vec<_> = set
            .iter()
            .filter_map(|(name, pick)| Some((age(pick.version), age(better.get(name)?.version))))
            .collect();
        both.iter().all(|(own, other)| own >= other) && both.iter().any(|(own, other)| own > other)
    }

    fn every_set<'set>(
        root: &Needs,
        packages: &'set [(&'set str, Vec<Candidate>)],
        picks: &mut Picks<'set>,
        found: &mut Vec<Picks<'set>>,
    ) {
        let Some(((name, candidates), rest)) = packages.split_first() else {
            let all = picks.keys().map(|name| (*name).to_owned()).collect();
            if fits(root, picks) && needed(root, picks) == all {
                found.push(picks.clone());
            }
            return;
        };
        every_set(root, rest, picks, found);
        for candidate in candidates {
            let _old = picks.insert(name, candidate);
            every_set(root, rest, picks, found);
        }
        let _last = picks.remove(name);
    }

    #[test]
    fn a_plugin_without_code_or_an_unreadable_requirement_stops_the_lock_only_when_every_other_set_is_older()
     {
        let hub = dx_families::hub("composer").expect("composer is registered");
        let spec = Spec::from(hub);
        let php = pinned(PHP);
        let mut random = Random(31);
        let names = ["acme/a", "acme/b", "acme/c", "acme/d"];
        let mut outcomes = BTreeSet::new();
        for case in 0..SETS {
            let packages: Vec<(&str, Vec<Candidate>)> = names
                .iter()
                .map(|name| {
                    let candidates = VERSIONS
                        .iter()
                        .map(|version| Candidate {
                            conflicts: Needs::new(),
                            needs: random.needs(&names),
                            offer: None,
                            readable: random.below(4) > 0,
                            version,
                        })
                        .collect();
                    (*name, candidates)
                })
                .collect();
            let root = random.needs(&names);
            let mut sets = Vec::new();
            every_set(&root, &packages, &mut Picks::new(), &mut sets);
            let readable: Vec<_> = sets
                .iter()
                .filter(|picks| picks.values().all(|pick| pick.readable))
                .collect();
            let want = readable
                .iter()
                .any(|set| !sets.iter().any(|better| is_older(set, better)));
            for shift in 0..names.len() {
                let renamed = |name: &str| {
                    let at = names.iter().position(|known| *known == name);
                    names[(at.expect("a known name") + shift) % names.len()].to_owned()
                };
                let rename = |needs: &Needs| -> Needs {
                    needs
                        .iter()
                        .map(|(name, range)| (renamed(name), *range))
                        .collect()
                };
                let entries: Vec<(String, Value)> = packages
                    .iter()
                    .map(|(name, candidates)| {
                        let releases = candidates
                            .iter()
                            .map(|candidate| {
                                let mut needs = require(&rename(&candidate.needs));
                                let plugin = !candidate.readable && shift % 2 == 1;
                                if !candidate.readable && !plugin {
                                    needs["acme/base"] = json!("^two");
                                }
                                let kind = if plugin { "composer-plugin" } else { "library" };
                                release(candidate.version, json!({"require": needs, "type": kind}))
                            })
                            .collect();
                        (renamed(name), releases)
                    })
                    .collect();
                let entries: Vec<(&str, Value)> = entries
                    .iter()
                    .map(|(name, releases)| (name.as_str(), releases.clone()))
                    .collect();
                let manifest = json!({"require": require(&rename(&root))}).to_string();
                let scratch = Scratch::new().expect("scratch");
                fs::write(scratch.set().join(&hub.manifest), manifest).expect("manifest");
                let catalog = Catalog(&entries);
                let outcome = Php::new(&spec, php.path().join("php_version"), &catalog)
                    .resolve(&scratch, None, None);
                let error = outcome.as_ref().err().map(ToString::to_string);
                assert_eq!(
                    outcome.is_ok(),
                    want,
                    "set {case}, shift {shift}: root {root:?}, packages {packages:?}, {error:?}"
                );
            }
            let _new = outcomes.insert((want, readable.is_empty()));
        }
        assert_eq!(
            outcomes,
            BTreeSet::from([(false, false), (false, true), (true, false)])
        );
    }

    #[test]
    fn a_branch_in_the_manifest_is_refused() {
        for (range, branch) in [
            ("dev-main", "dev-main"),
            ("2.0.x-dev as 2.0.0", "2.0.x-dev"),
            ("^1.0 || feature-dev", "feature-dev"),
        ] {
            let dir = set(&MANIFEST.replace("^1.1", range));
            let error = lock(dir.path(), &Remote(RefCell::default())).expect_err(range);
            assert_eq!(
                error.to_string(),
                format!(
                    "the root requires psr/http-factory: {branch:?} is a branch, and only stable releases lock"
                )
            );
        }
    }

    #[test]
    fn a_dev_minimum_stability_is_refused() {
        let dir = set(&MANIFEST.replacen('{', "{\n    \"minimum-stability\": \"dev\",", 1));
        let error = lock(dir.path(), &Remote(RefCell::default())).expect_err("unsupported");
        assert_eq!(
            error.to_string(),
            "minimum-stability \"dev\" is not supported; only stable releases lock"
        );
    }

    #[test]
    fn an_archive_with_an_unsafe_member_is_refused() {
        let dir = set(MANIFEST);
        let hub = dx_families::hub("composer").expect("composer is registered");
        let spec = Spec::from(hub);
        let php = pinned(PHP);
        let error = dx_lock_testing::lock(
            &spec,
            dir.path(),
            &Php::new(&spec, php.path().join("php_version"), &UnsafeArchive),
            &NoFetch,
        )
        .expect_err("dot dot");
        assert!(error.to_string().contains("'..'"), "{error}");
    }
}
