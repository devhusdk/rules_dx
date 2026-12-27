#[cfg(test)]
mod tests {
    use dx_archive::gzip;
    use dx_archive_testing::RawTar;
    use dx_lock::{Download, Error, Lock, Outcome, Scratch, Spec};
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
        let dir = set(&[("mix.exs", MIX_EXS), ("mix.lock", &mix_lock)]);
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

    #[test]
    fn a_git_mix_entry_fails() {
        let text = MIX_LOCK.replace(
            "\"deep_merge\": {:hex, :deep_merge,",
            "\"deep_merge\": {:git, :deep_merge,",
        );
        let dir = set(&[("mix.exs", MIX_EXS), ("mix.lock", &text)]);
        let error = lock(dir.path()).expect_err("refused");
        assert!(
            error.to_string().contains(
                "mix.lock: entry deep_merge is a git dependency; only hex entries are supported"
            ),
            "{error}"
        );
        assert!(!dir.path().join(spec().lock_name()).exists());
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
