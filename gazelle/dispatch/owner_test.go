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
			name: "a schema of another project", lang: "protobuf",
			build: "load(\"@protobuf//bazel:proto_library.bzl\", \"proto_library\")\n\nproto_library(\n    name = \"theirs\",\n    srcs = [\"a.proto\"],\n)\n",
			steps: []fixture.Step{
				{
					Write:     files{"a.proto": "syntax = \"proto3\";\n"},
					Want:      files{"theirs": "proto_library", "theirs.srcs": `["a.proto"]`, "demo_proto": ""},
					Unchecked: unchecked("a.proto", "third_party", `proto_library "theirs"`),
				},
				{
					Write:     files{"b.proto": "syntax = \"proto3\";\nimport \"pkg/demo/a.proto\";\n"},
					Want:      files{"theirs.srcs": `["a.proto"]`, "demo_proto.srcs": `["b.proto"]`},
					Unchecked: unchecked("a.proto", "third_party", `proto_library "theirs"`),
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

func TestAFileInAnUncheckedFilegroupGetsNoTarget(t *testing.T) {
	type files = map[string]string
	for _, tc := range []struct {
		lang, file, content, target string
	}{
		{"cc", "a.cc", "int a() { return 1; }\n", "demo"},
		{"flatbuffers", "a.fbs", "table A {}\n", "demo_fbs"},
		{"go", "a.go", "package demo\n", "demo"},
		{"java", "A.java", "package demo;\n\nclass A {}\n", "demo"},
		{"ownership", "a.json", "{}\n", "json_files"},
		{"ownership", "a.pkl", "a = 1\n", "pkl"},
		{"python", "a.py", "A = 1\n", "a"},
		{"rust", "src/lib.rs", "pub fn a() {}\n", "demo"},
	} {
		for _, call := range []string{"filegroup", "native.filegroup"} {
			group := func(tags string) string {
				return call + "(\n    name = \"group\",\n    srcs = [\"" + tc.file + "\"],\n    tags = [" + tags + "],\n)\n"
			}
			t.Run(tc.file+" "+call, func(t *testing.T) {
				fixture.RerunAt(t, composedByName()[tc.lang], packageRel(tc.lang), group(`"no-format", "no-lint", "no-typecheck"`),
					fixture.Step{Write: files{tc.file: tc.content}, Want: files{tc.target: ""}})
			})
			t.Run(tc.file+" "+call+" that keeps a check", func(t *testing.T) {
				written := files{tc.file: tc.content}
				if tc.lang == "go" {
					written["go.mod"] = "module example.test/demo\n"
				}
				fixture.RerunAt(t, composedByName()[tc.lang], packageRel(tc.lang), group(`"no-format", "no-lint"`),
					fixture.Step{Write: written, Want: files{tc.target + ".srcs": `["` + tc.file + `"]`}})
			})
		}
	}
}

func TestThePagesOfAWebBuildGetATarget(t *testing.T) {
	type files = map[string]string
	for _, framework := range []string{"astro", "mdx", "svelte", "vue"} {
		t.Run(framework, func(t *testing.T) {
			kind := framework + "_build"
			fixture.Rerun(t, composedByName()["ownership"], "load(\"@rules_dx//"+framework+":defs.bzl\", \""+kind+"\")\n\n"+kind+"(\n    name = \"site\",\n    srcs = glob([\"src/**\"]) + [\"index.html\"],\n)\n",
				fixture.Step{
					Write: files{"index.html": "<p>hi</p>\n", "src/site.css": "p { color: red; }\n"},
					Want:  files{"site": kind, "html_files.srcs": `["index.html"]`, "css_files.srcs": `["src/site.css"]`},
				})
		})
	}
}

func TestAFileThatMovesToAnUncheckedFilegroupLeavesItsTarget(t *testing.T) {
	type files = map[string]string
	for _, tc := range []struct {
		lang, target, moved string
		write               files
		before, left        string
	}{
		{"java", "demo", "A.java", files{"A.java": "package demo;\n\nclass A {}\n", "B.java": "package demo;\n\nclass B {}\n"}, `["A.java","B.java"]`, `["B.java"]`},
		{"ownership", "pkl", "A.pkl", files{"A.pkl": "a = 1\n"}, `["A.pkl"]`, ""},
		{"ownership", "json_files", "A.json", files{"A.json": "{}\n", "b.json": "{}\n"}, `["A.json","b.json"]`, `["b.json"]`},
	} {
		t.Run(tc.target, func(t *testing.T) {
			after := files{tc.target: ""}
			if tc.left != "" {
				after = files{tc.target + ".srcs": tc.left}
			}
			fixture.RerunAt(t, composedByName()[tc.lang], packageRel(tc.lang), "filegroup(\n    name = \"group\",\n    srcs = [],\n    tags = [\"no-format\", \"no-lint\", \"no-typecheck\"],\n)\n",
				fixture.Step{Write: tc.write, Want: files{tc.target + ".srcs": tc.before}},
				fixture.Step{Replace: "srcs = [],", New: "srcs = [\"" + tc.moved + "\"],", Want: after})
		})
	}
}

func TestAFileOfOursStaysWhenAnotherProjectListsIt(t *testing.T) {
	const ours = "kotlin_library(\n    name = \"demo\",\n    srcs = [\n        \"A.kt\",\n        \"B.kt\",\n    ],\n)\n"
	sources := map[string]string{"A.kt": "package demo\n\nclass A\n", "B.kt": "package demo\n\nclass B\n"}
	for _, tc := range []struct{ name, load, other string }{
		{"a rule dx does not know", "load(\"@rules_pkg//pkg:zip.bzl\", \"pkg_zip\")\n", "pkg_zip(\n    name = \"other\",\n    srcs = [\"A.kt\"],\n)\n"},
		{"a library of another project", "load(\"@rules_kotlin//kotlin:jvm.bzl\", \"kt_jvm_library\")\n", "kt_jvm_library(\n    name = \"other\",\n    srcs = [\"A.kt\"],\n)\n"},
	} {
		for _, build := range []string{ours + "\n" + tc.other, tc.other + "\n" + ours} {
			t.Run(tc.name, func(t *testing.T) {
				want := map[string]string{"demo.srcs": `["A.kt","B.kt"]`, "other.srcs": `["A.kt"]`}
				fixture.RerunAt(t, composedByName()["kotlin"], packageRel("kotlin"), "load(\"@rules_dx//kotlin:defs.bzl\", \"kotlin_library\")\n"+tc.load+"\n"+build,
					fixture.Step{Write: sources, Want: want}, fixture.Step{Want: want})
			})
		}
	}
}

func TestACrateInSeveralLibrariesOfOthersIsRefused(t *testing.T) {
	lang := composedByName()["rust"]()
	args := fixture.Args(t, "pkg/demo", map[string]string{
		"pkg/demo/Cargo.toml":  "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
		"pkg/demo/src/lib.rs":  "pub fn a() {}\n",
		"pkg/demo/src/main.rs": "fn main() {\n    demo::a();\n}\n",
	}, []string{"Cargo.toml"})
	file, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte("load(\"@rules_rust//rust:defs.bzl\", \"rust_library\")\n\nrust_library(\n    name = \"one\",\n    srcs = [\"src/lib.rs\"],\n)\n\nrust_library(\n    name = \"two\",\n    srcs = [\"src/lib.rs\"],\n)\n"))
	if err != nil {
		t.Fatal(err)
	}
	args.File = file
	args.Subdirs = []string{"src"}
	lang.GenerateRules(args)
	fixture.WantRefusal(t, fixture.Refusal(t, lang), "src/lib.rs is in rust_library targets one, two, and none is named demo_lib; keep it in one, or give one that name")
}

func TestAnImportOfACrateInSeveralLibrariesOfOthersIsRefused(t *testing.T) {
	library := func(name string) string {
		return "\nrust_library(\n    name = \"" + name + "\",\n    srcs = [\"src/lib.rs\"],\n    crate_name = \"demo\",\n)\n"
	}
	unchecked := func(name string) common.UncheckedFile {
		return common.UncheckedFile{Path: "pkg/demo/src/lib.rs", Reason: "third_party", Rule: `rust_library "` + name + `"`}
	}
	fixture.Rerun(t, composedByName()["rust"], "load(\"@rules_rust//rust:defs.bzl\", \"rust_library\")\n"+library("one")+library("two"), fixture.Step{
		Write:     map[string]string{"src/lib.rs": "pub fn a() {}\n", "src/main.rs": "fn main() {\n    demo::a();\n}\n"},
		Want:      map[string]string{"demo_bin": "rust_binary", "demo_bin.deps": ""},
		Refused:   []string{`rust: //pkg/demo:demo_bin: ambiguous import "demo" resolves to [//pkg/demo:one, //pkg/demo:two]; add "# gazelle:resolve rust demo <label>" to pkg/demo/BUILD.bazel`},
		Unchecked: []common.UncheckedFile{unchecked("one"), unchecked("two")},
	})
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

func TestAFileExportedToThePackageThatChecksItGetsNoTarget(t *testing.T) {
	type files = map[string]string
	const reader = "../reader/BUILD.bazel"
	for _, tc := range []struct {
		lang, module, file, content, target, kind string
	}{
		{"javascript", "javascript", "tool.mjs", "export const a = 1;\n", "tool", "javascript_library"},
		{"ownership", "core", "a.json", "{}\n", "json_files", "json_library"},
		{"python", "python", "a.py", "A = 1\n", "a", "python_library"},
		{"rust", "rust", "src/lib.rs", "pub fn a() {}\n", "demo", "rust_library"},
	} {
		lists := func(load, label string) string {
			return "load(\"" + load + "\", \"" + tc.kind + "\")\n\nFILES = [\"" + label + "\"]\n\n" + tc.kind + "(\n    name = \"checks\",\n    srcs = FILES,\n)\n"
		}
		ours, own := "@rules_dx//"+tc.module+":defs.bzl", "//pkg/demo:"+tc.file
		exports := func(visibility string) string {
			return "exports_files(\n    [\"" + tc.file + "\"],\n    visibility = [\"" + visibility + "\"],\n)\n"
		}
		srcs := files{tc.target + ".srcs": `["` + tc.file + `"]`}
		for _, step := range []struct {
			name, build, other string
			want               files
		}{
			{"checked there", exports("//pkg/reader:__pkg__"), lists(ours, own), files{tc.target: ""}},
			{"exported to everyone", exports("//visibility:public"), lists(ours, own), srcs},
			{"another file checked there", exports("//pkg/reader:__pkg__"), lists(ours, own+".old"), srcs},
			{"only a filegroup there", exports("//pkg/reader:__pkg__"), "filegroup(\n    name = \"group\",\n    srcs = [\"" + own + "\"],\n)\n", srcs},
			{"no such package", exports("//pkg/gone:__pkg__"), lists(ours, own), srcs},
		} {
			t.Run(tc.file+" "+step.name, func(t *testing.T) {
				fixture.Rerun(t, composedByName()[tc.lang], step.build,
					fixture.Step{Write: files{tc.file: tc.content, reader: step.other}, Want: step.want})
			})
		}
		t.Run(tc.file+" in a target here", func(t *testing.T) {
			fixture.Rerun(t, composedByName()[tc.lang], exports("//pkg/reader:__pkg__"),
				fixture.Step{Write: files{tc.file: tc.content}, Want: srcs},
				fixture.Step{Write: files{reader: lists(ours, own)}, Want: srcs})
		})
	}
}
