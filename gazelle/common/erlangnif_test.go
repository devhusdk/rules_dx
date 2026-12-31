package common

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func TestIsErlangNifDir(t *testing.T) {
	root := t.TempDir()
	write := func(rel string) {
		p := filepath.Join(root, rel)
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, nil, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	write("rebar/rebar.config")
	write("rebar/c_src/a.c")
	write("rebar/c_src/vendor/b.c")
	write("appsrc/src/demo.app.src")
	write("appsrc/c_src/a.c")
	write("plain/c_src/a.c")
	write("mk/c_src/a.c")
	write("make/c_src/a.c")
	write("mix/c_src/a.c")
	write("mix/mix.exs")
	for dir, makefile := range map[string]string{
		"mk":   "PROJECT = demo\ninclude ../erlang.mk\n",
		"make": "all:\n",
		"mix":  "include erlang.mk\n",
	} {
		if err := os.WriteFile(filepath.Join(root, dir, "Makefile"), []byte(makefile), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	write("c_src/a.c")
	cases := map[string]bool{
		"rebar/c_src":        true,
		"rebar/c_src/vendor": true,
		"appsrc/c_src":       true,
		"rebar":              false,
		"plain/c_src":        false,
		"mk/c_src":           true,
		"make/c_src":         false,
		"mix/c_src":          false,
		"c_src":              false,
		"":                   false,
	}
	uncached := &config.Config{RepoRoot: root}
	cached := &config.Config{RepoRoot: root, Exts: map[string]any{}}
	CacheDirs(cached)
	for rel, want := range cases {
		for name, c := range map[string]*config.Config{"uncached": uncached, "cached": cached} {
			if got := IsErlangNifDir(c, rel); got != want {
				t.Errorf("%s: IsErlangNifDir(%q) = %v, want %v", name, rel, got, want)
			}
		}
	}
}

func TestErlangAppWithGlobCharsInRoot(t *testing.T) {
	root := t.TempDir()
	for _, name := range []string{"app[1]", "a[!b]{c,d}"} {
		dir := filepath.Join(root, name)
		for _, rel := range []string{"demo/src/demo.app.src", "demo/c_src/a.c"} {
			p := filepath.Join(dir, rel)
			if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(p, nil, 0o644); err != nil {
				t.Fatal(err)
			}
		}
		c := &config.Config{RepoRoot: dir}
		if !IsErlangNifDir(c, "demo/c_src") {
			t.Errorf("%s: IsErlangNifDir(demo/c_src) = false, want true", name)
		}
		want := "demo/src/demo.app.src"
		if got := AppSrcFile(c, "demo"); got != want {
			t.Errorf("%s: AppSrcFile = %q, want %q", name, got, want)
		}
	}
}
