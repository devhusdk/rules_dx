//go:build !windows

package common

import (
	"os"
	"path/filepath"
	"slices"
	"strings"
	"syscall"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestNamedReportsAStarlarkFileThatCannotBeRead(t *testing.T) {
	for _, tc := range []struct {
		name  string
		place func(name string) error
		named bool
		cause string
	}{
		{"names it", func(name string) error { return os.WriteFile(name, []byte(`"tool"`), 0o600) }, true, ""},
		{"does not name it", func(name string) error { return os.WriteFile(name, nil, 0o600) }, false, ""},
		{"dangling link", func(name string) error { return os.Symlink("missing", name) }, false, ""},
		{"pipe", func(name string) error { return syscall.Mkfifo(name, 0o600) }, true, "not a regular file"},
		{"link to itself", func(name string) error { return os.Symlink("defs.bzl", name) }, true, "too many levels of symbolic links"},
		{"no permission", func(name string) error { return os.WriteFile(name, []byte(`"tool"`), 0) }, true, "permission denied"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if tc.cause == "permission denied" && os.Geteuid() == 0 {
				t.Skip("root reads every file")
			}
			cfg, root := externalConfig(t)
			CacheDirs(cfg)
			if err := tc.place(filepath.Join(root, "defs.bzl")); err != nil {
				t.Fatal(err)
			}
			Errors.Reset()
			if got := Named(language.GenerateArgs{Config: cfg, Rel: "pkg"}, "tool"); got != tc.named {
				t.Errorf("Named = %v, want %v", got, tc.named)
			}
			got := Messages(Errors.Take())
			want := []string{}
			if tc.cause != "" {
				want = []string{"gazelle: pkg: read defs.bzl: "}
			}
			if !slices.EqualFunc(got, want, func(got, prefix string) bool {
				return len(got) > len(prefix) && got[:len(prefix)] == prefix && strings.HasSuffix(got, tc.cause)
			}) {
				t.Errorf("errors = %q, want %q ending %q", got, want, tc.cause)
			}
		})
	}
}
