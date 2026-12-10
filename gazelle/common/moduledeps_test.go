package common

import (
	"os"
	"path/filepath"
	"testing"
)

func TestModuleDepsIncludes(t *testing.T) {
	root := t.TempDir()
	if err := os.MkdirAll(filepath.Join(root, "tools"), 0o755); err != nil {
		t.Fatal(err)
	}
	files := map[string]string{
		"MODULE.bazel":            "bazel_dep(name = \"root_dep\")\ninclude(\"//tools:deps.MODULE.bazel\")\n",
		"tools/deps.MODULE.bazel": "bazel_dep(name = \"included_dep\")\n",
	}
	for name, data := range files {
		if err := os.WriteFile(filepath.Join(root, filepath.FromSlash(name)), []byte(data), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	deps := ModuleDeps(root)
	for _, name := range []string{"root_dep", "included_dep"} {
		if !deps[name] {
			t.Errorf("ModuleDeps missing %q: %v", name, deps)
		}
	}
}

func TestModuleReposIncludes(t *testing.T) {
	root := t.TempDir()
	if err := os.MkdirAll(filepath.Join(root, "tools"), 0o755); err != nil {
		t.Fatal(err)
	}
	files := map[string]string{
		"MODULE.bazel":             "ext = use_extension(\"@m//:e.bzl\", \"e\")\nuse_repo(ext, \"root_repo\", alias = \"real\")\ninclude(\"//tools:repos.MODULE.bazel\")\n",
		"tools/repos.MODULE.bazel": "use_repo(ext, \"included_repo\")\n",
	}
	for name, data := range files {
		if err := os.WriteFile(filepath.Join(root, filepath.FromSlash(name)), []byte(data), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	repos := ModuleRepos(root)
	for _, name := range []string{"root_repo", "alias", "included_repo"} {
		if !repos[name] {
			t.Errorf("ModuleRepos missing %q: %v", name, repos)
		}
	}
	if repos["real"] || repos["ext"] {
		t.Errorf("ModuleRepos has a non-repo name: %v", repos)
	}
}
