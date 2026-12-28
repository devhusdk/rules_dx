package dispatch

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

const (
	loadElixir = "load(\"@rules_dx//elixir:defs.bzl\", \"elixir_app\", \"elixir_test\")\n\n"
	mixProject = "defmodule Shop.MixProject do\n  use Mix.Project\n\n  def project do\n    [app: :shop, version: \"1.0.0\"]\n  end\nend\n"
	otpProject = "defmodule Shop.MixProject do\n  use Mix.Project\n\n  def project do\n    [app: :shop, version: \"1.0.0\"]\n  end\n\n  def application do\n    [mod: {A, []}]\n  end\nend\n"
)

type depCase struct {
	name, build, kind, target string
	files                     map[string]string
	mentioned, computed       bool
}

func checkWrittenDeps(t *testing.T, lang string, cases []depCase) {
	t.Helper()
	const (
		one = "    deps = [\":core\"],\n"
		two = "    deps = [\n        \":core\",\n        \":extra\",\n    ],\n"
	)
	for _, tc := range cases {
		notice := []string{tc.kind + ` "` + tc.target + `" in pkg/demo/BUILD.bazel lists :extra in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`}
		for _, step := range []struct {
			name, deps, want string
			drop             bool
			notices          []string
		}{
			{name: "missing", want: one},
			{name: "unneeded", deps: two, want: two, notices: notice},
			{name: "unneeded, drop", deps: two, want: one, drop: true},
		} {
			if step.deps == "" && (tc.mentioned || tc.computed) {
				continue
			}
			if tc.computed {
				step.want, step.notices = step.deps, nil
			}
			t.Run(tc.name+": "+step.name, func(t *testing.T) {
				if step.drop {
					t.Setenv(common.EnvDropDeps, "1")
				}
				fixture.Rerun(t, composedByName()[lang], tc.build+step.deps+")\n", fixture.Step{
					Write: tc.files, Resolved: tc.build + step.want + ")\n", Notices: step.notices,
				})
			})
		}
	}
}

func TestElixirTargetsWithTheirOwnNames(t *testing.T) {
	type files = map[string]string
	const module, suite = "defmodule A do\nend\n", "defmodule ATest do\n  use ExUnit.Case\nend\n"
	for _, tc := range []struct {
		name, build string
		steps       []fixture.Step
	}{
		{
			name:  "an app keeps its files, a new file joins the conventional one, a deleted file leaves",
			build: loadElixir + erlangTarget("elixir_app", "ui", `srcs = ["lib/a.ex", "lib/b.ex"]`) + erlangTarget("elixir_app", "core", `srcs = ["lib/c.ex"]`),
			steps: []fixture.Step{
				{Write: files{"mix.exs": mixProject, "lib/a.ex": module, "lib/b.ex": module, "lib/c.ex": module}, Want: files{"ui.srcs": `["lib/a.ex","lib/b.ex"]`, "core.srcs": `["lib/c.ex"]`, "demo": ""}},
				{Write: files{"lib/d.ex": module}, Want: files{"ui.srcs": `["lib/a.ex","lib/b.ex"]`, "core.srcs": `["lib/c.ex"]`, "demo.srcs": `["lib/d.ex"]`}},
				{Remove: []string{"lib/b.ex"}, Want: files{"ui.srcs": `["lib/a.ex"]`, "core.srcs": `["lib/c.ex"]`, "demo.srcs": `["lib/d.ex"]`}},
				{Remove: []string{"lib/a.ex"}, Want: files{"ui": "", "core.srcs": `["lib/c.ex"]`, "demo.srcs": `["lib/d.ex"]`}},
			},
		},
		{
			name: "a generated server leaves with its app",
			steps: []fixture.Step{
				{Write: files{"mix.exs": otpProject, "lib/a.ex": module, "config/runtime.exs": "import Config\n"}, Want: files{"server.app": `":demo"`, "server.runtime_config": `"config/runtime.exs"`}},
				{Remove: []string{"lib/a.ex"}, Want: files{"demo": "", "server": ""}},
			},
		},
		{
			name:  "two tests keep their files",
			build: loadElixir + erlangTarget("elixir_test", "fast", `srcs = ["test/a_test.exs"]`) + erlangTarget("elixir_test", "slow", `srcs = ["test/b_test.exs"]`),
			steps: []fixture.Step{
				{Write: files{"mix.exs": mixProject, "test/a_test.exs": suite, "test/b_test.exs": suite, "test/test_helper.exs": "ExUnit.start()\n"}, Want: files{"fast.srcs": `["test/a_test.exs"]`, "slow.srcs": `["test/b_test.exs"]`, "demo_test": ""}},
				{Write: files{"test/c_test.exs": suite}, Want: files{"fast.srcs": `["test/a_test.exs"]`, "slow.srcs": `["test/b_test.exs"]`, "demo_test.srcs": `["test/c_test.exs","test/test_helper.exs"]`}},
			},
		},
		{
			name:  "a new test gets the helper that another test lists",
			build: loadElixir + erlangTarget("elixir_test", "fast", `srcs = ["test/a_test.exs", "test/test_helper.exs"]`) + erlangTarget("elixir_test", "slow", `srcs = ["test/b_test.exs"]`),
			steps: []fixture.Step{
				{Write: files{"mix.exs": mixProject, "test/a_test.exs": suite, "test/b_test.exs": suite, "test/c_test.exs": suite, "test/test_helper.exs": "ExUnit.start()\n"}, Want: files{"fast.srcs": `["test/a_test.exs","test/test_helper.exs"]`, "slow.srcs": `["test/b_test.exs"]`, "demo_test.srcs": `["test/c_test.exs","test/test_helper.exs"]`}},
				{Remove: []string{"test/c_test.exs"}, Want: files{"fast.srcs": `["test/a_test.exs","test/test_helper.exs"]`, "slow.srcs": `["test/b_test.exs"]`, "demo_test": ""}},
			},
		},
		{
			name:  "a test left with only the helper goes",
			build: loadElixir + erlangTarget("elixir_test", "fast", `srcs = ["test/a_test.exs", "test/test_helper.exs"]`),
			steps: []fixture.Step{
				{Write: files{"mix.exs": mixProject, "lib/a.ex": module, "test/a_test.exs": suite, "test/test_helper.exs": "ExUnit.start()\n"}, Want: files{"fast.srcs": `["test/a_test.exs","test/test_helper.exs"]`, "demo_test": ""}},
				{Remove: []string{"test/a_test.exs"}, Want: files{"fast": "", "demo_test": ""}},
			},
		},
		{
			name:  "an app named after the folder keeps its files beside the app of the project",
			build: loadElixir + erlangTarget("elixir_app", "shop", `srcs = ["lib/a.ex"]`) + erlangTarget("elixir_app", "demo", `srcs = ["lib/b.ex"]`),
			steps: []fixture.Step{
				{Write: files{"mix.exs": mixProject, "lib/a.ex": module, "lib/b.ex": module}, Want: files{"shop.srcs": `["lib/a.ex"]`, "demo.srcs": `["lib/b.ex"]`}},
				{Write: files{"lib/c.ex": module}, Want: files{"shop.srcs": `["lib/a.ex","lib/c.ex"]`, "demo.srcs": `["lib/b.ex"]`}},
				{Remove: []string{"lib/b.ex"}, Want: files{"shop.srcs": `["lib/a.ex","lib/c.ex"]`, "demo": ""}},
			},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()["elixir"], tc.build, tc.steps...)
		})
	}
}

