defmodule App.MixProject do
  use Mix.Project

  @version "0.2.0"

  def project do
    [
      # app: :old_name,
      app: :app,
      version: @version,
      elixirc_paths: elixirc_paths(Mix.env()),
      xref: [exclude: [:ssl, {Plug.Cowboy, :http, 3}]],
      elixirc_options: [no_warn_undefined: [Plug.Cowboy]],
      deps: [{:jason, "~> 1.4"}]
    ]
  end

  defp elixirc_paths(:test), do: ["lib", "test/support"]
  defp elixirc_paths(_), do: ["lib"]

  def application,
    do: [mod: {App.Application, []}, extra_applications: [:logger]]
end
