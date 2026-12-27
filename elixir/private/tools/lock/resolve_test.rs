#[cfg(test)]
mod tests {
    use dx_lock::{Error, Outcome, Scratch, Spec};
    use dx_lock_testing::NoFetch;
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
        let spec = spec();
        dx_lock_testing::lock(&spec, dir, &Hex::new(&spec, get), &NoFetch)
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
}
