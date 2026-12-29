defmodule Hello do
  @moduledoc false

  use Application

  @impl Application
  def start(_type, _args) do
    Task.start_link(&greet/0)
  end

  defp greet do
    IO.puts("hello from elixir")
    System.stop(0)
  end
end