func TestDepsOfElixirTargetsWithTheirOwnNames(t *testing.T) {
	app := func(name string) string {
		return "elixir_app(\n    name = \"" + name + "\",\n    srcs = [\"lib/" + name + ".ex\"],\n    visibility = [\"//visibility:public\"],\n"
	}
	build := loadElixir + app("core") + ")\n\n" + app("extra") + ")\n\n"
	other := "elixir_test(\n    name = \"other\",\n    srcs = [\"test/other_test.exs\"],\n)\n\n"
	var cases []depCase
	for _, tc := range []struct {
		name, body          string
		mentioned, computed bool
	}{
		{name: "call", body: "def f, do: Shop.Core.tax()"},
		{name: "alias", body: "alias Shop.Core\n  def f, do: Core.tax()"},
		{name: "several aliases", body: "alias Shop.{Core, Core.Rates}\n  def f, do: {Core.tax(), Rates.all()}"},
		{name: "import", body: "import Shop.Core"},
		{name: "struct", body: "def f, do: %Shop.Core{}"},
		{name: "value", body: "def f, do: [Shop.Core]"},
		{name: "value that no target defines", body: "def f, do: [Shop.Core, Shop.Missing]", computed: true},
		{name: "name in a comment", body: "# Shop.Core starts on its own", mentioned: true},
		{name: "computed module", body: "def f(name), do: Module.concat([name]).tax()", computed: true},
		{name: "configured module", body: "def f, do: Application.get_env(:shop, :rates).tax()", computed: true},
	} {
		sources := map[string]string{
			"mix.exs": mixProject, "lib/extra.ex": "defmodule Shop.Extra do\nend\n",
			"lib/core.ex": "defmodule Shop.Core do\n  defmodule Rates do\n  end\nend\n",
		}
		library := map[string]string{"lib/ui.ex": "defmodule Shop.Ui do\n  " + tc.body + "\nend\n"}
		suite := map[string]string{"test/other_test.exs": "defmodule Shop.OtherTest do\nend\n", "test/ui_test.exs": "defmodule Shop.UiTest do\n  use ExUnit.Case\n  " + tc.body + "\nend\n"}
		for file, content := range sources {
			library[file], suite[file] = content, content
		}
		cases = append(cases,
			depCase{name: "app, " + tc.name, build: build + app("ui"), kind: "elixir_app", target: "ui", files: library, mentioned: tc.mentioned, computed: tc.computed},
			depCase{name: "test, " + tc.name, build: build + other + "elixir_test(\n    name = \"unit\",\n    srcs = [\"test/ui_test.exs\"],\n", kind: "elixir_test", target: "unit", files: suite, mentioned: tc.mentioned, computed: tc.computed},
		)
	}
	checkWrittenDeps(t, "elixir", cases)
}

func TestDepsOfAnElixirAppWithTheDefaultSources(t *testing.T) {
	named := func(name string) string { return "elixir_app(\n    name = \"" + name + "\",\n" }
	for _, tc := range []struct{ name, core, ui, coreFile, uiFile string }{
		{"the app imports", "    srcs = [\"other/core.ex\"],\n", "", "other/core.ex", "lib/ui.ex"},
		{"the app is imported", "", "    srcs = [\"other/ui.ex\"],\n", "lib/core.ex", "other/ui.ex"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			build := loadElixir + named("core") + tc.core + ")\n\n" + named("ui") + tc.ui
			fixture.Rerun(t, composedByName()["elixir"], build+")\n", fixture.Step{
				Write:    map[string]string{tc.coreFile: "defmodule Core do\nend\n", tc.uiFile: "defmodule Ui do\n  def run, do: Core.run()\nend\n"},
				Resolved: build + "    deps = [\":core\"],\n)\n",
			})
		})
	}
}
