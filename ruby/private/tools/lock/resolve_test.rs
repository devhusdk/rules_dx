<<<<<<< HEAD
//! Ruby lock resolution from Gemfile pins and rubygems index fixtures.

#[cfg(test)]
mod tests {
    use core::cell::RefCell;
    use std::fs;
    use std::path::Path;

    use dx_lock::{Args, Download, Error, Lock, Outcome, run};
    use dx_lock_testing::NoFetch;
    use ruby_lock::{Ruby, pinned_ruby};
    use serde_json::to_string;

    const GEMFILE: &str = "source \"https://rubygems.org\"\n\ngem \"rainbow\", \"~> 3.0\"\n\ngroup :test do\n  gem \"rspec-core\"\nend\n";

=======
//! Ruby lock resolve tests.

#[cfg(test)]
mod tests {

    use Path;
    use core::cell::RefCell;
    use std::fs;

    use dx_archive_testing::RawTar;
    use dx_lock::{Args, Download, Error, Lock, Outcome, run};
    use dx_lock_testing::NoFetch;
    use ruby_lock::Ruby;

    const GEMFILE: &str = "source \"https://rubygems.org\"\n\ngem \"rainbow\", \"~> 3.0\"\n\ngroup :test do\n  gem \"rspec-core\"\nend\n";

>>>>>>> origin/main
    const RAINBOW_INFO: &str = "---\n2.2.2 |checksum:00\n3.0.0 |checksum:OLDRAINBOW\n3.1.1 |checksum:RAINBOW\n4.0.0 |checksum:00\n";
    const RSPEC_INFO: &str = "---\n3.13.7 rspec-support:~> 3.13.0|checksum:RSPEC,ruby:>= 2.5\n3.14.0.rc1 rspec-support:~> 3.14.0|checksum:00\n";
    const SUPPORT_INFO: &str = "---\n3.13.8 |checksum:SUPPORT\n3.14.0 |checksum:00\n";
    const MODERN_INFO: &str = "---\n1.0.0 |checksum:MODERN,ruby:>= 2.7&< 9.0\n2.0.0 |checksum:00,ruby:>= 9.0\n2.0.0-x86_64-linux |checksum:00\n";
    const NATIVE_INFO: &str =
        "---\n1.0.0-x86_64-linux |checksum:00\n1.0.0-arm64-darwin |checksum:00\n";

<<<<<<< HEAD
    type Summary = (String, String, Vec<String>, Vec<String>, bool);

    struct Index {
        gems: Vec<(String, Vec<u8>)>,
        seen: RefCell<Vec<String>>,
    }

    impl Index {
        fn new() -> Self {
            let gems = vec![
                ("rainbow-3.0.0".to_owned(), gem("lib", &["lib/rainbow.rb"])),
                (
                    "rainbow-3.1.1".to_owned(),
                    gem("lib", &["lib/rainbow.rb", "lib/rainbow/color.rb"]),
                ),
                (
                    "rspec-core-3.13.7".to_owned(),
                    gem("lib", &["lib/rspec/core.rb", "exe/rspec"]),
                ),
                (
                    "rspec-support-3.13.8".to_owned(),
                    gem("lib", &["lib/rspec/support.rb"]),
                ),
                ("modern-1.0.0".to_owned(), gem("lib", &["lib/modern.rb"])),
            ];
            Self {
                gems,
                seen: RefCell::default(),
            }
        }

        fn sha(&self, gem: &str) -> String {
            let entry = self.gems.iter().find(|entry| entry.0 == gem).expect("gem");
=======
    fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = dx_archive::TarWriter::new();
        for &(path, bytes) in files {
            writer.add_file(path, bytes, 0o644).expect("tar entry");
        }
        writer.finish_tar().expect("tar")
    }

    fn gz(bytes: &[u8]) -> Vec<u8> {
        dx_archive::gzip(bytes).expect("gzip")
    }

