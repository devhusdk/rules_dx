package elixir

import (
	"reflect"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

func TestParseMix(t *testing.T) {
	cases := []struct {
		name string
		src  string
		want Mix
	}{
		{"literal", `defmodule App.MixProject do
  use Mix.Project
  def project, do: [app: :app, version: "0.2.0", deps: deps()]
  def application, do: [mod: {App.Application, []}, extra_applications: [:logger]]
  defp deps, do: [{:jason, "~> 1.4", app: false}]
end
`, Mix{App: "app", Version: "0.2.0", Mod: "App.Application", ExtraApps: []string{"logger"}}},
		{"attribute", `defmodule X.MixProject do
  @version "1.2.3"
  def project, do: [app: :x, version: @version]
end
`, Mix{App: "x", Version: "1.2.3"}},
		{"missing version", `def project, do: [app: :y]`, Mix{App: "y"}},
		{"umbrella", `def project, do: [apps_path: "apps", version: "0.1.0"]`, Mix{Version: "0.1.0", Umbrella: true}},
		{"commented app", "# app: :old,\n@doc \"app: :doc\"\ndef project, do: [app: :new]", Mix{App: "new"}},
		{"application env", `def application do
  [
    extra_applications: [:logger, :eex, :logger, :elixir],
    env: [check: true, limit: 1_000, ratio: -1.5, name: "x", mode: :fast, handler: A.B, pairs: [{:a, nil}], chars: 'ab',]
  ]
end
def project, do: [app: :e, env: [ignored: 1]]`, Mix{App: "e", ExtraApps: []string{"eex", "logger"}, Env: `[{'check','true'},{'limit',1000},{'ratio',-1.5},{'name',<<"x"/utf8>>},{'mode','fast'},{'handler','Elixir.A.B'},{'pairs',[{'a','nil'}]},{'chars',"ab"}]`}},
		{"computed env", `def application, do: [env: [key: System.get_env("K")], extra_applications: extra(Mix.env())]`, Mix{}},
		{"appended env", `def application, do: [env: [a: 1] ++ more()]`, Mix{}},
		{"interpolated version", `def project, do: [app: :z, version: "#{@v}-dev"]`, Mix{App: "z"}},
		{"undefined allowed", `@optional [Plug.Cowboy, :ssl]
def project, do: [elixirc_options: [no_warn_undefined: @optional], xref: [exclude: [{A.B, :c, 2}, Plug.Cowboy]]]`, Mix{NoWarnUndefined: []string{":ssl", "Plug.Cowboy", "{A.B, :c, 2}"}}},
		{"packages", `def project, do: [app: :p, deps: deps() ++ test_deps() ++ extra(Mix.env()), docs: [extras: []]]
  defp deps do
    dev = {:dev_tool, "~> 1.0", only: :dev}
    [
      {:req, "~> 0.5"},
      dev,
      {:bandit, version(), [optional: true]},
      {:shared, in_umbrella: true},
      {:sentry, "~> 10.0", only: [:dev, :prod]},
      {:esbuild, "~> 0.8", runtime: Mix.env() == :dev},
      {:telemetry, "~> 1.0", runtime: true},
      {:heroicons, github: "tailwindlabs/heroicons", app: false},
      {:credo, "~> 1.7", only: [:dev, :test], runtime: false},
      {:lazy_html, ">= 0.1.0", only: :test},
      {:floki, "~> 0.36", only: ~w(dev test)a}
    ]
  end
  defp test_deps, do: [{:mox, "~> 1.0", only: [:test]}]
  defp extra(:dev), do: [{:never, "~> 1.0"}]
  defp other, do: [{:unused, "~> 1.0"}]
`, Mix{App: "p", Deps: []string{"bandit", "esbuild", "req", "sentry", "shared", "telemetry"}, TestDeps: []string{"floki", "lazy_html", "mox"}}},
		{"packages in an attribute", `@deps [{:req, "~> 0.5"}]
def project, do: [app: :p, deps: @deps, xref: [{:not_a_package, 1}]]`, Mix{App: "p", Deps: []string{"req"}}},
		{"computed undefined", `def project, do: [elixirc_options: [no_warn_undefined: optional()], xref: [exclude: [skip()]]]`, Mix{}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := ParseMix([]byte(tc.src)); !reflect.DeepEqual(got, tc.want) {
				t.Fatalf("ParseMix = %+v, want %+v", got, tc.want)
			}
		})
	}
}

func TestOwns(t *testing.T) {
	mk := func(kind, name string, srcs ...string) *rule.Rule {
		r := rule.NewRule(kind, name)
		if len(srcs) > 0 {
			r.SetAttr("srcs", srcs)
		}
		return r
	}
	cases := []struct {
		r    *rule.Rule
		want bool
	}{
		{mk(AppKind, "app", "lib/app.ex", "lib/app/x.ex"), true},
		{mk(AppKind, "app"), false},
		{mk(AppKind, "", "lib/app.ex"), false},
		{mk(AppKind, "app", "lib/app.ex", ":gen"), false},
		{mk(AppKind, "app", "src/app.ex"), false},
		{mk(TestKind, "t", "test/a_test.exs", "test/test_helper.exs"), true},
		{mk(TestKind, "t", "test/support/case.ex"), false},
		{mk(TestKind, "t", "other_test.exs"), false},
		{mk("elixir_library", "x", "lib/x.ex"), false},
	}
	for _, tc := range cases {
		if got := Owns(tc.r); got != tc.want {
			t.Errorf("Owns(%s %q %v) = %v, want %v", tc.r.Kind(), tc.r.Name(), tc.r.AttrStrings("srcs"), got, tc.want)
		}
	}
}
