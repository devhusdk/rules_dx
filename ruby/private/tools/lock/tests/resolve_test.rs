#[cfg(test)]
mod tests {

    use core::cell::RefCell;
    use std::collections::BTreeMap;
    use std::fmt::Write as _;
    use std::fs;
    use std::path::Path;

    use dx_archive_testing::RawTar;
    use dx_lock::{Args, Download, Error, Lock, Outcome, Spec, run};
    use dx_lock_testing::NoFetch;
    use ruby_lock::Ruby;

    const GEMFILE: &str = "source \"https://rubygems.org\"\n\ngem \"rainbow\", \"~> 3.0\"\n\ngroup :test do\n  gem \"rspec-core\"\nend\n";

    const RAINBOW_INFO: &str = "---\n2.2.2 |checksum:00\n3.0.0 |checksum:OLDRAINBOW\n3.1.1 |checksum:RAINBOW\n4.0.0 |checksum:00\n";
    const RSPEC_INFO: &str = "---\n3.13.7 rspec-support:~> 3.13.0|checksum:RSPEC,ruby:>= 2.5\n3.14.0.rc1 rspec-support:~> 3.14.0|checksum:00\n";
    const SUPPORT_INFO: &str = "---\n3.13.8 |checksum:SUPPORT\n3.14.0 |checksum:00\n";
    const MODERN_INFO: &str = "---\n1.0.0 |checksum:MODERN,ruby:>= 2.7&< 9.0\n2.0.0 |checksum:00,ruby:>= 9.0\n2.0.0-x86_64-linux |checksum:00\n";
    const NATIVE_INFO: &str =
        "---\n1.0.0-x86_64-linux |checksum:00\n1.0.0-arm64-darwin |checksum:00\n";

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

