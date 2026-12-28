defmodule ElixirApp.ProjectTest do
  use ExUnit.Case, async: true

  test "the mix.exs in data is the current project" do
    assert Mix.Project.get!() == ElixirApp.MixProject
    assert Mix.Project.config()[:app] == :elixir_app
  end

  test "a task that needs a built project neither resolves nor compiles" do
    for task <- ["loadpaths", "compile", "app.start"] do
      assert Mix.Task.run(task) == :noop
    end

    refute File.exists?("_build")
    refute File.exists?("deps")
  end

  test "a test can load a project of its own" do
    dir = Path.join(System.fetch_env!("TEST_TMPDIR"), "nested")
    File.mkdir_p!(dir)

    File.write!(Path.join(dir, "mix.exs"), """
    defmodule Nested.MixProject do
      use Mix.Project
      def project, do: [app: :nested, version: "0.1.0"]
    end
    """)

    assert :ok =
             Mix.Project.in_project(:nested, dir, fn _ ->
               Mix.Task.run("loadpaths")
             end)
  end
end
