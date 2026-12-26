package dispatch

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestRunsAgainWithRustFilesInSeveralTargets(t *testing.T) {
	type files = map[string]string
	const (
		tested = "pub fn f() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n"
		check  = "#[test]\nfn t() {}\n"
	)
	library := func(name string) string {
		return "rust_library(\n    name = \"" + name + "\",\n    srcs = [\"src/lib.rs\"],\n    crate_root = \"src/lib.rs\",\n)\n\n"
	}
	theirs := "rust_test(\n    name = \"demo_test\",\n    crate = \":demo\",\n    edition = \"2018\",\n)\n"
	tied := files{"first": "rust_library", "second": "rust_library", "check": "rust_test", "demo": "", "demo_test": ""}
	for _, tc := range []struct {
		name, build string
		steps       []fixture.Step
	}{
		{
			name:  "a test names one of two libraries",
			build: library("first") + library("second") + "rust_test(\n    name = \"check\",\n    crate = \":second\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"src/lib.rs": tested}, Want: tied},
				{Want: tied},
				{Replace: "crate = \":second\"", New: "crate = \":first\"", Want: tied},
			},
		},
		{
			name:  "a loop makes the tests",
			build: "[rust_test(\n    name = f,\n    srcs = [f],\n) for f in glob([\"*_test.rs\"])]\n",
			steps: []fixture.Step{
				{Write: files{"a_test.rs": check}, Want: files{"a_test": ""}},
				{Write: files{"b_test.rs": check}, Want: files{"a_test": "", "b_test": ""}},
			},
		},
		{
			name:  "another project tests the crate",
			build: "load(\"@rules_rust//rust:defs.bzl\", \"rust_test\")\n\n" + theirs,
			steps: []fixture.Step{
				{Write: files{"src/lib.rs": tested}, Want: files{"demo": "rust_library", "demo_test.edition": `"2018"`}},
				{Want: files{"demo": "rust_library", "demo_test.edition": `"2018"`}},
				{Replace: theirs, Want: files{"demo": "rust_library", "demo_test": "rust_test", "demo_test.edition": ""}},
			},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()["rust"], tc.build, tc.steps...)
		})
	}
}
