package common

import (
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestWebNames(t *testing.T) {
	library := func(kind, name, attr, src string) string {
		return kind + "(name = \"" + name + "\", " + attr + " = [\"" + src + "\"])\n"
	}
	for _, tc := range []struct {
		name, build string
		want        map[string]string
	}{
		{"alone", "", map[string]string{
			"a.js": "a", "b-c.jsx": "b_c", "d.tsx": "d", "e.d.mts": "e", "f.vue": "f", "g.test.js": "g_test", "h.spec.cts": "h_test", "i_test.mjs": "i_test", "archive.tar.js": "archive_tar",
		}},
		{"component and scripts", "", map[string]string{"+page.svelte": "page", "+page.js": "page_js", "+page.server.ts": "page_server"}},
		{"types beside a script", "", map[string]string{"a.js": "a", "a.d.ts": "a_ts"}},
		{"two scripts", "", map[string]string{"a.mts": "a", "a.js": "a_js"}},
		{"tests", "", map[string]string{"a.test.mts": "a_test", "a.test.js": "a_js_test"}},
		{"one language", "", map[string]string{"a.js": "a", "a.mjs": "a_mjs"}},
		{"one language, one written", library("javascript_library", "a", "srcs", "a.mjs"), map[string]string{"a.js": "a_js", "a.mjs": "a"}},
		{"three of two languages", "", map[string]string{"a.mts": "a", "a.js": "a_js", "a.cjs": "a_cjs"}},
		{"tests of one language", "", map[string]string{"a.test.js": "a_test", "a.test.mjs": "a_mjs_test"}},
		{"types of one language", "", map[string]string{"a.d.ts": "a", "a.d.mts": "a_d_mts"}},
		{"written first", library("javascript_library", "page", "srcs", "+page.js"), map[string]string{"+page.svelte": "page_svelte", "+page.js": "page"}},
		{"written tagged", library("svelte_library", "page_svelte", "srcs", "+page.svelte"), map[string]string{"+page.svelte": "page_svelte", "+page.js": "page"}},
		{"tagged and alone", library("javascript_library", "a_js", "srcs", "a.js"), map[string]string{"a.js": "a_js"}},
		{"plain and tagged", library("javascript_library", "a_js", "srcs", "a.js") + library("javascript_library", "a", "srcs", "a.js"), map[string]string{"a.js": "a"}},
		{"written types", library("typescript_library", "a", "declaration_srcs", "a.d.ts"), map[string]string{"a.js": "a_js", "a.d.ts": "a"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			file, err := rule.LoadData("BUILD.bazel", "pkg", []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			args := language.GenerateArgs{Dir: t.TempDir(), Rel: "pkg", Config: &config.Config{}, File: file}
			for src := range tc.want {
				args.RegularFiles = append(args.RegularFiles, src)
			}
			names := NewWebNames(args)
			for src, want := range tc.want {
				if got, nameErr := names.Of(src); nameErr != nil || got != want {
					t.Errorf("Of(%q) = %q, %v; want %q", src, got, nameErr, want)
				}
				if !NamedByDx(args, src, want) || NamedByDx(args, src, want+"_mine") {
					t.Errorf("NamedByDx(%q) does not tell %q from another name", src, want)
				}
			}
		})
	}
	twins := language.GenerateArgs{Dir: t.TempDir(), Config: &config.Config{}, RegularFiles: []string{"a.js", "a.ts"}}
	if got, err := NewWebNames(twins).Of("a.ts"); err != nil || got != "a" {
		t.Errorf("Of(a.ts) beside a.js = %q, %v; want a", got, err)
	}
	if !NamedByDx(twins, "a.js", "a") || NamedByDx(twins, "a.js", "a_js") {
		t.Error("a compiled script must give up only the plain name")
	}
	if gone := (language.GenerateArgs{Dir: t.TempDir(), Config: &config.Config{}, RegularFiles: []string{"sum.ts"}}); !NamedByDx(gone, "sum.mjs", "sum") || !NamedByDx(gone, "sum.mjs", "sum_js") || NamedByDx(gone, "sum.mjs", "mine") {
		t.Error("a deleted script must own every name dx could have given it, and no other")
	}
	if _, err := NewWebNames(language.GenerateArgs{}).Of("---.js"); err == nil {
		t.Error("Of(---.js) succeeded, want an error")
	}
}

func TestCompiledFrom(t *testing.T) {
	dir := t.TempDir()
	writeFiles(t, dir, map[string]string{"qt.ts": "<?xml version=\"1.0\"?>\n"})
	args := language.GenerateArgs{Dir: dir, Config: &config.Config{}, RegularFiles: []string{"a.ts", "b.tsx", "c.mts", "d.d.ts", "e.ts", "e.tsx", "qt.ts"}}
	want := map[string]string{"a.js": "a.ts", "a.mjs": "", "a.ts": "", "b.js": "b.tsx", "b.jsx": "", "c.mjs": "c.mts", "c.js": "", "d.js": "", "e.ts": "", "e.tsx": "e.ts", "qt.js": "", "a.vue": ""}
	for src, from := range want {
		if got := CompiledFrom(args, src); got != from {
			t.Errorf("CompiledFrom(%q) = %q, want %q", src, got, from)
		}
	}
	args.Config.Langs = []string{"javascript"}
	if got := CompiledFrom(args, "a.js"); got != "" {
		t.Errorf("CompiledFrom without typescript = %q, want none", got)
	}
}

func TestScriptTestMoveTakesItsSnapshot(t *testing.T) {
	root := t.TempDir()
	dotFile(t, root, "web/__snapshots__/a.spec.ts.snap", "")
	c := &config.Config{RepoRoot: root}
	for file, want := range map[string]string{
		"web/a.spec.ts": "git mv web/a.spec.ts web/a.test.ts && git mv web/__snapshots__/a.spec.ts.snap web/__snapshots__/a.test.ts.snap",
		"web/b_test.ts": "git mv web/b_test.ts web/b.test.ts",
	} {
		if got := scriptTestMove(c, file); got != want {
			t.Errorf("scriptTestMove(%q) = %q, want %q", file, got, want)
		}
	}
}
