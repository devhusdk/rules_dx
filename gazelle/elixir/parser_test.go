package elixir

import (
	"maps"
	"slices"
	"strings"
	"testing"
)

func TestParseDefinitions(t *testing.T) {
	src := `defmodule Outer do
  defmodule Inner do
    def f, do: :ok
  end

  defmodule __MODULE__.Child do
  end

  def g do
    fn x -> x end
  end
end

defmodule Sibling.Mod, do: def(h, do: 1)

defprotocol Proto do
  def p(x)
end

defmodule Elixir.Plain do
end
`
	got := ParseDefinitions([]byte(src))
	want := []string{"Outer", "Outer.Child", "Outer.Inner", "Plain", "Proto", "Sibling.Mod"}
	if !slices.Equal(got, want) {
		t.Fatalf("ParseDefinitions = %v, want %v", got, want)
	}
}

func TestParseReferencesDecoys(t *testing.T) {
	src := `defmodule App do
  @moduledoc """
  Uses Decoy.Heredoc and "Decoy.Quoted" in prose.
  """
  @doc ~S"""
  Decoy.Sigil #{Decoy.NoInterp}
  """
  # Decoy.Comment.call()
  def f do
    a = "Decoy.String"
    b = 'Decoy.Charlist'
    c = ~r/Decoy.Regex/
    d = ~S(Decoy.Upper #{Decoy.Upper2})
    e = [Decoy: 1, other: :Decoy]
    g = :"Decoy.Atom"
    h = ?"
    i = "a\"Decoy.Escaped"
    {a, b, c, d, e, g, h, i}
  end
end
`
	if got := ParseReferences([]byte(src)); len(got) != 0 {
		t.Fatalf("ParseReferences = %v, want none", got)
	}
}

func TestParseReferences(t *testing.T) {
	src := `defmodule App.Server do
  use GenServer
  alias Shared.Util
  alias Other.Long, as: Short
  alias Multi.{One, Two.Three}
  alias __MODULE__.State
  require Logger
  import Ecto.Query, only: [from: 2]
  @behaviour App.Behaviour

  defmodule Nested do
    defstruct [:x]
  end

  def run(x) do
    Logger.info("#{Shared.call()} done")
    Util.f()
    Short.g()
    One.h()
    Three.i()
    State.new()
    %Catalog.Item{}
    %Nested{}
    Jason.encode!(x)
    Elixir.Abs.x()
    :erlang.term_to_binary(x)
    &Capture.fun/1
    __MODULE__.helper()
  end
end

defimpl Jason.Encoder, for: App.Server.Nested do
  def encode(v, o), do: Jason.Encode.map(v, o)
end
`
	got := ParseReferences([]byte(src))
	want := []string{
		"Abs", "App.Behaviour", "App.Server.Nested", "App.Server.State", "Capture", "Catalog.Item",
		"Ecto.Query", "GenServer", "Jason", "Jason.Encode", "Jason.Encoder", "Logger",
		"Multi.One", "Multi.Two.Three", "Other.Long", "Shared", "Shared.Util", "erlang",
	}
	if !slices.Equal(got, want) {
		t.Fatalf("ParseReferences =\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

func TestParseReferencesAliasScope(t *testing.T) {
	for _, tc := range []struct {
		name, src string
		want      []string
	}{
		{
			name: "alias applies after its line",
			src:  "defmodule A do\n  def f do\n    Bar.run()\n    alias Foo.Bar\n    Bar.go()\n  end\nend\n",
			want: []string{"Bar", "Foo.Bar"},
		},
		{
			name: "require names an alias",
			src:  "defmodule A do\n  require Foo.Macros, as: M\n  M.go()\nend\n",
			want: []string{"Foo.Macros"},
		},
		{
			name: "several modules of one parent",
			src:  "defmodule A do\n  require Foo.{Bar, Baz}\n  import Foo.{One, Two.Three}\n  use(Foo.Parens)\n  alias(Other.Util)\n  Util.go()\nend\n",
			want: []string{"Foo.Bar", "Foo.Baz", "Foo.One", "Foo.Parens", "Foo.Two.Three", "Other.Util"},
		},
		{
			name: "function alias ends with the function",
			src:  "defmodule A do\n  def f do\n    alias Foo.Bar\n    Bar.go()\n  end\n  def g, do: Bar.run()\nend\n",
			want: []string{"Bar", "Foo.Bar"},
		},
		{
			name: "Erlang modules are atoms",
			src:  "defmodule A do\n  @behaviour :cowboy_stream\n  @derive [:decoy]\n  alias :queue, as: Q\n  import :math, only: [pi: 0]\n  defdelegate f(x), to: :lager\n  def g(x) when x in [:decoy, :other] do\n    Q.new()\n    :telemetry.span(x, :decoy, &:jsx.decode/1)\n    :\"Elixir.Plain\".go()\n  end\nend\n",
			want: []string{"Plain", "cowboy_stream", "jsx", "lager", "math", "queue", "telemetry"},
		},
		{
			name: "fn alias ends with the fn",
			src:  "Enum.map(xs, fn x ->\n  alias Foo.Bar\n  Bar.go(x)\nend)\nBar.run()\n",
			want: []string{"Bar", "Enum", "Foo.Bar"},
		},
		{
			name: "nested module alias ends with the outer module",
			src:  "defmodule Outer do\n  defmodule Foo.Bar do\n  end\n  Foo.Bar.x()\nend\nFoo.Bar.y()\n",
			want: []string{"Foo.Bar", "Outer.Foo.Bar"},
		},
	} {
		if got := ParseReferences([]byte(tc.src)); !slices.Equal(got, tc.want) {
			t.Errorf("%s: ParseReferences = %v, want %v", tc.name, got, tc.want)
		}
	}
}

func TestLexBalancesInterpolation(t *testing.T) {
	src := "x = \"#{ %{a: \"}\"} |> Map.get(:a) }\"\ny = Later.call()\n"
	got := ParseReferences([]byte(src))
	if !slices.Equal(got, []string{"Later", "Map"}) {
		t.Fatalf("ParseReferences = %v", got)
	}
}

func ParseReferences(content []byte) []string { return slices.Sorted(maps.Keys(analyze(content).refs)) }
