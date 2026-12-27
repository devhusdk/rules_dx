defmodule Settings.MixProject do
  use Mix.Project

  @optional [Settings.Optional]

  def project,
    do: [
      app: :settings,
      version: "0.1.0",
      elixirc_options: [no_warn_undefined: @optional]
    ]
end
