package common

import (
	"maps"
	"os"
	"path/filepath"
	"slices"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func TestNpmWorkspaceMembersAreFoundAtThePatternDepth(t *testing.T) {
	for _, tc := range []struct {
		patterns string
		want     []string
	}{
		{`[".", "!apps/a"]`, nil},
		{`["./apps/*"]`, []string{"a"}},
		{`["apps/*", "tools/*/*"]`, []string{"a", "c"}},
		{`["{apps,tools/x}/*/"]`, []string{"a", "c"}},
		{`["**", "!apps/a"]`, []string{"b", "c"}},
	} {
		c := config.New()
		c.RepoRoot = t.TempDir()
		files := map[string]string{
			"pnpm-workspace.yaml":        "packages: " + tc.patterns + "\n",
			"package.json":               `{"name": "root"}`,
			"apps/a/package.json":        `{"name": "a"}`,
			"apps/a/nested/package.json": `{"name": "b"}`,
			"tools/x/c/package.json":     `{"name": "c"}`,
		}
		for name, content := range files {
			path := filepath.Join(c.RepoRoot, filepath.FromSlash(name))
			if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		members := readNpmMembers(c, "")
		if members.err != nil {
			t.Fatal(members.err)
		}
		if got := slices.Sorted(maps.Keys(members.dirs)); !slices.Equal(got, tc.want) {
			t.Errorf("members of %s = %v, want %v", tc.patterns, got, tc.want)
		}
	}
}
