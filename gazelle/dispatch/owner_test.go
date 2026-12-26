package dispatch

import (
	"testing"

	"github.com/bazelbuild/bazel-gazelle/rule"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestFilesInRulesOfOthersStayUnchecked(t *testing.T) {
	type files = map[string]string
	unchecked := func(path, reason, rule string) []common.UncheckedFile {
		return []common.UncheckedFile{{Path: "pkg/demo/" + path, Reason: reason, Rule: rule}}
	}
	third := unchecked("a.go", "third_party", `go_library "theirs"`)
	for _, tc := range []struct {
		name, lang, build string
		steps             []fixture.Step
	}{
		{
			name: "a library of another project", lang: "go",
			build: "load(\"@rules_go//go:def.bzl\", \"go_library\")\n\ngo_library(\n    name = \"theirs\",\n    srcs = [\"a.go\"],\n    importpath = \"example.com/demo\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"a.go": "package demo\n"}, Want: files{"theirs.srcs": `["a.go"]`, "demo": ""}, Unchecked: third},
				{Want: files{"theirs.srcs": `["a.go"]`, "demo": ""}, Unchecked: third},
			},
		},
		{
			name: "a crate of another project", lang: "rust",
			build: "load(\"@rules_rust//rust:defs.bzl\", \"rust_library\")\n\nrust_library(\n    name = \"demo\",\n    srcs = [\"src/lib.rs\"],\n)\n",
			steps: []fixture.Step{
				{
					Write:     files{"src/lib.rs": "pub fn a() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn b() {}\n}\n"},
					Want:      files{"demo": "rust_library", "demo.edition": "", "demo_test": ""},
					Unchecked: unchecked("src/lib.rs", "third_party", `rust_library "demo"`),
				},
				{
					Write:     files{"src/main.rs": "fn main() {\n    demo::a();\n}\n"},
					Want:      files{"demo.edition": "", "demo_bin": "rust_binary"},
					Unchecked: unchecked("src/lib.rs", "third_party", `rust_library "demo"`),
				},
			},
		},
		{
			name: "a macro of the repository", lang: "python",
			build: "load(\":defs.bzl\", \"app\")\n\napp(\n    name = \"demo\",\n    files = [\"a.py\"],\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"a.py": "A = 1\n", "defs.bzl": "load(\"@rules_dx//python:defs.bzl\", \"python_library\")\n\ndef app(name, files):\n    python_library(name = name, srcs = files)\n"},
					Want:  files{"demo": "app", "a": ""},
				},
				{Remove: []string{"defs.bzl"}, Want: files{"demo": "app", "a": ""}, Unchecked: unchecked("a.py", "unreadable", `app "demo"`)},
			},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()[tc.lang], tc.build, tc.steps...)
		})
	}
}

func TestAFileAnotherLanguagePlacesIsChecked(t *testing.T) {
	args := fixture.Args(t, "pkg", map[string]string{"pkg/a.go": "package a\n"}, []string{"a.go"})
	file, err := rule.LoadData("BUILD.bazel", "pkg", []byte("load(\"@rules_go//go:def.bzl\", \"go_library\")\n\ngo_library(\n    name = \"x\",\n    srcs = [\"a.go\"],\n)\n"))
	if err != nil {
		t.Fatal(err)
	}
	args.File = file
	kinds := composedByName()["go"]().Kinds()
	placed := rule.NewRule("go_test", "y")
	placed.SetAttr("srcs", []string{"a.go"})
	for _, tc := range []struct {
		gen  []*rule.Rule
		want int
	}{{nil, 1}, {[]*rule.Rule{placed}, 0}} {
		common.TakeUncheckedFiles()
		common.Placeable(args, kinds, args.RegularFiles)
		args.OtherGen = tc.gen
		common.NoticeUncheckedFiles(args)
		if got := common.TakeUncheckedFiles(); len(got) != tc.want {
			t.Errorf("%d generated rules: unchecked = %q, want %d", len(tc.gen), got, tc.want)
		}
	}
}
