package common

import (
	"context"
	"os"
	"path/filepath"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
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
		top  string
		note string
	}{
		{"generated", `[":x", "//c/d"]`, `[":x", "//c/d"]`, "", ""},
		{"bare and full", `["x", "//c/d:d"]`, `["x", "//c/d:d"]`, "", ""},
		{"main repository", `["@//pkg:x", "@@//c/d"]`, `["@//pkg:x", "@@//c/d"]`, "", ""},
		{"module name", `["@workspace//pkg:x", "@workspace//c/d:d"]`, `["@workspace//pkg:x", "@workspace//c/d:d"]`, "", ""},
		{"comments", "[\n    \"x\",  # keep\n    # Needed at run time.\n    \"//c/d:d\",\n]", "[\n    \"x\",  # keep\n    # Needed at run time.\n    \"//c/d:d\",\n]", "", ""},
		{"kept over unkept", "[\n    \"//c/d\",\n    \"//c/d:d\",  # keep\n    \"x\",\n]", "[\n    \"//c/d:d\",  # keep\n    \"x\",\n]", "", ""},
		{"written twice", `["x", ":x", "//c/d:d", "//c/d"]`, `["x", "//c/d:d"]`, "", ""},
		{"other targets", `["//x", "@c//d", "//c/d:x"]`, `["//c/d", ":x"]`, "", ""},
		{"select", `["x"] + select({"//:fast": ["//c/d:d"], "//conditions:default": []})`, `["x"] + select({"//:fast": ["//c/d:d"], "//conditions:default": []})`, "", ""},
		{"missing", `[]`, `["//c/d", ":x"]`, "", ""},
		{"constant", `COMMON`, `COMMON + ["//c/d", ":x"]`, `COMMON = ["//e"]`, ""},
		{"constant with a dep", `COMMON`, `COMMON + [":x"]`, `COMMON = ["//e", "//c/d:d"]`, ""},
		{"constant with every dep", `COMMON`, `COMMON`, `COMMON = ["@//pkg:x"] + ["//c/d"]`, ""},
		{"constant and list", `COMMON + ["//e"]`, `COMMON + ["//c/d", "//e", ":x"]`, `COMMON = []`, ""},
		{
			"constant and select", `COMMON + select({"//:fast": ["x"], "//conditions:default": []})`,
			`COMMON + select({"//:fast": ["x"], "//conditions:default": []}) + ["//c/d"]`, `COMMON = ["//e"]`, "",
		},
		{"constant in parentheses", `(COMMON + ["x"])`, `(COMMON + ["//c/d", "x"])`, `COMMON = ["//e"]`, ""},
		{"constant label", `[X, "//e"]`, `[X, "//c/d", "//e"]`, `X = ":x"`, ""},
		{"constant of constants", `ALL`, `ALL + [":x"]`, "BASE = [\"//c/d\"]\nALL = BASE + [\"//e\"]", ""},
		{"constant naming itself", `ALL`, `ALL`, `ALL = ALL + ["//e"]`, "ALL in deps, so nothing was added; make sure deps lists //c/d, :x"},
		{"constant assigned twice", `COMMON`, `COMMON`, "COMMON = []\nCOMMON += [\"//c/d\"]", "COMMON in deps, so nothing was added; make sure deps lists //c/d, :x"},
		{"loaded constant", `COMMON + ["x"]`, `COMMON + ["x"]`, `load("//:x.bzl", "COMMON")`, "COMMON in deps, so nothing was added; make sure deps lists //c/d"},
		{"loaded constant with every dep listed", `COMMON + ["x", "//c/d"]`, `COMMON + ["x", "//c/d"]`, `load("//:x.bzl", "COMMON")`, ""},
		{"call", `macro("x")`, `macro("x")`, `load("//:x.bzl", "macro")`, "macro(\"x\") in deps, so nothing was added; make sure deps lists //c/d, :x"},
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
				markComputed(language.GenerateArgs{Config: cfg, Rel: "pkg", File: file}, l.Kinds(), []*rule.Rule{r})
				l.Resolve(cfg, index, nil, r, WrapImportSet([]string{"dot.Local", "dot.Other"}), label.New("workspace", "pkg", "app"))
				if l.Failed() {
					t.Fatalf("reported %v", l.errors)
				}
				merger.MergeFile(file, nil, []*rule.Rule{r}, merger.PostResolve, l.Kinds(), nil)
				return string(file.Format())
			}
			app := func(deps string) string {
				return tc.top + "\n\n" + dotKind + "(\n    name = \"app\",\n    deps = " + deps + ",\n)\n"
			}
			parsed, err := bzl.ParseBuild("BUILD.bazel", []byte(app(tc.want)))
			if err != nil {
				t.Fatal(err)
			}
			want := string(bzl.Format(parsed))
			var got string
			stderr := captureStderr(t, func() { got = run(app(tc.deps)) })
			if tc.note != "" {
				tc.note = "@workspace//pkg:app: cannot read " + tc.note + "\n"
			}
			if stderr != tc.note {
				t.Errorf("printed %q, want %q", stderr, tc.note)
			}
			if got != want {
				t.Errorf("merged to\n%s\nwant\n%s", got, want)
			}
			if again := run(got); again != got {
				t.Errorf("second merge changed\n%s\nto\n%s", got, again)
			}
		})
	}
}

func captureStderr(t *testing.T, run func()) string {
	t.Helper()
	file, err := os.Create(filepath.Join(t.TempDir(), "stderr"))
	if err != nil {
		t.Fatal(err)
	}
	defer func() {
		if closeErr := file.Close(); closeErr != nil {
			t.Error(closeErr)
		}
	}()
	original := os.Stderr
	os.Stderr = file
	defer func() { os.Stderr = original }()
	run()
	content, err := os.ReadFile(file.Name())
	if err != nil {
		t.Fatal(err)
	}
	return string(content)
}
