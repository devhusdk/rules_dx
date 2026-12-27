package zig

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

const (
	tested = "test \"works\" {}\n"
	main   = "pub fn main() void {}\n"
)

func TestGenerateUnitTests(t *testing.T) {
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"demo.zig": tested, "cli.zig": main + tested}, Want: map[string]string{"demo_test": TestKind, "demo_test.module": `":demo"`, "demo_test.main": "", "demo_test.deps": "", "cli_test.module": `":cli"`}},
		fixture.Step{Write: map[string]string{"demo_test.zig": tested}, Want: map[string]string{"demo_test.main": `"demo_test.zig"`, "demo_test.module": "", "demo_unit_test.module": `":demo"`}},
		fixture.Step{Remove: []string{"demo_test.zig"}, Want: map[string]string{"demo_test": "", "demo_unit_test.module": `":demo"`}},
		fixture.Step{Write: map[string]string{"demo.zig": ""}, Want: map[string]string{"demo": LibraryKind, "demo_unit_test": "", "cli_test": TestKind}},
		fixture.Step{Remove: []string{"cli.zig"}, Want: map[string]string{"cli": "", "cli_test": ""}},
	)
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"demo.zig": "const util = @import(\"util.zig\");\n", "util.zig": tested}, Want: map[string]string{"demo": LibraryKind, "demo_test": "", "util_test": ""}},
	)
}

func TestGenerateUnitTestsBesideHandwrittenRules(t *testing.T) {
	cases := map[string]struct {
		build string
		files map[string]string
		want  map[string]string
	}{
		"a test of the module under another name": {
			build: "zig_test(\n    name = \"checks\",\n    module = \":demo\",\n)\n",
			files: map[string]string{"demo.zig": tested},
			want:  map[string]string{"checks.module": `":demo"`, "demo_test": ""},
		},
		"a test of the main file": {
			build: "zig_test(\n    name = \"checks\",\n    main = \"demo.zig\",\n)\n",
			files: map[string]string{"demo.zig": tested},
			want:  map[string]string{"checks.main": `"demo.zig"`, "demo_test": ""},
		},
		"a rule with the name of the test": {
			build: "filegroup(name = \"demo_test\")\n",
			files: map[string]string{"demo.zig": tested},
			want:  map[string]string{"demo_test": "filegroup", "demo_unit_test.module": `":demo"`},
		},
		"a test with an attribute": {
			build: "zig_test(\n    name = \"demo_test\",\n    module = \":demo\",\n    tags = [\"manual\"],\n)\n",
			files: map[string]string{"demo.zig": tested},
			want:  map[string]string{"demo_test.module": `":demo"`, "demo_test.tags": `["manual"]`, "demo_unit_test": ""},
		},
		"a test of a target of another package": {
			build: "zig_test(\n    name = \"demo_test\",\n    module = \"//other:demo\",\n)\n",
			files: map[string]string{"demo.zig": ""},
			want:  map[string]string{"demo_test.module": `"//other:demo"`},
		},
		"a program under another name": {
			build: "zig_binary(\n    name = \"tool\",\n    main = \"cli.zig\",\n    data = [\"a.txt\"],\n)\n",
			files: map[string]string{"cli.zig": main + tested},
			want:  map[string]string{"tool": BinaryKind, "tool_test.module": `":tool"`, "cli": ""},
		},
		"a manual program": {
			build: "zig_binary(\n    name = \"tool\",\n    main = \"cli.zig\",\n    tags = [\"manual\"],\n)\n",
			files: map[string]string{"cli.zig": main + tested},
			want:  map[string]string{"tool": BinaryKind, "tool_test": ""},
		},
	}
	for name, tc := range cases {
		t.Run(name, func(t *testing.T) {
			fixture.Rerun(t, NewLanguage, tc.build, fixture.Step{Write: tc.files, Want: tc.want})
		})
	}
	const edited = "zig_test(\n    name = \"demo_test\",\n    module = \":demo\",\n    tags = [\"manual\"],\n)\n"
	fixture.Rerun(t, NewLanguage, edited, fixture.Step{
		Write:  map[string]string{"demo.zig": ""},
		Want:   map[string]string{"demo_test.module": `":demo"`},
		Broken: []string{`zig_test "demo_test" in pkg/demo/BUILD.bazel stays: no test block is left in the main file of demo; delete the target if nothing needs it`},
	})
}
