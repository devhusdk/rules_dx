#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;

    use dx_import::{Imported, Request};
    use dx_lock::{Download, Error};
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

    const REBAR: &str = r#"%% -*- mode: erlang -*-
{erl_opts, [debug_info, {d, 'TEST'}]}.
{minimum_otp_vsn, "26"}.
{deps, [
    jsx,
    {cowboy, "2.10.0"},
    {hackney, "~> 1.18"},
    {lager, ">= 3.9 and < 4.0"},
    {uuid, {pkg, uuid_erl}},
    {quickrand, "2.0.7", {pkg, quickrand}},
    {forked, {git, "https://github.com/a/forked.git", {branch, "main"}}},
    {old, ".*", {git_subdir, "https://github.com/a/old.git", {tag, "1"}, "old"}}
]}.
{project_plugins, [erlfmt, {rebar3_hex, "7.0.7"}]}.
{profiles, [
    {test, [{deps, [{meck, "0.9.2"}, {cowboy, "2.9.0"}]}, {ct_opts, [verbose]}]},
    {docs, [{deps, [edown]}]}
]}.
"#;

    const REBAR_OUT: &str = r#"defmodule ShopApi.MixProject do
  use Mix.Project

  def project do
    [
      app: :shop_api,
      version: "1.4.0",
      deps: deps()
    ]
  end

  defp deps do
    [
      {:cowboy, "2.10.0"},
      {:hackney, "~> 1.18"},
      {:jsx, ">= 0.0.0"},
      {:lager, ">= 3.9.0 and < 4.0.0"},
      {:quickrand, "2.0.7"},
      {:uuid, ">= 0.0.0", hex: :uuid_erl},
      {:edown, ">= 0.0.0", only: :docs},
      {:meck, "0.9.2", only: :test}
    ]
  end
end
"#;

    const REBAR_LOCK: &str = r#"{"1.2.0",
[{<<"cowboy">>,{pkg,<<"cowboy">>,<<"2.10.0">>},0},
 {<<"forked">>,{git,"https://github.com/a/forked.git",{ref,"abc"}},0},
 {<<"uuid">>,{pkg,<<"uuid_erl">>,<<"2.0.5">>},0}]}.
