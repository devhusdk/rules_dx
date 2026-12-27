defmodule DxImport do
  @moduledoc false

  @envs [:dev, :test, :prod]
  @functions [:application, :cli]

  def main([source, out]) do
    Mix.start()
    Code.put_compiler_option(:ignore_module_conflict, true)
    runs = Enum.map(@envs, &{&1, project(source, &1)})
    {packages, left} = packages(runs)
    {settings, unmoved} = settings(runs)

    File.write!(
      out,
      JSON.encode!(%{
        packages: packages,
        settings: settings,
        unmoved: left ++ unmoved
      })
    )
  end

  defp project(source, env) do
    Mix.env(env)
    Code.compile_file(source)

    case Mix.Project.pop() do
      %{name: module} when module != nil ->
        functions =
          for name <- @functions, function_exported?(module, name, 0) do
            {"def #{name}", apply(module, name, [])}
          end

        %{
          module: inspect(module),
          project: module.project(),
          functions: functions
        }

      _ ->
        raise "it has no module with `use Mix.Project`"
    end
  end

  defp packages(runs) do
    found =
      for {env, run} <- runs, dep <- run.project[:deps] || [] do
        {env, dep(dep)}
      end

    found
    |> Enum.group_by(fn {_, dep} -> dep.name end)
    |> Enum.sort()
    |> Enum.map(fn {_, asked} -> package(asked) end)
    |> Enum.split_with(&is_map_key(&1, :name))
  end

  defp dep({name, options}) when is_list(options), do: dep({name, nil, options})
  defp dep({name, requirement}), do: dep({name, requirement, []})

  defp dep({name, requirement, options}),
    do: %{name: name, requirement: requirement, options: options}

  defp dep(name) when is_atom(name), do: dep({name, nil, []})

  defp package([{_, first} | _] = asked) do
    {only, options} = Keyword.pop(first.options, :only)
    here = Enum.map(asked, fn {env, _} -> env end)
    source = Enum.find([:path, :git, :github, :in_umbrella], &options[&1])

    cond do
      Enum.any?(asked, fn {_, dep} -> dep != first end) ->
        left(
          first.name,
          "it asks for another version or other options in each `Mix.env()`"
        )

      source in [:path, :in_umbrella] ->
        left(
          first.name,
          "it is a folder, so list its target in the `deps` of your BUILD target"
        )

      source != nil ->
        left(
          first.name,
          "it comes from git, and dx takes only packages from Hex"
        )

      not (is_nil(first.requirement) or is_binary(first.requirement)) or
          not plain?(options) ->
        left(first.name, "its version or its options are code")

      true ->
        %{
          groups: groups(only, here),
          name: Atom.to_string(first.name),
          options: Enum.map(options, &option/1),
          requirement: first.requirement || ""
        }
    end
  end

  defp left(name, why), do: %{what: "the package #{name}", next: why}

  defp groups(nil, @envs), do: []
  defp groups(nil, here), do: Enum.map(here, &Atom.to_string/1)

  defp groups(only, _here),
    do: only |> List.wrap() |> Enum.map(&Atom.to_string/1)

  defp settings(runs) do
    [{_, first} | _] = runs

    all =
      Enum.map(runs, fn {_, run} ->
        Keyword.delete(run.project, :deps) ++ run.functions
      end)

    names = all |> Enum.concat() |> Enum.map(&elem(&1, 0)) |> Enum.uniq()

    {held, left} =
      names
      |> Enum.map(fn name -> kept(name, Enum.map(all, &value(&1, name))) end)
      |> Enum.unzip()

    held = for {name, value} when value != nil <- held, do: {name, value}

    {Map.new([{"defmodule", first.module} | held]),
     Enum.map(Enum.concat(left), fn name ->
       %{
         what: "the setting `#{name}`",
         next: "its value is code, so copy it by hand if you still need it"
       }
     end)}
  end

  defp kept(name, values) do
    whole = setting(values)

    if whole == nil and is_binary(name) and
         Enum.all?(values, &match?({:ok, [_ | _]}, &1)) and
         Enum.all?(values, fn {:ok, fields} -> Keyword.keyword?(fields) end) do
      fields = Enum.map(values, &elem(&1, 1))
      keys = fields |> Enum.concat() |> Keyword.keys() |> Enum.uniq()

      {same, left} =
        Enum.split_with(
          keys,
          &same?(Enum.map(fields, fn list -> value(list, &1) end))
        )

      same = Keyword.take(hd(fields), same)
      {{name, if(same != [], do: written(same))}, left}
    else
      {{to_string(name), whole}, if(whole == nil, do: [name], else: [])}
    end
  end

  defp same?([{:ok, value} = first | others]),
    do: plain?(value) and Enum.all?(others, &(&1 == first))

  defp same?(_), do: false

  defp value(fields, name) do
    Enum.find_value(fields, :absent, fn {key, value} ->
      key == name && {:ok, value}
    end)
  end

  defp setting([{:ok, false}, {:ok, false}, {:ok, true}]),
    do: "Mix.env() == :prod"

  defp setting([{:ok, value}, {:ok, value}, {:ok, value}]),
    do: if(plain?(value), do: written(value))

  defp setting(_), do: nil

  defp plain?(value) when is_list(value), do: Enum.all?(value, &plain?/1)

  defp plain?(value) when is_tuple(value),
    do: value |> Tuple.to_list() |> plain?()

  defp plain?(value) when is_binary(value), do: String.valid?(value)
  defp plain?(value), do: is_atom(value) or is_number(value)

  defp option(option), do: [option] |> written() |> String.slice(1..-2//1)

  defp written(value),
    do:
      inspect(value,
        limit: :infinity,
        printable_limit: :infinity,
        pretty: true,
        width: 80
      )
end

DxImport.main(System.argv())
