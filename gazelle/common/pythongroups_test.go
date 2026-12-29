package common

import (
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
)

const testUVModule = `uv = use_extension("@rules_py//uv:extensions.bzl", "uv")
uv.project(hub_name = "a", lock = "//a:uv.lock", pyproject = "//a:pyproject.toml")
uv.project(hub_name = "b", lock = "//b:uv.lock", pyproject = "//b:pyproject.toml")
use_repo(uv, "a", pypi_b = "b")
`

func uvPackages(entries ...string) string {
	text := "version = 1\n"
	for _, entry := range entries {
		name, rest, _ := strings.Cut(entry, "|")
		text += "\n[[package]]\nname = \"" + name + "\"\nversion = \"1\"\n" + rest + "\n"
	}
	return text
}

func depLabels(t *testing.T, deps string) []label.Label {
	t.Helper()
	var labels []label.Label
	for dep := range strings.FieldsSeq(deps) {
		parsed, err := label.Parse(dep)
		if err != nil {
			t.Fatal(err)
		}
		labels = append(labels, parsed)
	}
	return labels
}

func TestPythonDepGroup(t *testing.T) {
	lock := uvPackages(
		"App.One|source = { virtual = \".\" }\ndependencies = [{ name = \"idna\" }]\n[package.optional-dependencies]\nhttp = [{ name = \"h2\" }]\ncu-124 = [{ name = \"torch\" }]\nall = [{ name = \"app-one\", extra = [\"cu-124\"] }, { name = \"anyio\" }]",
		"idna", "torch", "anyio", "h2", "attrs", "pytest|dependencies = [{ name = \"pluggy\" }]", "pluggy",
		"requests|dependencies = [{ name = \"idna\" }]\n[package.optional-dependencies]\nsocks = [{ name = \"pysocks\" }]", "pysocks",
	)
	lock = "conflicts = [[{ package = \"app-one\", extra = \"cu-124\" }, { package = \"app-one\", extra = \"cpu\" }]]\n" + lock
	const plain = "[project]\nname = \"App.One\"\ndependencies = [\"idna\"]\n"
	const groups = plain + "[dependency-groups]\ndev = [\"pytest>=8\", { include-group = \"Net_Work\" }]\nnet-work = [\"requests[socks]>=2 ; python_version > '3'\"]\nlint = [\"attrs\"]\n"
	const folders = groups + "[tool.dx.dep-group-folders]\nlint = [\"x\"]\nnet-work = [\"x/net\"]\n"
	for _, tc := range []struct{ name, a, b, rel, written, deps, group, problem string }{
		{"project name", plain, plain, "a", "", "@a//idna", "App.One", ""},
		{"no packages, nearest project", plain, plain, "a", "", "", "App.One", ""},
		{"no packages, several projects", plain, plain, "", "", "", "", ""},
		{"hub under another name", plain, "[project]\nname = \"B\"\n", "", "", "@pypi_b//idna", "B", ""},
		{"package of an extra", plain, plain, "a", "", "@a//h2", "App.One", ""},
		{"package of an extra beside groups", groups, plain, "a", "", "@a//h2 @a//attrs", "lint", ""},
		{"extra that conflicts", plain, plain, "a", "", "@a//torch", "", "no dependency group has all of @a//torch"},
		{"extra that includes one that conflicts", plain, plain, "a", "", "@a//anyio", "App.One", ""},
		{"other repositories are ignored", plain, plain, "a", "", "@other//x //lib", "App.One", ""},
		{"smallest need, largest group", groups, plain, "a", "", "@a//idna", "dev", ""},
		{"included group and extra", groups, plain, "a", "", "@a//pytest @a//pysocks", "dev", ""},
		{"transitive package", groups, plain, "a", "", "@a//pluggy", "dev", ""},
		{"only one group has it", groups, plain, "a", "", "@a//attrs", "lint", ""},
		{"folder, versions exclude each other", folders, plain, "a/x/deep", "", "@a//idna", "lint", ""},
		{"folder, no packages", folders, plain, "a/x", "", "", "lint", ""},
		{"nearest folder", folders, plain, "a/x/net", "", "@a//idna", "net-work", ""},
		{"beside the folder", folders, plain, "a/xy", "", "@a//idna", "dev", ""},
		{"group of the folder lacks a package", folders, plain, "a/x", "", "@a//pytest", "dev", ""},
		{"no group has both", groups, plain, "a", "", "@a//attrs @a//pytest", "", "no dependency group has all of @a//attrs, @a//pytest"},
		{"empty groups table", plain + "[dependency-groups]\n", plain, "a", "", "@a//idna", "", "no dependency group has all of @a//idna"},
		{"written group fits", groups, plain, "a", "net-work", "@a//idna", "", ""},
		{"written group lacks it", groups, plain, "a", "lint", "@a//pytest", "", `its dep_group "lint" does not have all of @a//pytest`},
		{"two hubs, no common group", groups, plain, "a", "", "@a//attrs @pypi_b//idna", "", "no dependency group has all of @a//attrs, @pypi_b//idna"},
		{"two hubs, common group", groups, groups, "a", "", "@a//attrs @pypi_b//attrs", "lint", ""},
		{"no manifest", "", plain, "a", "", "@a//idna", "", ""},
		{"broken manifest", "[project", plain, "a", "", "@a//idna", "", "cannot read a/pyproject.toml: "},
		{"broken manifest, no packages", "[project", plain, "a", "", "", "", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"MODULE.bazel": testUVModule, "a/uv.lock": lock, "b/uv.lock": strings.ReplaceAll(lock, "App.One", "B")}
			if strings.Contains(tc.b, "App.One") {
				files["b/uv.lock"] = lock
			}
			for dir, text := range map[string]string{"a": tc.a, "b": tc.b} {
				if text != "" {
					files[dir+"/pyproject.toml"] = text
				}
			}
			cfg := taggedConfig(t, files)
			for i := range len(tc.rel) + 1 {
				if tc.rel == "" || i < len(tc.rel) && tc.rel[i] != '/' {
					continue
				}
				cfg = cfg.Clone()
				if errs := ConfigureExternal(cfg, tc.rel[:i], nil); errs != nil {
					t.Fatal(errs)
				}
			}
			group, problem := PythonDepGroup(cfg, tc.rel, tc.written, depLabels(t, tc.deps))
			if group != tc.group || problem != tc.problem && (tc.problem == "" || !strings.HasSuffix(tc.problem, ": ") || !strings.HasPrefix(problem, tc.problem)) {
				t.Errorf("got %q, %q; want %q, %q", group, problem, tc.group, tc.problem)
			}
			if errs := Errors.Take(); errs != nil {
				t.Errorf("errors = %v", errs)
			}
		})
	}
}

