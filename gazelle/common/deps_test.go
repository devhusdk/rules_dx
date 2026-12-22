package common

import (
	"context"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	bzl "github.com/bazelbuild/buildtools/build"
)

func TestResolvedDepsMatchWrittenLabels(t *testing.T) {
	const directives = "# gazelle:resolve dot dot.Local //pkg:x\n# gazelle:resolve dot dot.Other //c/d\n"
	for _, tc := range []struct {
		name string
		deps string
		want string
	}{
		{"generated", `[":x", "//c/d"]`, `[":x", "//c/d"]`},
		{"bare and full", `["x", "//c/d:d"]`, `["x", "//c/d:d"]`},
		{"main repository", `["@//pkg:x", "@@//c/d"]`, `["@//pkg:x", "@@//c/d"]`},
		{"module name", `["@workspace//pkg:x", "@workspace//c/d:d"]`, `["@workspace//pkg:x", "@workspace//c/d:d"]`},
		{"comments", "[\n    \"x\",  # keep\n    # Needed at run time.\n    \"//c/d:d\",\n]", "[\n    \"x\",  # keep\n    # Needed at run time.\n    \"//c/d:d\",\n]"},
		{"kept over unkept", "[\n    \"//c/d\",\n    \"//c/d:d\",  # keep\n    \"x\",\n]", "[\n    \"//c/d:d\",  # keep\n    \"x\",\n]"},
		{"written twice", `["x", ":x", "//c/d:d", "//c/d"]`, `["x", "//c/d:d"]`},
		{"other targets", `["//x", "@c//d", "//c/d:x"]`, `["//c/d", ":x"]`},
		{"select", `["x"] + select({"//:fast": ["//c/d:d"], "//conditions:default": []})`, `["x"] + select({"//:fast": ["//c/d:d"], "//conditions:default": []})`},
		{"missing", `[]`, `["//c/d", ":x"]`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cfg := resolveConfig(t, t.TempDir(), directives)
			cfg.RepoName = "workspace"
			l := newDotLang()
			l.Before(context.Background())
			index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return nil })
			run := func(build string) string {
				file, err := rule.LoadData("pkg/BUILD.bazel", "pkg", []byte(build))
				if err != nil {
					t.Fatal(err)
				}
				r := rule.NewRule(dotKind, "app")
				l.Resolve(cfg, index, nil, r, WrapImportSet([]string{"dot.Local", "dot.Other"}), label.New("workspace", "pkg", "app"))
				if l.Failed() {
					t.Fatalf("reported %v", l.errors)
				}
				merger.MergeFile(file, nil, []*rule.Rule{r}, merger.PostResolve, l.Kinds(), nil)
				return string(file.Format())
			}
			app := func(deps string) string { return dotKind + "(\n    name = \"app\",\n    deps = " + deps + ",\n)\n" }
			parsed, err := bzl.ParseBuild("BUILD.bazel", []byte(app(tc.want)))
			if err != nil {
				t.Fatal(err)
			}
			want := string(bzl.Format(parsed))
			got := run(app(tc.deps))
			if got != want {
				t.Errorf("merged to\n%s\nwant\n%s", got, want)
			}
			if again := run(got); again != got {
				t.Errorf("second merge changed\n%s\nto\n%s", got, again)
			}
		})
	}
}
