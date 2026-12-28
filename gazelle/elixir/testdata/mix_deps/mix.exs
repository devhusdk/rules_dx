defmodule Demo.MixProject do
  use Mix.Project

  def project, do: [app: :demo, version: "0.1.0", deps: deps()]
  def application, do: [mod: {Demo.Application, []}]

  defp deps do
    [
      {:jason, "~> 1.4"},
      {:telemetry_poller, "~> 1.0"},
      {:shared, path: "shared"},
      {:lazy_html, ">= 0.1.0", only: :test},
      {:esbuild, "~> 0.8", runtime: Mix.env() == :dev},
      {:credo, "~> 1.7", only: [:dev, :test], runtime: false}
    ]
  end
end
