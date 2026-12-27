package common

import (
	"maps"
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/treetest"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestBazelIgnored(t *testing.T) {
	for _, tc := range []struct {
		name, repo string
		ignored    []string
		refused    bool
	}{
		{"both files", "ignore_directories([\"**/out\", \"gen/*\"])\n", []string{"old", "out", "a/out", "gen/x"}, false},
		{"no list", "repo(default_visibility = [])\n", []string{"old"}, false},
		{"computed", "DIRS = [\"out\"]\nignore_directories(DIRS)\n", []string{"old"}, true},
		{"broken", "ignore_directories([\n", []string{"old"}, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			treetest.Write(t, root, map[string]string{".bazelignore": "# c\n\nold/\n", "REPO.bazel": tc.repo})
			refused := false
			ignored := BazelIgnored(&config.Config{RepoRoot: root, Exts: map[string]any{}}, "test", func(PackageRef, string, ...any) { refused = true })
			var got []string
			for _, dir := range []string{"old", "out", "a/out", "gen/x", "gen", "a/old"} {
				if ignored.Has(dir) {
					got = append(got, dir)
				}
			}
			if !slices.Equal(got, tc.ignored) || refused != tc.refused {
				t.Errorf("ignored %q, refused %v; want %q, %v", got, refused, tc.ignored, tc.refused)
			}
		})
	}
}

func TestShouldSetVisibility(t *testing.T) {
	for _, tc := range []struct {
		name, repo, build string
		want              bool
	}{
		{"no REPO.bazel", "", "", true},
		{"other settings", "repo(features = [\"a\"])\nignore_directories([\"default_visibility\"])\n", "", true},
		{"repo default", "repo(default_visibility = [\"//visibility:private\"])\n", "", false},
		{"empty repo default", "repo(\n    features = [],\n    default_visibility = [],\n)\n", "", false},
		{"repo default and testonly package", "repo(default_visibility = [])\n", "package(default_testonly = True)\n", false},
		{"package default", "", "package(default_visibility = [])\n", false},
		{"broken", "repo(default_visibility = [\n", "", true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			if tc.repo != "" {
				treetest.Write(t, root, map[string]string{"REPO.bazel": tc.repo})
			}
			file, err := rule.LoadData("BUILD.bazel", "", []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			args := language.GenerateArgs{Config: &config.Config{RepoRoot: root, Exts: map[string]any{}}, File: file}
			if got := ShouldSetVisibility(args); got != tc.want {
				t.Errorf("ShouldSetVisibility() = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestModuleLocks(t *testing.T) {
	root := t.TempDir()
	treetest.Write(t, root, map[string]string{"MODULE.bazel": `maven = use_extension("@rules_jvm_external//:extensions.bzl", "maven")
maven.install(name = "a", lock_file = "//jvm:app.lock.json")
maven.install(name = "b", lock_file = "@other//:other.json")
npm = use_extension("@aspect_rules_js//npm:extensions.bzl", "npm")
npm.npm_translate_lock(name = "npm", pnpm_lock = "//:deps.yaml", data = ["//:package.json"])
crate = use_extension("@rules_rs//rs:extensions.bzl", "crate")
crate.from_cargo(name = "crates", cargo_lock = "//rust:crates.toml", cargo_toml = "//rust:Cargo.toml")
julia = use_extension("@rules_julia//julia/pkg:extensions.bzl", "pkg")
julia.install(name = "julia", lockfile = "//julia:packages.toml")
uv = use_extension("@rules_py//uv:extensions.bzl", "uv")
uv.project(hub_name = "pypi", lock = "//python:pins.toml")
go_deps = use_extension("@gazelle//:extensions.bzl", "go_deps")
go_deps.from_file(go_mod = "//go:go.mod")
`})
	got := slices.Sorted(maps.Keys(ModuleLocks(&config.Config{RepoRoot: root, Exts: map[string]any{}})))
	if want := []string{"deps.yaml", "julia/packages.toml", "jvm/app.lock.json", "python/pins.toml", "rust/crates.toml"}; !slices.Equal(got, want) {
		t.Errorf("locks = %q, want %q", got, want)
	}
}

func TestLeftAloneReadsTheFileName(t *testing.T) {
	for file, want := range map[string]bool{
		"settings.local.json":     true,
		"app/settings.local.json": true,
		"my.local.d/conf.json":    false,
		"app/my.local.d/a.toml":   false,
		"app/uv.lock":             true,
	} {
		if got := LeftAlone(file); got != want {
			t.Errorf("LeftAlone(%q) = %v, want %v", file, got, want)
		}
	}
}
