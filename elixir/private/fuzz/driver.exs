defmodule DxFuzz do
  @moduledoc false

  def fuzz(target) when is_function(target, 1), do: DxElixirFuzz.run(target)
end

defmodule DxElixirFuzz do
  @moduledoc false

  @crash_exit 77
  @timeout_exit 70
  @default_timeout_seconds 1200
  @default_max_len 4096

  def main(args) do
    {options, flags} =
      parse(args, %{
        erl_libs: [],
        apps: [],
        instrument: [],
        harness: nil,
        module: nil,
        nif: nil
      })

    :persistent_term.put(__MODULE__, flags)

    options.erl_libs
    |> Enum.flat_map(&Path.wildcard(Path.join(Path.expand(&1), "*/ebin")))
    |> Code.append_paths()

    System.put_env("DX_EX_FUZZ_NIF", options.nif)
    applications = applications(options.erl_libs)
    Enum.each(options.apps, &start(Map.fetch!(applications, &1)))

    instrument(
      Enum.flat_map(options.instrument, &modules(Map.fetch!(applications, &1)))
    )

    case options do
      %{harness: nil, module: module} ->
        run(entry_point(String.to_existing_atom(module)))

      %{harness: harness} ->
        Code.require_file(harness)
        abort("#{Path.basename(harness)} never called DxFuzz.fuzz")
    end
  end

  defp entry_point(module) do
    if Code.ensure_loaded?(module) and
         function_exported?(module, :fuzz_one_input, 1) do
      &module.fuzz_one_input/1
    else
      abort("#{module} does not export fuzz_one_input/1")
    end
  end

  def run(target) do
    flags = :persistent_term.get(__MODULE__)
    {switches, paths} = Enum.split_with(flags, &String.starts_with?(&1, "-"))
    settings = Enum.reduce(switches, defaults(), &switch/2)
    one = fn [data] -> target.(data) end

    case Enum.split_with(paths, &File.regular?/1) do
      {[], directories} -> fuzz(one, directories, settings)
      {files, _directories} -> reproduce(one, files, settings)
    end
  end

  defp defaults do
    %{
      max_len: @default_max_len,
      timeout: @default_timeout_seconds,
      seconds: nil,
      runs: nil,
      seed: nil,
      artifacts: ""
    }
  end

  defp switch("-runs=" <> value, settings), do: %{settings | runs: limit(value)}

  defp switch("-max_total_time=" <> value, settings),
    do: %{settings | seconds: limit(value)}

  defp switch("-seed=0", settings), do: settings

  defp switch("-seed=" <> value, settings),
    do: %{settings | seed: String.to_integer(value)}

  defp switch("-max_len=0", settings), do: settings

  defp switch("-max_len=" <> value, settings),
    do: %{settings | max_len: String.to_integer(value)}

  defp switch("-timeout=" <> value, settings),
    do: %{settings | timeout: limit(value)}

  defp switch("-artifact_prefix=" <> value, settings),
    do: %{settings | artifacts: value}

  defp switch(other, settings) do
    IO.puts(:stderr, "ignoring unknown flag #{other}")
    settings
  end

  defp limit(value) do
    case String.to_integer(value) do
      number when number > 0 -> number
      _ -> nil
    end
  end

  defp milliseconds(nil), do: :infinity
  defp milliseconds(seconds), do: seconds * 1000

  defp reproduce(target, files, settings) do
    Enum.each(files, fn file ->
      input = File.read!(file)

      case ExFuzz.Executor.run(target, [input],
             timeout: milliseconds(settings.timeout)
           ) do
        :ok -> IO.puts(:stderr, "#{file} passed")
        outcome -> fail(outcome, input)
      end
    end)

    System.halt(0)
  end

  defp fuzz(target, directories, settings) do
    {:ok, engine} =
      ExFuzz.Engine.new(
        Map.merge(:persistent_term.get({__MODULE__, :probes}), %{
          seeds: seeds(directories, settings.max_len),
          max_input_len: settings.max_len,
          rng_seed: settings.seed
        })
      )

    corpus = List.first(directories)
    reporter = spawn_link(fn -> report(corpus) end)

    budget =
      if(settings.runs, do: [max_execs: settings.runs], else: []) ++
        if settings.seconds, do: [max_time: settings.seconds * 1000], else: []

    result =
      ExFuzz.Runner.run(
        engine,
        target,
        [
          report_to: reporter,
          corpus_to: reporter,
          timeout: milliseconds(settings.timeout)
        ] ++
          budget
      )

    send(reporter, {:flush, self()})

    receive do
      :flushed -> :ok
    end

    case result do
      {:done, stats} ->
        IO.puts(:stderr, "Done: #{describe(stats)}")
        System.halt(0)

      {:solution, %{inputs: [input], outcome: outcome}, stats} ->
        IO.puts(:stderr, "Found after #{describe(stats)}")
        write_artifact(settings.artifacts, outcome, input)
        fail(outcome, input)
    end
  end

  defp seeds(directories, max_len) do
    seeds =
      for directory <- directories,
          file <-
            Enum.sort(Path.wildcard(Path.join(Path.expand(directory), "*"))),
          File.regular?(file),
          uniq: true do
        input = File.read!(file)
        [binary_part(input, 0, min(byte_size(input), max_len))]
      end

    if seeds == [], do: [[""]], else: seeds
  end

  defp report(corpus) do
    receive do
      {:ex_fuzz, :corpus, found} ->
        if corpus do
          Enum.each(found, fn [input] ->
            File.write!(Path.join(corpus, digest(input)), input)
          end)
        end

        report(corpus)

      {:ex_fuzz, :stats, stats} ->
        IO.puts(:stderr, describe(stats))
        report(corpus)

      {:flush, from} ->
        send(from, :flushed)
    end
  end

  defp describe(%{engine: engine, elapsed_ms: elapsed}),
    do:
      "#{engine.executions} runs, #{engine.corpus} in the corpus, #{div(elapsed, 1000)}s"

  defp digest(input), do: Base.encode16(:crypto.hash(:sha, input), case: :lower)

  defp write_artifact(prefix, outcome, input) do
    kind = if match?({:timeout, _}, outcome), do: "timeout", else: "crash"
    File.write!("#{prefix}#{kind}-#{digest(input)}", input)
  end

  defp fail({:timeout, stacktrace}, input) do
    IO.puts(:stderr, "Timeout on #{inspect(input)}")
    IO.puts(:stderr, Exception.format_stacktrace(stacktrace))
    System.halt(@timeout_exit)
  end

  defp fail({:crash, kind, reason, stacktrace}, input) do
    IO.puts(:stderr, "Crash on #{inspect(input)}")
    IO.puts(:stderr, Exception.format(kind, reason, stacktrace))
    System.halt(@crash_exit)
  end

  defp instrument(modules) do
    case ExFuzz.Instrument.instrument(modules) do
      {:ok, instrumented} ->
        :ok = ExFuzz.Instrument.load(instrumented.binaries)

        :persistent_term.put({__MODULE__, :probes}, %{
          coverage_probes: max(instrumented.coverage_probes, 1),
          cmp_sites: instrumented.cmp_sites,
          tokens: instrumented.tokens
        })

      {:error, reason} ->
        abort("Could not instrument the code under test: #{inspect(reason)}")
    end
  end

  defp applications(erl_libs) do
    for root <- erl_libs,
        file <- Path.wildcard(Path.join(Path.expand(root), "*/ebin/*.app")),
        into: %{} do
      {:ok, [{:application, name, _}]} = :file.consult(String.to_charlist(file))
      {Atom.to_string(name), name}
    end
  end

  defp modules(name) do
    _ = Application.load(name)
    {:ok, modules} = :application.get_key(name, :modules)
    modules
  end

  defp start(app) do
    case Application.ensure_all_started(app) do
      {:ok, _} ->
        :ok

      {:error, reason} ->
        abort("Could not start application #{app}: #{inspect(reason)}")
    end
  end

  defp abort(message) do
    IO.puts(:stderr, message)
    System.halt(1)
  end

  defp parse(["--" | flags], options),
    do:
      {%{
         options
         | apps: Enum.reverse(options.apps),
           instrument: Enum.reverse(options.instrument)
       }, flags}

  defp parse(["--erl-lib", dir | rest], options),
    do: parse(rest, %{options | erl_libs: [dir | options.erl_libs]})

  defp parse(["--app", app | rest], options),
    do: parse(rest, %{options | apps: [app | options.apps]})

  defp parse(["--instrument", app | rest], options),
    do: parse(rest, %{options | instrument: [app | options.instrument]})

  defp parse(["--harness", harness | rest], options),
    do: parse(rest, %{options | harness: harness})

  defp parse(["--module", module | rest], options),
    do: parse(rest, %{options | module: module})

  defp parse(["--nif", nif | rest], options),
    do: parse(rest, %{options | nif: nif})
end

DxElixirFuzz.main(System.argv())
