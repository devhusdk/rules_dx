package rust

import (
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func testRoots(result language.GenerateResult) []string {
	var roots []string
	for _, r := range result.Gen {
		if r.Kind() == testKind {
			roots = append(roots, r.Name()+"="+effectiveCrateRoot(r))
		}
	}
	return roots
}

func ruleWithSrcs(kind, name string, srcs ...string) *rule.Rule {
	r := rule.NewRule(kind, name)
	r.SetAttr("srcs", srcs)
	return r
}

func stderrOf(t *testing.T, run func()) []string {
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
	return slices.Collect(strings.Lines(string(content)))
}

func TestPackageTestOwners(t *testing.T) {
	cases := map[string]struct {
		files    map[string]string
		existing []*rule.Rule
		want     []string
	}{
		"the unit test of the crate has the name": {
			files: map[string]string{"src/lib.rs": "#[test]\nfn a() {}\n", "demo_test.rs": "#[test]\nfn t() {}\n"},
			want:  []string{"demo_unit_test=", "demo_test=demo_test.rs"},
		},
		"a hand-written library compiles the file": {
			files:    map[string]string{"a_test.rs": "#[test]\nfn t() {}\n"},
			existing: []*rule.Rule{ruleWithSrcs(libraryKind, "a", "a_test.rs")},
			want:     []string{"a_test=a_test.rs"},
		},
		"a file group also names the file of a test": {
			files:    map[string]string{"a_test.rs": "#[test]\nfn t() {}\n"},
			existing: []*rule.Rule{ruleWithSrcs("filegroup", "files", "a_test.rs"), ruleWithSrcs(testKind, "other", "a_test.rs")},
			want:     []string{"other=a_test.rs"},
		},
		"a test whose module declaration is gone": {
			files:    map[string]string{"a_test.rs": "#[test]\nfn t() {}\n", "b_test.rs": "#[test]\nfn t() {}\n"},
			existing: []*rule.Rule{ruleWithSrcs(testKind, "a_test", "a_test.rs", "b_test.rs")},
			want:     []string{"a_test=a_test.rs", "b_test=b_test.rs"},
		},
		"a test shares a source with the library": {
			files: map[string]string{"src/lib.rs": "mod shared;\n", "src/shared.rs": "", "a_test.rs": "#[path = \"src/shared.rs\"]\nmod shared;\n#[test]\nfn t() {}\n"},
			want:  []string{"a_test=a_test.rs"},
		},
	}
	for name, c := range cases {
		t.Run(name, func(t *testing.T) {
			files := make(map[string]string, len(c.files))
			for file, content := range c.files {
				files["tests/demo/"+file] = content
			}
			args := fixture.Args(t, "tests/demo", files, nil)
			if c.existing != nil {
				file := rule.EmptyFile(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel)
				for _, r := range c.existing {
					r.Insert(file)
				}
				file.Sync()
				args.File = file
			}
			l := &rustLang{}
			if got := testRoots(l.GenerateRules(withSubdirs(args))); len(l.errors) != 0 || !slices.Equal(got, c.want) {
				t.Errorf("tests = %v, want %v (errors %v)", got, c.want, l.errors)
			}
		})
	}
}

func TestIntegrationTestsLiveInATestsDirectory(t *testing.T) {
	const body = "#[test]\nfn t() {}\n"
	manifest := func(path string) string {
		return "[package]\nname = \"demo\"\nedition = \"2024\"\n[lib]\npath = \"src/lib.rs\"\n[[test]]\nname = \"a_test\"\npath = \"" + path + "\"\n"
	}
	for name, c := range map[string]struct {
		files   map[string]string
		build   string
		failure string
	}{
		"the test of a binary's own root": {
			files: map[string]string{"tool.rs": body},
			build: "rust_binary(name = \"tool\", srcs = [\"tool.rs\"])\nrust_test(name = \"tool_test\", srcs = [\"tool.rs\"], crate_root = \"tool.rs\")\n",
		},
		"a hand-written test beside the library": {
			files:   map[string]string{"src/lib.rs": "", "b_test.rs": body},
			build:   "rust_test(name = \"other\", srcs = [\"b_test.rs\"])\n",
			failure: "mkdir -p demo/tests && git mv demo/b_test.rs demo/tests/b_test.rs",
		},
		"a file beside the library": {
			files:   map[string]string{"src/lib.rs": "", "a_test.rs": body},
			failure: "mkdir -p demo/tests && git mv demo/a_test.rs demo/tests/a_test.rs",
		},
		"a Cargo target outside tests": {
			files:   map[string]string{"Cargo.toml": manifest("a_test.rs"), "src/lib.rs": "", "a_test.rs": body},
			failure: "mkdir -p demo/tests && git mv demo/a_test.rs demo/tests/a_test.rs",
		},
		"a file in tests":          {files: map[string]string{"src/lib.rs": "", "tests/a.rs": body}},
		"a Cargo target in tests":  {files: map[string]string{"Cargo.toml": manifest("tests/a.rs"), "src/lib.rs": "", "tests/a.rs": body}},
		"a module of the library":  {files: map[string]string{"src/lib.rs": "#[cfg(test)]\n#[path = \"../a_test.rs\"]\nmod tests;\n", "a_test.rs": body}},
		"a file without any tests": {files: map[string]string{"src/lib.rs": "", "a_test.rs": "pub fn helper() {}\n"}},
	} {
		t.Run(name, func(t *testing.T) {
			files := make(map[string]string, len(c.files))
			for file, content := range c.files {
				files["demo/"+file] = content
			}
			args := fixture.Args(t, "demo", files, nil)
			if c.build != "" {
				file, err := rule.LoadData("BUILD.bazel", "demo", []byte(c.build))
				if err != nil {
					t.Fatal(err)
				}
				args.File = file
			}
			l := &rustLang{}
			l.GenerateRules(withSubdirs(args))
			if c.failure == "" && len(l.errors) != 0 || c.failure != "" && (len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, c.failure)) {
				t.Errorf("errors = %v, want %q", l.errors, c.failure)
			}
		})
	}
}

