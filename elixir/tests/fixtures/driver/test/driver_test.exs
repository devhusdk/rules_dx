defmodule DriverTest do
  use ExUnit.Case

  test "a read-only compiled Erlang module is rewritten in the ebin directory" do
    tmp = System.fetch_env!("TEST_TMPDIR")
    beam = Path.join(tmp, "Elixir.DriverProbe.beam")
    app = Path.join(tmp, "probe.app")
    out = Path.join(tmp, "ebin")

    [{_, binary}] =
      Code.compile_string("defmodule DriverProbe do\nend")

    File.write!(beam, binary)
    File.chmod!(beam, 0o444)
    File.write!(app, "{application, probe, []}.\n")

    driver =
      Path.join([
        System.fetch_env!("TEST_SRCDIR"),
        System.fetch_env!("TEST_WORKSPACE"),
        "elixir/private/tools/elixir_driver.exs"
      ])

    args = [driver, "compile", out, app, "false", ".", "--erlang", beam, "--"]
    assert {_, 0} = System.cmd("elixir", args, stderr_to_stdout: true)

    mode = File.stat!(Path.join(out, "Elixir.DriverProbe.beam")).mode
    assert Bitwise.band(mode, 0o200) != 0
  end
end
