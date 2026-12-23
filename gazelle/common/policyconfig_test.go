package common

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func TestBindsRootConfigs(t *testing.T) {
	cfg := config.New()
	cfg.RepoRoot = t.TempDir()
	if BindsRootConfigs(cfg) {
		t.Error("a workspace without .dx/bazelrc binds its root configs")
	}
	rc := filepath.Join(cfg.RepoRoot, ".dx", "bazelrc")
	if err := os.MkdirAll(filepath.Dir(rc), 0o755); err != nil {
		t.Fatal(err)
	}
	for text, want := range map[string]bool{
		"build --verbose_failures\n":                                           false,
		"# common --repo_env=DX_FAMILIES=go\n":                                 false,
		"build --verbose_failures\ncommon --repo_env=DX_FAMILIES=go,python\n":  true,
		"build --verbose_failures\r\ncommon --repo_env=DX_FAMILIES=python\r\n": true,
	} {
		if err := os.WriteFile(rc, []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
		if got := BindsRootConfigs(cfg); got != want {
			t.Errorf("%q: BindsRootConfigs = %v, want %v", text, got, want)
		}
	}
}