    fn gem(require_path: &str, files: &[&str]) -> Vec<u8> {
        let metadata = format!(
            "--- !ruby/object:Gem::Specification\nname: x\nrequire_paths:\n- {require_path}\nfiles: []\n"
        );
        let entries: Vec<(&str, &[u8])> =
            files.iter().map(|file| (*file, b"".as_slice())).collect();
        let data = gz(&tar(&entries));
        let packed = gz(metadata.as_bytes());
        tar(&[("metadata.gz", &packed), ("data.tar.gz", &data)])
    }

    type Summary = (String, String, Vec<String>, Vec<String>, bool);

    struct Index {
        gems: Vec<(String, Vec<u8>)>,
        seen: RefCell<Vec<String>>,
    }

    impl Index {
        fn new() -> Self {
            let gems = vec![
                ("rainbow-3.0.0".to_owned(), gem("lib", &["lib/rainbow.rb"])),
                (
                    "rainbow-3.1.1".to_owned(),
                    gem("lib", &["lib/rainbow.rb", "lib/rainbow/color.rb"]),
                ),
                (
                    "rspec-core-3.13.7".to_owned(),
                    gem("lib", &["lib/rspec/core.rb", "exe/rspec"]),
                ),
                (
                    "rspec-support-3.13.8".to_owned(),
                    gem("lib", &["lib/rspec/support.rb"]),
                ),
                ("modern-1.0.0".to_owned(), gem("lib", &["lib/modern.rb"])),
            ];
            Self {
                gems,
                seen: RefCell::default(),
            }
        }

        fn sha(&self, gem: &str) -> String {
            let entry = self
                .gems
                .iter()
                .find(|candidate| candidate.0 == gem)
                .expect("gem");
>>>>>>> origin/main
            dx_digest::sha256_hex(&entry.1)
        }
    }

    impl Download for Index {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.seen.borrow_mut().push(url.to_owned());
            let info = |text: &str| {
                Ok(text
                    .replace("OLDRAINBOW", &self.sha("rainbow-3.0.0"))
                    .replace("RAINBOW", &self.sha("rainbow-3.1.1"))
                    .replace("RSPEC", &self.sha("rspec-core-3.13.7"))
                    .replace("SUPPORT", &self.sha("rspec-support-3.13.8"))
                    .replace("MODERN", &self.sha("modern-1.0.0"))
                    .into_bytes())
            };
            match url {
                "https://rubygems.org/info/rainbow" => info(RAINBOW_INFO),
                "https://rubygems.org/info/rspec-core" => info(RSPEC_INFO),
                "https://rubygems.org/info/rspec-support" => info(SUPPORT_INFO),
                "https://rubygems.org/info/modern" => info(MODERN_INFO),
                "https://rubygems.org/info/native" => info(NATIVE_INFO),
                other => {
                    let stem = other
                        .strip_prefix("https://rubygems.org/gems/")
                        .and_then(|rest| rest.strip_suffix(".gem"));
                    self.gems
                        .iter()
                        .find(|entry| Some(entry.0.as_str()) == stem)
                        .map(|entry| entry.1.clone())
                        .ok_or_else(|| Error::new(format!("unexpected download of {other}")))
                }
            }
        }
    }

<<<<<<< HEAD
    fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = dx_archive::TarWriter::new();
        for entry in files {
            writer.add_file(entry.0, entry.1, 0o644).expect("tar entry");
        }
        writer.finish_tar().expect("tar")
    }

    fn gz(bytes: &[u8]) -> Vec<u8> {
        dx_archive::gzip(bytes).expect("gzip")
    }