func TestPackageTestWithoutItsModuleFails(t *testing.T) {
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(fixture.Args(t, "crates/demo", map[string]string{"crates/demo/a_test.rs": "mod absent;\n"}, nil)))
	if len(result.Gen) != 0 || len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "orphan module `absent`") {
		t.Errorf("errors = %v, rules = %v", l.errors, result.Gen)
	}
}

func TestPackageTestsOfHandWrittenCrates(t *testing.T) {
	const lib = "#[cfg(test)]\nmod foo_test;\n"
	crate := map[string]string{"lib.rs": lib, "foo_test.rs": "#[test]\nfn t() {}\n", "alone_test.rs": "#[test]\nfn t() {}\n"}
	alone := []string{"alone_test=alone_test.rs"}
	const suite = "load(\"@rules_rust//rust:defs.bzl\", \"rust_test_suite\")\n"
	cases := map[string]struct {
		files map[string]string
		build string
		want  []string
	}{
		"a library that globs its sources": {files: crate, build: `rust_library(name = "demo", srcs = glob(["*.rs"]))`, want: alone},
		"a library that leaves its tests out": {
			files: crate, build: `rust_library(name = "demo", srcs = glob(["*.rs"], exclude = ["*_test.rs"]))`, want: alone,
		},
		"a macro around the library": {files: crate, build: `my_library(name = "demo", srcs = glob(["*.rs"]))`, want: alone},
		"a root with another name": {
			files: map[string]string{"demo.rs": lib, "foo_test.rs": "#[test]\nfn t() {}\n"}, build: `my_library(name = "demo", srcs = glob(["*.rs"]))`,
		},
		"a module below its parent": {
			files: map[string]string{"demo.rs": "mod foo_test;\n", "demo/foo_test.rs": "#[test]\nfn t() {}\n", "foo_test.rs": "#[test]\nfn t() {}\n"},
			build: `my_library(name = "demo", srcs = glob(["demo/*.rs"]))`,
			want:  []string{"foo_test=foo_test.rs"},
		},
		"a crate with a generated module": {
			files: map[string]string{"lib.rs": "mod made;\n" + lib, "foo_test.rs": "#[test]\nfn t() {}\n"}, build: `my_library(name = "demo", srcs = glob(["*.rs"]))`,
		},
		"a macro that dx cannot read": {
			files: map[string]string{"a_test.rs": "mod absent;\n"}, build: "load(\":defs.bzl\", \"wrapper_test\")\nwrapper_test(name = \"a\", srcs = [\":a_test.rs\"])",
		},
		"a testonly library shares the test": {
			files: crate, build: `rust_library(name = "shared", testonly = True, srcs = ["foo_test.rs"])`, want: alone,
		},
		"a testonly library beside the test of its root": {
			files: map[string]string{"foo_test.rs": "#[test]\nfn t() {}\n"},
			build: "rust_library(name = \"shared\", testonly = True, srcs = [\"foo_test.rs\"])\nrust_test(name = \"foo\", srcs = [\"foo_test.rs\"])",
			want:  []string{"foo=foo_test.rs"},
		},
		"a testonly library rooted in the tests directory": {
			files: map[string]string{"src/lib.rs": "", "tests/shared.rs": "#[test]\nfn t() {}\n"}, build: `rust_library(name = "shared", testonly = True, srcs = ["tests/shared.rs"])`,
		},
		"a testonly library rooted in the tests directory of a Cargo package": {
			files: map[string]string{"Cargo.toml": "[package]\nname = \"demo\"\nedition = \"2024\"\n", "src/lib.rs": "", "tests/shared.rs": "#[test]\nfn t() {}\n"},
			build: `rust_library(name = "shared", testonly = True, srcs = ["tests/shared.rs"])`,
		},
		"a testonly library with another root": {
			files: map[string]string{"helpers.rs": "", "foo_test.rs": "#[test]\nfn t() {}\n"},
			build: `rust_library(name = "helpers", testonly = True, srcs = ["foo_test.rs", "helpers.rs"], crate_root = "helpers.rs")`,
			want:  []string{"foo_test=foo_test.rs"},
		},
		"a suite of all tests":        {files: crate, build: suite + `rust_test_suite(name = "demo", srcs = glob(["*_test.rs"]))`},
		"a suite of a constant":       {files: crate, build: suite + "TESTS = glob([\"*_test.rs\"])\nrust_test_suite(name = \"demo\", srcs = TESTS)"},
		"a loop over all tests":       {files: crate, build: `[rust_test(name = f, srcs = [f]) for f in glob(["*_test.rs"])]`},
		"a loop that makes no tests":  {files: crate, build: `[genrule(name = f, srcs = [f], outs = [f + ".txt"]) for f in glob(["*_test.rs"])]`, want: alone},
		"a check of all files":        {files: crate, build: `license_test(name = "demo", srcs = glob(["**/*"]))`, want: alone},
		"a loop over checks":          {files: crate, build: `[license_test(name = f, srcs = [f]) for f in glob(["*.rs"])]`, want: alone},
		"a test that reads the files": {files: crate, build: `sh_test(name = "demo", srcs = ["a.sh"], data = glob(["*.rs"]))`, want: alone},
	}
	for name, c := range cases {
		t.Run(name, func(t *testing.T) {
			files := make(map[string]string, len(c.files))
			for file, content := range c.files {
				files["tests/demo/"+file] = content
			}
			args := fixture.Args(t, "tests/demo", files, nil)
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(c.build))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			l := &rustLang{}
			got := testRoots(l.GenerateRules(withSubdirs(args)))
			if len(l.errors) != 0 || !slices.Equal(got, c.want) {
				t.Errorf("tests = %v, want %v (errors %v)", got, c.want, l.errors)
			}
		})
	}
}

