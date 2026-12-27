#[cfg(test)]
mod tests {
    use std::env;

    use dx_import::{Imported, Request};
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::resolve_runfiles;

    const LOGIC: &str = r#"defmodule Own.MixProject do
  use Mix.Project
  @version "1.2.0"

  def project do
    [
      app: :own,
      version: @version,
      elixir: "~> 1.15",
      elixirc_paths: elixirc_paths(Mix.env()),
      start_permanent: Mix.env() == :prod,
      deps: deps() ++ extra(Mix.env()),
      aliases: [setup: ["deps.get", "compile"], check: &check/1],
      docs: [main: "readme", extras: ["README.md"]]
    ]
  end

  def application do
    [extra_applications: [:logger], mod: {Own.Application, []}]
  end

  defp check(_), do: :ok
  defp elixirc_paths(:test), do: ["lib", "test/support"]
  defp elixirc_paths(_), do: ["lib"]
  defp extra(:test), do: [{:mox, "~> 1.0"}]
  defp extra(_), do: []

  defp deps do
    version = "~> 1.4"

    [
      {:jason, version},
      {:credo, "~> 1.7", only: [:dev, :test], runtime: false},
      {:plug, ">= 1.0.0", only: :dev},
      {:telemetry, ">= 0.0.0", override: true, hex: :telemetry},
      {:core, path: "../core"},
      {:forked, github: "a/forked", branch: "main"}
    ]
  end
end
"#;

    const LOGIC_OUT: &str = r#"defmodule Own.MixProject do
  use Mix.Project

  def project do
    [
      app: :own,
      version: "1.2.0",
      docs: [main: "readme", extras: ["README.md"]],
      elixir: "~> 1.15",
      start_permanent: Mix.env() == :prod,
      deps: deps()
    ]
  end

  def application do
    [extra_applications: [:logger], mod: {Own.Application, []}]
  end

  defp deps do
    [
      {:jason, "~> 1.4"},
      {:telemetry, ">= 0.0.0", override: true, hex: :telemetry},
      {:plug, ">= 1.0.0", only: :dev},
      {:credo, "~> 1.7", only: [:dev, :test], runtime: false},
      {:mox, "~> 1.0", only: :test}
    ]
  end
end
"#;

    const LOCK: &str = r#"%{
  "forked": {:git, "https://github.com/a/forked.git", "abc", [branch: "main"]},
  "jason": {:hex, :jason, "1.4.4", "aa", [:mix], [], "hexpm", "bb"},
}
"#;

    const CHILD: &str = r#"defmodule Child.MixProject do
  use Mix.Project
  def project, do: [app: :child, version: "0.1.0", deps: [{:jason, "~> 1.2"}, {:own, in_umbrella: true}, :bare]]
end
"#;

    const PARENT: &str = r#"defmodule Parent.MixProject do
  use Mix.Project
  def project, do: [apps_path: "apps", version: "0.1.0", deps: [{:jason, "~> 1.4"}]]
end
"#;

    const PARENT_OUT: &str = r#"defmodule Parent.MixProject do
  use Mix.Project

  def project do
    [
      version: "0.1.0",
      apps_path: "apps",
      deps: deps()
    ]
  end

  defp deps do
    [
      {:bare, ">= 0.0.0"},
      {:jason, "~> 1.4"}
    ]
  end
end
"#;

    fn import(files: &[(&str, &str)], asked: &[&str]) -> Result<Imported, String> {
        let dir = tempdir("elixir-import-");
        for (rel, text) in files {
            write_file(dir.path(), rel, text);
        }
        let driver = resolve_runfiles(&env::var("DRIVER").unwrap());
        let request = Request {
            files: asked.iter().map(|&file| file.to_owned()).collect(),
            root: dir.path().to_path_buf(),
        };
        elixir_import::import(&driver, &request).map_err(|error| error.to_string())
    }

    fn left(imported: &Imported) -> Vec<String> {
        imported
            .unmoved
            .iter()
            .map(|entry| format!("{}: {}", entry.file, entry.what))
            .collect()
    }

    #[test]
    fn mix_reads_the_packages_and_dx_writes_them_plain() {
        let logic = import(
            &[("app/mix.exs", LOGIC), ("app/mix.lock", LOCK)],
            &["app/mix.exs"],
        )
        .unwrap();
        assert_eq!(logic.manifest, LOGIC_OUT);
        assert_eq!(
            left(&logic),
            [
                "app/mix.exs: the package core",
                "app/mix.exs: the package forked",
                "app/mix.exs: the setting `elixirc_paths`",
                "app/mix.exs: the setting `aliases`",
            ]
        );
        let kept: String = LOCK
            .split_inclusive('\n')
            .filter(|line| !line.contains("forked"))
            .collect();
        assert_eq!(logic.extra, [("mix.lock".to_owned(), kept)].into());

        let umbrella = import(
            &[("apps/child/mix.exs", CHILD), ("mix.exs", PARENT)],
            &["apps/child/mix.exs", "mix.exs"],
        )
        .unwrap();
        assert_eq!(umbrella.manifest, PARENT_OUT);
        assert_eq!(
            left(&umbrella),
            [
                "apps/child/mix.exs: the package own",
                "apps/child/mix.exs: jason ~> 1.2",
                "apps/child/mix.exs: the settings of this project",
            ]
        );
    }

    #[test]
    fn a_mix_exs_that_elixir_refuses_is_an_error_that_names_it() {
        for (text, reason) in [
            ("missing()\n", "missing"),
            ("defmodule Own do\n", "missing terminator"),
            ("defmodule Own do\nend\n", "use Mix.Project"),
        ] {
            let error = import(&[("app/mix.exs", text)], &["app/mix.exs"]).unwrap_err();
            assert!(error.starts_with("app/mix.exs: "), "{error}");
            assert!(error.contains(reason), "{error}");
        }
    }
}
