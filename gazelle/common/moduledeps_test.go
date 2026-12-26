package common

import (
	"os"
	"path/filepath"
	"strings"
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
		"tools/repos.MODULE.bazel": "use_repo(ext, \"included_repo\", **{\"dotted.alias\": \"real\"})\n",
	}
	for name, data := range files {
		if err := os.WriteFile(filepath.Join(root, filepath.FromSlash(name)), []byte(data), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	repos := ModuleRepos(root)
	for _, name := range []string{"root_repo", "alias", "included_repo", "dotted.alias"} {
		if !repos[name] {
			t.Errorf("ModuleRepos missing %q: %v", name, repos)
		}
	}
	if repos["real"] || repos["ext"] {
		t.Errorf("ModuleRepos has a non-repo name: %v", repos)
	}
}

func TestModuleReportsBrokenFiles(t *testing.T) {
	include := "bazel_dep(name = \"root_dep\")\ninclude(\"//tools:deps.MODULE.bazel\")\n"
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  string
	}{
		{"missing", nil, ""},
		{"missing include", map[string]string{"MODULE.bazel": include}, ""},
		{"unreadable", map[string]string{"MODULE.bazel/child": ""}, "(MODULE.bazel)"},
		{"malformed", map[string]string{"MODULE.bazel": "bazel_dep(\n"}, "(MODULE.bazel)"},
		{"unreadable include", map[string]string{"MODULE.bazel": include, "tools/deps.MODULE.bazel/child": ""}, "(tools/deps.MODULE.bazel)"},
		{"malformed include", map[string]string{"MODULE.bazel": include, "tools/deps.MODULE.bazel": "bazel_dep(\n"}, "(tools/deps.MODULE.bazel)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			for name, content := range tc.files {
				dotFile(t, root, name, content)
			}
			Errors.Reset()
			for range 2 {
				ModuleDeps(root)
			}
			got := Messages(Errors.Take())
			if tc.want == "" && len(got) != 0 {
				t.Errorf("errors = %q, want none", got)
			}
			if tc.want != "" && (len(got) != 1 || !strings.Contains(got[0], tc.want)) {
				t.Errorf("errors = %q, want one for %s", got, tc.want)
			}
		})
	}
}
