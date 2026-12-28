defmodule DxStarted.MixProject do
  use Mix.Project

  def project, do: [app: :dx_started, version: "1.0.0"]

  def application do
    [
      mod: {DxStarted.Application, []},
      extra_applications: [:logger],
      env: [greeting: "hi"]
    ]
  end
end
