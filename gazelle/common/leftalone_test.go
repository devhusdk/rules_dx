package common

import (
	"maps"
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/treetest"

	"github.com/bazelbuild/bazel-gazelle/config"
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

func TestModuleLocks(t *testing.T) {
	root := t.TempDir()
	treetest.Write(t, root, map[string]string{"MODULE.bazel": `maven = use_extension("@rules_jvm_external//:extensions.bzl", "maven")
maven.install(name = "a", lock_file = "//jvm:app.lock.json")
maven.install(name = "b", lock_file = "@other//:other.json")
npm = use_extension("@aspect_rules_js//npm:extensions.bzl", "npm")
npm.npm_translate_lock(name = "npm", pnpm_lock = "//:deps.yaml", data = ["//:package.json"])
`})
	got := slices.Sorted(maps.Keys(ModuleLocks(&config.Config{RepoRoot: root, Exts: map[string]any{}})))
	if want := []string{"deps.yaml", "jvm/app.lock.json"}; !slices.Equal(got, want) {
		t.Errorf("locks = %q, want %q", got, want)
	}
}
