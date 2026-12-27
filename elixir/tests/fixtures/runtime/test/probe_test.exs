defmodule DxRuntimeProbeTest do
  use ExUnit.Case, async: true

  test "runs on the pinned Elixir and OTP" do
    assert DxRuntimeProbe.versions() ==
             {System.fetch_env!("DX_ELIXIR_VERSION"),
              System.fetch_env!("DX_OTP_RELEASE")}
  end

  test "starts the app from its compiled ebin" do
    assert List.keymember?(
             Application.started_applications(),
             :dx_runtime_probe,
             0
           )

    assert Enum.sort(Application.spec(:dx_runtime_probe, :modules)) == [
             DxRuntimeProbe,
             DxRuntimeProbe.Paths,
             DxRuntimeProbe.Priv,
             DxRuntimeProbe.Templates,
             DxRuntimeProbe.Versioned,
             DxRuntimeProbe.Words,
             :dx_runtime_words
           ]

    ebin = Application.app_dir(:dx_runtime_probe, "ebin")
    assert File.exists?(Path.join(ebin, "Elixir.DxRuntimeProbe.beam"))
  end

  test "finds its own priv files while it compiles and while it runs" do
    assert DxRuntimeProbe.Priv.compiled() == "hello from priv\n"
    assert DxRuntimeProbe.Priv.loaded() == "hello from priv\n"
  end

  test "reads files of the project folder while it compiles" do
    assert DxRuntimeProbe.Templates.from_project() == "hello from lib\n"
    assert DxRuntimeProbe.Templates.from_source() == "hello from lib\n"
  end

  test "records the files of stack traces relative to the workspace" do
    {_, _, _, place} =
      try do
        DxRuntimeProbe.Templates.check(false)
      rescue
        _ -> hd(__STACKTRACE__)
      end

    assert to_string(place[:file]) ==
             "elixir/tests/fixtures/runtime/lib/dx_runtime_templates.ex"
  end

  test "calls its own Erlang module while it compiles and while it runs" do
    assert DxRuntimeProbe.Words.compiled() == [:hello, :world]
    assert DxRuntimeProbe.Words.loaded() == [:hello, :world]

    assert :code.lib_dir(:dx_runtime_probe)
           |> Path.join("include/dx_runtime_words.hrl")
           |> File.exists?()
  end

  test "loads a test-only app" do
    assert DxTestSupport.ok() == :ok
  end

  test "runs Elixir from the declared runtime, not the host" do
    elixir = System.find_executable("elixir")
    assert elixir =~ "dx_elixir/elixir_tree_root/bin/elixir"

    assert :code.root_dir()
           |> to_string()
           |> String.contains?("dx_erlang_toolchains__")
  end

  test "records source paths relative to the workspace" do
    assert DxRuntimeProbe.source_file() ==
             "elixir/tests/fixtures/runtime/lib/dx_runtime_probe.ex"

    assert DxRuntimeProbe.source_dir() == "elixir/tests/fixtures/runtime/lib"
  end

  test "keeps an explicit @vsn" do
    assert DxRuntimeProbe.Versioned.module_info(:attributes)[:vsn] == ["2.1"]
  end

  test "records interpolated source paths relative to the workspace" do
    assert DxRuntimeProbe.Paths.data("x") ==
             "elixir/tests/fixtures/runtime/lib/data/x"
  end
end
