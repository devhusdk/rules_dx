defmodule Server do
  @moduledoc false

  use Application

  @impl Application
  def start(_type, _args) do
    case Application.fetch_env!(:server, :answer)[:mark] do
      "refused" ->
        {:error, :refused}

      _ ->
        child =
          Supervisor.child_spec({Task, &answer/0}, restart: :permanent)

        Supervisor.start_link([child], strategy: :one_for_one, max_restarts: 0)
    end
  end

  defp answer do
    case IO.gets("") do
      "ask\n" ->
        IO.puts(Enum.join(words(), " "))
        answer()

      "crash\n" ->
        exit(:crashed)

      _ ->
        System.stop(0)
    end
  end

  defp words do
    config = Application.fetch_env!(:server, :answer)

    [
      config[:word],
      config[:mark],
      to_string(config[:env] == Settings.running()),
      Path.basename(File.cwd!()) | System.argv()
    ]
  end
end
