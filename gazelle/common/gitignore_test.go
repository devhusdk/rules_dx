package common

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/treetest"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func TestGitIgnored(t *testing.T) {
	root := t.TempDir()
	treetest.Write(t, root, map[string]string{
		".gitignore":     "# c\n*.log\n!keep.log\n/top.json\nout/\nsub/deep/*.md\nall/**\n[!a]x.toml\n",
		"sub/.gitignore": "!*.log\nlocal.yaml\r\n",
	})
	c := &config.Config{RepoRoot: root, Exts: map[string]any{}}
	for _, tc := range []struct {
		rel  string
		dir  bool
		want bool
	}{
		{"a.log", false, true},
		{"keep.log", false, false},
		{"top.json", false, true},
		{"sub/top.json", false, false},
		{"out", true, true},
		{"out", false, false},
		{"a/out/keep.log", false, true},
		{"sub/deep/a.md", false, true},
		{"sub/deep/x/a.md", false, false},
		{"all/x/y", false, true},
		{"all", true, false},
		{"bx.toml", false, true},
		{"ax.toml", false, false},
		{"sub/a.log", false, false},
		{"sub/x/local.yaml", false, true},
		{"local.yaml", false, false},
		{"", true, false},
	} {
		if got := GitIgnored(c, tc.rel, tc.dir, "test", func(PackageRef, string, ...any) { t.Error("refused") }); got != tc.want {
			t.Errorf("%q dir %v: got %v, want %v", tc.rel, tc.dir, got, tc.want)
		}
	}
}

func TestGitIgnoredFolder(t *testing.T) {
	root := t.TempDir()
	treetest.Write(t, root, map[string]string{
		".gitignore":        "/named/\n*.log\n",
		"named/a":           "",
		"inside/.gitignore": "*\n",
		"inside/sub/a":      "",
		"kept/.gitignore":   "*\n!.gitignore\n",
		"kept/a":            "",
		"partly/.gitignore": "*\n!a\n",
		"partly/a":          "",
		"partly/b":          "",
		"logs/a.log":        "",
		"lines/.gitignore":  "*.tmp\n",
		"lines/a":           "",
	})
	c := &config.Config{RepoRoot: root, Exts: map[string]any{}}
	for rel, want := range map[string]bool{
		"": false, "named": true, "inside": true, "inside/sub": true, "kept": true, "partly": false, "logs": true, "lines": false, "missing": false,
	} {
		if got := GitIgnoredFolder(c, rel, "test", func(PackageRef, string, ...any) { t.Error("refused") }); got != want {
			t.Errorf("%q: got %v, want %v", rel, got, want)
		}
	}
}
