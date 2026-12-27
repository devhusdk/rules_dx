defmodule LockHello.MixProject do
  use Mix.Project

  def project do
    [
      app: :lock_hello,
      version: "1.0.0",
      language: :erlang,
      deps: [{:thoas, "1.2.1"}]
    ]
  end
end
