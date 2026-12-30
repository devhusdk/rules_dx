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

func TestImportedFilesLooksInThePublicFolderForRootImports(t *testing.T) {
	root := t.TempDir()
	for name, content := range map[string]string{
		"site/package.json":     `{}`,
		"site/public/logo.svg":  "<svg/>",
		"site/public/both.svg":  "<svg/>",
		"site/both.svg":         "<svg/>",
		"site/local.svg":        "<svg/>",
		"shared.svg":            "<svg/>",
		"site/src/App.js":       "import a from '/logo.svg'\nimport b from '/both.svg'\nimport c from '/local.svg'\nimport d from '/shared.svg'\n",
		"loose/public/logo.svg": "<svg/>",
		"loose/App.js":          "import a from '/logo.svg'\n",
		"site/public/icons.svg": "<svg/>",
		"site/src/label.js":     "import a from '//logo.svg'\nimport b from '//:shared.svg'\n",
		"site/src/Icon.vue":     `<template><svg><use href="/icons.svg#docs"></use></svg></template>`,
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

	for script, want := range map[string][]string{
		"site/src/App.js":   {"site/public/both.svg", "site/local.svg", "site/public/logo.svg", "shared.svg"},
		"loose/App.js":      nil,
		"site/src/label.js": nil,
		"site/src/Icon.vue": {"site/public/icons.svg"},
	} {
		got, err := ImportedFiles(c, nil, script)
		if err != nil {
			t.Fatal(err)
		}
		if !slices.Equal(got, want) {
			t.Errorf("%s imports %v, want %v", script, got, want)
		}
	}
}
