package common

import (
	"maps"
	"os"
	"path/filepath"
	"slices"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/rule"
)

func TestImportedDataLeavesOutIgnoredScripts(t *testing.T) {
	root := t.TempDir()
	for name, content := range map[string]string{
		".gitignore":   "git/\nlone.js\n",
		".bazelignore": "bazel\n",
		"kept/a.js":    `require("./kept.json")`,
		"out/a.js":     `require("./out.json")`,
		"git/a.js":     `require("./git.json")`,
		"bazel/a.js":   `require("./bazel.json")`,
		"lone.js":      `require("./lone.json")`,
	} {
		file := filepath.Join(root, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(file), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(file, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	c := &config.Config{RepoRoot: root, Exts: map[string]any{}}
	build, err := rule.LoadData("BUILD.bazel", "", []byte("# gazelle:exclude out\n"))
	if err != nil {
		t.Fatal(err)
	}
	ConfigureExcludes(c, "", build)

	imported, err := importedData(c, "test", func(_ PackageRef, format string, args ...any) { t.Errorf(format, args...) })
	if err != nil {
		t.Fatal(err)
	}
	if got, want := slices.Collect(maps.Keys(imported)), []string{"kept/kept.json"}; !slices.Equal(got, want) {
		t.Errorf("imported %v, want %v", got, want)
	}
}