[{pkg_hash,[{<<"cowboy">>, <<"AA">>}]}].
"#;

    const REBAR_LOCK_OUT: &str = r#"%{
  "cowboy": {:hex, :cowboy, "2.10.0"},
  "uuid": {:hex, :uuid_erl, "2.0.5"},
}
"#;

    const APP: &str = "{application, shop_api, [{vsn, \"1.4.0\"}, {applications, [kernel]}]}.\n";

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
        elixir_import::import(&driver, &request, &Hex).map_err(|error| error.to_string())
    }

    struct Hex;

    impl Download for Hex {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            match url {
                "https://repo.hex.pm/tarballs/statistex-1.1.1.tar" => {
                    Ok(fs::read(resolve_runfiles(&env::var("STATISTEX").unwrap())).unwrap())
                }
                "https://repo.hex.pm/tarballs/down-1.0.0.tar" => Err(Error::new("HTTP 503")),
                _ => Err(Error::missing("HTTP 404")),
            }
        }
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
    fn a_rebar_config_becomes_a_mix_exs_with_its_locked_versions() {
        let imported = import(
            &[
                ("rebar.config", REBAR),
                ("rebar.config.script", "CONFIG.\n"),
                ("rebar.lock", REBAR_LOCK),
                ("src/shop_api.app.src", APP),
            ],
            &["rebar.config"],
        )
        .unwrap();
        assert_eq!(imported.manifest, REBAR_OUT);
        assert_eq!(
            imported.extra,
            [("mix.lock".to_owned(), REBAR_LOCK_OUT.to_owned())].into()
        );
        assert_eq!(
            left(&imported),
            [
                "rebar.config: the package forked",
                "rebar.config: the package old",
                "rebar.config: the rebar3 plugin erlfmt",
                "rebar.config: the rebar3 plugin rebar3_hex",
                "rebar.config: the settings minimum_otp_vsn, test.ct_opts",
                "rebar.config: the code in rebar.config.script",
                "rebar.config: cowboy 2.9.0",
            ]
        );
    }

    #[test]
    fn rebar_applications_share_one_mix_exs() {
        let lock = "[{<<\"jsx\">>,{pkg,<<\"jsx\">>,<<\"3.1.0\">>},0}].\n";
        let files = [
            ("apps/web/rebar.config", "{deps, [{jsx, \"3.0.0\"}]}.\n"),
            (
                "apps/web/src/web.app.src",
                "{application, web, [{vsn, git}]}.\n",
            ),
            (
                "apps/core/rebar.config",
                "{deps, [{jsx, \"3.1.0\"}, gproc]}.\n",
            ),
            ("apps/core/rebar.lock", lock),
        ];
        let asked = ["apps/core/rebar.config", "apps/web/rebar.config"];
        let one = import(&files, &asked).unwrap();
        assert!(one.manifest.contains("app: :core"), "{}", one.manifest);
        assert_eq!(left(&one), ["apps/web/rebar.config: jsx 3.0.0"]);
        assert_eq!(
            one.extra,
            [(
                "mix.lock".to_owned(),
                "%{\n  \"jsx\": {:hex, :jsx, \"3.1.0\"},\n}\n".to_owned()
            )]
            .into()
        );
        let more = [files.as_slice(), &[("apps/web/rebar.lock", lock)]].concat();
        let two = import(&more, &asked).unwrap();
        assert!(two.extra.is_empty());
        assert_eq!(
            left(&two),
            [
                "apps/web/rebar.config: jsx 3.0.0",
                "apps/core/rebar.lock: the locked versions",
                "apps/web/rebar.lock: the locked versions",
            ]
        );
    }

    #[test]
    fn a_rebar_lock_without_packages_locks_nothing() {
        let config = "{profiles, [{test, [{deps, [meck]}]}]}.\n";
        for lock in ["", "[].\n", "{\"1.2.0\", []}.\n"] {
            let files = [("rebar.config", config), ("rebar.lock", lock)];
            let imported = import(&files, &["rebar.config"]).unwrap();
            assert!(imported.manifest.contains(":meck"), "{lock}");
            assert_eq!(imported.extra, [].into(), "{lock}");
        }
    }

    #[test]
    fn a_rebar_config_without_packages_imports_nothing() {
        for text in ["", "{erl_opts, [debug_info]}.\n", "{deps, []}.\n"] {
            assert_eq!(
                import(&[("rebar.config", text)], &["rebar.config"]),
                Ok(Imported::default()),
                "{text}"
            );
        }
    }

    #[test]
    fn packages_that_cannot_move_are_named_when_none_can() {
        let config = concat!(
            "{plugins, [rebar3_hex]}.\n{relx, []}.\n",
            "{deps, [{ranch, \".*\", {git, \"https://github.com/a/ranch\", \"1.8.0\"}}]}.\n",
        );
        let imported = import(&[("rebar.config", config)], &["rebar.config"]).unwrap();
        assert_eq!(left(&imported), ["rebar.config: the package ranch"]);
        let nothing_written = Imported {
            unmoved: imported.unmoved.clone(),
            ..Imported::default()
        };
        assert_eq!(imported, nothing_written);
    }

    #[test]
    fn a_git_tag_moves_when_hex_has_that_release_of_the_repository() {
        for (dependency, want) in [
            (
                "{statistex, \".*\", {git, \"https://github.com/bencheeorg/statistex\", \"1.1.1\"}}",
                "",
            ),
            (
                "{statistex, {git, \"git@github.com:BencheeOrg/statistex.git\", {tag, \"v1.1.1\"}}}",
                "",
            ),
            (
                "{statistex, {git, \"https://github.com/a/statistex\", {tag, \"1.1.1\"}}}",
                "Hex has no statistex 1.1.1 that links to https://github.com/a/statistex",
            ),
            (
                "{statistex, {git, \"https://github.com/bencheeorg/statistex\", {tag, \"1.1.2\"}}}",
                "Hex has no statistex 1.1.2",
            ),
            (
                "{statistex, {git, \"https://github.com/bencheeorg/statistex\", {ref, \"1.1.1\"}}}",
                "only a git tag",
            ),
            (
                "{statistex, {git, \"https://github.com/bencheeorg/statistex\", \"master\"}}",
                "only a git tag",
            ),
        ] {
            let config = format!("{{deps, [{dependency}]}}.\n");
            let imported = import(&[("rebar.config", &config)], &["rebar.config"]).unwrap();
            if want.is_empty() {
                assert!(
                    imported.manifest.contains("{:statistex, \"1.1.1\"}"),
                    "{config}"
                );
                assert!(imported.unmoved.is_empty(), "{config}");
            } else {
                assert!(imported.manifest.is_empty(), "{config}");
                let [entry] = imported.unmoved.as_slice() else {
                    panic!("{config}");
                };
                assert!(entry.next.contains(want), "{}", entry.next);
            }
        }
        let config = "{deps, [{down, {git, \"https://github.com/a/down\", \"1.0.0\"}}]}.\n";
        let error = import(&[("rebar.config", config)], &["rebar.config"]).unwrap_err();
        assert!(error.contains("down-1.0.0.tar: HTTP 503"), "{error}");
    }

    #[test]
    fn a_broken_rebar_file_is_an_error_that_names_it() {
        let deps = "{deps, [jsx]}.\n";
        for (file, text) in [
            ("rebar.config", "{deps, [\n"),
            ("rebar.lock", "{\"1.2.0\"}.\n"),
            ("rebar.lock", "{\"1.2.0\", [\n"),
            ("src/own.app.src", "{application, own\n"),
        ] {
            let error =
                import(&[("rebar.config", deps), (file, text)], &["rebar.config"]).unwrap_err();
            assert!(error.starts_with(&format!("{file}: ")), "{error}");
        }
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
