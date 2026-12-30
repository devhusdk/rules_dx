defmodule DxElixirDriver do
  @moduledoc false

  @write_done "done = System.fetch_env!(~s(DX_EX_UNIT_DONE)); System.at_exit(fn _ -> File.write!(done, []) end)"

  @run_suite "Application.load(:ex_unit); ran = :counters.new(1, []); " <>
               "ExUnit.after_suite(fn _ -> :counters.add(ran, 1, 1) end); " <>
               "System.at_exit(fn status -> " <>
               "if status == 0 and :counters.get(ran, 1) == 0 do " <>
               "{:ok, _} = Application.ensure_all_started(:ex_unit); " <>
               "if ExUnit.run().failures > 0, " <>
               "do: exit({:shutdown, Application.fetch_env!(:ex_unit, :exit_status)}) " <>
               "end end)"

  @select_tests "case System.get_env(~s(TESTBRIDGE_TEST_ONLY), ~s()) do " <>
                  "~s() -> :ok; " <>
                  "only -> ExUnit.configure(exclude: [:test], include: [test: Regex.compile!(only)]) end"

  @built_tasks ~w(loadconfig deps.loadpaths loadpaths compile app.config app.start)

  @load_project "undefined = Code.get_compiler_option(:no_warn_undefined); " <>
                  "Code.put_compiler_option(:no_warn_undefined, :all); " <>
                  "Code.compile_file(~s(mix.exs)); " <>
                  "Code.put_compiler_option(:no_warn_undefined, undefined); " <>
                  "project = Mix.Project.get!(); " <>
                  "Mix.State.write_cache({:cached_deps, project}, {{Mix.env(), Mix.target()}, []}); " <>
                  "for task <- ~w(#{Enum.join(@built_tasks, " ")}), " <>
                  "do: Mix.TasksServer.put({:task, task, project})"

  def main(["check", log, status_file | rest]) do
    out = log <> ".beams"
    File.rm_rf!(out)
    {output, status} = elixirc(out, rest)
    File.rm_rf!(out)
    File.write!(log, DxBeamScrub.relative(output, File.cwd!()))
    File.write!(status_file, "#{status}\n")
  end

  def main(["compile", out, app_file, warnings_as_errors | rest]) do
    {mix_exs, _} = values("--mix-exs", rest, [])
    {output, status} = elixirc(out, rest)
    IO.write(:stderr, output)

    cond do
      status != 0 ->
        System.halt(status)

      warnings_as_errors == "true" and warned?(output) ->
        IO.puts(
          :stderr,
          "Compilation failed due to warnings while using the --warnings-as-errors option"
        )

        System.halt(1)

      true ->
        cwd = File.cwd!()
        beams = out |> Path.join("*.beam") |> Path.wildcard() |> Enum.sort()
        Enum.each(beams, &DxBeamScrub.rewrite(&1, cwd))

        write_app(
          out,
          app_file,
          beams,
          Enum.flat_map(mix_exs, &application(out, &1))
        )
    end
  end

  def main(["ex_unit" | args]) do
    config =
      parse(args, %{
        stage: [],
        opts: [],
        requires: [],
        apps: [],
        mix_apps: [],
        configs: [],
        package: "",
        erl_libs: []
      })

    tmp = System.fetch_env!("TEST_TMPDIR")

    for {dest, src} <- config.stage do
      target = Path.join(tmp, dest)
      File.mkdir_p!(Path.dirname(target))
      File.cp!(src, target)
    end

    dir = Path.join(tmp, config.package)
    File.mkdir_p!(dir)

    bins = [
      Path.join(elixir_root(), "bin"),
      Path.join(to_string(:code.root_dir()), "bin"),
      System.get_env("PATH", "")
    ]

    path = Enum.join(bins, path_separator())
    srcdir = System.fetch_env!("TEST_SRCDIR")
    done = Path.join(tmp, "done.#{System.pid()}")

    env = [
      {"DX_EX_UNIT_DONE", done},
      {"HOME", dir},
      {"HEX_HOME", Path.join(dir, ".hex")},
      {"MIX_ARCHIVES", false},
      {"MIX_HOME", Path.join(dir, ".mix")},
      {"MIX_PATH", false},
      {"PATH", path}
      | erl_libs_env(
          mix_build(dir, srcdir, config) ++
            Enum.map(config.erl_libs, &Path.join(srcdir, &1))
        )
    ]

    {helpers, tests} =
      Enum.split_while(
        config.requires,
        &(not String.ends_with?(&1, "_test.exs"))
      )

    requires = Enum.flat_map(helpers, &["-r", &1]) ++ require_together(tests)
    configs = Enum.flat_map(config.configs, &configure(&1, tmp))
    starts = Enum.flat_map(config.apps, &["-e", start(&1)])

    project =
      if Enum.any?(config.stage, fn {dest, _} ->
           dest == Path.join(config.package, "mix.exs")
         end),
         do: ["-e", @load_project],
         else: []

    port =
      Port.open({:spawn_executable, erl()}, [
        :binary,
        :exit_status,
        args:
          elixir_args([
            "-e",
            @write_done,
            "-e",
            "Mix.start(); Mix.env(:test)"
            | config.opts ++
                configs ++
                project ++
                starts ++
                ["-e", @run_suite] ++ requires ++ ["-e", @select_tests]
          ]),
        cd: dir,
        env:
          for(
            {key, value} <- env,
            do: {String.to_charlist(key), value && String.to_charlist(value)}
          )
      ])

    {status, tail} = relay(port, "", "")

    cond do
      status != 0 ->
        System.halt(status)

      File.rm(done) == {:error, :enoent} ->
        target = System.get_env("TEST_TARGET", "The target")

        IO.puts(
          :stderr,
          "#{target} stopped before ExUnit finished. Remove calls such as System.halt/1 from the tests."
        )

        System.halt(1)

      ran_nothing?(tail) ->
        IO.puts(
          :stderr,
          "ex_unit_test: the suite executed no tests, and excluded none"
        )

        System.halt(1)

      true ->
        System.halt(0)
    end
  end

  defp mix_build(dir, srcdir, config) do
    lib = Path.join([dir, "_build", "test", "lib"])

    copied =
      for app <- config.mix_apps,
          root <- config.erl_libs,
          source = Path.join([srcdir, root, app]),
          File.dir?(source) do
        File.mkdir_p!(lib)
        File.cp_r!(source, Path.join(lib, app), dereference_symlinks: true)
      end

    if copied == [], do: [], else: [lib]
  end

  defp elixirc(out, args) do
    {mix_exs, [package | args]} = values("--mix-exs", args, [])
    {erl_libs, rest} = values("--erl-libs", args, [])
    {erlang, rest} = values("--erlang", rest, [])
    {configs, rest} = values("--mix-config", rest, [])
    {undefined, rest} = values("--no-warn-undefined", rest, [])
    {opts, ["--" | srcs]} = Enum.split_while(rest, &(&1 != "--"))
    File.mkdir_p!(out)

    Enum.each(
      erlang,
      &File.write!(Path.join(out, Path.basename(&1)), File.read!(&1))
    )

    if srcs == [] do
      {"", 0}
    else
      opts = ["-pa", Path.expand(out), "-o", Path.expand(out) | opts]

      configure =
        Enum.flat_map(mix_exs, &["-e", load(&1)]) ++
          Enum.flat_map(configs, &configure(&1, ".")) ++
          allow_undefined(undefined)

      args = ["+elixirc" | opts ++ Enum.map(srcs, &Path.expand/1)]
      elixirc(out, package, erl_libs, configure ++ args)
    end
  end

  defp elixirc(out, package, erl_libs, args) do
    args_file = Path.expand(out <> ".args")

    File.write!(
      args_file,
      Enum.map_join(
        [
          "-eval",
          "{ok,_}=application:ensure_all_started(elixir),'Elixir.Code':put_compiler_option(relative_paths,false)."
          | elixir_args(args)
        ],
        "\n",
        &escaped/1
      )
    )

    result =
      System.cmd(erl(), ["-args_file", args_file],
        cd: if(File.dir?(package), do: package, else: "."),
        env: [
          {"ERL_COMPILER_OPTIONS", "deterministic"},
          {"ERL_CRASH_DUMP_BYTES", "0"} | erl_libs_env(erl_libs)
        ],
        stderr_to_stdout: true
      )

    File.rm!(args_file)
    result
  end

  defp escaped(arg),
    do: String.replace(arg, ~r/[\s\\"'#$`]/, &("\\" <> &1))

  defp application(out, mix_exs) do
    result = Path.expand(out <> ".application")

    code =
      load(mix_exs) <>
        "project = Mix.Project.get!(); " <>
        "spec = if function_exported?(project, :application, 0), do: project.application(), else: []; " <>
        "File.write!(~S|#{result}|, :erlang.term_to_binary(spec))"

    case System.cmd(erl(), elixir_args(["-e", code]),
           cd: Path.dirname(mix_exs),
           stderr_to_stdout: true
         ) do
      {_, 0} ->
        spec = result |> File.read!() |> :erlang.binary_to_term()
        File.rm!(result)
        spec

      {output, status} ->
        IO.write(:stderr, output)
        System.halt(status)
    end
  end

  defp load(mix_exs),
    do:
      "{:ok, _} = Application.ensure_all_started(:mix); Mix.env(:prod); " <>
        "Code.compile_file(~S|#{Path.basename(mix_exs)}|); "

  defp merge_application(props, spec) do
    {extra, spec} = Keyword.pop(spec, :extra_applications, [])
    {listed, spec} = Keyword.pop(spec, :applications, [])

    {names, optional} =
      Enum.map_reduce(extra ++ listed, [], fn
        {name, :optional}, optional -> {name, [name | optional]}
        {name, _}, optional -> {name, optional}
        name, optional -> {name, optional}
      end)

    applications = Enum.uniq(Keyword.get(props, :applications, []) ++ names)

    props =
      List.keystore(props, :applications, 0, {:applications, applications})

    props =
      if optional == [],
        do: props,
        else:
          List.keystore(
            props,
            :optional_applications,
            0,
            {:optional_applications, Enum.reverse(optional)}
          )

    Enum.reduce(spec, props, fn {key, value}, acc ->
      List.keystore(acc, key, 0, {key, value})
    end)
  end

  defp write_app(out, app_file, beams, spec) do
    {:ok, [{:application, name, props}]} = :file.consult(app_file)

    modules =
      for beam <- beams,
          do: Keyword.fetch!(:beam_lib.info(String.to_charlist(beam)), :module)

    props = merge_application(props, spec)

    app =
      {:application, name,
       List.keystore(props, :modules, 0, {:modules, modules})}

    text = :unicode.characters_to_binary(:io_lib.format(~c"~tp.~n", [app]))
    File.write!(Path.join(out, "#{name}.app"), text)
  end

  defp parse([], config) do
    Map.new(config, fn
      {key, value} when is_list(value) -> {key, Enum.reverse(value)}
      entry -> entry
    end)
  end

  defp parse(["--stage", dest, src | rest], config),
    do: parse(rest, %{config | stage: [{dest, src} | config.stage]})

  defp parse(["--package", package | rest], config),
    do: parse(rest, %{config | package: package})

  defp parse(["--erl-lib", dir | rest], config),
    do: parse(rest, %{config | erl_libs: [dir | config.erl_libs]})

  defp parse(["--app", app | rest], config),
    do: parse(rest, %{config | apps: [app | config.apps]})

  defp parse(["--mix-app", app | rest], config),
    do: parse(rest, %{config | mix_apps: [app | config.mix_apps]})

  defp parse(["--mix-config", spec | rest], config),
    do: parse(rest, %{config | configs: [spec | config.configs]})

  defp parse(["--opt", opt | rest], config),
    do: parse(rest, %{config | opts: [opt | config.opts]})

  defp parse(["--require", file | rest], config),
    do: parse(rest, %{config | requires: [file | config.requires]})

  defp configure(spec, root) do
    [env, path] = String.split(spec, ":", parts: 2)

    [
      "-e",
      "{:ok, _} = Application.ensure_all_started(:mix); " <>
        "Mix.env(String.to_atom(~s(#{env}))); " <>
        "Application.put_all_env(Config.Reader.read!(" <>
        "~S|#{Path.expand(path, root)}|, env: Mix.env(), target: :host), " <>
        "persistent: true)"
    ]
  end

  defp allow_undefined([]), do: []

  defp allow_undefined(references),
    do: [
      "-e",
      "Code.put_compiler_option(:no_warn_undefined, [#{Enum.join(references, ", ")}])"
    ]

  defp start(app),
    do: "{:ok, _} = Application.ensure_all_started(String.to_atom(~s(#{app})))"

  defp require_together([]), do: []

  defp require_together(files) do
    paths = Enum.map_join(files, ", ", &inspect(&1, printable_limit: :infinity))

    [
      "-e",
      "with {:error, _, _} <- Kernel.ParallelCompiler.require([#{paths}], return_diagnostics: true), do: exit({:shutdown, 1})"
    ]
  end

  defp values(flag, [flag, value | rest], acc),
    do: values(flag, rest, [value | acc])

  defp values(_, rest, acc), do: {Enum.reverse(acc), rest}

  defp erl_libs_env([]), do: []

  defp erl_libs_env(dirs),
    do: [
      {"ERL_LIBS", Enum.map_join(dirs, path_separator(), &Path.expand/1)}
    ]

  defp erl do
    bin = Path.join(to_string(:code.root_dir()), "bin")

    case :os.find_executable(~c"erl", String.to_charlist(bin)) do
      false -> raise "no erl in #{bin}"
      path -> to_string(path)
    end
  end

  defp elixir_root,
    do:
      :elixir
      |> :code.lib_dir()
      |> to_string()
      |> Path.dirname()
      |> Path.dirname()

  defp elixir_args(args) do
    lib = Path.join(elixir_root(), "lib")

    paths =
      Enum.flat_map(["elixir", "mix"], &["-pa", Path.join([lib, &1, "ebin"])])

    ["-noshell", "-elixir_root", lib | paths] ++
      [
        "+fnu",
        "-kernel",
        "standard_io_encoding",
        "unicode",
        "-s",
        "elixir",
        "start_cli",
        "-extra" | args
      ]
  end

  defp path_separator do
    case :os.type() do
      {:win32, _} -> ";"
      _ -> ":"
    end
  end

  defp warned?(output) do
    output
    |> String.split("\n")
    |> Enum.any?(
      &(Regex.match?(~r/^\s*warning:/, &1) and
          not String.contains?(&1, "native name encoding of latin1"))
    )
  end

  defp relay(port, pending, tail) do
    receive do
      {^port, {:data, data}} ->
        pending = emit(pending <> data)
        relay(port, pending, last_bytes(tail <> data, 8192))

      {^port, {:exit_status, status}} ->
        IO.write(pending)
        {status, tail}
    end
  end

  defp last_bytes(bytes, limit) when byte_size(bytes) > limit,
    do: binary_part(bytes, byte_size(bytes) - limit, limit)

  defp last_bytes(bytes, _), do: bytes

  defp emit(bytes) do
    case :unicode.characters_to_binary(bytes) do
      text when is_binary(text) ->
        IO.write(text)
        ""

      {:incomplete, text, rest} ->
        IO.write(text)
        rest

      {:error, text, <<_, rest::binary>>} ->
        IO.write(text <> "�")
        emit(rest)
    end
  end

  defp ran_nothing?(output) do
    summary =
      output
      |> String.trim_trailing("\n")
      |> String.split("\n")
      |> Enum.take(-4)
      |> Enum.join("\n")

    Regex.match?(~r/Result: 0 tests|(^|[^0-9])0 tests,/m, summary) and
      not String.contains?(summary, "excluded")
  end
end

defmodule DxBeamScrub do
  @moduledoc false

  @seeded [~c"AtU8", ~c"Code", ~c"StrT", ~c"ImpT", ~c"ExpT", ~c"LitT"]

  def rewrite(beam, cwd) do
    file = String.to_charlist(beam)
    {:ok, module, chunks} = :beam_lib.all_chunks(file)
    {:ok, {_, md5}} = :beam_lib.md5(file)
    chunks = for {id, data} <- chunks, do: {id, chunk(id, data, cwd)}

    chunks =
      if cwd_in_strings?(chunks, cwd),
        do: recompile(module, chunks),
        else: chunks

    seed = :erlang.md5(for {id, data} <- chunks, id in @seeded, do: data)
    chunks = for {id, data} <- chunks, do: {id, reseed(id, data, md5, seed)}
    {:ok, binary} = :beam_lib.build_module(chunks)
    File.write!(beam, binary)
  end

  def relative(cwd, cwd), do: "."
  def relative(string, cwd), do: String.replace(string, cwd <> "/", "")

  defp chunk(~c"LitT", <<0::32, literals::binary>>, cwd),
    do: <<0::32, literals(literals, cwd)::binary>>

  defp chunk(~c"LitT", <<_::32, packed::binary>>, cwd) do
    body = literals(:zlib.uncompress(packed), cwd)
    <<byte_size(body)::32, :zlib.compress(body)::binary>>
  end

  defp chunk(~c"Line", data, cwd), do: line_files(data, cwd <> "/")

  defp chunk(id, data, cwd) when id in [~c"Dbgi", ~c"Docs"] do
    :erlang.term_to_binary(scrub(:erlang.binary_to_term(data), cwd), [
      :compressed,
      :deterministic
    ])
  end

  defp chunk(_, data, _), do: data

  defp line_files(data, prefix) do
    case :binary.match(data, prefix) do
      {at, length} ->
        <<before::binary-size(^at - 2), size::16, _::binary-size(^length),
          rest::binary>> = data

        <<before::binary, size - length::16, line_files(rest, prefix)::binary>>

      :nomatch ->
        data
    end
  end

  defp cwd_in_strings?(chunks, cwd) do
    {_, strings} = List.keyfind(chunks, ~c"StrT", 0, {~c"StrT", ""})
    :binary.match(strings, cwd) != :nomatch
  end

  defp recompile(module, chunks) do
    {_, dbgi} = List.keyfind(chunks, ~c"Dbgi", 0)
    {:debug_info_v1, backend, data} = :erlang.binary_to_term(dbgi)
    {:ok, forms} = backend.debug_info(:erlang_v1, module, data, [])

    {:ok, ^module, binary} =
      :compile.noenv_forms(forms, [
        :binary,
        :deterministic,
        :no_spawn_compiler_process
      ])

    {:ok, _, code} = :beam_lib.all_chunks(binary)
    code = Map.drop(Map.new(code), [~c"Attr", ~c"CInf", ~c"Dbgi"])
    for {id, data} <- chunks, do: {id, Map.get(code, id, data)}
  end

  defp literals(<<count::32, entries::binary>>, cwd) do
    for <<size::32, term::binary-size(size) <- entries>>, into: <<count::32>> do
      bin =
        :erlang.term_to_binary(scrub(:erlang.binary_to_term(term), cwd), [
          :deterministic
        ])

      <<byte_size(bin)::32, bin::binary>>
    end
  end

  defp reseed(~c"Attr", data, md5, seed) do
    attrs = :erlang.binary_to_term(data)

    attrs =
      if attrs[:vsn] == [:binary.decode_unsigned(md5)],
        do: Keyword.replace(attrs, :vsn, [:binary.decode_unsigned(seed)]),
        else: attrs

    :erlang.term_to_binary(attrs, [:deterministic])
  end

  defp reseed(~c"FunT", <<count::32, funs::binary>>, _, <<uniq::32, _::binary>>) do
    <<count::32,
      for(<<head::binary-size(20), _::32 <- funs>>,
        into: <<>>,
        do: <<head::binary, uniq::32>>
      )::binary>>
  end

  defp reseed(_, data, _, _), do: data

  defp scrub(term, cwd) when is_binary(term), do: relative(term, cwd)

  defp scrub([head | tail] = term, cwd) do
    if List.ascii_printable?(term),
      do: term |> List.to_string() |> relative(cwd) |> String.to_charlist(),
      else: [scrub(head, cwd) | scrub(tail, cwd)]
  end

  defp scrub(term, cwd) when is_tuple(term),
    do: term |> Tuple.to_list() |> Enum.map(&scrub(&1, cwd)) |> List.to_tuple()

  defp scrub(term, cwd) when is_map(term),
    do: :maps.map(fn _key, value -> scrub(value, cwd) end, term)

  defp scrub(term, _), do: term
end

DxElixirDriver.main(System.argv())
