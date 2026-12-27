use super::*;
use dx_manifest_testing::{Change::*, Edit, edits, reads, refuses, survives_broken_input};

const PHOENIX: &str = r##"defmodule Demo.MixProject do
  use Mix.Project

  @version "0.1.0"

  def project do
    [
      app: :demo,
      version: @version,
      elixirc_paths: elixirc_paths(Mix.env()),
      start_permanent: Mix.env() == :prod,
      aliases: aliases(),
      test_paths: Enum.map(["a", "b"], fn dir -> "#{dir}/test" end),
      deps: deps(),
      name: "Demo"
    ]
  end

  def application do
    [mod: {Demo.Application, []}, extra_applications: [:logger]]
  end

  # Specifies which paths to compile per environment.
  defp elixirc_paths(:test), do: ["lib", "test/support"]
  defp elixirc_paths(_), do: ["lib"]

  defp deps do
    [
      {:phoenix, "~> 1.7.18"},
      {:ecto_sql, "~> 3.10", override: true},
      {:floki, ">= 0.30.0", only: :test},
      {:esbuild, "~> 0.8", runtime: Mix.env() == :dev},
      {:credo, "~> 1.7", only: [:dev, :test], runtime: false}, # lint
      {:heroicons,
       github: "tailwindlabs/heroicons",
       tag: "v2.1.1"},
      {:bandit, "~> 1.5", [only: ~w(dev)a]}
    ]
  end

  defp aliases do
    [
      setup: ["deps.get", "ecto.setup"],
      check: ~r/["'\/]do/
    ]
  end
end
"##;

fn project(deps: &str) -> String {
    format!(
        "defmodule A.MixProject do\n  use Mix.Project\n  def project, do: [app: :a, deps: {deps}\nend\n"
    )
}

#[test]
fn reads_what_phoenix_writes() {
    reads(
        &MixExs,
        PHOENIX,
        &[
            ("phoenix", "~> 1.7.18", "", &[], 29),
            ("ecto_sql", "~> 3.10", "", &["override: true"], 30),
            ("floki", ">= 0.30.0", "test", &[], 31),
            ("esbuild", "~> 0.8", "", &["runtime: Mix.env() == :dev"], 32),
            ("credo", "~> 1.7", "dev", &["runtime: false"], 33),
            ("credo", "~> 1.7", "test", &["runtime: false"], 33),
            (
                "heroicons",
                "",
                "",
                &["github: \"tailwindlabs/heroicons\"", "tag: \"v2.1.1\""],
                34,
            ),
            ("bandit", "~> 1.5", "dev", &[], 37),
        ],
    );
}

#[test]
fn reads_a_list_inside_the_project() {
    reads(
        &MixExs,
        &project("[{:b, \"1.0.0\"}, c: \"2.0.0\"]]"),
        &[("b", "1.0.0", "", &[], 3), ("c", "2.0.0", "", &[], 3)],
    );
    reads(
        &MixExs,
        "defmodule Other do\n  def project, do: 1\nend\n\ndefmodule A.MixProject do\n  use Mix.Project\n  def project() do\n    [app: :a]\n  end\nend\n",
        &[],
    );
}

#[test]
fn logic_names_the_line_and_what_to_write() {
    let broken = |deps: &str, line, message: &str| {
        refuses(&MixExs, &[(&project(deps), line, message)]);
    };
    broken(
        "deps() ++ more()]",
        Some(3),
        "can't use `+`. Write each package",
    );
    broken("deps()]", Some(3), "no function `deps`");
    broken("deps(:dev)]", Some(3), "`deps(:dev)`");
    broken("[{:b, version()}]]", Some(3), "`version()`");
    broken("[{:b, @version}]]", Some(3), "`@`");
    broken("[{:b, \"#{v}\"}]]", Some(3), "`\"#{v}\"`");
    broken("[{:b, \"1\", only: envs()}]]", Some(3), "`envs()`");
    broken(
        "[{:b, \"1\", path: System.get_env(\"B\")}]]",
        Some(3),
        "`System.get_env(\"B\")`",
    );
    broken("[{b, \"1\"}]]", Some(3), "`b`");
    broken("[:b]]", Some(3), "`:b`");
    broken("[]] ++ more()", Some(3), "`+`");
    broken("[", Some(4), "ends too early");
    refuses(
        &MixExs,
        &[
            ("", None, "no module with `use Mix.Project`"),
            (
                "defmodule A do\n  use Mix.Project\nend\n",
                None,
                "no `def project`",
            ),
            (
                "defmodule A do\n  use Mix.Project\n",
                Some(2),
                "ends too early",
            ),
            (
                "defmodule A do\n  @a \"x\nend\n",
                Some(2),
                "the text is not closed",
            ),
            ("end\n", Some(1), "`end`"),
            (
                "defmodule A do\n  use Mix.Project\n  def project do\n    [deps: deps()]\n  end\n  defp deps do\n    x = 1\n    [{:b, x}]\n  end\nend\n",
                Some(7),
                "`x`",
            ),
        ],
    );
}

#[test]
fn edits_keep_everything_else() {
    let list = |deps: &str| {
        format!(
            "defmodule A.MixProject do\n  use Mix.Project\n\n  def project do\n    [app: :a, deps: deps()]\n  end\n\n  defp deps do\n{deps}  end\nend\n"
        )
    };
    let edit = |before: &str, change, after: &str| {
        edits(
            &MixExs,
            &[Edit {
                before: &list(before),
                change,
                after: Ok(&list(after)),
            }],
        );
    };
    edit(
        "    []\n",
        Add("b", "1.0.0", ""),
        "    [\n      {:b, \"1.0.0\"}\n    ]\n",
    );
    edit(
        "    [{:c, \"1\"}]\n",
        Add("b", "", "dev"),
        "    [{:c, \"1\"}, {:b, \">= 0.0.0\", only: :dev}]\n",
    );
    edit(
        "    [\n      # {:x, \"1\"}\n    ]\n",
        Add("b", "1", ""),
        "    [\n      # {:x, \"1\"}\n      {:b, \"1\"}\n    ]\n",
    );
    edit(
        "    [\n      {:c, \"1\"} # why\n      # end\n    ]\n",
        Add("b", "1", ""),
        "    [\n      {:c, \"1\"}, # why\n      # end\n      {:b, \"1\"}\n    ]\n",
    );
    edit(
        "    [{:c, \"1\", only: :dev}]\n",
        Add("c", "2", "dev"),
        "    [{:c, \"2\", only: :dev}]\n",
    );
    edit(
        "    [{:c, path: \"c\"}]\n",
        Require("c", "2"),
        "    [{:c, \"2\", path: \"c\"}]\n",
    );
    edit(
        "    [\n      {:b, \"1\"}, # b\n      {:c,\n       \"1\"}\n    ]\n",
        Remove("c"),
        "    [\n      {:b, \"1\"} # b\n    ]\n",
    );
    edit(
        "    [{:b, \"1\"}, {:c, \"1\"}, {:d, \"1\"}]\n",
        Remove("b"),
        "    [{:c, \"1\"}, {:d, \"1\"}]\n",
    );
    edit(
        "    [{:b, \"1\"}, {:c, \"1\"}, {:d, \"1\"}]\n",
        Remove("c"),
        "    [{:b, \"1\"}, {:d, \"1\"}]\n",
    );
    edit(
        "    [{:b, \"1\"}, {:c, \"1\"}, {:d, \"1\"}]\n",
        Remove("d"),
        "    [{:b, \"1\"}, {:c, \"1\"}]\n",
    );
    edit("    [{:b, \"1\"}]\n", Remove("b"), "    []\n");
    edits(
        &MixExs,
        &[
            Edit {
                before: "defmodule A.MixProject do\n  use Mix.Project\n\n  def project do\n    [\n      app: :a\n    ]\n  end\nend\n",
                change: Add("b", "1", ""),
                after: Ok(
                    "defmodule A.MixProject do\n  use Mix.Project\n\n  def project do\n    [\n      app: :a,\n      deps: deps()\n    ]\n  end\n\n  defp deps do\n    [\n      {:b, \"1\"}\n    ]\n  end\nend\n",
                ),
            },
            Edit {
                before: &list("    [{:c, \"1\", only: :dev}]\n"),
                change: Add("c", "2", ""),
                after: Err("already lists `c`"),
            },
            Edit {
                before: &list("    []\n"),
                change: Remove("c"),
                after: Err("\"c\" is not in the manifest"),
            },
            Edit {
                before: &list("    []\n"),
                change: Add("a-b", "1", ""),
                after: Err("dx can't write `a-b` to mix.exs"),
            },
        ],
    );
}

#[test]
fn a_new_mix_exs_takes_packages() {
    for (project, start) in [
        (
            "my-app",
            "defmodule MyApp.MixProject do\n  use Mix.Project\n\n  def project do\n    [\n      app: :my_app,",
        ),
        (
            "3 é",
            "defmodule App3.MixProject do\n  use Mix.Project\n\n  def project do\n    [\n      app: :app_3,",
        ),
        (
            "",
            "defmodule App.MixProject do\n  use Mix.Project\n\n  def project do\n    [\n      app: :app,",
        ),
    ] {
        let text = MixExs::template(project);
        assert!(text.starts_with(start), "{text}");
        reads(&MixExs, &text, &[]);
    }
}

#[test]
fn broken_input_never_panics() {
    survives_broken_input(&MixExs, PHOENIX, "new");
}