    fn gem(require_path: &str, files: &[&str]) -> Vec<u8> {
        let metadata = format!(
            "--- !ruby/object:Gem::Specification\nname: x\nrequire_paths:\n- {require_path}\nfiles: []\n"
        );
        let entries: Vec<(&str, &[u8])> =
            files.iter().map(|file| (*file, b"".as_slice())).collect();
        let data = gz(&tar(&entries));
        let packed = gz(metadata.as_bytes());
        tar(&[("metadata.gz", &packed), ("data.tar.gz", &data)])
    }

=======
>>>>>>> origin/main
    fn set(gemfile: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("set directory");
        fs::write(dir.path().join("Gemfile"), gemfile).expect("Gemfile");
        dir
    }

    fn lock(dir: &Path, index: &Index, check: bool) -> Result<Outcome, Error> {
        let hub = dx_families::hub("ruby").expect("ruby is registered");
        let spec = Ruby::spec(hub);
        run(
            &spec,
            &Args {
                dir: dir.to_owned(),
                check,
                upgrade: Vec::new(),
            },
            &Ruby::new(&spec, index),
            &NoFetch,
        )
    }

    #[test]
    fn index_fixtures_write_the_lock_and_gemfile_lock() {
        let dir = set(GEMFILE);
        let index = Index::new();
        assert_eq!(lock(dir.path(), &index, false), Ok(Outcome::Written));
        let text = fs::read_to_string(dir.path().join("ruby.lock.json")).expect("lock");
        let written = Lock::from_json(&text).expect("lock parses");
        let summary: Vec<Summary> = written
            .packages
            .iter()
            .map(|package| {
                (
                    package.name.clone(),
                    package.version.clone(),
                    package.deps.clone(),
                    package.provides.clone(),
                    package.dev,
                )
            })
            .collect();
        let strings = |items: &[&str]| {
            items
                .iter()
                .map(|item| (*item).to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            summary,
            vec![
                (
                    "rainbow".to_owned(),
                    "3.1.1".to_owned(),
                    strings(&[]),
                    strings(&["rainbow"]),
                    false
                ),
                (
                    "rspec-core".to_owned(),
                    "3.13.7".to_owned(),
                    strings(&["rspec-support"]),
                    strings(&["rspec/core"]),
                    true
                ),
                (
                    "rspec-support".to_owned(),
                    "3.13.8".to_owned(),
                    strings(&[]),
                    strings(&["rspec/support"]),
                    true
                ),
            ]
        );
        let archive = &written.packages.first().expect("rainbow").archives;
        assert_eq!(
<<<<<<< HEAD
            archive.first().map(|entry| entry.urls.clone()),
=======
            archive.first().map(|item| item.urls.clone()),
>>>>>>> origin/main
            Some(vec![
                "https://rubygems.org/gems/rainbow-3.1.1.gem".to_owned()
            ])
        );
        assert_eq!(
<<<<<<< HEAD
            archive.first().map(|entry| entry.sha256.clone()),
=======
            archive.first().map(|item| item.sha256.clone()),
>>>>>>> origin/main
            Some(index.sha("rainbow-3.1.1"))
        );
        let extras: Vec<String> = written
            .packages
            .iter()
<<<<<<< HEAD
            .map(|package| to_string(&package.extra).expect("extra"))
=======
            .map(|package| serde_json::to_string(&package.extra).expect("extra"))
>>>>>>> origin/main
            .collect();
        assert_eq!(
            extras,
            vec![
                "{}".to_owned(),
                r#"{"gem_deps":{"rspec-support":"~> 3.13.0"}}"#.to_owned(),
                "{}".to_owned(),
            ]
        );
        let state = fs::read_to_string(dir.path().join("Gemfile.lock")).expect("state");
        assert_eq!(
            state,
            format!(
                "GEM\n  remote: https://rubygems.org/\n  specs:\n    rainbow (3.1.1)\n    rspec-core (3.13.7)\n      rspec-support (~> 3.13.0)\n    rspec-support (3.13.8)\n\nPLATFORMS\n  ruby\n\nDEPENDENCIES\n  rainbow (~> 3.0)\n  rspec-core\n\nCHECKSUMS\n  rainbow (3.1.1) sha256={}\n  rspec-core (3.13.7) sha256={}\n  rspec-support (3.13.8) sha256={}\n",
                index.sha("rainbow-3.1.1"),
                index.sha("rspec-core-3.13.7"),
                index.sha("rspec-support-3.13.8"),
            )
        );
        assert_eq!(lock(dir.path(), &Index::new(), true), Ok(Outcome::Fresh));
    }

    #[test]
    fn locked_versions_are_kept_and_unchanged_gems_are_not_downloaded() {
        let dir = set(GEMFILE);
        assert_eq!(lock(dir.path(), &Index::new(), false), Ok(Outcome::Written));
        let state = dir.path().join("Gemfile.lock");
        let pinned = format!(
            "{}\nBUNDLED WITH\n   2.6.9\n",
            fs::read_to_string(&state)
                .expect("state")
                .replace("rainbow (3.1.1)\n", "rainbow (3.0.0)\n")
        );
        fs::write(&state, pinned).expect("state");
        fs::write(dir.path().join("Gemfile"), format!("{GEMFILE}\n")).expect("Gemfile");
        let index = Index::new();
        assert_eq!(lock(dir.path(), &index, false), Ok(Outcome::Written));
        assert_eq!(
            index
                .seen
                .borrow()
                .iter()
                .filter(|url| {
<<<<<<< HEAD
                    Path::new(url)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("gem"))
=======
                    Path::new(url.as_str())
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("gem"))
>>>>>>> origin/main
                })
                .cloned()
                .collect::<Vec<_>>(),
            vec!["https://rubygems.org/gems/rainbow-3.0.0.gem".to_owned()]
        );
        let written = fs::read_to_string(&state).expect("state");
        assert!(written.contains("    rainbow (3.0.0)\n"), "{written}");
        assert!(written.ends_with("\nBUNDLED WITH\n   2.6.9\n"), "{written}");
    }

    #[test]
    fn a_git_gem_fails() {
        let dir =
            set("source \"https://rubygems.org\"\ngem \"x\", git: \"https://example.com/x\"\n");
        let error = lock(dir.path(), &Index::new(), false).expect_err("refused");
        assert!(error.to_string().contains("uses git:"), "{error}");
    }

    #[test]
    fn an_unsatisfiable_requirement_fails() {
        let dir = set("source \"https://rubygems.org\"\ngem \"rainbow\", \">= 9\"\n");
        let error = lock(dir.path(), &Index::new(), false).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("no version of rainbow satisfies >= 9"),
            "{error}"
        );
    }

    #[test]
    fn versions_whose_ruby_requirement_excludes_the_pinned_ruby_are_skipped() {
        let dir = set("source \"https://rubygems.org\"\ngem \"modern\"\n");
        assert_eq!(lock(dir.path(), &Index::new(), false), Ok(Outcome::Written));
        let state = fs::read_to_string(dir.path().join("Gemfile.lock")).expect("state");
        assert!(state.contains("    modern (1.0.0)\n"), "{state}");
    }

    #[test]
    fn a_requirement_only_a_newer_ruby_meets_fails() {
        let dir = set("source \"https://rubygems.org\"\ngem \"modern\", \">= 2\"\n");
        let error = lock(dir.path(), &Index::new(), false).expect_err("refused");
        assert!(
<<<<<<< HEAD
            error.to_string().contains(&format!(
                "no version of modern satisfies >= 2 on the pinned Ruby {}; modern 2.0.0 needs ruby >= 9.0",
                pinned_ruby()
            )),
            "{error}"
        );
    }

    #[test]
    fn a_gem_with_only_platform_builds_fails() {
        let dir = set("source \"https://rubygems.org\"\ngem \"native\"\n");
        let error = lock(dir.path(), &Index::new(), false).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("native 1.0.0 ships only platform builds (arm64-darwin, x86_64-linux)"),
            "{error}"
        );
    }

    #[test]
    fn a_gemfile_ruby_line_the_pinned_ruby_misses_fails() {
        let dir = set("source \"https://rubygems.org\"\nruby \">= 9.0\"\ngem \"rainbow\"\n");
        let error = lock(dir.path(), &Index::new(), false).expect_err("refused");
        assert!(
            error.to_string().contains(&format!(
                "ruby >= 9.0 does not allow the pinned Ruby {}",
                pinned_ruby()
            )),
            "{error}"
        );
        let later_dir =
            set("source \"https://rubygems.org\"\nruby \">= 3.0\"\ngem \"rainbow\", \"~> 3.0\"\n");
        assert_eq!(
            lock(later_dir.path(), &Index::new(), false),
            Ok(Outcome::Written)
        );
    }

    #[test]
    fn a_gem_with_an_unsafe_member_is_refused() {
        let mut writer = dx_archive_testing::RawTar::new();
        writer.add_file("../lib/modern.rb", b"").expect("tar entry");
        let data = gz(&writer.finish().expect("tar"));
        let metadata =
            gz(b"--- !ruby/object:Gem::Specification\nname: modern\nrequire_paths:\n- lib\n");
        let mut index = Index::new();
        for entry in &mut index.gems {
            if entry.0 == "modern-1.0.0" {
                entry.1 = tar(&[("metadata.gz", &metadata), ("data.tar.gz", &data)]);
            }
        }
        let dir = set("source \"https://rubygems.org\"\ngem \"modern\"\n");
        let error = lock(dir.path(), &index, false).expect_err("dot dot");
        assert!(error.to_string().contains("'..'"), "{error}");
    }
