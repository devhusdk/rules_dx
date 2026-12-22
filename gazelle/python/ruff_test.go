package python

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

func TestRuffHintDroppedWhenInitOwnsConfig(t *testing.T) {
	existing := rule.NewRule(libraryKind, "lib")
	existing.SetAttr("aspect_hints", []string{"//:user_hint", "//:ruff_config"})
	got := withRuffHint(config.New(), existing, &ruffState{rel: "", initOwned: true}, "pkg")
	if strings.Join(got, ",") != "//:user_hint" {
		t.Errorf("hints = %v, want only the user hint", got)
	}
	existing.SetAttr("aspect_hints", []string{":ruff_config"})
	if got := withRuffHint(config.New(), existing, &ruffState{rel: "", initOwned: true}, ""); len(got) != 0 {
		t.Errorf("root hints = %v, want none", got)
	}
}

func TestRuffHintKeptForNestedOverrideWhenInitOwned(t *testing.T) {
	root := t.TempDir()
	writeFile(t, filepath.Join(root, "ruff.toml"), "line-length = 100\n")
	writeFile(t, filepath.Join(root, "pkg", "ruff.toml"), "line-length = 80\n")
	writeFile(t, filepath.Join(root, ".dx", "bazelrc"), "common --repo_env=DX_FAMILIES=python\n")
	cfg := config.New()
	cfg.RepoRoot = root
	configureRuff(cfg, "", nil, nil)
	nested := cfg.Clone()
	configureRuff(nested, "pkg", nil, nil)
	if ruffAt(nested).initOwned {
		t.Fatal("nested override marked init-owned")
	}
	got := withRuffHint(nested, nil, ruffAt(nested), "pkg")
	if strings.Join(got, ",") != ":ruff_config" {
		t.Errorf("override hints = %v, want [:ruff_config]", got)
	}
}

func TestConfigureRuffInitOwned(t *testing.T) {
	for _, tc := range []struct {
		file, text, rc string
		want           bool
	}{
		{"ruff.toml", "line-length = 100\n", "common --repo_env=DX_FAMILIES=python\n", true},
		{"ruff.toml", "line-length = 100\n", "build --verbose_failures\n", false},
		{uvManifestFile, "[tool.ruff]\n", "common --repo_env=DX_FAMILIES=python\n", false},
	} {
		root := t.TempDir()
		writeFile(t, filepath.Join(root, tc.file), tc.text)
		writeFile(t, filepath.Join(root, ".dx", "bazelrc"), tc.rc)
		cfg := config.New()
		cfg.RepoRoot = root
		configureRuff(cfg, "", nil, nil)
		if got := ruffAt(cfg).initOwned; got != tc.want {
			t.Errorf("%s with %q: initOwned = %v, want %v", tc.file, tc.rc, got, tc.want)
		}
		if got := withRuffHint(cfg, nil, ruffAt(cfg), "pkg"); (len(got) == 0) != tc.want {
			t.Errorf("%s with %q: hints = %v", tc.file, tc.rc, got)
		}
	}
}

func writeFile(t *testing.T, path, content string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
}
