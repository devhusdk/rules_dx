package zig

import (
	"path/filepath"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/linktest"
)

func opens(file string) string { return "test {\n    try open(\"" + file + "\");\n}\n" }

func TestATestGetsTheFilesItNames(t *testing.T) {
	const elsewhere = `pkg/demo/demo_test.zig names "pkg/shared.txt", which belongs to another package; if zig_test "demo_test" opens it, add its label to data`
	written := func(data string) string {
		return "zig_test(\n    name = \"demo_test\",\n    data = " + data + ",\n    main = \"demo_test.zig\",\n)\n"
	}
	for name, tc := range map[string]struct {
		build string
		steps []fixture.Step
	}{
		"a file in a folder of the package": {"", []fixture.Step{
			{Write: map[string]string{"testdata/a.txt": "", "demo_test.zig": opens("pkg/demo/testdata/a.txt")}, Want: map[string]string{"demo_test.data": `["testdata/a.txt"]`}},
			{Write: map[string]string{"testdata/b.txt": "", "demo_test.zig": opens("./pkg/demo/testdata/b.txt")}, Remove: []string{"testdata/a.txt"}, Want: map[string]string{"demo_test.data": `["testdata/b.txt"]`}},
			{Remove: []string{"testdata/b.txt"}, Want: map[string]string{"demo_test": TestKind, "demo_test.data": ""}},
			{Write: map[string]string{"testdata/b.txt": ""}, Want: map[string]string{"demo_test.data": `["testdata/b.txt"]`}},
			{Remove: []string{"demo_test.zig"}, Want: map[string]string{"demo_test": ""}},
		}},
		"a source it also imports": {"", []fixture.Step{
			{Write: map[string]string{"util.zig": "", "demo_test.zig": "const util = @import(\"util.zig\");\n" + opens("pkg/demo/util.zig")}, Want: map[string]string{"demo_test.srcs": `["util.zig"]`, "demo_test.data": `["util.zig"]`}},
		}},
		"a file that an imported file names": {"", []fixture.Step{
			{Write: map[string]string{"a.txt": "", "util.zig": "pub const file = \"pkg/demo/a.txt\";\n", "demo_test.zig": "const util = @import(\"util.zig\");\n"}, Want: map[string]string{"demo_test.data": `["a.txt"]`}},
		}},
		"the test of a module": {"", []fixture.Step{
			{Write: map[string]string{"a.txt": "", "demo.zig": opens("pkg/demo/a.txt")}, Want: map[string]string{"demo_test.module": `":demo"`, "demo_test.data": `["a.txt"]`}},
			{Write: map[string]string{"demo.zig": ""}, Want: map[string]string{"demo": LibraryKind, "demo_test": ""}},
		}},
		"text that names no file of the project": {"", []fixture.Step{
			{Write: map[string]string{"a.txt": "", "testdata/b.txt": "", "demo_test.zig": opens("a.txt") + opens("pkg/demo/testdata") + opens("/pkg/demo/a.txt") + opens("../a.txt") + opens(".") + opens("pkg/demo/gone.txt") + opens(strings.Repeat("long", 200)+"/"+strings.Repeat("long", 200))}, Want: map[string]string{"demo_test": TestKind, "demo_test.data": ""}},
		}},
		"data written by hand": {written(`["b.txt", "//tools:files"]`), []fixture.Step{
			{Write: map[string]string{"a.txt": "", "b.txt": "", "demo_test.zig": opens("pkg/demo/a.txt")}, Want: map[string]string{"demo_test.data": `["a.txt","b.txt","//tools:files"]`}},
			{Remove: []string{"demo_test.zig"}, Want: map[string]string{"demo_test": TestKind}},
		}},
		"a folder that becomes a package": {"", []fixture.Step{
			{Write: map[string]string{"testdata/a.txt": "", "demo_test.zig": opens("pkg/demo/testdata/a.txt")}, Want: map[string]string{"demo_test.data": `["testdata/a.txt"]`}},
			{
				Write:   map[string]string{"testdata/BUILD.bazel": ""},
				Want:    map[string]string{"demo_test": TestKind, "demo_test.data": ""},
				Skipped: []string{`pkg/demo/demo_test.zig names "pkg/demo/testdata/a.txt", which belongs to another package; if zig_test "demo_test" opens it, add its label to data`},
			},
		}},
		"a file of another package": {"", []fixture.Step{
			{Write: map[string]string{"../shared.txt": "", "demo_test.zig": opens("pkg/shared.txt")}, Want: map[string]string{"demo_test.data": ""}, Skipped: []string{elsewhere}},
		}},
		"a file of another package in data": {written(`["//pkg:shared.txt"]`), []fixture.Step{
			{Write: map[string]string{"../shared.txt": "", "demo_test.zig": opens("pkg/shared.txt")}, Want: map[string]string{"demo_test.data": `["//pkg:shared.txt"]`}},
		}},
		"another file of that package in data": {written(`["//other:shared.txt"]`), []fixture.Step{
			{Write: map[string]string{"../shared.txt": "", "demo_test.zig": opens("pkg/shared.txt")}, Want: map[string]string{"demo_test.data": `["//other:shared.txt"]`}, Skipped: []string{elsewhere}},
		}},
	} {
		t.Run(name, func(t *testing.T) { fixture.Rerun(t, NewLanguage, tc.build, tc.steps...) })
	}
}

func TestATestInTheRootPackageGetsTheFilesItNames(t *testing.T) {
	fixture.RerunAt(t, NewLanguage, "", "", fixture.Step{
		Write: map[string]string{"testdata/a.txt": "", "demo_test.zig": opens("testdata/a.txt")},
		Want:  map[string]string{"demo_test.data": `["testdata/a.txt"]`},
	})
}

func TestATestGetsNoFileThatGitOrGenerateLeavesOut(t *testing.T) {
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{
		".git/HEAD":          "",
		".gitignore":         "out.txt\n",
		"BUILD.bazel":        "# gazelle:exclude demo/left.txt\n",
		"demo/out.txt":       "",
		"demo/left.txt":      "",
		"demo/in.txt":        "",
		"demo/demo_test.zig": opens("demo/out.txt") + opens("demo/left.txt") + opens("demo/in.txt"),
	})
	build := generateTwice(t, root, "demo").builds["demo"]
	if !strings.Contains(build, `data = ["in.txt"]`) {
		t.Errorf("BUILD file\n%s\nwant data with only in.txt", build)
	}
}

func TestATestThatNamesAFileThatCannotBeReadFails(t *testing.T) {
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{"demo/demo_test.zig": opens("demo/loop.txt")})
	linktest.Link(t, "loop.txt", filepath.Join(root, "demo", "loop.txt"))
	tree := generateTree(t, root, []string{"demo"})
	if len(tree.refusals) != 1 || !strings.Contains(tree.refusals[0], "read demo/loop.txt: ") {
		t.Errorf("refusals = %q, want one for demo/loop.txt", tree.refusals)
	}
}
