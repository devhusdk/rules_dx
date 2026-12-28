defmodule Demo.Application do
  @moduledoc false
  use Application

  def start(_type, _args) do
    IO.puts(Jason.encode!(%{}))

    Supervisor.start_link([{:telemetry_poller, measurements: []}],
      strategy: :one_for_one
    )
  end
end
