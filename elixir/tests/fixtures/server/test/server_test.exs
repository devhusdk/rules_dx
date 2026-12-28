defmodule ServerTest do
  use ExUnit.Case, async: true

  @package "elixir/tests/fixtures/server"
  @timeout 30_000

  setup do
    tmp = System.fetch_env!("TEST_TMPDIR")
    dir = Path.join(tmp, "case#{System.unique_integer([:positive])}")
    File.mkdir_p!(Path.join(dir, "here"))
    %{dir: dir}
  end

  test "an app runs until it stops, with its configuration", %{dir: dir} do
    server = open(Path.join(dir, "here"), [{"MARK", "one"}], ["a", "b c"])
    assert ask(server, "ask") == "built one true here a b c"
    assert ask(server, "ask") == "built one true here a b c"
    assert exit_status(server, "stop") == 0
  end

  test "bazel run reads the configuration of the workspace", %{dir: dir} do
    config = Path.join([dir, @package, "config"])
    settings = Path.join(dir, "elixir/tests/fixtures/mix_config/config")
    File.mkdir_p!(config)
    File.mkdir_p!(settings)

    File.write!(
      Path.join(config, "config.exs"),
      "import Config\nconfig :server, :answer, word: Path.basename(__DIR__)\n"
    )

    File.write!(
      Path.join(config, "runtime.exs"),
      "import Config\nconfig :server, :answer, mark: \"edited\", env: \"mine\"\n"
    )

    File.write!(
      Path.join(settings, "config.exs"),
      "import Config\nconfig :settings, :flavor, \"mine\"\n"
    )

    server = open(dir, [{"BUILD_WORKSPACE_DIRECTORY", dir}], [])
    assert ask(server, "ask") == "config edited true server"
    assert exit_status(server, "stop") == 0
  end

  test "an app that fails ends the program with an error", %{dir: dir} do
    assert exit_status(open(dir, [{"MARK", "one"}], []), "crash") != 0

    refused = open(dir, [{"MARK", "refused"}], [])
    {output, status} = finish(refused, "")
    assert output =~ "refused"
    assert status != 0
  end

  defp open(dir, env, args) do
    path =
      Path.join([
        System.fetch_env!("TEST_SRCDIR"),
        System.fetch_env!("TEST_WORKSPACE"),
        @package,
        "run"
      ])

    env =
      for {key, value} <- [{"ERL_CRASH_DUMP_BYTES", "0"} | env],
          do: {String.to_charlist(key), String.to_charlist(value)}

    Port.open({:spawn_executable, path}, [
      :binary,
      :exit_status,
      :stderr_to_stdout,
      line: 4096,
      args: args,
      cd: dir,
      env: env
    ])
  end

  defp ask(server, line) do
    Port.command(server, line <> "\n")
    assert_receive {^server, {:data, {:eol, answer}}}, @timeout
    String.trim_trailing(answer, "\r")
  end

  defp exit_status(server, line) do
    Port.command(server, line <> "\n")
    assert_receive {^server, {:exit_status, status}}, @timeout
    status
  end

  defp finish(server, output) do
    receive do
      {^server, {:data, {_, line}}} -> finish(server, output <> line <> "\n")
      {^server, {:exit_status, status}} -> {output, status}
    after
      @timeout -> flunk("The program did not end:\n" <> output)
    end
  end
end