func TestPythonDepGroupOfMembersWithRootGroups(t *testing.T) {
	const manifest = "[project]\nname = \"shop\"\n[dependency-groups]\ndev = [\"pytest\"]\n"
	lock := "conflicts = [[{ package = \"clashing\" }, { package = \"other\" }]]\n[manifest]\nmembers = [\"shop\", \"api\", \"clashing\"]\n" + uvPackages(
		"shop|source = { virtual = \".\" }",
		"api|source = { editable = \"api\" }\ndependencies = [{ name = \"click\" }]",
		"clashing|source = { editable = \"clashing\" }\ndependencies = [{ name = \"torch\" }]",
		"click", "torch", "pytest",
	)
	for _, tc := range []struct{ name, dep, group, problem string }{
		{"package of a member", "@pypi//click @pypi//pytest", "dev", ""},
		{"package of a member that conflicts", "@pypi//torch", "", "no dependency group has all of @pypi//torch"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cfg := taggedConfig(t, map[string]string{
				"MODULE.bazel": `uv = use_extension("@rules_py//uv:extensions.bzl", "uv")
uv.project(hub_name = "pypi", lock = "//:uv.lock", pyproject = "//:pyproject.toml")
use_repo(uv, "pypi")
`,
				"uv.lock":        lock,
				"pyproject.toml": manifest,
			})
			if group, problem := PythonDepGroup(cfg, "", "", depLabels(t, tc.dep)); group != tc.group || problem != tc.problem {
				t.Errorf("got %q, %q; want %q, %q", group, problem, tc.group, tc.problem)
			}
		})
	}
}

