#[cfg(test)]
mod tests {
    use dx_archive::gzip;
    use dx_archive_testing::RawTar;
    use dx_lock::{Download, Error, Lock, Outcome, Resolver as _, Scratch, Spec};
    use dx_lock_testing::{FixtureFetch, NoFetch};
    use elixir_lock::Hex;
    use std::fs;
    use std::path::Path;

    const MIX_EXS: &str = "defmodule Bench.MixProject do
  use Mix.Project

  def project, do: [app: :bench, version: \"0.1.0\", deps: [{:benchee, \"~> 1.5\"}]]
end
";

    const MIX_LOCK: &str = r#"%{
  "benchee": {:hex, :benchee, "1.5.1", "b95cbc36c4b98969a5c592a246e171041eb683c56bad1cb4f49a3b081ba66087", [:mix], [{:deep_merge, "~> 1.0", [hex: :deep_merge, repo: "hexpm", optional: false]}, {:statistex, "~> 1.1", [hex: :statistex, repo: "hexpm", optional: false]}, {:table, "~> 0.1.0", [hex: :table, repo: "hexpm", optional: true]}], "hexpm", "a539301f8dfd4efc5c5123bfb9d47ebde20092a863a5b5b16c2a60d2243dfce7"},
  "deep_merge": {:hex, :deep_merge, "1.0.2", "476aa7ea61c54de96220051b998d893869069094da65b96101aebf79416f8a1e", [:mix], [], "hexpm", "737a53cdc9758fedbb608bdc213969e65729466c4ef3cd8e8726d0335dff116c"},
  "statistex": {:hex, :statistex, "1.1.1", "73612aa7f79e53c30569be065fd121e380f1cf57bc4c2da5b41be9246da18df9", [:mix], [], "hexpm", "310c4b49b34adf683de3103639006bed233ab54c08a4add65a531448e653857c"},
}
"#;

    fn mix_exs(deps: &str) -> String {
        MIX_EXS.replace("{:benchee, \"~> 1.5\"}", deps)
    }

    fn set(files: &[(&str, &str)]) -> dx_lock_testing::TempDir {
        dx_lock_testing::dir_with(files)
    }

    fn spec() -> Spec {
        elixir_lock::spec(dx_families::hub("hex").expect("hex registry entry"))
    }

    fn lock(dir: &Path) -> Result<Outcome, Error> {
        lock_with(dir, |_| Err(Error::new("mix ran")))
    }

    fn lock_with(
        dir: &Path,
        get: impl Fn(&Scratch) -> Result<(), Error>,
    ) -> Result<Outcome, Error> {
        lock_from(dir, &releases(), get)
    }

    fn lock_from(
        dir: &Path,
        download: &dyn Download,
        get: impl Fn(&Scratch) -> Result<(), Error>,
    ) -> Result<Outcome, Error> {
        let spec = spec();
        dx_lock_testing::lock(&spec, dir, &Hex::new(&spec, download, get), &NoFetch)
    }

    fn releases() -> FixtureFetch {
        FixtureFetch::new(&[
            ("/benchee-1.5.1.tar", "BENCHEE"),
            ("/deep_merge-1.0.2.tar", "DEEP_MERGE"),
            ("/statistex-1.1.1.tar", "STATISTEX"),
        ])
    }

    struct OneRelease(Vec<u8>);

    impl Download for OneRelease {
        fn bytes(&self, _: &str) -> Result<Vec<u8>, Error> {
            Ok(self.0.clone())
        }
    }

    fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = RawTar::new();
        for (name, data) in files {
            writer.add_file(name, data).expect("append");
        }
        writer.finish().expect("tar")
    }

    fn release(metadata: &str, sources: &[(&str, &[u8])]) -> OneRelease {
        OneRelease(tar(&[
            ("metadata.config", metadata.as_bytes()),
            (
                "contents.tar.gz",
                &gzip(&tar(sources)).expect("contents.tar.gz"),
            ),
        ]))
    }

    fn lock_release(metadata: &str, sources: &[(&str, &[u8])]) -> Result<Vec<String>, Error> {
        let served = release(metadata, sources);
        let mix_lock = format!(
            "%{{\n  \"demo\": {{:hex, :demo, \"1.0.0\", \"\", [:rebar3], [], \"hexpm\", \"{}\"}},\n}}\n",
            dx_digest::sha256_hex(&served.0)
        );
        let dir = set(&[
            ("mix.exs", &mix_exs("{:demo, \"1.0.0\"}")),
            ("mix.lock", &mix_lock),
        ]);
        let _outcome: Outcome = lock_from(dir.path(), &served, |_| Err(Error::new("mix ran")))?;
        let text = fs::read_to_string(dir.path().join(spec().lock_name())).expect("lock");
        Ok(Lock::from_json(&text)?.packages.remove(0).provides)
    }

    fn get(scratch: &Scratch) -> Result<(), Error> {
        dx_test_scratch::write_file(scratch.set(), "mix.lock", MIX_LOCK);
        Ok(())
    }

    fn golden(dir: &Path, env: &str, rel: &str) {
        dx_lock_testing::assert_golden(env, &dir.join(spec().lock_name()), rel);
    }

    #[test]
    fn a_mix_lock_writes_the_golden_lock() {
        let dir = set(&[("mix.exs", MIX_EXS), ("mix.lock", MIX_LOCK)]);
        assert_eq!(lock(dir.path()), Ok(Outcome::Written));
        golden(
            dir.path(),
            "MIX_GOLDEN",
            "elixir/private/tools/lock/testdata/mix.lock.json",
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("mix.lock")).expect("mix.lock"),
            MIX_LOCK
        );
    }

    #[test]
    fn an_unchanged_set_is_fresh() {
        let dir = set(&[("mix.exs", MIX_EXS), ("mix.lock", MIX_LOCK)]);
        assert_eq!(lock(dir.path()), Ok(Outcome::Written));
        assert_eq!(lock(dir.path()), Ok(Outcome::Fresh));
    }

    #[test]
    fn mix_completes_a_lock_that_is_missing_or_holds_only_versions() {
        for files in [
            &[("mix.exs", MIX_EXS)][..],
            &[
                ("mix.exs", MIX_EXS),
                (
                    "mix.lock",
                    "%{\n  \"benchee\": {:hex, :benchee, \"1.5.1\"},\n}\n",
                ),
            ][..],
        ] {
            let dir = set(files);
            let failed = lock(dir.path()).expect_err("mix fails");
            assert_eq!(failed.to_string(), "mix ran");
            assert_eq!(lock_with(dir.path(), get), Ok(Outcome::Written));
            assert_eq!(
                fs::read_to_string(dir.path().join("mix.lock")).expect("mix.lock"),
                MIX_LOCK
            );
            golden(
                dir.path(),
                "MIX_GOLDEN",
                "elixir/private/tools/lock/testdata/mix.lock.json",
            );
            assert_eq!(lock(dir.path()), Ok(Outcome::Fresh));
        }
    }

    #[test]
    fn mix_locks_again_what_no_longer_meets_the_manifest() {
        let stale = MIX_LOCK.replace("\"1.5.1\"", "\"1.4.0\"");
        let added = MIX_LOCK.replace("\"benchee\":", "\"other\":");
        for kept in [&stale, &added] {
            let dir = set(&[("mix.exs", MIX_EXS), ("mix.lock", kept)]);
            assert_eq!(lock_with(dir.path(), get), Ok(Outcome::Written));
            assert_eq!(
                fs::read_to_string(dir.path().join("mix.lock")).expect("mix.lock"),
                MIX_LOCK
            );
        }
    }

    #[test]
    fn mix_locks_again_when_nothing_needs_a_locked_package() {
        let unused = MIX_LOCK.replace(
            "  \"statistex\"",
            "  \"jsx\": {:hex, :jsx, \"3.1.0\", \"\", [:rebar3], [], \"hexpm\", \"0000000000000000000000000000000000000000000000000000000000000000\"},\n  \"statistex\"",
        );
        let dir = set(&[("mix.exs", MIX_EXS), ("mix.lock", &unused)]);
        let error = lock(dir.path()).expect_err("unused").to_string();
        assert!(
            error.contains("jsx is locked, but nothing needs it"),
            "{error}"
        );
        assert_eq!(lock_with(dir.path(), get), Ok(Outcome::Written));
        assert_eq!(
            fs::read_to_string(dir.path().join("mix.lock")).expect("mix.lock"),
            MIX_LOCK
        );
        golden(
            dir.path(),
            "MIX_GOLDEN",
            "elixir/private/tools/lock/testdata/mix.lock.json",
        );
    }

    #[test]
    fn packages_that_only_a_local_project_needs_stay_locked() {
        for manifest in [
            mix_exs("{:local, path: \"../local\"}"),
            mix_exs("{:sibling, in_umbrella: true}"),
            MIX_EXS.replace(
                "deps: [{:benchee, \"~> 1.5\"}]",
                "apps_path: \"apps\", deps: []",
            ),
        ] {
            let dir = set(&[("mix.exs", &manifest), ("mix.lock", MIX_LOCK)]);
            assert_eq!(lock(dir.path()), Ok(Outcome::Written));
            assert_eq!(
                fs::read_to_string(dir.path().join("mix.lock")).expect("mix.lock"),
                MIX_LOCK
            );
        }
    }

    #[test]
    fn a_lock_that_mix_cannot_bring_to_the_manifest_names_the_update_command() {
        for (manifest, problem) in [
            (
                mix_exs("{:benchee, \"== 1.4.0\"}"),
                "benchee 1.5.1 does not meet \"== 1.4.0\"",
            ),
            (
                mix_exs("{:benchee, \"~> 1.5\"}, {:decimal, \"~> 2.0\"}"),
                "decimal is not locked",
            ),
            (
                mix_exs("{:benchee, version()}"),
                "its requirements could not be read",
            ),
        ] {
            let dir = set(&[("mix.exs", &manifest), ("mix.lock", MIX_LOCK)]);
            let error = lock(dir.path()).expect_err("stale").to_string();
            for part in [
                "mix.lock is not known to meet mix.exs",
                problem,
                "Run `dx update --apply hex`",
                "mix ran",
            ] {
                assert!(error.contains(part), "{error}");
            }
            assert_eq!(
                fs::read_to_string(dir.path().join("mix.lock")).expect("mix.lock"),
                MIX_LOCK
            );
            assert!(!dir.path().join(spec().lock_name()).exists());
        }
    }

    #[test]
    fn a_set_whose_mix_writes_no_lock_fails() {
        let dir = set(&[("mix.exs", MIX_EXS)]);
        let error = lock_with(dir.path(), |_| Ok(())).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("mix deps.get wrote no mix.lock; list a package in mix.exs first"),
            "{error}"
        );
    }

    const COMMIT: &str = "aca0ad953417b29bab2c41eeb4c37c98606c848b";

    fn git_lock(source: &str, options: &str) -> String {
        format!(
            "%{{\n  \"cowlib\": {{:git, \"{source}\", \"{COMMIT}\", [{options}]}},\n  \"ranch\": {{:git, \"https://github.com/a/ranch.git\", \"{COMMIT}\", []}},\n}}\n"
        )
    }

    fn repository() -> OneRelease {
        let top = format!("cowlib-{COMMIT}");
        let sources: [(&str, &[u8]); 3] = [
            ("src/cow_http.erl", b"-module(cow_http).\n"),
            ("test/cow_tests.erl", b"-module(cow_tests).\n"),
            ("lib/cow.ex", b"defmodule Cow do\nend\n"),
        ];
        let named = sources.map(|(name, text)| (format!("{top}/{name}"), text));
        let files: Vec<(&str, &[u8])> = named
            .iter()
            .map(|(name, text)| (name.as_str(), *text))
            .collect();
        OneRelease(gzip(&tar(&files)).expect("archive"))
    }

    #[test]
    fn a_git_package_is_locked_as_the_archive_of_its_commit() {
        let text = git_lock("https://github.com/ninenines/cowlib", "tag: \"v2.16.0\"");
        let manifest = mix_exs("{:cowlib, github: \"ninenines/cowlib\", tag: \"v2.16.0\"}");
        let dir = set(&[("mix.exs", &manifest), ("mix.lock", &text)]);
        let served = repository();
        let read_by_mix = |scratch: &Scratch| {
            dx_test_scratch::write_file(
                &scratch.tmp(),
                "git_deps.json",
                "{\"cowlib\": [false, [\"ranch\"]], \"ranch\": [false, []]}",
            );
            Ok(())
        };
        assert_eq!(
            lock_from(dir.path(), &served, read_by_mix),
            Ok(Outcome::Written)
        );
        let written = fs::read_to_string(dir.path().join(spec().lock_name())).expect("lock");
        let packages = Lock::from_json(&written).expect("lock").packages;
        let [cowlib, ranch] = packages.as_slice() else {
            panic!("{written}");
        };
        assert_eq!(
            (cowlib.version.as_str(), ranch.version.as_str()),
            ("2.16.0", COMMIT)
        );
        assert_eq!(cowlib.deps, ["ranch"]);
        assert_eq!(cowlib.provides, ["Cow", "app:cowlib", "cow_http"]);
        let [archive] = cowlib.archives.as_slice() else {
            panic!("{written}");
        };
        assert_eq!(
            archive.urls,
            [format!(
                "https://github.com/ninenines/cowlib/archive/{COMMIT}.tar.gz"
            )]
        );
        assert_eq!(archive.strip_prefix, format!("cowlib-{COMMIT}"));
        assert_eq!(archive.sha256, dx_digest::sha256_hex(&served.0));

        dx_test_scratch::write_file(dir.path(), "mix.exs", &format!("{manifest}\n"));
        assert_eq!(lock(dir.path()), Ok(Outcome::Written));
        let again = fs::read_to_string(dir.path().join(spec().lock_name())).expect("lock");
        assert_eq!(
            Lock::from_json(&again).expect("lock").packages,
            packages,
            "an unchanged commit is not read again"
        );
    }

    #[test]
    fn a_git_package_without_code_is_locked_as_files() {
        let manifest = |folder: &str, options: &str| {
            mix_exs(&format!(
                "{{:cowlib, github: \"ninenines/cowlib\", sparse: \"{folder}\"{options}}}, {{:ranch, github: \"a/ranch\"}}"
            ))
        };
        let mix_lock = |folder: &str| {
            git_lock(
                "https://github.com/ninenines/cowlib",
                &format!("sparse: \"{folder}\", depth: 1"),
            )
        };
        let assets = ", app: false, compile: false";
        let dir = set(&[
            ("mix.exs", &manifest("lib", assets)),
            ("mix.lock", &mix_lock("lib")),
        ]);
        let served = repository();
        let relock = |has_code: bool| {
            lock_from(dir.path(), &served, move |scratch: &Scratch| {
                dx_test_scratch::write_file(
                    &scratch.tmp(),
                    "git_deps.json",
                    &format!(
                        "{{\"cowlib\": [{}, []], \"ranch\": [false, []]}}",
                        !has_code
                    ),
                );
                Ok(())
            })
        };
        let cowlib = || {
            let text = fs::read_to_string(dir.path().join(spec().lock_name())).expect("lock");
            let package = Lock::from_json(&text).expect("lock").packages.remove(0);
            let folder = package
                .extra
                .get("sparse")
                .and_then(|value| value.as_str())
                .map(str::to_owned);
            (
                folder,
                package.extra.contains_key("assets"),
                package.provides,
            )
        };
        let files = |folder: &str| (Some(folder.to_owned()), true, Vec::<String>::new());

        assert_eq!(relock(false), Ok(Outcome::Written));
        assert_eq!(cowlib(), files("lib"));

        dx_test_scratch::write_file(
            dir.path(),
            "mix.exs",
            &format!("{}\n", manifest("lib", assets)),
        );
        assert_eq!(lock(dir.path()), Ok(Outcome::Written), "mix is not needed");
        assert_eq!(cowlib(), files("lib"));

        dx_test_scratch::write_file(dir.path(), "mix.exs", &manifest("src", assets));
        dx_test_scratch::write_file(dir.path(), "mix.lock", &mix_lock("src"));
        assert_eq!(relock(false), Ok(Outcome::Written));
        assert_eq!(cowlib(), files("src"));

        dx_test_scratch::write_file(dir.path(), "mix.exs", &manifest("src", ""));
        let error = lock(dir.path()).expect_err("other options").to_string();
        assert!(
            error.contains("cowlib is locked with other `app` and `compile` options"),
            "{error}"
        );
        assert_eq!(relock(true), Ok(Outcome::Written));
        let (_, is_assets, provides) = cowlib();
        assert!(!is_assets);
        assert_eq!(provides, ["Cow", "app:cowlib", "cow_http"]);
    }

    #[test]
    fn a_git_package_that_is_no_whole_github_repository_fails() {
        for (source, options, reason) in [
            (
                "https://git.example/cowlib.git",
                "",
                "entry cowlib is not from https://github.com/",
            ),
            (
                "https://github.com/a/cowlib.git",
                "subdir: \"apps/cowlib\"",
                "entry cowlib sets subdir, which dx can't lock",
            ),
        ] {
            let text = git_lock(source, options);
            let dir = set(&[("mix.exs", MIX_EXS), ("mix.lock", &text)]);
            let error = lock(dir.path()).expect_err("refused").to_string();
            assert!(error.contains(&format!("mix.lock: {reason}")), "{error}");
            assert!(!dir.path().join(spec().lock_name()).exists());
        }
    }

    #[test]
    fn a_private_repository_fails() {
        let text = MIX_LOCK.replace("[], \"hexpm\"", "[], \"acme\"");
        let dir = set(&[("mix.exs", MIX_EXS), ("mix.lock", &text)]);
        let error = lock(dir.path()).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("mix.lock: entry deep_merge is not from the hexpm repository"),
            "{error}"
        );
    }
    #[test]
    fn a_release_provides_its_application_and_modules() {
        let provides = lock_release(
            "{<<\"name\">>,<<\"demo\">>}.\n{<<\"app\">>,<<\"other\">>}.\n",
            &[
                ("src/other.erl", b"-module(other).\n"),
                ("src/deep/other_http.erl", b"-module(other_http).\n"),
                ("test/other_tests.erl", b"-module(other_tests).\n"),
                (
                    "lib/other.ex",
                    b"defmodule Other.Client do\n  defmodule Error do\n  end\nend\n",
                ),
                ("test/support.ex", b"defmodule Support do\nend\n"),
            ],
        );
        let names =
            ["Other", "Other.Client", "app:other", "other", "other_http"].map(str::to_owned);
        assert_eq!(provides, Ok(names.to_vec()));
    }

    #[test]
    fn c_code_that_dx_does_not_build_gives_a_warning() {
        for (name, file, want) in [
            ("jiffy", "c_src/jiffy.c", true),
            ("exqlite", "c_src/sqlite3_nif.c", false),
            ("cowlib", "src/cowlib.erl", false),
        ] {
            let served = release(
                &format!("{{<<\"app\">>,<<\"{name}\">>}}.\n"),
                &[(file, b"")],
            );
            let mix_lock = format!(
                "%{{\n  \"{name}\": {{:hex, :{name}, \"1.0.0\", \"\", [:rebar3], [], \"hexpm\", \"{}\"}},\n}}\n",
                dx_digest::sha256_hex(&served.0)
            );
            let dir = set(&[
                ("mix.exs", &mix_exs(&format!("{{:{name}, \"1.0.0\"}}"))),
                ("mix.lock", &mix_lock),
            ]);
            let spec = spec();
            let hex = Hex::new(&spec, &served, |_: &Scratch| Err(Error::new("mix ran")));
            assert_eq!(
                dx_lock_testing::lock(&spec, dir.path(), &hex, &NoFetch),
                Ok(Outcome::Written)
            );
            let text = fs::read_to_string(dir.path().join(spec.lock_name())).expect("lock");
            let warnings = hex.warnings(&Lock::from_json(&text).expect("lock"));
            let annotation = format!("hex.annotation(package = \"{name}\"");
            assert_eq!(warnings.len(), usize::from(want), "{name}");
            assert!(
                warnings.iter().all(|warning| warning.contains(&annotation)),
                "{warnings:?}"
            );
        }
    }

    #[test]
    fn a_release_without_an_application_fails() {
        let error = lock_release("{<<\"name\">>,<<\"demo\">>}.\n", &[]).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("demo 1.0.0: metadata.config names no app"),
            "{error}"
        );
    }

    #[test]
    fn a_release_with_another_checksum_fails() {
        let dir = set(&[("mix.exs", MIX_EXS), ("mix.lock", MIX_LOCK)]);
        let error = lock_from(dir.path(), &release("", &[]), |_| {
            Err(Error::new("mix ran"))
        })
        .expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("which is not the checksum in the lock"),
            "{error}"
        );
    }

    #[test]
    fn a_package_depends_on_an_optional_package_only_when_that_is_locked() {
        let release = release("{<<\"app\">>,<<\"demo\">>}.\n", &[]);
        let sha256 = dx_digest::sha256_hex(&release.0);
        let entry = |name: &str, deps: &str| {
            format!(
                "  \"{name}\": {{:hex, :{name}, \"1.0.0\", \"\", [:mix], [{deps}], \"hexpm\", \"{sha256}\"}},\n"
            )
        };
        let mail = entry(
            "mail",
            "{:web, \"~> 1.0\", [hex: :web, repo: \"hexpm\", optional: true]}, {:http, \"~> 1.0\", [hex: :http, repo: \"hexpm\", optional: true]}",
        );
        let mix_lock = format!("%{{\n{mail}{}}}\n", entry("web", ""));
        let dir = set(&[
            (
                "mix.exs",
                &mix_exs("{:mail, \"~> 1.0\"}, {:web, \"~> 1.0\"}"),
            ),
            ("mix.lock", &mix_lock),
        ]);
        let relock = |root: &Path| lock_from(root, &release, |_| Err(Error::new("mix ran")));
        assert_eq!(relock(dir.path()), Ok(Outcome::Written));
        let text = fs::read_to_string(dir.path().join(spec().lock_name())).expect("lock");
        let deps: Vec<(String, Vec<String>)> = Lock::from_json(&text)
            .expect("lock")
            .packages
            .into_iter()
            .map(|package| (package.name, package.deps))
            .collect();
        assert_eq!(
            deps,
            [
                ("mail".to_owned(), vec!["web".to_owned()]),
                ("web".to_owned(), Vec::new())
            ]
        );
        dx_test_scratch::write_file(dir.path(), "mix.exs", &mix_exs("{:mail, \"~> 1.0\"}"));
        let error = relock(dir.path()).expect_err("unused").to_string();
        assert!(
            error.contains("web is locked, but nothing needs it"),
            "{error}"
        );
    }

    #[test]
    fn only_a_changed_package_is_downloaded_again() {
        let line = MIX_LOCK
            .lines()
            .find(|line| line.starts_with("  \"deep_merge\""))
            .expect("deep_merge");
        let without = MIX_LOCK.replace(&format!("{line}\n"), "").replace(
            "{:deep_merge, \"~> 1.0\", [hex: :deep_merge, repo: \"hexpm\", optional: false]}, ",
            "",
        );
        let dir = set(&[("mix.exs", MIX_EXS), ("mix.lock", &without)]);
        assert_eq!(lock(dir.path()), Ok(Outcome::Written));
        dx_test_scratch::write_file(dir.path(), "mix.lock", MIX_LOCK);
        let download = releases();
        assert_eq!(
            lock_from(dir.path(), &download, |_| Err(Error::new("mix ran"))),
            Ok(Outcome::Written)
        );
        assert_eq!(
            download.asked(),
            ["https://repo.hex.pm/tarballs/deep_merge-1.0.2.tar"]
        );
    }
}
