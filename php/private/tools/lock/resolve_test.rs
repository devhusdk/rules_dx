#[cfg(test)]
mod tests {
    use core::cell::RefCell;
    use dx_semver as _;
    use md5 as _;
    use serde_json as _;
    use std::fs;
    use std::io;
    use std::path::Path;

    use dx_lock::{Download, Error, Outcome, Spec};
    use dx_lock_testing::NoFetch;
    use php_lock::Php;

    const FACTORY_ZIP: &str = "https://example.com/zipball/factory.zip";
    const MESSAGE_ZIP: &str = "https://example.com/zipball/message.zip";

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

    fn lock(dir: &Path, remote: &Remote) -> Result<Outcome, Error> {
        let hub = dx_families::hub("composer").expect("composer is registered");
        let spec = Spec::from(hub);
        dx_lock_testing::lock(&spec, dir, &Php::new(&spec, remote), &NoFetch)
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
    fn a_branch_constraint_names_the_requirement() {
        let dir = set(&MANIFEST.replace("^1.1", "dev-main"));
        let error = lock(dir.path(), &Remote(RefCell::default())).expect_err("unsupported");
        assert!(error.to_string().contains("psr/http-factory"), "{error}");
    }

    #[test]
    fn a_dev_minimum_stability_is_refused() {
        let dir = set(&MANIFEST.replacen('{', "{\n    \"minimum-stability\": \"dev\",", 1));
        let error = lock(dir.path(), &Remote(RefCell::default())).expect_err("unsupported");
        assert!(error.to_string().contains("minimum-stability"), "{error}");
    }

    #[test]
    fn an_archive_with_an_unsafe_member_is_refused() {
        let dir = set(MANIFEST);
        let hub = dx_families::hub("composer").expect("composer is registered");
        let spec = Spec::from(hub);
        let error = dx_lock_testing::lock(
            &spec,
            dir.path(),
            &Php::new(&spec, &UnsafeArchive),
            &NoFetch,
        )
        .expect_err("dot dot");
        assert!(error.to_string().contains("'..'"), "{error}");
    }

    #[test]
    fn a_short_version_equals_its_padded_form_and_prereleases_are_not_releases() {
        use php_lock::{Constraint, parse_version};
        let release = |text: &str| parse_version(text).unwrap_or_else(|| panic!("{text}"));
        assert_eq!(release("1.2"), release("1.2.0"));
        assert_eq!(release("v1.2.3.0"), release("1.2.3"));
        assert!(release("1.2.3.4.5") > release("1.2.3.4"));
        assert!(parse_version("1.2.3-RC1").is_none());
        assert!(parse_version("dev-main").is_none());
        let caret = Constraint::parse("^1.2").expect("constraint");
        assert!(caret.allows(&release("1.2.0")));
        assert!(caret.allows(&release("1.9.9.9.9")));
        assert!(!caret.allows(&release("2.0")));
        let pinned = Constraint::parse("1.2.3").expect("constraint");
        assert!(pinned.allows(&release("1.2.3.0")));
    }

    #[test]
    fn constraints_split_like_composer() {
        use php_lock::{Constraint, parse_version};
        let release = |text: &str| parse_version(text).unwrap_or_else(|| panic!("{text}"));
        for (text, allowed, refused) in [
            ("^1.0|^2.0", ["1.5", "2.1"], ["0.9", "3.0"]),
            ("^1.0 | ^2.0", ["1.5", "2.1"], ["0.9", "3.0"]),
            ("^1.0 || ^2.0", ["1.5", "2.1"], ["0.9", "3.0"]),
            (">= 1.0 < 2.0", ["1.0", "1.9"], ["0.9", "2.0"]),
            (">=1.0, <2.0", ["1.0", "1.9"], ["0.9", "2.0"]),
            ("!= 1.5 , ^1.0", ["1.0", "1.6"], ["1.5", "2.0"]),
            ("1.0 - 2.0", ["1.0", "2.0.9"], ["0.9", "2.1"]),
        ] {
            let constraint =
                Constraint::parse(text).unwrap_or_else(|error| panic!("{text}: {error}"));
            for version in allowed {
                assert!(
                    constraint.allows(&release(version)),
                    "{text} allows {version}"
                );
            }
            for version in refused {
                assert!(
                    !constraint.allows(&release(version)),
                    "{text} refuses {version}"
                );
            }
        }
    }
}