=======
        error.to_string().contains(&format!(
            "no version of modern satisfies >= 2 on the pinned Ruby {}; modern 2.0.0 needs ruby >= 9.0",
            ruby_lock::pinned_ruby()
        )),
        "{error}"
    );
    }

    #[test]
    fn a_gem_with_only_platform_builds_fails() {
        let dir = set("source \"https://rubygems.org\"\ngem \"native\"\n");
        let error = lock(dir.path(), &Index::new(), false).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("native 1.0.0 ships only platform builds (arm64-darwin, x86_64-linux)"),
            "{error}"
        );
    }

    #[test]
    fn a_gemfile_ruby_line_the_pinned_ruby_misses_fails() {
        let dir = set("source \"https://rubygems.org\"\nruby \">= 9.0\"\ngem \"rainbow\"\n");
        let error = lock(dir.path(), &Index::new(), false).expect_err("refused");
        assert!(
            error.to_string().contains(&format!(
                "ruby >= 9.0 does not allow the pinned Ruby {}",
                ruby_lock::pinned_ruby()
            )),
            "{error}"
        );
        let relaxed =
            set("source \"https://rubygems.org\"\nruby \">= 3.0\"\ngem \"rainbow\", \"~> 3.0\"\n");
        assert_eq!(
            lock(relaxed.path(), &Index::new(), false),
            Ok(Outcome::Written)
        );
    }

    #[test]
    fn a_gem_with_an_unsafe_member_is_refused() {
        let mut writer = RawTar::new();
        writer.add_file("../lib/modern.rb", b"").expect("tar entry");
        let data = gz(&writer.finish().expect("tar"));
        let metadata =
            gz(b"--- !ruby/object:Gem::Specification\nname: modern\nrequire_paths:\n- lib\n");
        let mut index = Index::new();
        for entry in &mut index.gems {
            if entry.0 == "modern-1.0.0" {
                entry.1 = tar(&[("metadata.gz", &metadata), ("data.tar.gz", &data)]);
            }
        }
        let dir = set("source \"https://rubygems.org\"\ngem \"modern\"\n");
        let error = lock(dir.path(), &index, false).expect_err("dot dot");
        assert!(error.to_string().contains("'..'"), "{error}");
    }
>>>>>>> origin/main
}