        fn gems(&self) -> Vec<String> {
            self.seen
                .borrow()
                .iter()
                .filter(|url| {
                    Path::new(url.as_str())
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("gem"))
                })
                .cloned()
                .collect()
        }

        fn sha(&self, gem: &str) -> String {
            let entry = self
                .gems
                .iter()
                .find(|candidate| candidate.0 == gem)
                .expect("gem");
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

    fn gemfile(gems: &[&str]) -> String {
        format!(
            "source \"https://rubygems.org\"\ngem \"{}\"\n",
            gems.join("\"\ngem \"")
        )
    }

    fn set(gemfile: &str) -> dx_lock_testing::TempDir {
        dx_lock_testing::dir_with(&[("Gemfile", gemfile)])
    }

    fn lock(dir: &Path, index: &dyn Download, check: bool) -> Result<Outcome, Error> {
        let hub = dx_families::hub("ruby").expect("ruby is registered");
        let spec = Spec::from(hub);
        run(
            &spec,
            &dx_lock_testing::args(dir, check),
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
            archive.first().map(|item| item.urls.clone()),
            Some(vec![
                "https://rubygems.org/gems/rainbow-3.1.1.gem".to_owned()
            ])
        );
        assert_eq!(
            archive.first().map(|item| item.sha256.clone()),
            Some(index.sha("rainbow-3.1.1"))
        );
        let extras: Vec<String> = written
            .packages
            .iter()
            .map(|package| serde_json::to_string(&package.extra).expect("extra"))
            .collect();
        assert_eq!(
            extras,
            vec![
                r#"{"gemfile":{}}"#.to_owned(),
                r#"{"gem_deps":{"rspec-support":"~> 3.13.0"},"gemfile":{"groups":["test"]}}"#
                    .to_owned(),
                "{}".to_owned(),
            ]
        );
        let state = fs::read_to_string(dir.path().join("Gemfile.lock")).expect("state");
        assert_eq!(
            state,
            format!(
                "GEM\n  remote: https://rubygems.org/\n  specs:\n    rainbow (3.1.1)\n    rspec-core (3.13.7)\n      rspec-support (~> 3.13.0)\n    rspec-support (3.13.8)\n\nPLATFORMS\n  aarch64-linux\n  aarch64-mingw-ucrt\n  arm64-darwin\n  ruby\n  x64-mingw-ucrt\n  x86_64-linux\n\nDEPENDENCIES\n  rainbow (~> 3.0)\n  rspec-core\n\nCHECKSUMS\n  rainbow (3.1.1) sha256={}\n  rspec-core (3.13.7) sha256={}\n  rspec-support (3.13.8) sha256={}\n",
                index.sha("rainbow-3.1.1"),
                index.sha("rspec-core-3.13.7"),
                index.sha("rspec-support-3.13.8"),
            )
        );
        assert_eq!(lock(dir.path(), &Index::new(), true), Ok(Outcome::Fresh));
    }

    struct Served(BTreeMap<String, Vec<u8>>);

    impl Download for Served {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.0
                .get(url)
                .cloned()
                .ok_or_else(|| Error::new(format!("unexpected download of {url}")))
        }
    }

    fn rails() -> Served {
        let mut served = BTreeMap::new();
        for (name, deps, files) in [
            ("engine", "rails:= 1.0.0", ["lib/engine.rb"].as_slice()),
            ("rails", "railties:= 1.0.0", ["README.md"].as_slice()),
            (
                "railties",
                "",
                ["lib/rails.rb", "lib/minitest/rails_plugin.rb"].as_slice(),
            ),
            ("tzinfo-data", "", ["README.md"].as_slice()),
        ] {
            let bytes = gem("lib", files);
            let sum = dx_digest::sha256_hex(&bytes);
            let _info = served.insert(
                format!("https://rubygems.org/info/{name}"),
                format!("---\n1.0.0 {deps}|checksum:{sum}\n").into_bytes(),
            );
            let _gem = served.insert(format!("https://rubygems.org/gems/{name}-1.0.0.gem"), bytes);
        }
        Served(served)
    }

    fn providers(dir: &Path, name: &str) -> Vec<String> {
        let text = fs::read_to_string(dir.join("ruby.lock.json")).expect("lock");
        Lock::from_json(&text)
            .expect("lock parses")
            .packages
            .into_iter()
            .filter(|package| package.provides.iter().any(|provided| provided == name))
            .map(|package| package.name)
            .collect()
    }

    #[test]
    fn one_gem_provides_the_name_of_a_gem_without_ruby_files() {
        for (gems, name, provider) in [
            (["rails"].as_slice(), "rails", "rails"),
            (["rails", "railties"].as_slice(), "rails", "rails"),
            (["railties"].as_slice(), "rails", "railties"),
            (["engine", "railties"].as_slice(), "rails", "railties"),
            (["rails"].as_slice(), "minitest/rails_plugin", "railties"),
            (["tzinfo-data"].as_slice(), "tzinfo-data", "tzinfo-data"),
        ] {
            let dir = set(&gemfile(gems));
            assert_eq!(lock(dir.path(), &rails(), false), Ok(Outcome::Written));
            assert_eq!(providers(dir.path(), name), [provider], "{gems:?}");
        }
    }

    #[test]
    fn the_provider_of_a_name_follows_the_gemfile_of_a_locked_project() {
        let dir = set(&gemfile(&["rails"]));
        assert_eq!(lock(dir.path(), &rails(), false), Ok(Outcome::Written));
        for (gems, provider) in [
            (["railties"].as_slice(), "railties"),
            (["rails"].as_slice(), "rails"),
            (["engine", "railties"].as_slice(), "railties"),
            (["rails", "engine"].as_slice(), "rails"),
        ] {
            fs::write(dir.path().join("Gemfile"), gemfile(gems)).expect("Gemfile");
            assert_eq!(lock(dir.path(), &rails(), false), Ok(Outcome::Written));
            assert_eq!(providers(dir.path(), "rails"), [provider], "{gems:?}");
            assert_eq!(lock(dir.path(), &rails(), true), Ok(Outcome::Fresh));
        }
    }

    fn native() -> Served {
        let mut served = BTreeMap::new();
        for (name, lines) in [
            (
                "native",
                [
                    ("1.0.0", "portile:~> 2.8"),
                    ("1.0.0-aarch64-linux-gnu", ""),
                    ("1.0.0-x86_64-linux-gnu", ""),
                    ("1.0.0-x86_64-linux-musl", ""),
                ]
                .as_slice(),
            ),
            ("portile", [("2.8.9", "")].as_slice()),
        ] {
            let mut info = "---\n".to_owned();
            for &(version, deps) in lines {
                let bytes = gem("lib", &[format!("lib/{name}.rb").as_str()]);
                writeln!(
                    info,
                    "{version} {deps}|checksum:{}",
                    dx_digest::sha256_hex(&bytes)
                )
                .expect("index line");
                let _gem = served.insert(
                    format!("https://rubygems.org/gems/{name}-{version}.gem"),
                    bytes,
                );
            }
            let _info = served.insert(
                format!("https://rubygems.org/info/{name}"),
                info.into_bytes(),
            );
        }
        Served(served)
    }

    #[test]
    fn a_platform_of_the_gemfile_lock_pins_its_build_beside_the_source_gem() {
        let dir = set(&gemfile(&["native"]));
        fs::write(
            dir.path().join("Gemfile.lock"),
            "GEM\n  specs:\n\nPLATFORMS\n  aarch64-linux\n  x86_64-linux\n",
        )
        .expect("state");
        assert_eq!(lock(dir.path(), &native(), false), Ok(Outcome::Written));
        let text = fs::read_to_string(dir.path().join("ruby.lock.json")).expect("lock");
        let written = Lock::from_json(&text).expect("lock parses");
        let locked = written.packages.first().expect("native");
        let archives: Vec<(&str, String)> = locked
            .archives
            .iter()
            .map(|archive| (archive.platform.as_str(), archive.urls.join("")))
            .collect();
        let url = |version: &str| format!("https://rubygems.org/gems/native-{version}.gem");
        assert_eq!(
            archives,
            [
                ("", url("1.0.0")),
                ("linux_arm64", url("1.0.0-aarch64-linux-gnu")),
                ("linux_x86_64", url("1.0.0-x86_64-linux-gnu")),
            ]
        );
        assert_eq!(
            serde_json::to_string(&locked.extra).expect("extra"),
            r#"{"gem_deps":{"portile":"~> 2.8"},"gem_platform_deps":{"linux_arm64":{},"linux_x86_64":{}},"gemfile":{}}"#
        );
        assert_eq!(lock(dir.path(), &native(), true), Ok(Outcome::Fresh));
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
            index.gems(),
            vec!["https://rubygems.org/gems/rainbow-3.0.0.gem".to_owned()]
        );
        let written = fs::read_to_string(&state).expect("state");
        assert_eq!(
            written,
            "GEM\n  remote: https://rubygems.org/\n  specs:\n    rainbow (3.0.0)\n    rspec-core (3.13.7)\n      \
             rspec-support (~> 3.13.0)\n    rspec-support (3.13.8)\n\nPLATFORMS\n  aarch64-linux\n  aarch64-mingw-ucrt\n  arm64-darwin\n  ruby\n  x64-mingw-ucrt\n  x86_64-linux\n\nDEPENDENCIES\n  \
             rainbow (~> 3.0)\n  rspec-core\n\nCHECKSUMS\n  \
             rainbow (3.0.0) sha256=9db31d25a96beb1e5d21b028e3de7b8b26c1fc4e224188fd802f1bd8f2a873c3\n  \
             rspec-core (3.13.7) sha256=31769a2f651913285f704c0c1bf1e7630dbbe85fee24003f3770a2d8046b03a5\n  \
             rspec-support (3.13.8) sha256=53232a620ba8981650fadafc57fb110023390ba94e368c351224c065a086715c\n\n\
             BUNDLED WITH\n   2.6.9\n"
        );
    }

    #[test]
    fn an_upgrade_that_moves_nothing_downloads_no_gem() {
        let dir = set(GEMFILE);
        assert_eq!(lock(dir.path(), &Index::new(), false), Ok(Outcome::Written));
        let files = ["Gemfile.lock", "ruby.lock.json"].map(|name| dir.path().join(name));
        let before = files.each_ref().map(|path| fs::read(path).expect("locked"));
        let spec = Spec::from(dx_families::hub("ruby").expect("ruby is registered"));
        let index = Index::new();
        let args = Args {
            upgrade_all: true,
            ..dx_lock_testing::args(dir.path(), false)
        };
        assert_eq!(
            run(&spec, &args, &Ruby::new(&spec, &index), &NoFetch),
            Ok(Outcome::Written)
        );
        assert_eq!(index.gems(), Vec::<String>::new());
        let after = files.each_ref().map(|path| fs::read(path).expect("locked"));
        assert_eq!(after, before);
    }

    #[test]
    fn an_upgrade_moves_only_the_gems_it_names() {
        const SUPPORT: &str = "---\n3.13.7 |checksum:SUPPORT\n3.13.8 |checksum:SUPPORT\n";
        struct Older(Index);
        impl Download for Older {
            fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
                match url {
                    "https://rubygems.org/info/rspec-support" => Ok(SUPPORT
                        .replace("SUPPORT", &self.0.sha("rspec-support-3.13.8"))
                        .into_bytes()),
                    "https://rubygems.org/gems/rspec-support-3.13.7.gem" => self
                        .0
                        .bytes("https://rubygems.org/gems/rspec-support-3.13.8.gem"),
                    other => self.0.bytes(other),
                }
            }
        }
        let hub = dx_families::hub("ruby").expect("ruby is registered");
        let spec = Spec::from(hub);
        for (flags, rainbow, support) in [
            (vec![], "3.0.0", "3.13.7"),
            (vec!["--upgrade", "rainbow"], "3.1.1", "3.13.7"),
            (vec!["--upgrade", "rspec-support"], "3.0.0", "3.13.8"),
            (vec!["--upgrade-all"], "3.1.1", "3.13.8"),
        ] {
            let dir = set(GEMFILE);
            let state = dir.path().join("Gemfile.lock");
            fs::write(
                &state,
                "GEM\n  remote: https://rubygems.org/\n  specs:\n    rainbow (3.0.0)\n    rspec-core (3.13.7)\n    rspec-support (3.13.7)\n\nBUNDLED WITH\n   2.6.9\n",
            )
            .expect("state");
            let mut words = vec!["--dir".to_owned(), dir.path().display().to_string()];
            words.extend(flags.iter().map(|&flag| flag.to_owned()));
            let index = Older(Index::new());
            assert_eq!(
                run(
                    &spec,
                    &Args::parse(words).expect("flags"),
                    &Ruby::new(&spec, &index),
                    &NoFetch,
                ),
                Ok(Outcome::Written),
                "{flags:?}"
            );
            let written = fs::read_to_string(&state).expect("state");
            for wanted in [
                format!("    rainbow ({rainbow})\n"),
                format!("    rspec-support ({support})\n"),
                "BUNDLED WITH\n   2.6.9\n".to_owned(),
            ] {
                assert!(written.contains(&wanted), "{flags:?}: {written}");
            }
        }
    }

    const BUILDS: &[(&str, &[&str])] = &[
        (
            "app",
            &["1.0.0 bundler:>= 1.15|", "1.0.0-java bundler:>= 1.15|"],
        ),
        ("bundler", &["2.0.0 |"]),
        (
            "fast",
            &[
                "1.0.0 |",
                "1.0.0-x86_64-linux |",
                "1.1.0 |",
                "1.1.0-aarch64-linux |",
                "1.1.0-arm-linux-gnueabihf |",
                "1.1.0-arm64-darwin |",
                "1.1.0-arm64-darwin-23 |",
                "1.1.0-universal-mingw32 |",
                "1.1.0-x64-mingw-ucrt |ruby:< 3.0,",
                "1.1.0-x86-linux |",
                "1.1.0-x86_64-linux-gnu |",
                "1.1.0-x86_64-linux-musl |",
            ],
        ),
        (
            "jar",
            &["0.5.0 |", "0.5.0-java |", "0.6.0 |", "0.6.0-java |"],
        ),
        (
            "native",
            &[
                "1.0.0 portile:~> 2.8|",
                "1.0.0-arm64-darwin |",
                "1.0.0-x86_64-linux-gnu |",
                "1.1.0 portile:~> 2.8|",
                "1.1.0-arm64-darwin |",
                "1.1.0-x86_64-linux-gnu |",
            ],
        ),
        ("portile", &["2.8.9 |"]),
        ("script", &["1.0.0 |", "1.0.0-java jar:>= 0.5|"]),
        (
            "stuck",
            &[
                "1.0.0 portile:~> 2.8|",
                "1.0.0-java portile:>= 3|",
                "1.0.0-x86_64-linux jar:>= 100|",
            ],
        ),
    ];

    struct Platforms<'case> {
        case: &'case str,
        flags: &'case [&'case str],
        gems: &'case [&'case str],
        old: Option<(&'case [&'case str], &'case [&'case str])>,
        packages: &'case [&'case str],
        tail: &'case str,
        want: (&'case [&'case str], &'case [&'case str]),
    }

    fn build_sum(name: &str, version: &str) -> String {
        if version.contains('-') {
            dx_digest::sha256_hex(format!("{name}-{version}").as_bytes())
        } else {
            dx_digest::sha256_hex(&gem("lib", &[&format!("lib/{name}.rb")]))
        }
    }

    fn builds(later: &[&str]) -> Served {
        let mut served = BTreeMap::new();
        for &(name, lines) in BUILDS {
            let mut info = vec!["---".to_owned()];
            for line in lines.iter().chain(later) {
                let version = line.split(' ').next().expect("version");
                info.push(format!("{line}checksum:{}", build_sum(name, version)));
                if !version.contains('-') {
                    drop(served.insert(
                        format!("https://rubygems.org/gems/{name}-{version}.gem"),
                        gem("lib", &[&format!("lib/{name}.rb")]),
                    ));
                }
            }
            drop(served.insert(
                format!("https://rubygems.org/info/{name}"),
                format!("{}\n", info.join("\n")).into_bytes(),
            ));
        }
        Served(served)
    }

    fn state_of(specs: &[&str], platforms: &[&str], gems: &[&str], tail: &str) -> String {
        let is_bundler = |line: &str| line.starts_with("bundler (");
        let list = |lines: Vec<String>| lines.join("\n");
        let mut sums: Vec<String> = specs
            .iter()
            .filter(|line| !line.starts_with(' '))
            .map(|line| {
                let (name, version) = line
                    .strip_suffix(')')
                    .and_then(|pin| pin.split_once(" ("))
                    .expect("pin");
                format!("  {line} sha256={}", build_sum(name, version))
            })
            .collect();
        sums.sort();
        format!(
            "GEM\n  remote: https://rubygems.org/\n  specs:\n{}\n\nPLATFORMS\n{}\n\nDEPENDENCIES\n{}\n\nCHECKSUMS\n{}\n{tail}",
            list(
                specs
                    .iter()
                    .filter(|line| !is_bundler(line))
                    .map(|line| format!("    {line}"))
                    .collect()
            ),
            list(platforms.iter().map(|line| format!("  {line}")).collect()),
            list(gems.iter().map(|line| format!("  {line}")).collect()),
            list(sums),
        )
    }

    fn locked_packages(dir: &Path) -> Vec<String> {
        let text = fs::read_to_string(dir.join("ruby.lock.json")).expect("lock");
        Lock::from_json(&text)
            .expect("lock parses")
            .packages
            .iter()
            .map(|package| format!("{} {}", package.name, package.version))
            .collect()
    }

    #[test]
    fn the_platforms_of_a_gemfile_lock_are_kept() {
        const TWO: &str = "\nRUBY VERSION\n  ruby 4.0.10\n\nBUNDLED WITH\n  4.0.23\n";
        const THREE: &str = "\nRUBY VERSION\n   ruby 3.4.1p0\n\nBUNDLED WITH\n   2.6.9\n";
        const HOSTS: &[&str] = &["arm64-darwin", "ruby", "x86_64-linux"];
        const NATIVE: &[&str] = &[
            "native (1.0.0)",
            "  portile (~> 2.8)",
            "native (1.0.0-arm64-darwin)",
            "native (1.0.0-x86_64-linux-gnu)",
            "portile (2.8.9)",
        ];
        const NATIVE_NEXT: &[&str] = &[
            "native (1.1.0)",
            "  portile (~> 2.8)",
            "native (1.1.0-arm64-darwin)",
            "native (1.1.0-x86_64-linux-gnu)",
            "portile (2.8.9)",
        ];
        const FAST_NATIVE: &[&str] = &[
            "fast (1.0.0)",
            "fast (1.0.0-x86_64-linux)",
            "native (1.0.0)",
            "  portile (~> 2.8)",
            "native (1.0.0-x86_64-linux-gnu)",
            "portile (2.8.9)",
        ];
        for row in [
            Platforms {
                case: "an unchanged gem, two spaces",
                flags: &[],
                gems: &["native"],
                old: Some((NATIVE, HOSTS)),
                packages: &["native 1.0.0", "portile 2.8.9"],
                tail: TWO,
                want: (NATIVE, HOSTS),
            },
            Platforms {
                case: "an unchanged gem, three spaces",
                flags: &[],
                gems: &["native"],
                old: Some((NATIVE, HOSTS)),
                packages: &["native 1.0.0", "portile 2.8.9"],
                tail: THREE,
                want: (NATIVE, HOSTS),
            },
            Platforms {
                case: "an upgrade of one gem renames its build and leaves the other",
                flags: &["--upgrade", "fast"],
                gems: &["fast", "native"],
                old: Some((FAST_NATIVE, HOSTS)),
                packages: &["fast 1.1.0", "native 1.0.0", "portile 2.8.9"],
                tail: TWO,
                want: (
                    &[
                        "fast (1.1.0)",
                        "fast (1.1.0-arm64-darwin)",
                        "fast (1.1.0-x86_64-linux-gnu)",
                        "native (1.0.0)",
                        "  portile (~> 2.8)",
                        "native (1.0.0-x86_64-linux-gnu)",
                        "portile (2.8.9)",
                    ],
                    HOSTS,
                ),
            },
            Platforms {
                case: "an upgrade of every gem",
                flags: &["--upgrade-all"],
                gems: &["native"],
                old: Some((NATIVE, HOSTS)),
                packages: &["native 1.1.0", "portile 2.8.9"],
                tail: THREE,
                want: (NATIVE_NEXT, HOSTS),
            },
            Platforms {
                case: "a new gem on platforms with a version, a libc and an old CPU name",
                flags: &[],
                gems: &["fast"],
                old: Some((
                    &["portile (2.8.9)"],
                    &[
                        "aarch64-linux-gnu",
                        "arm64-darwin-24",
                        "armv7-linux",
                        "i686-linux",
                        "x64-mingw-ucrt",
                        "x86_64-linux-musl",
                    ],
                )),
                packages: &["fast 1.1.0"],
                tail: "",
                want: (
                    &[
                        "fast (1.1.0)",
                        "fast (1.1.0-aarch64-linux)",
                        "fast (1.1.0-arm-linux-gnueabihf)",
                        "fast (1.1.0-arm64-darwin)",
                        "fast (1.1.0-universal-mingw32)",
                        "fast (1.1.0-x86-linux)",
                        "fast (1.1.0-x86_64-linux-musl)",
                    ],
                    &[
                        "aarch64-linux-gnu",
                        "arm64-darwin-24",
                        "armv7-linux",
                        "i686-linux",
                        "ruby",
                        "x64-mingw-ucrt",
                        "x86_64-linux-musl",
                    ],
                ),
            },
            Platforms {
                case: "a removed gem",
                flags: &[],
                gems: &["fast"],
                old: Some((FAST_NATIVE, HOSTS)),
                packages: &["fast 1.0.0"],
                tail: TWO,
                want: (&["fast (1.0.0)", "fast (1.0.0-x86_64-linux)"], HOSTS),
            },
            Platforms {
                case: "a lock without the ruby platform keeps its version",
                flags: &[],
                gems: &["native"],
                old: Some((&["native (1.0.0-x86_64-linux-gnu)"], &["x86_64-linux"])),
                packages: &["native 1.0.0", "portile 2.8.9"],
                tail: TWO,
                want: (
                    &[
                        "native (1.0.0)",
                        "  portile (~> 2.8)",
                        "native (1.0.0-x86_64-linux-gnu)",
                        "portile (2.8.9)",
                    ],
                    &["ruby", "x86_64-linux"],
                ),
            },
            Platforms {
                case: "a gem that only one platform needs",
                flags: &[],
                gems: &["script"],
                old: Some((
                    &[
                        "jar (0.5.0)",
                        "script (1.0.0)",
                        "script (1.0.0-java)",
                        "  jar (>= 0.5)",
                    ],
                    &["java", "ruby"],
                )),
                packages: &["script 1.0.0"],
                tail: TWO,
                want: (
                    &[
                        "jar (0.5.0)",
                        "script (1.0.0)",
                        "script (1.0.0-java)",
                        "  jar (>= 0.5)",
                    ],
                    &["java", "ruby"],
                ),
            },
            Platforms {
                case: "a new gem that only one platform needs brings its own build",
                flags: &[],
                gems: &["script"],
                old: Some((&["portile (2.8.9)"], &["java"])),
                packages: &["script 1.0.0"],
                tail: TWO,
                want: (
                    &[
                        "jar (0.6.0)",
                        "jar (0.6.0-java)",
                        "script (1.0.0)",
                        "script (1.0.0-java)",
                        "  jar (>= 0.5)",
                    ],
                    &["java", "ruby"],
                ),
            },
            Platforms {
                case: "a build whose dependencies cannot be met",
                flags: &[],
                gems: &["stuck"],
                old: Some((&["portile (2.8.9)"], &["java", "x86_64-linux"])),
                packages: &["portile 2.8.9", "stuck 1.0.0"],
                tail: TWO,
                want: (
                    &["portile (2.8.9)", "stuck (1.0.0)", "  portile (~> 2.8)"],
                    &["java", "ruby", "x86_64-linux"],
                ),
            },
            Platforms {
                case: "a dependency on bundler",
                flags: &[],
                gems: &["app"],
                old: Some((
                    &[
                        "app (1.0.0)",
                        "  bundler (>= 1.15)",
                        "app (1.0.0-java)",
                        "  bundler (>= 1.15)",
                        "bundler (2.0.0)",
                    ],
                    &["java", "ruby"],
                )),
                packages: &["app 1.0.0", "bundler 2.0.0"],
                tail: TWO,
                want: (
                    &[
                        "app (1.0.0)",
                        "  bundler (>= 1.15)",
                        "app (1.0.0-java)",
                        "  bundler (>= 1.15)",
                        "bundler (2.0.0)",
                    ],
                    &["java", "ruby"],
                ),
            },
            Platforms {
                case: "no Gemfile.lock",
                flags: &[],
                gems: &["app", "fast"],
                old: None,
                packages: &["app 1.0.0", "bundler 2.0.0", "fast 1.1.0"],
                tail: "",
                want: (
                    &[
                        "app (1.0.0)",
                        "  bundler (>= 1.15)",
                        "fast (1.1.0)",
                        "fast (1.1.0-aarch64-linux)",
                        "fast (1.1.0-arm64-darwin)",
                        "fast (1.1.0-universal-mingw32)",
                        "fast (1.1.0-x86_64-linux-gnu)",
                    ],
                    &[
                        "aarch64-linux",
                        "aarch64-mingw-ucrt",
                        "arm64-darwin",
                        "ruby",
                        "x64-mingw-ucrt",
                        "x86_64-linux",
                    ],
                ),
            },
            Platforms {
                case: "a Gemfile.lock that lists no platform but ruby",
                flags: &[],
                gems: &["app", "fast"],
                old: Some((&[], &["ruby"])),
                packages: &["app 1.0.0", "bundler 2.0.0", "fast 1.1.0"],
                tail: "",
                want: (
                    &["app (1.0.0)", "  bundler (>= 1.15)", "fast (1.1.0)"],
                    &["ruby"],
                ),
            },
        ] {
            let dir = set(&gemfile(row.gems));
            let state = dir.path().join("Gemfile.lock");
            if let Some((specs, platforms)) = row.old {
                fs::write(&state, state_of(specs, platforms, row.gems, row.tail)).expect("state");
            }
            let spec = Spec::from(dx_families::hub("ruby").expect("ruby is registered"));
            let mut words = vec!["--dir".to_owned(), dir.path().display().to_string()];
            words.extend(row.flags.iter().map(|&flag| flag.to_owned()));
            let index = builds(&[]);
            let args = Args::parse(words).expect("flags");
            assert_eq!(
                run(&spec, &args, &Ruby::new(&spec, &index), &NoFetch),
                Ok(Outcome::Written),
                "{}",
                row.case
            );
            let want = state_of(row.want.0, row.want.1, row.gems, row.tail);
            let read = || fs::read_to_string(&state).expect("state");
            assert_eq!(read(), want, "{}", row.case);
            assert_eq!(locked_packages(dir.path()), row.packages, "{}", row.case);
            assert_eq!(
                lock(dir.path(), &index, true),
                Ok(Outcome::Fresh),
                "{}",
                row.case
            );
            fs::write(
                dir.path().join("Gemfile"),
                format!("{}\n", gemfile(row.gems)),
            )
            .expect("Gemfile");
            assert_eq!(
                lock(dir.path(), &builds(&["99.0.0 |"]), false),
                Ok(Outcome::Written),
                "{}",
                row.case
            );
            assert_eq!(read(), want, "{}, locked again", row.case);
            assert_eq!(locked_packages(dir.path()), row.packages, "{}", row.case);
        }
    }

    #[test]
    fn a_state_that_is_not_text_is_refused() {
        let dir = set(GEMFILE);
        fs::write(dir.path().join("Gemfile.lock"), b"\xff").expect("state");
        let error = lock(dir.path(), &Index::new(), false).expect_err("state");
        assert!(error.to_string().starts_with("Gemfile.lock: "), "{error}");
    }

    #[test]
    fn a_state_that_cannot_be_read_names_the_line() {
        let dir = set(GEMFILE);
        let state = dir.path().join("Gemfile.lock");
        fs::write(&state, "GEM\n  specs:\n    rainbow\n").expect("state");
        let error = lock(dir.path(), &Index::new(), false).expect_err("state");
        assert_eq!(
            error.to_string(),
            "Gemfile.lock: cannot read the line \"rainbow\" on line 3"
        );
        fs::write(&state, "").expect("state");
        assert_eq!(lock(dir.path(), &Index::new(), false), Ok(Outcome::Written));
    }

    #[test]
    fn a_gemfile_that_cannot_be_locked_names_the_line() {
        for (gemfile, want) in [
            (
                "source \"https://rubygems.org\"\ngem \"x\", git: \"https://example.com/x\"\n",
                "line 2: `gem \"x\"` takes `git:`, and dx takes gems from rubygems.org only; depend on the Bazel target of a gem of this repository. Write each gem on its own line, such as `gem \"rack\", \"3.1.8\"`",
            ),
            (
                "source \"https://gems.example.com\"\n",
                "line 1: source https://gems.example.com is not https://rubygems.org",
            ),
            (
                "gem \"x\", \"~> one!\"\n",
                "line 1: \"~> one!\" is not a gem requirement",
            ),
            (
                "\nsource ENV[\"GEMS\"]\n",
                "line 2: dx reads a Gemfile as a plain list and does not run it, so it can't use `ENV`. Write each gem on its own line, such as `gem \"rack\", \"3.1.8\"`",
            ),
        ] {
            let error = lock(set(gemfile).path(), &Index::new(), false).expect_err(want);
            assert_eq!(error.to_string(), format!("Gemfile: {want}"));
        }
    }

    #[test]
    fn a_requirement_picks_the_newest_gem_it_allows() {
        struct Versions(&'static [&'static str]);
        impl Download for Versions {
            fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
                let packed = gem("lib", &["lib/lib.rb"]);
                if url != "https://rubygems.org/info/lib" {
                    return Ok(packed);
                }
                let sha256 = dx_digest::sha256_hex(&packed);
                let lines: Vec<String> = self
                    .0
                    .iter()
                    .map(|version| format!("{version} |checksum:{sha256}\n"))
                    .collect();
                Ok(format!("---\n{}", lines.concat()).into_bytes())
            }
        }
        let index = Versions(&[
            "1.9",
            "1.10",
            "2.4.1",
            "2.4.9",
            "2.5.0",
            "2.9",
            "3.0.0.rc9",
            "3.0.0.rc10",
            "3.0.0",
            "3.9",
            "4.0",
            "4.1.0.rc1",
        ]);
        for (requirement, version, clauses) in [
            ("\"~> 1.9\"", "1.10", " (~> 1.9)"),
            ("\"~> 2.4.1\"", "2.4.9", " (~> 2.4.1)"),
            ("\"~> 2.3\"", "2.9", " (~> 2.3)"),
            ("\"~> 3\"", "3.9", " (~> 3)"),
            ("\"= 3.0\"", "3.0.0", " (= 3.0)"),
            (
                "\"< 3.0.0\", \">= 3.0.0.rc1\"",
                "3.0.0.rc10",
                " (>= 3.0.0.rc1, < 3.0.0)",
            ),
            (
                "\"<= 3.0.0\", \">= 3.0.0.rc1\"",
                "3.0.0",
                " (>= 3.0.0.rc1, <= 3.0.0)",
            ),
            ("\">= 0\"", "4.0", ""),
        ] {
            let dir = set(&format!("gem \"lib\", {requirement}\n"));
            assert_eq!(
                lock(dir.path(), &index, false),
                Ok(Outcome::Written),
                "{requirement}"
            );
            let text = fs::read_to_string(dir.path().join("ruby.lock.json")).expect("lock");
            let packages = Lock::from_json(&text).expect("lock parses").packages;
            let found: Vec<&str> = packages
                .iter()
                .map(|package| package.version.as_str())
                .collect();
            assert_eq!(found, [version], "{requirement}");
            let state = fs::read_to_string(dir.path().join("Gemfile.lock")).expect("state");
            assert!(
                state.contains(&format!("DEPENDENCIES\n  lib{clauses}\n\n")),
                "{requirement}: {state}"
            );
        }
    }

    #[test]
    fn a_gem_of_the_gemfile_keeps_its_groups_and_options() {
        let dir = set(
            "group :development do\n  gem \"rspec-core\", require: false\nend\nplatforms :mri do\n  gem \"rainbow\", \"~> 3.0\"\nend\n",
        );
        assert_eq!(lock(dir.path(), &Index::new(), false), Ok(Outcome::Written));
        let text = fs::read_to_string(dir.path().join("ruby.lock.json")).expect("lock");
        let declared: Vec<Option<serde_json::Value>> = Lock::from_json(&text)
            .expect("lock parses")
            .packages
            .iter()
            .map(|package| package.extra.get("gemfile").cloned())
            .collect();
        assert_eq!(
            declared,
            [
                Some(serde_json::json!({"options": ["platforms :mri"]})),
                Some(serde_json::json!({"groups": ["development"], "options": ["require: false"]})),
                None,
            ]
        );
    }

    #[test]
    fn only_gems_that_no_other_group_reaches_are_dev() {
        let core = "gem \"rspec-core\"";
        let support = "gem \"rspec-support\"";
        for (gemfile, want) in [
            (format!("{core}, group: :test\n"), [true, true]),
            (
                format!("{core}, groups: [:development, :test]\n"),
                [true, true],
            ),
            (
                format!("{core}, groups: [:test, :production]\n"),
                [false, false],
            ),
            (
                format!("group :test do\n  {core}\nend\n{support}\n"),
                [true, false],
            ),
            (format!("{core}, require: false\n"), [false, false]),
            (
                "group :test, optional: true do\n  gem(\"rspec-core\",\n    \">= 0\")\nend\n"
                    .to_owned(),
                [true, true],
            ),
        ] {
            let dir = set(&gemfile);
            assert_eq!(
                lock(dir.path(), &Index::new(), false),
                Ok(Outcome::Written),
                "{gemfile}"
            );
            let text = fs::read_to_string(dir.path().join("ruby.lock.json")).expect("lock");
            let packages = Lock::from_json(&text).expect("lock parses").packages;
            let dev: Vec<(&str, bool)> = packages
                .iter()
                .map(|package| (package.name.as_str(), package.dev))
                .collect();
            assert_eq!(
                dev,
                [("rspec-core", want[0]), ("rspec-support", want[1])],
                "{gemfile}"
            );
        }
    }

    #[test]
    fn a_gem_that_differs_from_the_index_is_refused() {
        struct Swapped(Index);
        impl Download for Swapped {
            fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
                if url == "https://rubygems.org/gems/modern-1.0.0.gem" {
                    return Ok(gem("lib", &["lib/other.rb"]));
                }
                self.0.bytes(url)
            }
        }
        let index = Index::new();
        let stated = index.sha("modern-1.0.0");
        let found = dx_digest::sha256_hex(&gem("lib", &["lib/other.rb"]));
        let dir = set("gem \"modern\"\n");
        let error = lock(dir.path(), &Swapped(index), false).expect_err("refused");
        assert_eq!(
            error.to_string(),
            format!(
                "gem modern 1.0.0: https://rubygems.org/gems/modern-1.0.0.gem has the sha256 {found}, the index states {stated}"
            )
        );
        assert!(!dir.path().join("Gemfile.lock").exists());
    }

    #[test]
    fn an_unsatisfiable_requirement_fails() {
        let dir = set("source \"https://rubygems.org\"\ngem \"rainbow\", \">= 9\"\n");
        let error = lock(dir.path(), &Index::new(), false).expect_err("refused");
        assert_eq!(error.to_string(), "no version of rainbow satisfies >= 9");
    }

    #[test]
    fn versions_whose_ruby_requirement_excludes_the_pinned_ruby_are_skipped() {
        let dir = set("source \"https://rubygems.org\"\ngem \"modern\"\n");
        assert_eq!(lock(dir.path(), &Index::new(), false), Ok(Outcome::Written));
        let state = fs::read_to_string(dir.path().join("Gemfile.lock")).expect("state");
        assert_eq!(
            state,
            "GEM\n  remote: https://rubygems.org/\n  specs:\n    modern (1.0.0)\n\nPLATFORMS\n  aarch64-linux\n  aarch64-mingw-ucrt\n  arm64-darwin\n  ruby\n  x64-mingw-ucrt\n  x86_64-linux\n\n\
             DEPENDENCIES\n  modern\n\nCHECKSUMS\n  \
             modern (1.0.0) sha256=eb0501744eb12a95de3671f9cf6c9f7fdfe9dc842cbf3dc5a4f0dccda15589ab\n"
        );
    }

    #[test]
    fn a_requirement_only_a_newer_ruby_meets_fails() {
        let dir = set("source \"https://rubygems.org\"\ngem \"modern\", \">= 2\"\n");
        let error = lock(dir.path(), &Index::new(), false).expect_err("refused");
        assert_eq!(
            error.to_string(),
            format!(
                "no version of modern satisfies >= 2 on the pinned Ruby {}; modern 2.0.0 needs ruby >= 9.0",
                ruby_lock::pinned_ruby()
            )
        );
    }

    fn sorbet(info: &[&str]) -> Served {
        let mut served = BTreeMap::new();
        for (name, lines) in [
            ("checker", ["1.0.0 checker-static:= 1.0.0|"].as_slice()),
            ("checker-static", info),
        ] {
            let mut text = vec!["---".to_owned()];
            for line in lines {
                let (version, _) = line.split_once(' ').expect("version");
                let bytes = gem("lib", &[&format!("lib/{name}.rb")]);
                text.push(format!("{line}checksum:{}", dx_digest::sha256_hex(&bytes)));
                drop(served.insert(
                    format!("https://rubygems.org/gems/{name}-{version}.gem"),
                    bytes,
                ));
            }
            drop(served.insert(
                format!("https://rubygems.org/info/{name}"),
                format!("{}\n", text.join("\n")).into_bytes(),
            ));
        }
        Served(served)
    }

    #[test]
    fn a_gem_with_only_platform_builds_locks_one_build_per_host() {
        let served = sorbet(&[
            "1.0.0-aarch64-linux |",
            "1.0.0-java |",
            "1.0.0-universal-darwin |",
            "1.0.0-x86_64-linux |",
        ]);
        let dir = set(&gemfile(&["checker"]));
        assert_eq!(lock(dir.path(), &served, false), Ok(Outcome::Written));
        let text = fs::read_to_string(dir.path().join("ruby.lock.json")).expect("lock");
        let written = Lock::from_json(&text).expect("lock parses");
        let builds: Vec<(&str, &str)> = written
            .packages
            .iter()
            .filter(|package| package.name == "checker-static")
            .flat_map(|package| &package.archives)
            .map(|archive| {
                let url = archive.urls.first().expect("url");
                let file = url.rsplit('/').next().expect("file");
                (archive.platform.as_str(), file)
            })
            .collect();
        assert_eq!(
            builds,
            [
                ("linux_arm64", "checker-static-1.0.0-aarch64-linux.gem"),
                ("linux_x86_64", "checker-static-1.0.0-x86_64-linux.gem"),
                ("macos_arm64", "checker-static-1.0.0-universal-darwin.gem"),
            ]
        );
        let state = fs::read_to_string(dir.path().join("Gemfile.lock")).expect("state");
        assert_eq!(
            locked_packages(dir.path()),
            ["checker 1.0.0", "checker-static 1.0.0"]
        );
        assert_eq!(lock(dir.path(), &served, true), Ok(Outcome::Fresh));
        assert_eq!(lock(dir.path(), &served, false), Ok(Outcome::Fresh));
        assert_eq!(
            fs::read_to_string(dir.path().join("Gemfile.lock")).expect("state"),
            state
        );
    }

    #[test]
    fn a_gem_with_no_build_for_any_host_fails() {
        let dir = set(&gemfile(&["checker"]));
        let error = lock(dir.path(), &sorbet(&["1.0.0-java |"]), false).expect_err("refused");
        assert_eq!(
            error.to_string(),
            "no version of checker-static satisfies = 1.0.0 on a platform dx supports; checker-static 1.0.0 ships only platform builds (java)"
        );
    }

    #[test]
    fn a_gemfile_ruby_line_the_pinned_ruby_misses_fails() {
        let dir = set("source \"https://rubygems.org\"\nruby \">= 9.0\"\ngem \"rainbow\"\n");
        let error = lock(dir.path(), &Index::new(), false).expect_err("refused");
        assert_eq!(
            error.to_string(),
            format!(
                "Gemfile: line 2: ruby >= 9.0 does not allow the pinned Ruby {}",
                ruby_lock::pinned_ruby()
            )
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
        assert_eq!(
            error.to_string(),
            "gem modern 1.0.0: https://rubygems.org/gems/modern-1.0.0.gem: data.tar.gz: archive member name \
             \"../lib/modern.rb\" must not contain '.' or '..'"
        );
    }
}
