defmodule DxLock.GitHubTest do
  use ExUnit.Case, async: true

  alias DxLock.GitHub

  @old "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
  @new "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
  @tagged "cccccccccccccccccccccccccccccccccccccccc"

  defp refs do
    GitHub.parse_refs(
      "001e# service=git-upload-pack\n0000" <>
        "0100#{@new} HEAD\0multi_ack symref=HEAD:refs/heads/main\n" <>
        "003d#{@new} refs/heads/main\n" <>
        "003d#{@old} refs/heads/1.x\n" <>
        "003d#{@tagged} refs/tags/1.0\n" <>
        "003d#{@old} refs/tags/1.0^{}\n0000"
    )
  end

  test "a branch, a tag and a ref name one commit" do
    for {asked, commit} <- [
          {[], @new},
          {[branch: "HEAD"], @new},
          {[branch: "1.x"], @old},
          {[tag: "1.0"], @old},
          {[ref: "1.0"], @old},
          {[ref: "main"], @new},
          {[tag: "2.0"], nil}
        ] do
      assert GitHub.commit(asked, &refs/0) == commit, inspect(asked)
    end
  end

  test "a full commit needs no list of names" do
    assert GitHub.commit([ref: @old], fn -> flunk("asked") end) == @old
  end

  test "every form of a GitHub address is one repository" do
    for url <- [
          "https://github.com/a/own",
          "https://github.com/a/own.git",
          "git://github.com/a/own.git",
          "ssh://git@github.com/a/own.git",
          "git@github.com:a/own.git"
        ] do
      assert GitHub.accepts_options(:own, git: url, dest: "deps/own")[:git] ==
               "https://github.com/a/own"
    end

    assert GitHub.accepts_options(:own, github: "a/own", dest: "deps/own")[
             :checkout
           ] == "deps/own"

    assert GitHub.accepts_options(:own, hex: "own") == nil
  end

  test "other hosts and parts of a repository are refused by name" do
    for options <- [
          [git: "https://git.example/a/own.git"],
          [github: "a/own", sparse: "apps/own"],
          [github: "a/own", sparse: "apps/own", app: false],
          [github: "a/own", subdir: "apps/own"],
          [github: "a/own", submodules: true]
        ] do
      assert_raise Mix.Error, ~r/the git package own /, fn ->
        GitHub.accepts_options(:own, options)
      end
    end
  end

  test "a package without code may name the folder that holds its files" do
    options = [github: "a/icons", sparse: "svg", app: false, compile: false]

    opts = GitHub.accepts_options(:icons, [{:dest, "deps/icons"} | options])
    assert opts[:checkout] == "deps/icons"
    assert opts[:dest] == "deps/icons/svg"
  end

  @tag :tmp_dir
  test "a lock holds until the package asks for something else", %{
    tmp_dir: tmp
  } do
    url = "https://github.com/a/own"

    opts = [
      app: :own,
      checkout: tmp,
      git: url,
      lock: {:git, url <> ".git", @old, [tag: "1.0"]},
      tag: "1.0"
    ]

    assert GitHub.lock_status(opts) == :mismatch
    File.write!(Path.join(tmp, ".dx_commit"), @old)
    assert GitHub.lock_status(opts) == :ok
    assert GitHub.lock_status(Keyword.put(opts, :tag, "2.0")) == :outdated
    assert GitHub.lock_status(Keyword.put(opts, :sparse, "svg")) == :outdated
    assert GitHub.lock_status(Keyword.put(opts, :lock, nil)) == :mismatch
  end

  defp entry(name, type, link \\ "", body \\ "") do
    field = fn text, size ->
      text <> :binary.copy(<<0>>, size - byte_size(text))
    end

    number = fn value, size ->
      String.pad_leading(Integer.to_string(value, 8), size - 1, "0") <> <<0>>
    end

    head =
      field.(name, 100) <>
        number.(0o755, 8) <>
        number.(0, 8) <>
        number.(0, 8) <>
        number.(byte_size(body), 12) <> number.(0, 12)

    tail = type <> field.(link, 100) <> field.("ustar\000" <> "00", 255)
    sum = Enum.sum(:binary.bin_to_list(head <> "        " <> tail))
    padding = rem(512 - rem(byte_size(body), 512), 512)

    head <>
      number.(sum, 7) <> " " <> tail <> body <> :binary.copy(<<0>>, padding)
  end

  @tag :tmp_dir
  test "an archive is unpacked without its top folder and its links", %{
    tmp_dir: tmp
  } do
    archive =
      :zlib.gzip(
        entry("own-1/", "5") <>
          entry("own-1/src/", "5") <>
          entry("own-1/src/own.erl", "0", "", "-module(own).\n") <>
          entry("own-1/link", "2", "/outside") <>
          :binary.copy(<<0>>, 1024)
      )

    out = Path.join(tmp, "deps/own")
    GitHub.extract(archive, out)

    assert Path.wildcard(Path.join(out, "**")) == [
             Path.join(out, "src"),
             Path.join(out, "src/own.erl")
           ]

    assert File.read!(Path.join(out, "src/own.erl")) == "-module(own).\n"
    assert File.ls!(Path.dirname(out)) == ["own"]
  end
end
