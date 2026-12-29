package ownership

import (
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestPagesServeThePublicFolderAtTheirSiteRoot(t *testing.T) {
	for _, tc := range []struct {
		name, rel, page string
		files           []string
		root, public    string
		links           []string
	}{
		{"root page", "web", `<link href="/logo.svg"><script src="/main.js"></script>`, []string{"web/public/logo.svg", "web/main.js"}, "web", "web/public", []string{"main.js", "public/logo.svg"}},
		{"nested page", "web/src", `<base href="/"><link href="favicon.ico">`, []string{"web/public/favicon.ico"}, "web/src", "web/public", []string{"//web:markdown_linked_files"}},
		{"no public folder", "web", `<link href="/logo.svg">`, []string{"web/logo.svg"}, "", "", nil},
		{"nothing served", "web", `<a href="other.html">b</a>`, []string{"web/public/logo.svg", "web/other.html"}, "", "", []string{"other.html"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"web/package.json": "{}", tc.rel + "/BUILD.bazel": "", tc.rel + "/index.html": tc.page}
			if tc.rel != "web" {
				files["web/BUILD.bazel"] = `filegroup(name = "markdown_linked_files", srcs = ["public/favicon.ico"])`
			}
			for _, file := range tc.files {
				files[file] = ""
			}
			args := fixture.Args(t, tc.rel, files, []string{"BUILD.bazel", "index.html"})
			r := common.ExistingRule(resolved(t, args, ""), htmlKind, htmlName)
			if r == nil {
				t.Fatal("no html_library was generated")
			}
			if root, public := r.AttrString(siteRootAttr), r.AttrString(publicDirAttr); root != tc.root || public != tc.public {
				t.Errorf("site_root %q public_dir %q, want %q and %q", root, public, tc.root, tc.public)
			}
			got := r.AttrStrings("links")
			slices.Sort(got)
			if !slices.Equal(got, tc.links) {
				t.Errorf("links %q, want %q", got, tc.links)
			}
		})
	}
}