func TestDirectoriesOfAnotherPackageGetNoTests(t *testing.T) {
	for name, c := range map[string]struct {
		rel   string
		files map[string]string
		want  []string
	}{
		"the tests directory of a package": {rel: "demo/tests", files: map[string]string{"demo/tests/smoke_test.rs": "#[test]\nfn t() {}\n"}},
		"the tests directory of the root":  {rel: "tests", files: map[string]string{"tests/smoke_test.rs": "#[test]\nfn t() {}\n"}},
		"modules of an inline module":      {rel: "demo/parts", files: map[string]string{"demo/a_test.rs": "mod parts { mod deep_test; }\n", "demo/parts/deep_test.rs": "#[test]\nfn t() {}\n"}},
		"a module named by its path":       {rel: "demo/parts", files: map[string]string{"demo/a_test.rs": "#[path = \"parts/deep_test.rs\"]\nmod deep;\n", "demo/parts/deep_test.rs": "#[test]\nfn t() {}\n"}},
		"a directory beside a file of that name": {
			rel: "tests/demo/parts", files: map[string]string{"tests/demo/parts.rs": "", "tests/demo/parts/deep_test.rs": "#[test]\nfn t() {}\n"}, want: []string{"deep_test=tests/demo/parts/deep_test.rs"},
		},
	} {
		t.Run(name, func(t *testing.T) {
			l := &rustLang{}
			got := testRoots(l.GenerateRules(withSubdirs(fixture.Args(t, c.rel, c.files, nil))))
			for i, root := range got {
				got[i] = strings.Replace(root, "=", "="+c.rel+"/", 1)
			}
			if len(l.errors) != 0 || !slices.Equal(got, c.want) {
				t.Errorf("tests = %v, want %v (errors %v)", got, c.want, l.errors)
			}
		})
	}
}

func TestTestsDirectoryOfAnIgnoredPackageIsNoticed(t *testing.T) {
	for name, c := range map[string]struct {
		rel, parent string
		want        []string
	}{
		"an ignored parent": {
			rel: "demo/tests", parent: "# gazelle:ignore\n",
			want: []string{"rust: demo/tests: a_test.rs, b_test.rs get no rust_test, because demo/BUILD.bazel has \"# gazelle:ignore\"; add a BUILD file to demo/tests or write the rules in demo\n"},
		},
		"the ignored root": {
			rel: "tests", parent: "# gazelle:ignore\n",
			want: []string{"rust: tests: a_test.rs, b_test.rs get no rust_test, because BUILD.bazel has \"# gazelle:ignore\"; add a BUILD file to tests or write the rules in the repository root\n"},
		},
		"a parent with generated tests": {rel: "demo/tests", parent: "# gazelle:prefix demo\n"},
	} {
		t.Run(name, func(t *testing.T) {
			build := path.Join(path.Dir(c.rel), "BUILD.bazel")
			args := fixture.Args(t, c.rel, map[string]string{build: c.parent, c.rel + "/a_test.rs": "#[test]\nfn t() {}\n", c.rel + "/b_test.rs": "#[test]\nfn t() {}\n"}, nil)
			l := &rustLang{}
			var got []string
			notes := stderrOf(t, func() { got = testRoots(l.GenerateRules(withSubdirs(args))) })
			if len(l.errors) != 0 || len(got) != 0 || !slices.Equal(notes, c.want) {
				t.Errorf("tests = %v, notes = %q, want %q (errors %v)", got, notes, c.want, l.errors)
			}
		})
	}
}
