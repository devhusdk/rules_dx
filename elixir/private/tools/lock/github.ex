defmodule DxLock.GitHub do
  @moduledoc false
  @behaviour Mix.SCM

  @asks [:branch, :ref, :tag]
  @checkouts [:sparse, :subdir, :depth]
  @commit ~r/\A[0-9a-f]{40}\z/
  @marker ".dx_commit"
  @refused [:subdir, :submodules]
  @repository ~r{\A(?:(?:https?|git|ssh)://(?:git@)?github\.com/|git@github\.com:)([^/]+)/([^/]+?)(?:\.git)?/?\z}

  @impl true
  def accepts_options(app, opts) do
    url =
      if opts[:github],
        do: "https://github.com/#{opts[:github]}",
        else: opts[:git]

    if url do
      for key <- @refused, opts[key] do
        Mix.raise("the git package #{app} sets `#{key}`, which dx can't lock")
      end

      if opts[:sparse] && !assets?(opts) do
        Mix.raise(
          "the git package #{app} sets `sparse`, which dx locks only with `app: false` and `compile: false`"
        )
      end

      opts
      |> Keyword.delete(:github)
      |> Keyword.merge(
        git: url(app, url),
        checkout: opts[:dest],
        dest: Path.join(opts[:dest], opts[:sparse] || "")
      )
    end
  end

  def assets?(opts), do: opts[:app] == false and opts[:compile] == false

  @impl true
  def fetchable?, do: true

  @impl true
  def format(opts), do: opts[:git]

  @impl true
  def format_lock(opts) do
    case opts[:lock] do
      {:git, _, commit, _} -> commit
      _ -> nil
    end
  end

  @impl true
  def checked_out?(opts), do: opts |> marker() |> File.regular?()

  @impl true
  def lock_status(opts) do
    case {opts[:lock], locked(opts)} do
      {nil, _} ->
        :mismatch

      {_, nil} ->
        :outdated

      {_, commit} ->
        if File.read(marker(opts)) == {:ok, commit}, do: :ok, else: :mismatch
    end
  end

  @impl true
  def equal?(one, other) do
    one[:git] == other[:git] and asked(one) == asked(other)
  end

  @impl true
  def managers(_opts), do: []

  @impl true
  def update(opts), do: checkout(opts)

  @impl true
  def checkout(opts) do
    url = opts[:git]

    asked = Keyword.take(opts, @asks)
    locked = locked(opts)

    commit =
      locked || commit(asked, fn -> refs(url) end) ||
        Mix.raise("#{url} has no #{inspect(asked)}")

    _ = File.rm_rf!(opts[:checkout])
    extract(read("#{url}/archive/#{commit}.tar.gz"), opts[:checkout])
    File.write!(marker(opts), commit)
    if locked, do: opts[:lock], else: {:git, url, commit, asked(opts)}
  end

  def url(app, url) do
    case Regex.run(@repository, url) do
      [_, owner, repository] ->
        "https://github.com/#{owner}/#{repository}"

      nil ->
        Mix.raise(
          "the git package #{app} is not on github.com, and dx locks git packages only from there"
        )
    end
  end

  def commit([], refs), do: refs.()["HEAD"]
  def commit([branch: "HEAD"], refs), do: refs.()["HEAD"]
  def commit([branch: branch], refs), do: refs.()["refs/heads/#{branch}"]
  def commit([tag: tag], refs), do: tagged(refs.(), tag)

  def commit([ref: ref], refs) do
    if ref =~ @commit do
      ref
    else
      refs = refs.()
      tagged(refs, ref) || refs["refs/heads/#{ref}"]
    end
  end

  def parse_refs(body) do
    for [_, commit, name] <-
          Regex.scan(~r/([0-9a-f]{40}) ([^\s\0]+)/, body),
        into: %{},
        do: {name, commit}
  end

  def extract(archive, out) do
    {:ok, files} = :erl_tar.extract({:binary, archive}, [:compressed, :memory])

    for {name, content} <- files do
      [_top | inside] = name |> to_string() |> Path.split()
      {:ok, inside} = inside |> Path.join() |> Path.safe_relative()
      path = Path.join(out, inside)
      File.mkdir_p!(Path.dirname(path))
      File.write!(path, content)
    end

    :ok
  end

  defp tagged(refs, tag),
    do: refs["refs/tags/#{tag}^{}"] || refs["refs/tags/#{tag}"]

  defp refs(url),
    do: parse_refs(read("#{url}.git/info/refs?service=git-upload-pack"))

  defp read(url) do
    case Mix.Utils.read_path(url) do
      {:ok, body} -> body
      {_, why} -> Mix.raise("#{url}: #{why}")
    end
  end

  defp asked(opts), do: Keyword.take(opts, @asks ++ @checkouts)

  defp locked(opts) do
    with {:git, url, commit, asked} <- opts[:lock],
         true <- commit =~ @commit,
         true <- url(opts[:app], url) == opts[:git],
         true <- asked(asked) == asked(opts) do
      commit
    else
      _ -> nil
    end
  end

  defp marker(opts), do: Path.join(opts[:checkout], @marker)
end

defmodule Mix.Tasks.DxLock.Deps do
  @moduledoc false
  use Mix.Task

  alias Mix.Dep.Converger

  @impl true
  def run([out]) do
    found =
      for %{scm: DxLock.GitHub} = dep <- Converger.converge([]),
          into: %{},
          do:
            {dep.app,
             [
               DxLock.GitHub.assets?(dep.opts),
               for(child <- dep.deps, name = name(dep, child), do: name)
             ]}

    File.write!(out, JSON.encode!(found))
  end

  defp name(dep, child) do
    cond do
      child.opts[:optional] ->
        nil

      child.scm == Mix.SCM.Path ->
        Mix.raise(
          "the git package #{dep.app} needs the folder of #{child.app}, which dx can't lock"
        )

      true ->
        to_string(child.opts[:hex] || child.app)
    end
  end
end