func TestPythonDepGroupWithoutProjectDependencies(t *testing.T) {
	const project = "[project]\nname = \"app\"\ndependencies = [\"idna\"]\n"
	const groups = project + "[dependency-groups]\nlint = [\"attrs\"]\n"
	for _, tc := range []struct{ name, setting, manifest, dep, group, problem string }{
		{"left out", "False", groups, "@pypi//idna", "", "no dependency group has all of @pypi//idna"},
		{"extra left out", "False", groups, "@pypi//h2", "", "no dependency group has all of @pypi//h2"},
		{"own package", "False", groups, "@pypi//attrs", "lint", ""},
		{"project without groups", "False", project, "@pypi//idna", "app", ""},
		{"included", "True", groups, "@pypi//idna", "lint", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cfg := taggedConfig(t, map[string]string{
				"MODULE.bazel": `uv = use_extension("@rules_py//uv:extensions.bzl", "uv")
uv.project(hub_name = "pypi", lock = "//:uv.lock", pyproject = "//:pyproject.toml", include_project_dependencies = ` + tc.setting + `)
use_repo(uv, "pypi")
`,
				"uv.lock":        uvPackages("app|source = { virtual = \".\" }\ndependencies = [{ name = \"idna\" }]\n[package.optional-dependencies]\nhttp = [{ name = \"h2\" }]", "idna", "attrs", "h2"),
				"pyproject.toml": tc.manifest,
			})
			if group, problem := PythonDepGroup(cfg, "", "", depLabels(t, tc.dep)); group != tc.group || problem != tc.problem {
				t.Errorf("got %q, %q; want %q, %q", group, problem, tc.group, tc.problem)
			}
		})
	}
}

func TestPythonLibraryDepGroup(t *testing.T) {
	cfg := taggedConfig(t, map[string]string{
		"uv.lock":        uvPackages("app|source = { virtual = \".\" }", "idna", "attrs"),
		"pyproject.toml": "[project]\nname = \"app\"\n[dependency-groups]\nads = [\"idna\"]\nall = [\"idna\", \"attrs\"]\n[tool.dx.dep-group-folders]\nads = [\"src/ads\"]\n",
	})
	for _, tc := range []struct{ name, rel, written, deps, group, problem string }{
		{"folder with a group", "src/ads/deep", "", "@pypi//idna", "ads", ""},
		{"no dependencies", "src/ads", "", "", "", ""},
		{"folder without a group", "src/web", "", "@pypi//idna", "", ""},
		{"group of the folder lacks a package", "src/ads", "", "@pypi//attrs", "", ""},
		{"no group has it", "src/ads", "", "@pypi//gone", "", ""},
		{"written group fits", "src/web", "ads", "@pypi//idna", "", ""},
		{"written group lacks it", "src/ads", "ads", "@pypi//attrs", "", `its dep_group "ads" does not have all of @pypi//attrs`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if group, problem := PythonLibraryDepGroup(cfg, tc.rel, tc.written, depLabels(t, tc.deps)); group != tc.group || problem != tc.problem {
				t.Errorf("got %q, %q; want %q, %q", group, problem, tc.group, tc.problem)
			}
		})
	}
}

func TestPythonDepGroupOfWorkspaceMembers(t *testing.T) {
	cfg := taggedConfig(t, map[string]string{
		"uv.lock": "version = 1\n\n[manifest]\nmembers = [\"api\", \"root\"]\n" + strings.TrimPrefix(uvPackages(
			"api|source = { editable = \"api\" }\ndependencies = [{ name = \"idna\" }]", "root|source = { virtual = \".\" }", "idna"), "version = 1\n"),
		"pyproject.toml": "[project]\nname = \"root\"\n",
	})
	if group, problem := PythonDepGroup(cfg, "", "", depLabels(t, "@pypi//idna")); group != "root" || problem != "" {
		t.Errorf("got %q, %q", group, problem)
	}
}

func TestGonePythonDepGroup(t *testing.T) {
	const project = "[project]\nname = \"now\"\n"
	for _, tc := range []struct {
		name, module, b string
		want            bool
	}{
		{"every project is known", testUVModule, project, true},
		{"a project without a manifest", testUVModule, "", false},
		{"a computed hub", strings.Replace(testUVModule, `"b", lock`, `HUB, lock`, 1), project, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"MODULE.bazel": tc.module, "a/uv.lock": uvPackages("idna"), "b/uv.lock": uvPackages("idna"), "a/pyproject.toml": project}
			if tc.b != "" {
				files["b/pyproject.toml"] = tc.b
			}
			cfg := taggedConfig(t, files)
			if got := GonePythonDepGroup(cfg, "before"); got != tc.want {
				t.Errorf("gone = %v, want %v", got, tc.want)
			}
			if GonePythonDepGroup(cfg, "now") {
				t.Error("a defined group counts as gone")
			}
			if errs := Errors.Take(); errs != nil {
				t.Errorf("errors = %v", errs)
			}
		})
	}
}
