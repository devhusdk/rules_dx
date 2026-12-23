//go:build !windows

package common

import (
	"os"
	"path/filepath"
	"slices"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

func TestGlobStopsOnlyForAFolderItReaches(t *testing.T) {
	lock := func(name string) error { return os.Chmod(name, 0) }
	unreadable := []string{"glob: pkg: read src/**/*.go: open src/shut: permission denied"}
	if os.Geteuid() == 0 {
		unreadable = nil
	}
	for _, tc := range []struct {
		name, glob string
		odd        func(name string) error
		file       string
		want       []string
		errors     []string
	}{
		{"nested folders", `glob(["src/**/*.go"])`, nil, "", []string{"src/b.go", "src/deep/c.go"}, nil},
		{"own folder", `glob(["*.go"])`, nil, "", []string{"a.go"}, nil},
		{"braces", `glob(["{lib,src}/*.go"])`, nil, "", []string{"src/b.go"}, nil},
		{"excluded folder", `glob(["**"], exclude = ["src/**"])`, nil, "", []string{"a.go"}, nil},
		{"excluded files", `glob(["**/*.go"], exclude = ["src/*"])`, nil, "", []string{"a.go", "src/deep/c.go"}, nil},
		{"link to a directory", `glob(["*.go"])`, func(name string) error { return os.Symlink("src", name) }, "odd.go", []string{"a.go"}, nil},
		{"link to itself", `glob(["*.go"])`, func(name string) error { return os.Symlink("odd.go", name) }, "odd.go", []string{"a.go"}, nil},
		{"unreadable file", `glob(["*.go"])`, lock, "a.go", []string{"a.go"}, nil},
		{"unreadable folder", `glob(["src/**/*.go"])`, lock, "src/shut", []string{"src/b.go", "src/deep/c.go"}, unreadable},
		{"unreadable folder below the pattern", `glob(["src/*.go"])`, lock, "src/shut", []string{"src/b.go"}, nil},
		{"unreadable folder beside the pattern", `glob(["src/deep/**"])`, lock, "src/shut", []string{"src/deep/c.go"}, nil},
		{"unreadable excluded folder", `glob(["src/**/*.go"], exclude = ["src/shut/**"])`, lock, "src/shut", []string{"src/b.go", "src/deep/c.go"}, nil},
		{"unreadable folder with excluded contents", `glob(["src/**/*.go"], exclude = ["src/shut/**/*"])`, lock, "src/shut", []string{"src/b.go", "src/deep/c.go"}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			dir := t.TempDir()
			for _, name := range []string{"a.go", "src/b.go", "src/deep/c.go"} {
				file := filepath.Join(dir, name)
				if err := os.MkdirAll(filepath.Dir(file), 0o755); err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(file, nil, 0o644); err != nil {
					t.Fatal(err)
				}
			}
			if err := os.Mkdir(filepath.Join(dir, "src", "shut"), 0o755); err != nil {
				t.Fatal(err)
			}
			if tc.odd != nil {
				if err := tc.odd(filepath.Join(dir, tc.file)); err != nil {
					t.Fatal(err)
				}
			}
			file, err := rule.LoadData(filepath.Join(dir, "BUILD.bazel"), "pkg", []byte("go_library(name = \"x\", srcs = "+tc.glob+")\n"))
			if err != nil {
				t.Fatal(err)
			}
			Errors.Reset()
			for range 2 {
				if got := LocalSources(file, file.Rules[0], "srcs"); !slices.Equal(got, tc.want) {
					t.Errorf("sources = %v, want %v", got, tc.want)
				}
			}
			if got := Messages(Errors.Take()); !slices.Equal(got, tc.errors) {
				t.Errorf("errors = %v, want %v", got, tc.errors)
			}
		})
	}
}
