package common

import (
	"errors"
	"os"
	"path/filepath"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func TestBindsRootConfigs(t *testing.T) {
	cfg := config.New()
	cfg.RepoRoot = t.TempDir()
	if got, err := BindsRootConfigs(cfg); got || err != nil {
		t.Errorf("a workspace without .dx/bazelrc: BindsRootConfigs = %v, %v", got, err)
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
		if got, err := BindsRootConfigs(cfg); got != want || err != nil {
			t.Errorf("%q: BindsRootConfigs = %v, %v, want %v", text, got, err, want)
		}
	}
	if err := errors.Join(os.Remove(rc), os.Mkdir(rc, 0o755)); err != nil {
		t.Fatal(err)
	}
	if _, err := BindsRootConfigs(cfg); err == nil {
		t.Error("an unreadable .dx/bazelrc is read as absent")
	}
}
