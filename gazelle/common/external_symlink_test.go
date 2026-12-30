//go:build !windows

package common

import (
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"syscall"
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
		{"dangling link", func(name string) error { return os.Symlink("missing", name) }, "no such file or directory"},
		{"folder", func(name string) error { return os.Mkdir(name, 0o755) }, "is a directory"},
		{"pipe", func(name string) error { return syscall.Mkfifo(name, 0o600) }, "not a regular file"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if tc.cause == "permission denied" && os.Geteuid() == 0 {
				t.Skip("root reads every file")
			}
			parent, root := externalConfig(t)
			CacheDirs(parent)
			dotFile(t, root, "go.mod", testGoMod)
			if errs := ConfigureExternal(parent, "", nil); errs != nil {
				t.Fatal(errs)
			}
			cfg := parent.Clone()
			if err := os.Mkdir(filepath.Join(root, "mod"), 0o755); err != nil {
				t.Fatal(err)
			}
			if err := tc.place(filepath.Join(root, "mod", "go.mod")); err != nil {
				t.Fatal(err)
			}
			want := "cannot read the manifest: " + tc.cause + "; make this file readable or correct it, then run Gazelle again (mod/go.mod)"
			if errs := ConfigureExternal(cfg, "mod", nil); !reflect.DeepEqual(errs, []GenerationError{{Package: InPackage("mod"), Message: want}}) {
				t.Errorf("errors = %+v, want %q", errs, want)
			}
			if labels, hint := ExternalLabels(cfg, "go", cmp); len(labels) != 0 || hint != want {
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

func TestNpmFilesThatCannotBeReadAreReported(t *testing.T) {
	for _, broken := range []string{"web/ui/package.json", "web/ui/pnpm-lock.yaml", "web/pnpm-lock.yaml", "pnpm-lock.yaml"} {
		for name, place := range map[string]func(name string) error{
			"link to itself": func(name string) error { return os.Symlink(filepath.Base(name), name) },
			"dangling link":  func(name string) error { return os.Symlink("missing", name) },
			"folder":         func(name string) error { return os.Mkdir(name, 0o755) },
		} {
			for _, cached := range []bool{false, true} {
				cfg, root := externalConfig(t)
				if cached {
					CacheDirs(cfg)
				}
				if err := os.MkdirAll(filepath.Join(root, "web", "ui"), 0o755); err != nil {
					t.Fatal(err)
				}
				if broken != "web/ui/package.json" {
					dotFile(t, root, "web/ui/package.json", "{}")
				}
				if err := place(filepath.Join(root, filepath.FromSlash(broken))); err != nil {
					t.Fatal(err)
				}
				below, err := npmBelow(cfg, "web/ui")
				if failed := (*ManifestError)(nil); below || !errors.As(err, &failed) || failed.Path != broken {
					t.Errorf("%s in place of %s (cached %v): below = %v, error = %v", name, broken, cached, below, err)
				}
			}
		}
	}
}
