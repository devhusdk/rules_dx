defmodule DxStarted.Application do
  @moduledoc false
  use Application

  @impl Application
  def start(_type, _args),
    do: Agent.start_link(fn -> :up end, name: DxStarted)
end
