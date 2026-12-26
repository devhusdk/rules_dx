//go:build !windows

package common

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestDiscoveredManifestThatCannotBeRead(t *testing.T) {
	const cmp = "github.com/google/go-cmp/cmp"
	for _, tc := range []struct {
		name  string
		place func(name string) error
		cause string
	}{
		{"link to itself", func(name string) error { return os.Symlink("go.mod", name) }, "too many levels of symbolic links"},
		{"no permission", func(name string) error { return os.WriteFile(name, []byte(testGoMod), 0) }, "permission denied"},
		{"dangling link", func(name string) error { return os.Symlink("missing", name) }, ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if tc.cause == "permission denied" && os.Geteuid() == 0 {
				t.Skip("root reads every file")
			}
			cfg, root := externalConfig(t)
			CacheDirs(cfg)
			if err := os.Mkdir(filepath.Join(root, "mod"), 0o755); err != nil {
				t.Fatal(err)
			}
			if err := tc.place(filepath.Join(root, "mod", "go.mod")); err != nil {
				t.Fatal(err)
			}
			if errs := ConfigureExternal(cfg, "mod", nil); errs != nil {
				t.Fatal(errs)
			}
			labels, hint := ExternalLabels(cfg, "go", cmp)
			want := ""
			if tc.cause != "" {
				want = "cannot read the manifest: " + tc.cause + "; make this file readable or correct it, then run Gazelle again (mod/go.mod)"
			}
			if len(labels) != 0 || hint != want {
				t.Errorf("labels = %v, hint = %q, want %q", labels, hint, want)
			}
		})
	}
}

func TestLoadExternalReadsAgainAfterAFailedRead(t *testing.T) {
	if os.Geteuid() == 0 {
		t.Skip("root reads every file")
	}
	file := filepath.Join(t.TempDir(), "go.mod")
	if err := os.WriteFile(file, []byte(testGoMod), 0); err != nil {
		t.Fatal(err)
	}
	parser := externalParsers["go"]
	if _, err := loadExternal(parser, file, "go.mod"); err == nil || strings.Contains(err.Error(), file) {
		t.Fatalf("read of an unreadable file: %v", err)
	}
	if err := os.Chmod(file, 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := loadExternal(parser, file, "go.mod"); err != nil {
		t.Errorf("read after the repair: %v", err)
	}
}
