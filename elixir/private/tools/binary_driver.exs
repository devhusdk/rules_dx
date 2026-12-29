defmodule DxElixirBinary do
  @moduledoc false

  @envs %{"dev" => :dev, "prod" => :prod, "test" => :test}

  def main(args) do
    {options, args} =
      parse(args, %{package: "", app: nil, erl_libs: [], configs: []})

    System.argv(args)
    workspace = System.get_env("BUILD_WORKSPACE_DIRECTORY")
    if workspace, do: File.cd!(Path.join(workspace, options.package))

    options.erl_libs
    |> Enum.flat_map(&Path.wildcard(Path.join(Path.expand(&1), "*/ebin")))
    |> Code.append_paths()

    configure(Enum.reverse(options.configs), workspace)

    options.app |> application() |> start()
    Process.sleep(:infinity)
  end

  defp application(name) do
    file = :code.where_is_file(String.to_charlist(name <> ".app"))
    {:ok, [{:application, app, _}]} = :file.consult(file)
    app
  end

  defp start(app) do
    case Application.ensure_all_started(app, :permanent) do
      {:ok, _} ->
        :ok

      {:error, {app, reason}} ->
        IO.puts(
          :stderr,
          "Could not start application #{app}: #{Application.format_error(reason)}"
        )

        System.halt(1)
    end
  catch
    :exit, :terminating -> :stopping
    :exit, {reason, {:gen_server, :call, _}} -> {:stopping, reason}
  end

  defp configure(configs, workspace) do
    {:ok, started} = Application.ensure_all_started(:mix)

    configs
    |> Enum.reduce([], fn {env, in_workspace, runfile, imports}, config ->
      Mix.env(env)

      path =
        if workspace && in_workspace != "",
          do: Path.join(workspace, in_workspace),
          else: runfile

      options = [env: env, target: :host] ++ imports
      Config.Reader.merge(config, Config.Reader.read!(path, options))
    end)
    |> Application.put_all_env(persistent: true)

    remove_mix(started)
  end

  defp remove_mix(started) do
    level = Logger.level()
    Logger.configure(level: :none)
    for app <- Enum.reverse(started), do: :ok = Application.stop(app)
    Logger.configure(level: level)
    {:ok, modules} = :application.get_key(:mix, :modules)
    true = Code.delete_path(:code.lib_dir(:mix, :ebin))

    for module <- modules do
      :code.purge(module)
      :code.delete(module)
    end
  end

  defp parse(["--" | args], options), do: {options, args}

  defp parse(["--package", package | rest], options),
    do: parse(rest, %{options | package: package})

  defp parse(["--app", app | rest], options),
    do: parse(rest, %{options | app: app})

  defp parse(["--erl-lib", dir | rest], options),
    do: parse(rest, %{options | erl_libs: [dir | options.erl_libs]})

  defp parse(["--config", env, in_workspace, runfile | rest], options),
    do: add_config(rest, options, {env, in_workspace, runfile, []})

  defp parse(["--runtime-config", env, in_workspace, runfile | rest], options),
    do:
      add_config(
        rest,
        options,
        {env, in_workspace, runfile, [imports: :disabled]}
      )

  defp add_config(rest, options, {env, in_workspace, runfile, imports}) do
    config = {Map.fetch!(@envs, env), in_workspace, runfile, imports}
    parse(rest, %{options | configs: [config | options.configs]})
  end
end

DxElixirBinary.main(System.argv())
