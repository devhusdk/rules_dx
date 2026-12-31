package rust

import (
	"cmp"
	"context"
	"encoding/json"
	"fmt"
	"maps"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"sort"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
	bzl "github.com/bazelbuild/buildtools/build"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestCargoLeavesOutTheSourcesOfAFolderThatBecomesAPackage(t *testing.T) {
	args := withSubdirs(fixture.Args(t, "crates/demo", map[string]string{
		"crates/demo/Cargo.toml":       "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
		"crates/demo/src/lib.rs":       "",
		"crates/demo/tests/browser.rs": "#[test]\nfn t() {}\n",
	}, nil))
	args.Config.Exts = map[string]any{}
	common.CacheDirs(args.Config)
	common.MarkPackage(args.Config, "crates/demo/tests")
	for _, r := range NewLanguage().GenerateRules(args).Gen {
		if root := effectiveCrateRoot(r); strings.HasPrefix(root, "tests/") {
			t.Errorf("%s(%s) takes %s from another package", r.Kind(), r.Name(), root)
		}
	}
}

func generateFixture(t *testing.T, files map[string]string) language.GenerateResult {
	t.Helper()
	return NewLanguage().GenerateRules(withSubdirs(fixture.Args(t, "crates/demo", files, nil)))
}

func TestGenerateSourceOnlyCrate(t *testing.T) {
	result := generateFixture(t, map[string]string{
		"crates/demo/src/lib.rs":          "mod model;\nuse local_dep::Thing;\n#[cfg(test)] mod tests;\n",
		"crates/demo/src/model.rs":        "use std::fmt::Debug;\n",
		"crates/demo/src/tests.rs":        "use test_dep::Helper;\n#[test]\nfn t() {}\n",
		"crates/demo/tests/common.rs":     "use demo::Thing;\n#[test]\nfn t() {}\n",
		"crates/demo/tests/helper/mod.rs": "use ignored_nested_root::Nope;\n",
	})
	if len(result.Gen) != 3 || len(result.Imports) != 3 {
		t.Fatalf("generated %d rules and %d import sets, want 3 each", len(result.Gen), len(result.Imports))
	}
	lib := result.Gen[0]
	if lib.Kind() != libraryKind || lib.Name() != "demo" {
		t.Fatalf("library = %s(%s)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "src/lib.rs,src/model.rs" {
		t.Errorf("library srcs = %q, want the test-only module left out", got)
	}
	if lib.Attr("crate_root") != nil || lib.Attr("crate_name") != nil {
		t.Errorf("library writes the defaults: root=%q crate=%q", lib.AttrString("crate_root"), lib.AttrString("crate_name"))
	}
	unit := result.Gen[1]
	if unit.Kind() != testKind || unit.Name() != "demo_test" || unit.Attr("crate") != nil ||
		strings.Join(unit.AttrStrings("srcs"), ",") != "src/lib.rs,src/model.rs,src/tests.rs" ||
		unit.Attr("crate_root") != nil || unit.AttrString("crate_name") != "demo" || unitTestOf(unit) != "demo" {
		t.Errorf("unit test = %s(%s), crate=%q srcs=%v root=%q", unit.Kind(), unit.Name(), unit.AttrString("crate"), unit.AttrStrings("srcs"), unit.AttrString("crate_root"))
	}
	integration := result.Gen[2]
	if integration.Kind() != testKind || integration.Name() != "common_test" {
		t.Errorf("integration test = %s(%s)", integration.Kind(), integration.Name())
	}
	libImports := common.MustAs[targetImports](result.Imports[0])
	if strings.Join(libImports.production, ",") != "local_dep" || strings.Join(libImports.test, ",") != "test_dep" {
		t.Errorf("library imports = %+v", libImports)
	}
	unitImports := common.MustAs[targetImports](result.Imports[1])
	if strings.Join(unitImports.production, ",") != "local_dep" || strings.Join(unitImports.test, ",") != "test_dep" {
		t.Errorf("unit imports = %+v", unitImports)
	}
}

func TestGenerateSourceOnlyBinaryUnitTest(t *testing.T) {
	result := generateFixture(t, map[string]string{
		"crates/demo/src/main.rs": "#[test]\nfn works() {}\n",
	})
	if len(result.Gen) != 2 || result.Gen[0].Kind() != binaryKind || result.Gen[1].AttrString("crate") != ":demo" {
		t.Errorf("binary unit-test generation = %+v", result.Gen)
	}
}

func TestGenerateSourceOnlyFailures(t *testing.T) {
	cases := []struct {
		files map[string]string
		want  string
	}{
		{map[string]string{"crates/demo/src/lib.rs": "mod missing;\n"}, "orphan module"},
		{map[string]string{
			"crates/demo/src/lib.rs":    "mod shared;\n",
			"crates/demo/src/main.rs":   "#[path = \"shared.rs\"] mod shared;\n",
			"crates/demo/src/shared.rs": "",
		}, "owned by both"},
		{map[string]string{
			"crates/demo/tests/login.rs":      "",
			"crates/demo/tests/login_test.rs": "",
		}, "normalized name"},
	}
	for _, tc := range cases {
		root := t.TempDir()
		for name, content := range tc.files {
			fixture.Write(t, root, name, content)
		}
		l := &rustLang{}
		l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "crates/demo"), Rel: "crates/demo"}))
		if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, tc.want) {
			t.Errorf("files %v errors = %v, want %q", tc.files, l.errors, tc.want)
		}
	}
}

func TestGenerateSourceOnlySharedTestModules(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "crates/demo/tests/a.rs", "mod common;\n#[test]\nfn t() {}\n")
	fixture.Write(t, root, "crates/demo/tests/b.rs", "mod common;\n#[test]\nfn t() {}\n")
	fixture.Write(t, root, "crates/demo/tests/common/mod.rs", "pub fn helper() {}\n")
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "crates/demo"), Rel: "crates/demo"}))
	if len(l.errors) != 0 {
		t.Fatalf("errors = %v", l.errors)
	}
	byName := make(map[string]*rule.Rule)
	for _, r := range result.Gen {
		byName[r.Name()] = r
	}
	for _, name := range []string{"a_test", "b_test"} {
		r, ok := byName[name]
		if !ok {
			t.Errorf("missing rule %s in %v", name, byName)
			continue
		}
		if !slices.Contains(r.AttrStrings("srcs"), "tests/common/mod.rs") {
			t.Errorf("%s srcs = %v, want tests/common/mod.rs", name, r.AttrStrings("srcs"))
		}
	}
}

func TestGenerateDoesNotWalkDirectoriesOfAncestorCrate(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "crates/demo/src/lib.rs", "")
	l := &rustLang{}
	result := l.GenerateRules(language.GenerateArgs{
		Config: &config.Config{RepoRoot: root},
		Dir:    filepath.Join(root, "crates/demo/src/unwalkable"),
		Rel:    "crates/demo/src/unwalkable",
	})
	if len(l.errors) != 0 || len(result.Gen) != 0 || len(result.Empty) != 0 {
		t.Errorf("errors = %v, gen = %v, empty = %v; want the ancestor-owned directory left unwalked", l.errors, result.Gen, result.Empty)
	}
}

func TestGenerateSkipsModulesOfAncestorCrate(t *testing.T) {
	cases := []struct {
		name     string
		rel      string
		files    map[string]string
		existing bool
		want     []string
	}{
		{
			name: "Cargo package",
			files: map[string]string{
				"crates/demo/Cargo.toml":               "[package]\nname = \"demo\"\n",
				"crates/demo/src/lib.rs":               "mod real;\n",
				"crates/demo/src/real/tests/common.rs": "#[test]\nfn t() {}\n",
			},
		},
		{
			name: "source-only crate",
			files: map[string]string{
				"crates/demo/src/lib.rs":               "mod real;\n",
				"crates/demo/src/real/tests/common.rs": "#[test]\nfn t() {}\n",
			},
		},
		{
			name: "BUILD file between",
			files: map[string]string{
				"crates/demo/Cargo.toml":               "[package]\nname = \"demo\"\n",
				"crates/demo/src/BUILD.bazel":          "",
				"crates/demo/src/real/tests/common.rs": "#[test]\nfn t() {}\n",
			},
			want: []string{"common_test"},
		},
		{
			name: "existing package",
			files: map[string]string{
				"crates/demo/Cargo.toml":               "[package]\nname = \"demo\"\n",
				"crates/demo/src/real/tests/common.rs": "#[test]\nfn t() {}\n",
			},
			existing: true,
			want:     []string{"common_test"},
		},
		{
			name: "library beside a source-only library",
			rel:  "crates/demo/parser",
			files: map[string]string{
				"crates/demo/src/lib.rs":        "",
				"crates/demo/parser/src/lib.rs": "",
			},
			want: []string{"parser"},
		},
		{
			name: "library beside a source-only main binary",
			rel:  "crates/demo/parser",
			files: map[string]string{
				"crates/demo/src/main.rs":       "fn main() {}\n",
				"crates/demo/parser/src/lib.rs": "",
			},
			want: []string{"parser"},
		},
		{
			name: "library beside a found binary",
			rel:  "crates/demo/parser",
			files: map[string]string{
				"crates/demo/BUILD.bazel":       "",
				"crates/demo/src/bin/tool.rs":   "fn main() {}\n",
				"crates/demo/parser/src/lib.rs": "",
			},
			want: []string{"parser"},
		},
		{
			name: "module outside src",
			rel:  "crates/demo/parser",
			files: map[string]string{
				"crates/demo/src/lib.rs":        "#[path = \"../parser/src/lib.rs\"]\nmod parser;\n",
				"crates/demo/parser/src/lib.rs": "",
			},
		},
		{
			name: "file included from src",
			rel:  "crates/demo/fixtures",
			files: map[string]string{
				"crates/demo/src/lib.rs":            "const DATA: &[u8] = include_bytes!(\"../fixtures/src/data.bin\");\n",
				"crates/demo/fixtures/src/data.bin": "",
				"crates/demo/fixtures/src/main.rs":  "fn main() {}\n",
			},
		},
		{
			name: "integration tests of a source-only crate",
			rel:  "crates/demo/tests/suite",
			files: map[string]string{
				"crates/demo/src/lib.rs":                  "",
				"crates/demo/tests/suite/tests/common.rs": "#[test]\nfn t() {}\n",
			},
		},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			for name, content := range tc.files {
				fixture.Write(t, root, name, content)
			}
			rel := cmp.Or(tc.rel, "crates/demo/src/real")
			args := language.GenerateArgs{Config: &config.Config{RepoRoot: root, ValidBuildFileNames: config.DefaultValidBuildFileNames, Exts: map[string]any{}}, Dir: filepath.Join(root, rel), Rel: rel}
			if tc.existing {
				args.File = rule.EmptyFile(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel)
			}
			l := &rustLang{}
			result := l.GenerateRules(withSubdirs(args))
			if len(l.errors) != 0 {
				t.Fatalf("errors = %v", l.errors)
			}
			var got []string
			for _, r := range result.Gen {
				got = append(got, r.Name())
			}
			if !slices.Equal(got, tc.want) {
				t.Errorf("generated %v, want %v", got, tc.want)
			}
		})
	}
}

func TestGenerateSkipsExcludedCrateRoots(t *testing.T) {
	for _, regular := range [][]string{nil, {"Cargo.toml"}} {
		args := fixture.Args(t, "demo", map[string]string{
			"demo/Cargo.toml":      "[package]\nname = \"demo\"\n",
			"demo/src/lib.rs":      "mod wire_gen;\n",
			"demo/src/wire_gen.rs": "",
			"demo/tests/fast.rs":   "#[test]\nfn t() {}\n",
			"demo/tests/slow.rs":   "#[test]\nfn t() {}\n",
		}, regular)
		file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte("# gazelle:exclude tests/slow.rs\n# gazelle:exclude src/*_gen.rs\n"))
		if err != nil {
			t.Fatal(err)
		}
		args.File = file
		args.Config.Exts = map[string]any{}
		l := &rustLang{}
		l.Configure(args.Config, args.Rel, file)
		got := map[string][]string{}
		for _, r := range l.GenerateRules(withSubdirs(args)).Gen {
			got[r.Name()] = r.AttrStrings("srcs")
		}
		want := map[string][]string{"demo": {"src/lib.rs", "src/wire_gen.rs"}, "fast_test": {"tests/fast.rs"}}
		if len(l.errors) != 0 || !reflect.DeepEqual(got, want) {
			t.Errorf("manifest %v: generated %v, want %v (errors %v)", regular, got, want, l.errors)
		}
	}
}

func TestGenerateNamesTheCargoTargetsItLeavesOut(t *testing.T) {
	const manifest = "[package]\nname = \"demo\"\n[features]\nhttp = []\n[lib]\ncrate-type = [\"cdylib\", \"rlib\"]\n[[example]]\nname = \"fetch\"\nrequired-features = [\"http\"]\n"
	const fetch = `rust_binary(name = "fetch", srcs = ["examples/fetch.rs"], crate_features = ["http"])` + "\n"
	const shared = `rust_shared_library(name = "demo_shared", srcs = ["src/lib.rs"])` + "\n"
	for _, tc := range []struct {
		name, build string
		want        []string
	}{
		{"no targets by hand", "", []string{"demo/examples/fetch.rs", "demo/src/lib.rs"}},
		{"an example by hand", fetch, []string{"demo/src/lib.rs"}},
		{"a shared library by hand", shared, []string{"demo/examples/fetch.rs"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := fixture.Args(t, "demo", map[string]string{
				"demo/Cargo.toml":        manifest,
				"demo/src/lib.rs":        "",
				"demo/examples/fetch.rs": "fn main() {}\n",
			}, []string{"Cargo.toml"})
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			args.Config.Exts = map[string]any{}
			common.TakeSkippedFiles()
			l := &rustLang{}
			l.Configure(args.Config, args.Rel, file)
			l.GenerateRules(withSubdirs(args))
			var got []string
			for _, notice := range common.TakeSkippedFiles() {
				got = append(got, notice.Path)
			}
			if len(l.errors) != 0 || !slices.Equal(got, tc.want) {
				t.Errorf("left out %v, want %v (errors %v)", got, tc.want, l.errors)
			}
		})
	}
}

func TestTargetsOutsideTheManifestAcrossRuns(t *testing.T) {
	const manifest = "[package]\nname = \"tok\"\n[features]\nhttp = []\n"
	const cli = manifest + "[[bin]]\nname = \"cli\"\npath = \"src/cli.rs\"\n"
	const gated = cli + "required-features = [\"http\"]\n"
	const cdylib = manifest + "[lib]\ncrate-type = [\"cdylib\"]\n"
	const both = manifest + "[lib]\ncrate-type = [\"cdylib\", \"rlib\"]\n"
	const libraryOnly = "pkg/demo/src/lib.rs is built only as a rust_library: pkg/demo/Cargo.toml also asks for crate-type \"cdylib\"; write a rust_shared_library by hand if you need it"
	const needsFeatures = "pkg/demo/src/cli.rs is in no target: Cargo builds cli only with the features http, and dx turns on only the default features; write the target by hand with crate_features"
	first := map[string][]string{both: {libraryOnly}, gated: {needsFeatures}}
	const shared = `rust_shared_library(name = "tok_shared", srcs = ["src/lib.rs"])` + "\n"
	files := map[string]string{"src/lib.rs": "pub fn tok() {}\n", "src/cli.rs": "mod args;\nfn main() {}\n#[test]\nfn runs() {}\n", "src/args.rs": ""}
	for _, tc := range []struct {
		name, build, before, after string
		add                        string
		want                       map[string]string
		skipped                    []string
	}{
		{
			name: "a shared library by hand", before: both, after: both, add: shared,
			want: map[string]string{"tok": "rust_library", "tok_shared": "rust_shared_library"},
		},
		{
			name: "a shared library by hand and its test", before: both, after: both,
			add:  shared + `rust_test(name = "tok_shared_test", crate = ":tok_shared")` + "\n",
			want: map[string]string{"tok": "rust_library", "tok_shared": "rust_shared_library", "tok_shared_test": "rust_test"},
		},
		{
			name: "a static library nobody asks for", before: both, after: both,
			add:     `rust_static_library(name = "tok_static", srcs = ["src/lib.rs"])` + "\n",
			want:    map[string]string{"tok": "rust_library", "tok_static": ""},
			skipped: []string{libraryOnly},
		},
		{
			name: "a shared library that dx wrote", before: cdylib, after: both,
			want:    map[string]string{"tok": "rust_library"},
			skipped: []string{libraryOnly},
		},
		{
			name: "a binary that dx wrote", before: cli, after: gated,
			want:    map[string]string{"tok": "rust_library", "cli": "", "cli_test": ""},
			skipped: []string{needsFeatures},
		},
		{
			name: "a binary by hand", before: gated, after: gated,
			add:  `rust_binary(name = "cli", srcs = ["src/args.rs", "src/cli.rs"], crate_root = "src/cli.rs", crate_features = ["http"])` + "\n",
			want: map[string]string{"cli": "rust_binary", "cli.crate_features": `["http"]`},
		},
		{
			name: "a binary by hand under its own name", before: gated, after: gated,
			add:  `rust_binary(name = "tool", srcs = ["src/args.rs", "src/cli.rs"], crate_root = "src/cli.rs")` + "\n",
			want: map[string]string{"tool": "rust_binary"},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			write := maps.Clone(files)
			write["Cargo.toml"] = tc.before
			newLanguage := func() language.Language { return NewLanguage() }
			build := string(fixture.Rerun(t, newLanguage, "", fixture.Step{Write: write, Skipped: first[tc.before]}).Format())
			write["Cargo.toml"] = tc.after
			fixture.Rerun(t, newLanguage, build+tc.add, fixture.Step{Write: write, Want: tc.want, Skipped: tc.skipped}, fixture.Step{Want: tc.want, Skipped: tc.skipped})
		})
	}
}

func TestDefaultFeaturesOfTheManifest(t *testing.T) {
	const manifest = "[package]\nname = \"tok\"\nversion = \"0.1.0\"\n[features]\ndefault = [\"http\"]\nhttp = []\n[[bin]]\nname = \"cli\"\npath = \"src/cli.rs\"\nrequired-features = [\"http\"]\n"
	const features = `["default","http"]`
	files := map[string]string{
		"Cargo.toml":   manifest,
		"build.rs":     "fn main() {}\n",
		"src/lib.rs":   "pub mod fake;\n#[test]\nfn works() {}\n",
		"src/fake.rs":  "#![cfg(test)]\n",
		"src/cli.rs":   "fn main() {}\n#[test]\nfn runs() {}\n",
		"tests/api.rs": "#[test]\nfn works() {}\n",
	}
	for _, tc := range []struct {
		name, build, own, untested string
	}{
		{"a new package", "", features, ""},
		{"targets without features", `rust_library(name = "tok", srcs = ["src/lib.rs"], crate_root = "src/lib.rs")
rust_binary(name = "cli", srcs = ["src/cli.rs"], crate_root = "src/cli.rs")
rust_test(name = "cli_bin_test", crate = ":cli")
`, features, ""},
		{"a library and a binary with their own features", `rust_library(name = "tok", srcs = ["src/lib.rs"], crate_features = ["x"], crate_root = "src/lib.rs")
rust_binary(name = "cli", srcs = ["src/cli.rs"], crate_features = ["x"], crate_root = "src/cli.rs")
`, `["x"]`, "rust_test"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			want := map[string]string{
				"tok.crate_features":              tc.own,
				"tok_test.crate_features":         tc.own,
				"cli.crate_features":              tc.own,
				"cli_bin_test.crate_features":     tc.own,
				"api_test.crate_features":         features,
				"tok_build_script.crate_features": features,
			}
			fixture.Rerun(t, func() language.Language { return NewLanguage() }, tc.build,
				fixture.Step{Write: files, Want: want},
				fixture.Step{Want: want},
				fixture.Step{Write: map[string]string{"src/cli.rs": "fn main() {}\n"}, Want: map[string]string{"cli.crate_features": tc.own, "cli_bin_test": tc.untested}},
			)
		})
	}
}

func TestGenerateLeavesNamesToTheirOwners(t *testing.T) {
	const library = `rust_library(name = "demo", srcs = ["src/lib.rs"])` + "\n"
	const shared = `srcs = ["src/bin/demo.rs", "src/bin/shared/mod.rs"], crate_root = "src/bin/demo.rs")`
	for _, tc := range []struct {
		name, manifest, build string
		files                 []string
		want                  map[string]string
		fail                  string
	}{
		{
			name:  "an excluded binary beside a test of its name",
			build: "# gazelle:exclude src/bin/api_test.rs\n",
			files: []string{"src/bin/api_test.rs", "tests/api.rs"},
			want:  map[string]string{"api_test": "tests/api.rs"},
		},
		{
			name:  "an excluded binary beside a library of its name",
			build: "# gazelle:exclude src/bin/demo.rs\n",
			files: []string{"src/bin/demo.rs", "src/lib.rs"},
			want:  map[string]string{"demo": "src/lib.rs"},
		},
		{
			name:     "an excluded declared binary beside a test of its name",
			manifest: "[[bin]]\nname = \"api_test\"\npath = \"tools/api.rs\"\n",
			build:    "# gazelle:exclude tools\n",
			files:    []string{"tools/api.rs", "tests/api.rs"},
			want:     map[string]string{"api_test": "tests/api.rs"},
		},
		{
			name:     "an excluded binary that needs features",
			manifest: "[[bin]]\nname = \"slow\"\nrequired-features = [\"slow\"]\n",
			build:    "# gazelle:exclude src/bin/slow.rs\n",
			files:    []string{"src/bin/slow.rs", "src/lib.rs"},
			want:     map[string]string{"demo": "src/lib.rs"},
		},
		{
			name:     "a binary that needs features beside a library of its name",
			manifest: "[features]\nslow = []\n[[bin]]\nname = \"demo\"\npath = \"src/bin/slow.rs\"\nrequired-features = [\"slow\"]\n",
			files:    []string{"src/bin/slow.rs", "src/lib.rs"},
			want:     map[string]string{"demo": "src/lib.rs"},
		},
		{
			name:  "the fallback name held by another binary",
			build: library + `rust_binary(name = "demo_bin", srcs = ["tools/x.rs"])`,
			files: []string{"src/bin/demo.rs", "src/lib.rs", "tools/x.rs"},
			want:  map[string]string{"demo": "src/lib.rs"},
		},
		{
			name:  "the fallback name held by a binary of selected sources",
			build: library + `rust_binary(name = "demo_bin", srcs = select({"//conditions:default": ["tools/x.rs", "tools/y.rs"]}))`,
			files: []string{"src/bin/demo.rs", "src/lib.rs", "tools/x.rs"},
			want:  map[string]string{"demo": "src/lib.rs"},
		},
		{
			name:  "the fallback name held by a binary of generated sources",
			build: library + `rust_binary(name = "demo_bin", srcs = [":main_src"])`,
			files: []string{"src/bin/demo.rs", "src/lib.rs"},
			want:  map[string]string{"demo": "src/lib.rs"},
		},
		{
			name:  "the fallback name held by a kept binary",
			build: library + "# keep\n" + `rust_binary(name = "demo_bin", srcs = ["tools/x.rs"])`,
			files: []string{"src/bin/demo.rs", "src/lib.rs", "tools/x.rs"},
			want:  map[string]string{"demo": "src/lib.rs", "demo_bin": "src/bin/demo.rs"},
		},
		{
			name:  "the same binary under a handwritten name",
			build: library + `rust_binary(name = "demo_bin", srcs = ["tools/x.rs"])` + "\n" + `rust_binary(name = "cli", srcs = ["src/bin/demo.rs"])`,
			files: []string{"src/bin/demo.rs", "src/lib.rs", "tools/x.rs"},
			want:  map[string]string{"cli": "src/bin/demo.rs", "demo": "src/lib.rs"},
		},
		{
			name:  "a binary that moved to its own directory",
			build: library + `rust_binary(name = "demo_bin", ` + shared,
			files: []string{"src/bin/demo/main.rs", "src/bin/shared/mod.rs", "src/lib.rs"},
			want:  map[string]string{"demo": "src/lib.rs", "demo_bin": "src/bin/demo/main.rs"},
		},
		{
			name:  "a found binary whose name another one holds",
			build: `rust_binary(name = "report", srcs = ["tools/report.rs"])`,
			files: []string{"src/bin/report.rs", "tools/report.rs"},
			want:  map[string]string{},
		},
		{
			name:     "a declared binary with a new path",
			manifest: "[[bin]]\nname = \"report\"\npath = \"tools/new.rs\"\n",
			build:    `rust_binary(name = "report", srcs = ["tools/report.rs"])`,
			files:    []string{"tools/new.rs", "tools/report.rs"},
			want:     map[string]string{"report": "tools/new.rs"},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"demo/Cargo.toml": "[package]\nname = \"demo\"\n" + tc.manifest}
			for _, name := range tc.files {
				files["demo/"+name] = "fn main() {}\n"
				if strings.HasPrefix(name, "tests/") {
					files["demo/"+name] = "#[test]\nfn t() {}\n"
				}
			}
			args := fixture.Args(t, "demo", files, []string{"Cargo.toml"})
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			args.Config.Exts = map[string]any{}
			l := &rustLang{}
			l.Configure(args.Config, args.Rel, file)
			result := l.GenerateRules(withSubdirs(args))
			if tc.fail != "" {
				if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, tc.fail) || len(result.Gen) != 0 {
					t.Errorf("generated %d rules, errors %v, want %q", len(result.Gen), l.errors, tc.fail)
				}
				return
			}
			got := map[string]string{}
			for _, r := range conventional(result) {
				got[r.Name()] = effectiveCrateRoot(r)
			}
			if len(l.errors) != 0 || !reflect.DeepEqual(got, tc.want) {
				t.Errorf("generated %v, want %v (errors %v)", got, tc.want, l.errors)
			}
		})
	}
}

type manifestCase struct {
	name  string
	files []string
}

func manifestsFor(root string) []manifestCase {
	cases := []manifestCase{{"", []string{"Cargo.toml"}}}
	if strings.HasPrefix(root, "src/bin/") {
		cases = append(cases, manifestCase{name: " without Cargo.toml"})
	}
	return cases
}

func (m manifestCase) with(root, source string) map[string]string {
	files := map[string]string{"demo/" + root: source}
	for _, name := range m.files {
		files["demo/"+name] = "[package]\nname = \"demo\"\nedition = \"2021\"\n"
	}
	return files
}

func TestDiscoveredTargetsYieldToHandwrittenRules(t *testing.T) {
	const tool = "src/bin/tool.rs"
	full := `rust_binary(name = "tool_full", srcs = ["src/bin/tool.rs"], crate_features = ["full"], crate_root = "src/bin/tool.rs", deps = ["//hand:dep"])` + "\n"
	small := `rust_binary(name = "tool_small", srcs = ["src/bin/tool.rs"], crate_root = "src/bin/tool.rs")` + "\n"
	const (
		external = "load(\"@my_rules//:defs.bzl\", \"my_binary\", \"my_test\")\n"
		local    = "load(\":defs.bzl\", \"checks\")\nchecks(name = \"extra\", crate = \":tool\")\n"
		tested   = "fn main() {}\n#[test]\nfn works() {}\n"
	)
	macro := func(kind string) string {
		return "load(\"@rules_dx//rust:defs.bzl\", \"" + kind + "\")\n\ndef checks(name, crate):\n    " + kind + "(name = name, crate = crate)\n"
	}
	for _, tc := range []struct {
		name, root, source, build string
		want                      []string
		defs                      string
	}{
		{"two binaries of one root", tool, "fn main() {}\n", full + small, []string{"rust_binary tool_full", "rust_binary tool_small"}, ""},
		{"two binaries and their test", tool, "fn main() {}\n#[test]\nfn works() {}\n", full + small + `rust_test(name = "check", crate = ":tool_full")`, []string{"rust_binary tool_full", "rust_binary tool_small", "rust_test check"}, ""},
		{"a second binary beside the generated one", tool, "fn main() {}\n", full + `rust_binary(name = "tool", srcs = ["src/bin/tool.rs"], crate_root = "src/bin/tool.rs")`, []string{"rust_binary tool_full", "rust_binary tool"}, ""},
		{"two tests of the generated binary", tool, "fn main() {}\n#[test]\nfn works() {}\n", `rust_test(name = "fast", crate = ":tool")` + "\n" + `rust_test(name = "slow", crate = ":tool", crate_features = ["slow"])`, []string{"rust_test fast", "rust_test slow", "rust_binary tool"}, ""},
		{"two integration tests of one root", "tests/api.rs", "#[test]\nfn works() {}\n", `rust_test(name = "api_a", srcs = ["tests/api.rs"], crate_features = ["a"])` + "\n" + `rust_test(name = "api_b", srcs = ["tests/api.rs"])`, []string{"rust_test api_a", "rust_test api_b"}, ""},
		{"a macro around the binary", tool, "fn main() {}\n#[test]\nfn works() {}\n", external + `my_binary(name = "tool", src = "src/bin/tool.rs")`, []string{"my_binary tool"}, ""},
		{"a macro around a labelled root", tool, "fn main() {}\n", external + `my_binary(name = "tool", main = ":src/bin/tool.rs")`, []string{"my_binary tool"}, ""},
		{"a macro around all binaries", tool, "fn main() {}\n", external + `my_binary(name = "tool", srcs = glob(["src/bin/*.rs"]))`, []string{"my_binary tool"}, ""},
		{"a macro around the unit test", tool, "fn main() {}\n#[test]\nfn works() {}\n", external + `my_test(name = "tool_bin_test", crate = ":tool")`, []string{"my_test tool_bin_test", "rust_binary tool"}, ""},
		{"a macro around the tested source", tool, "fn main() {}\n#[test]\nfn works() {}\n", external + `my_test(name = "tool_bin_test", srcs = ["src/bin/tool.rs"])`, []string{"my_test tool_bin_test", "rust_binary tool"}, ""},
		{"one binary under its own name", tool, "fn main() {}\n", full, []string{"rust_binary tool_full"}, ""},
		{"a local macro that tests the binary", tool, tested, local, []string{"checks extra", "rust_binary tool"}, macro("rust_test")},
		{"a local macro that only documents the binary", tool, tested, local, []string{"checks extra", "rust_binary tool", "rust_test tool_bin_test"}, macro("rust_doc_test")},
	} {
		for _, manifest := range manifestsFor(tc.root) {
			t.Run(tc.name+manifest.name, func(t *testing.T) {
				files := manifest.with(tc.root, tc.source)
				if tc.defs != "" {
					files["demo/defs.bzl"] = tc.defs
				}
				args := fixture.Args(t, "demo", files, manifest.files)
				var runs []string
				for range 3 {
					args.Config.Exts = map[string]any{}
					content := tc.build
					if len(runs) > 0 {
						content = runs[len(runs)-1]
					}
					file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(content))
					if err != nil {
						t.Fatal(err)
					}
					args.File = file
					l := &rustLang{}
					l.Configure(args.Config, args.Rel, file)
					result := l.GenerateRules(withSubdirs(args))
					if len(l.errors) != 0 {
						t.Fatalf("run %d stopped: %v", len(runs)+1, l.errors)
					}
					merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, l.Kinds(), nil)
					var got []string
					for _, r := range file.Rules {
						got = append(got, r.Kind()+" "+r.Name())
						if r.Name() == "tool_full" && r.Attr("crate_features") == nil {
							t.Errorf("run %d removed crate_features of tool_full", len(runs)+1)
						}
					}
					if !reflect.DeepEqual(got, tc.want) {
						t.Fatalf("run %d left %q, want %q", len(runs)+1, got, tc.want)
					}
					runs = append(runs, string(file.Format()))
				}
				if runs[1] != runs[0] || runs[2] != runs[1] {
					t.Errorf("later runs changed the file:\n%s", strings.Join(runs, "\n---\n"))
				}
			})
		}
	}
}

func TestTwoFilesOfOneBinaryName(t *testing.T) {
	const file, dir, main, named = "src/bin/tool.rs", "src/bin/tool/main.rs", "src/main.rs", "src/bin/demo.rs"
	for _, tc := range []struct{ name, build, binary, kept, keptTest, lost, lostTest string }{
		{"a new package", "", "tool", file, "tool_bin_test", dir, "tool_bin_test"},
		{"a binary of the file", `rust_binary(name = "tool", srcs = ["src/bin/tool.rs"])`, "tool", file, "tool_bin_test", dir, "tool_bin_test"},
		{"a binary of the directory", `rust_binary(name = "tool", srcs = ["src/bin/tool/main.rs"])`, "tool", dir, "tool_bin_test", file, "tool_bin_test"},
		{"a new package with a main binary", "", "demo", main, "demo_test", named, "demo_bin_test"},
		{"a binary of the main file", `rust_binary(name = "demo", srcs = ["src/main.rs"])`, "demo", main, "demo_test", named, "demo_bin_test"},
		{"a binary of the file named like the package", `rust_binary(name = "demo", srcs = ["src/bin/demo.rs"])`, "demo", named, "demo_bin_test", main, "demo_test"},
	} {
		for _, tested := range [][]string{nil, {tc.kept}, {tc.lost}, {tc.kept, tc.lost}} {
			t.Run(fmt.Sprintf("%s with tests in %v", tc.name, tested), func(t *testing.T) {
				files := map[string]string{}
				for _, src := range []string{tc.kept, tc.lost} {
					files["demo/"+src] = "fn main() {}\n"
					if slices.Contains(tested, src) {
						files["demo/"+src] += "#[test]\nfn works() {}\n"
					}
				}
				args := fixture.Args(t, "demo", files, nil)
				args.Config.Exts = map[string]any{}
				build, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(tc.build))
				if err != nil {
					t.Fatal(err)
				}
				args.File = build
				l := &rustLang{}
				l.Configure(args.Config, args.Rel, build)
				common.TakeNamesTaken()
				result := l.GenerateRules(withSubdirs(args))
				var got []string
				for _, r := range result.Gen {
					got = append(got, r.Name())
				}
				want := []string{tc.binary}
				if slices.Contains(tested, tc.kept) {
					want = append(want, tc.keptTest)
				}
				if len(l.errors) != 0 || !slices.Equal(got, want) || effectiveCrateRoot(result.Gen[0]) != tc.kept {
					t.Fatalf("generated %v (errors %v), want %v of %s", got, l.errors, want, tc.kept)
				}
				noTest := ""
				if slices.Contains(tested, tc.lost) {
					lostTest := tc.lostTest
					if len(tested) == 2 && tc.keptTest == tc.lostTest {
						lostTest = "tool_bin_unit_test"
					}
					noTest = fmt.Sprintf(" and no rust_test %q", lostTest)
				}
				notice := fmt.Sprintf(`demo/%s gets no rust_binary %q%s and is in no other target: generated rust_binary %q (demo/%s) has that name; rename one of the files`, tc.lost, tc.binary, noTest, tc.binary, tc.kept)
				if notices := common.TakeNamesTaken(); len(notices) != 1 || notices[0].Message != notice {
					t.Errorf("notices = %v, want %q", notices, notice)
				}
			})
		}
	}
}

func TestUnitTestsFollowTheirOwnBinary(t *testing.T) {
	const file, dir = "src/bin/tool.rs", "src/bin/tool/main.rs"
	for _, tc := range []struct {
		name, build string
		want        map[string]string
	}{
		{
			name: "the test of the directory binary has its own name",
			build: `rust_binary(name = "tool", srcs = ["src/bin/tool/main.rs"])
rust_test(name = "tool_check", crate = ":tool")`,
			want: map[string]string{"tool": dir, "tool_check": ":tool"},
		},
		{
			name: "the test of the directory binary lists its sources",
			build: `rust_binary(name = "tool", srcs = ["src/bin/tool/main.rs"])
rust_test(name = "tool_check", srcs = ["src/bin/tool/main.rs"], crate_name = "tool")`,
			want: map[string]string{"tool": dir, "tool_check": ":tool"},
		},
		{
			name:  "the directory binary has its own name",
			build: `rust_binary(name = "served", srcs = ["src/bin/tool/main.rs"])`,
			want:  map[string]string{"served": dir, "tool": file, "tool_bin_test": ":tool", "tool_bin_unit_test": ":served"},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			const source = "fn main() {}\n#[test]\nfn works() {}\n"
			args := fixture.Args(t, "demo", map[string]string{"demo/" + file: source, "demo/" + dir: source}, nil)
			args.Config.Exts = map[string]any{}
			build, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			args.File = build
			l := &rustLang{}
			l.Configure(args.Config, args.Rel, build)
			got := map[string]string{}
			for _, r := range l.GenerateRules(withSubdirs(args)).Gen {
				got[r.Name()] = cmp.Or(r.AttrString("crate"), effectiveCrateRoot(r))
			}
			common.TakeNamesTaken()
			if len(l.errors) != 0 || !maps.Equal(got, tc.want) {
				t.Errorf("generated %v (errors %v), want %v", got, l.errors, tc.want)
			}
		})
	}
}

func TestDiscoveredTargetsReportUnrelatedNames(t *testing.T) {
	for _, tc := range []struct{ name, root, source, build, want, notice string }{
		{"integration test", "tests/api.rs", "#[test]\nfn works() {}\n", `py_test(name = "api_test", srcs = ["api_test.py"])`, `"api_test"`, ""},
		{"binary", "src/bin/tool.rs", "fn main() {}\n", `sh_binary(name = "tool", srcs = ["tool.sh"])`, "", `demo/src/bin/tool.rs gets no rust_binary "tool" and is in no other target: existing sh_binary "tool" in demo/BUILD.bazel has that name; rename or delete it to get the target`},
		{"unit test", "src/bin/tool.rs", "fn main() {}\n#[test]\nfn works() {}\n", `py_test(name = "tool_bin_test", srcs = ["check.py"])`, `"tool_bin_test"`, ""},
	} {
		for _, manifest := range manifestsFor(tc.root) {
			t.Run(tc.name+manifest.name, func(t *testing.T) {
				args := fixture.Args(t, "demo", manifest.with(tc.root, tc.source), manifest.files)
				args.Config.Exts = map[string]any{}
				file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(tc.build))
				if err != nil {
					t.Fatal(err)
				}
				args.File = file
				l := &rustLang{}
				l.Configure(args.Config, args.Rel, file)
				common.TakeNamesTaken()
				l.GenerateRules(withSubdirs(args))
				if tc.want == "" && len(l.errors) > 0 || tc.want != "" && (len(l.errors) != 1 || !strings.Contains(fmt.Sprint(l.errors[0]), tc.want)) {
					t.Fatalf("errors = %v, want one about %q", l.errors, tc.want)
				}
				var notices []string
				for _, taken := range common.TakeNamesTaken() {
					notices = append(notices, taken.Message)
				}
				if got := strings.Join(notices, "\n"); got != tc.notice {
					t.Errorf("notices = %q, want %q", got, tc.notice)
				}
			})
		}
	}
}

func TestExcludedLibraryLinksHandwrittenOne(t *testing.T) {
	const excludes = "# gazelle:exclude src/lib.rs\n# gazelle:exclude build.rs\n"
	for _, tc := range []struct {
		name, manifest, build, other string
		script                       bool
		want                         []string
		fail                         string
	}{
		{
			name:  "another name",
			build: `rust_library(name = "core", srcs = ["src/lib.rs"], crate_name = "demo")`,
			want:  []string{":core"},
		},
		{
			name: "the default name beside a variant",
			build: `rust_library(name = "demo", srcs = ["src/lib.rs"])
rust_library(name = "demo_full", srcs = ["src/lib.rs"], crate_name = "demo")`,
			want: []string{":demo"},
		},
		{
			name:  "another package",
			other: `rust_library(name = "demo", srcs = ["lib.rs"])`,
			want:  []string{"//other:demo"},
		},
		{
			name:     "a declared build script",
			manifest: "build = \"build.rs\"\n",
			script:   true,
			build: `rust_library(name = "core", srcs = ["src/lib.rs"], crate_name = "demo")
rust_build_script(name = "generate", srcs = ["build.rs"])`,
			want: []string{":core", ":generate"},
		},
		{
			name:     "a declared build script whose file is gone",
			manifest: "build = \"build.rs\"\n",
			build: `rust_library(name = "core", srcs = ["src/lib.rs"], crate_name = "demo")
rust_build_script(name = "generate", srcs = ["build.rs"])`,
			want: []string{":core"},
		},
		{
			name:   "a build script without a manifest key",
			script: true,
			build:  `rust_library(name = "core", srcs = ["src/lib.rs"], crate_name = "demo")`,
			want:   []string{":core"},
		},
		{name: "no library", fail: `add a local rust_library with crate_name "demo"`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{
				"demo/Cargo.toml":   "[package]\nname = \"demo\"\n" + tc.manifest + "[[bin]]\nname = \"tool\"\npath = \"src/tool.rs\"\n",
				"demo/src/lib.rs":   "",
				"demo/src/tool.rs":  "#[cfg(test)] mod tests;\nfn main() { demo::run(); }\n",
				"demo/src/tests.rs": "#[test]\nfn works() {}\n",
				"demo/tests/api.rs": "use demo::run;\n#[test]\nfn t() {}\n",
			}
			if tc.script {
				files["demo/build.rs"] = "fn main() {}\n"
			}
			args := fixture.Args(t, "demo", files, []string{"Cargo.toml"})
			args.Config = fixture.ResolverConfig(t, nil)
			args.Config.RepoRoot = filepath.Dir(args.Dir)
			load := func(pkg, content string) *rule.File {
				f, err := rule.LoadData(filepath.Join(pkg, "BUILD.bazel"), pkg, []byte(content))
				if err != nil {
					t.Fatal(err)
				}
				return f
			}
			args.File = load("demo", excludes+tc.build)
			l := &rustLang{}
			l.Configure(args.Config, "demo", args.File)
			result := l.GenerateRules(withSubdirs(args))
			if len(l.errors) != 0 {
				t.Fatalf("errors = %v", l.errors)
			}
			index := fileIndex(l, args.File, load("other", tc.other))
			for i, r := range result.Gen {
				l.Resolve(args.Config, index, nil, r, result.Imports[i], label.New("", "demo", r.Name()))
			}
			got := map[string][]string{}
			for _, r := range conventional(result) {
				got[r.Name()] = r.AttrStrings("deps")
			}
			want := map[string][]string{"tool": tc.want, "tool_bin_test": tc.want, "api_test": tc.want}
			if tc.fail != "" {
				if len(l.errors) != len(want) || !strings.Contains(l.errors[0].Message, tc.fail) {
					t.Errorf("errors = %v, want %q", l.errors, tc.fail)
				}
				return
			}
			if len(l.errors) != 0 || !reflect.DeepEqual(got, want) {
				t.Errorf("deps = %v, want %v (errors %v)", got, want, l.errors)
			}
		})
	}
}

func TestGenerateStaleRules(t *testing.T) {
	f := rule.EmptyFile("BUILD.bazel", "crates/demo")
	f.Rules = append(f.Rules,
		rule.NewRule(libraryKind, "old"),
		rule.NewRule("filegroup", "keep"),
	)
	root := t.TempDir()
	dir := filepath.Join(root, "crates", "demo")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	result := NewLanguage().GenerateRules(withSubdirs(language.GenerateArgs{
		Config: &config.Config{RepoRoot: root},
		Dir:    dir,
		Rel:    "crates/demo",
		File:   f,
	}))
	if len(result.Empty) != 1 || result.Empty[0].Kind() != libraryKind || result.Empty[0].Name() != "old" {
		t.Fatalf("empty rules = %v", result.Empty)
	}
}

func TestGenerateIncludedFiles(t *testing.T) {
	const kinds = "rust_library(\n    name = \"demo\",\n    crate_root = \"src/lib.rs\",\n%s)\n\nrust_test(\n    name = \"demo_test\",\n    crate_root = \"src/lib.rs\",\n%s)\n"
	const inner = "#[cfg(test)]\nmod tests {\n    const T: &str = include_str!(\"../t.txt\");\n    #[test]\n    fn t() {}\n}\n"
	cases := []struct {
		name, lib, build, demo, test string
	}{
		{name: "test includes go to the test", lib: "const A: &str = include_str!(\"../a.txt\");\n" + inner, demo: "[\"a.txt\"]", test: "[\"t.txt\"]"},
		{name: "self-contained test lists every include", lib: "const A: &str = include_str!(\"../a.txt\");\n#[cfg(test)]\nmod checks;\n", demo: "[\"a.txt\"]", test: "[\"a.txt\",\"t.txt\"]"},
		{name: "files outside the package are left to the user", lib: "const A: &str = include_str!(\"../sub/s.txt\");\nconst B: &str = include_str!(\"../../up.txt\");\nconst C: &str = include_str!(\"../gone.txt\");\n"},
		{
			name:  "missing files join the listed ones",
			lib:   "const A: &str = include_str!(\"../a.txt\");\nconst M: &str = include_str!(\"../m.txt\");\n#[cfg(test)]\nmod checks;\n",
			build: fmt.Sprintf(kinds, "    compile_data = [\":a.txt\", \"z.txt\"],\n", "    compile_data = [\":a.txt\", \"z.txt\"],\n"),
			demo:  "[\":a.txt\",\"m.txt\",\"z.txt\"]",
			test:  "[\":a.txt\",\"m.txt\",\"t.txt\",\"z.txt\"]",
		},
		{
			name:  "test inherits the listed files of its crate",
			lib:   "const A: &str = include_str!(\"../a.txt\");\n#[cfg(test)]\nmod checks;\n",
			build: fmt.Sprintf(kinds, "    compile_data = [\"z.txt\"],\n", ""),
			demo:  "[\"a.txt\",\"z.txt\"]",
			test:  "[\"a.txt\",\"t.txt\",\"z.txt\"]",
		},
		{
			name:  "computed lists stay as written",
			lib:   "const A: &str = include_str!(\"../a.txt\");\n#[cfg(test)]\nmod checks;\n",
			build: fmt.Sprintf(kinds, "    compile_data = [\"a.txt\"],\n", "    compile_data = glob([\"*.txt\"]),\n"),
			demo:  "[\"a.txt\"]",
			test:  "glob([\"*.txt\"])",
		},
		{
			name:  "lists with targets stay as written",
			lib:   "const A: &str = include_str!(\"../a.txt\");\n",
			build: fmt.Sprintf(kinds, "    compile_data = [\":texts\"],\n", "") + "\nfilegroup(\n    name = \"texts\",\n    srcs = [\"a.txt\"],\n)\n",
			demo:  "[\":texts\"]",
		},
		{
			name:  "a renamed file replaces its old name",
			lib:   "const A: &str = include_str!(\"../a.txt\");\n#[cfg(test)]\nmod checks;\n",
			build: fmt.Sprintf(kinds, "    compile_data = [\"old.txt\", \"z.txt\"],\n", "    compile_data = [\"old.txt\", \"t.txt\", \"z.txt\"],\n"),
			demo:  "[\"a.txt\",\"z.txt\"]",
			test:  "[\"a.txt\",\"t.txt\",\"z.txt\"]",
		},
		{
			name:  "directories stay and cover the files in them",
			lib:   "const A: &str = include_str!(\"../a.txt\");\nconst D: &str = include_str!(\"../assets/d.txt\");\n",
			build: fmt.Sprintf(kinds, "    compile_data = [\"assets\"],\n", ""),
			demo:  "[\"a.txt\",\"assets\"]",
		},
		{
			name:  "selected files stay beside the listed ones",
			lib:   "const A: &str = include_str!(\"../a.txt\");\nconst M: &str = include_str!(\"../m.txt\");\n",
			build: fmt.Sprintf(kinds, "    compile_data = [\"//x:y.txt\", \"assets\"] + select({\"//os:windows\": [\"m.txt\"]}),\n", ""),
			demo:  "[\"//x:y.txt\",\"a.txt\",\"assets\"]+select({\"//os:windows\":[\"m.txt\"]})",
		},
		{
			name:  "missing files marked keep stay",
			lib:   "const A: &str = include_str!(\"../a.txt\");\n",
			build: fmt.Sprintf(kinds, "    compile_data = [\n        \"old.txt\",  # keep\n    ],\n", ""),
			demo:  "[\"a.txt\",\"old.txt\",#keep]",
		},
		{
			name:  "generated files stay",
			lib:   "const A: &str = include_str!(\"../a.txt\");\n",
			build: fmt.Sprintf(kinds, "    compile_data = [\"made.txt\", \"old.txt\"],\n", "") + "\ngenrule(\n    name = \"make\",\n    outs = [\"made.txt\"],\n)\n",
			demo:  "[\"a.txt\",\"made.txt\"]",
		},
	}
	oneLine := strings.NewReplacer(",\n]", "]", "\n", "", " ", "")
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			args := fixture.Args(t, "pkg/demo", map[string]string{
				"pkg/demo/src/lib.rs": tc.lib, "pkg/demo/src/checks.rs": "const T: &str = include_str!(\"../t.txt\");\n#[test]\nfn t() {}\n",
				"pkg/demo/a.txt": "", "pkg/demo/assets/d.txt": "", "pkg/demo/m.txt": "", "pkg/demo/t.txt": "", "pkg/demo/z.txt": "",
				"pkg/up.txt": "", "pkg/demo/sub/BUILD.bazel": "", "pkg/demo/sub/s.txt": "",
			}, nil)
			file, err := rule.LoadData("BUILD.bazel", args.Rel, []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			l := &rustLang{}
			result := l.GenerateRules(withSubdirs(args))
			if len(l.errors) != 0 {
				t.Fatalf("errors = %v", l.errors)
			}
			got := map[string]string{}
			for _, r := range slices.Concat(result.Gen, file.Rules) {
				if value := r.Attr("compile_data"); value != nil {
					got[r.Name()] = oneLine.Replace(bzl.FormatString(value))
				}
			}
			if got["demo"] != tc.demo || got["demo_test"] != tc.test {
				t.Errorf("compile_data = %v, want demo %s and demo_test %s", got, tc.demo, tc.test)
			}
		})
	}
}

func TestGenerateSetsManifestDirOfTests(t *testing.T) {
	const include = "const A: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/a.txt\"));\n"
	const value = "const D: &str = env!(\"CARGO_MANIFEST_DIR\");\n"
	const written = "rust_test(name = \"api_test\", crate_root = \"tests/api.rs\", rustc_env = %s)\n"
	const crate = "rust_library(name = \"demo\", crate_root = \"src/lib.rs\", rustc_env = {\"MODE\": \"x\"})\n"
	const dir = `"CARGO_MANIFEST_DIR":"$${pwd}/pkg/demo"`
	for _, tc := range []struct {
		name, lib, api, build string
		want                  map[string]string
		refused               []string
	}{
		{name: "no include"},
		{name: "read as a value by the crate", lib: value, want: map[string]string{"demo": `{"CARGO_MANIFEST_DIR":"pkg/demo"}`}},
		{name: "value no longer read", build: "rust_library(name = \"demo\", crate_root = \"src/lib.rs\", rustc_env = {\"CARGO_MANIFEST_DIR\": \"pkg/demo\", \"MODE\": \"x\"})\n", want: map[string]string{"demo": `{"CARGO_MANIFEST_DIR":"pkg/demo","MODE":"x"}`, "demo_test": `{"MODE":"x"}`}},
		{name: "value becomes an include", lib: include, build: "rust_library(name = \"demo\", crate_root = \"src/lib.rs\", rustc_env = {\"CARGO_MANIFEST_DIR\": \"pkg/demo\"})\n", want: map[string]string{"demo_test": "{" + dir + "}"}},
		{name: "included in an integration test", api: include, want: map[string]string{"api_test": "{" + dir + "}"}},
		{name: "included in the crate of a unit test", lib: include, want: map[string]string{"demo_test": "{" + dir + "}"}},
		{name: "also read at run time", api: include + value, refused: []string{"api_test"}},
		{name: "beside other variables", api: include, build: fmt.Sprintf(written, `{"MODE": "x"}`), want: map[string]string{"api_test": "{" + dir + `,"MODE":"x"}`}},
		{name: "no longer possible", api: include + value, refused: []string{"api_test"}, build: fmt.Sprintf(written, `{"CARGO_MANIFEST_DIR": "$${pwd}/pkg/demo", "MODE": "x"}`), want: map[string]string{"api_test": `{"MODE":"x"}`}},
		{name: "written for a macro", build: fmt.Sprintf(written, `{"CARGO_MANIFEST_DIR": "$${pwd}/pkg/demo"}`), want: map[string]string{"api_test": "{" + dir + "}"}},
		{name: "another folder", api: include, build: fmt.Sprintf(written, `{"CARGO_MANIFEST_DIR": "own"}`), want: map[string]string{"api_test": `{"CARGO_MANIFEST_DIR":"own"}`}},
		{name: "computed", api: include, build: fmt.Sprintf(written, "ENV"), want: map[string]string{"api_test": "ENV"}},
		{
			name: "inherited by a self-contained test", lib: include, build: crate + "rust_test(name = \"demo_test\", crate_root = \"src/lib.rs\", rustc_env = {\"CARGO_MANIFEST_DIR\": \"$${pwd}/pkg/demo\", \"MODE\": \"x\"})\n",
			want: map[string]string{"demo": `{"MODE":"x"}`, "demo_test": "{" + dir + `,"MODE":"x"}`},
		},
		{
			name: "added to a self-contained test", lib: include, build: crate + "rust_test(name = \"demo_test\", crate_root = \"src/lib.rs\")\n",
			want: map[string]string{"demo": `{"MODE":"x"}`, "demo_test": "{" + dir + `,"MODE":"x"}`},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := fixture.Args(t, "pkg/demo", map[string]string{
				"pkg/demo/src/lib.rs": tc.lib + "#[cfg(test)]\nmod checks;\n", "pkg/demo/src/checks.rs": "#[test]\nfn t() {}\n",
				"pkg/demo/tests/api.rs": tc.api + "#[test]\nfn t() {}\n", "pkg/demo/a.txt": "",
			}, nil)
			file, err := rule.LoadData("BUILD.bazel", args.Rel, []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			common.TakeSkippedFiles()
			l := &rustLang{}
			result := l.GenerateRules(withSubdirs(args))
			if len(l.errors) != 0 {
				t.Fatalf("errors = %v", l.errors)
			}
			var refused []string
			for _, notice := range common.TakeSkippedFiles() {
				_, rest, _ := strings.Cut(notice.Message, "cannot build rust_test \"")
				name, _, _ := strings.Cut(rest, "\"")
				refused = append(refused, name)
			}
			if !slices.Equal(refused, tc.refused) {
				t.Errorf("refused = %q, want %q", refused, tc.refused)
			}
			merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, l.Kinds(), nil)
			got := make(map[string]string)
			for _, r := range file.Rules {
				if value := r.Attr("rustc_env"); value != nil {
					got[r.Name()] = strings.NewReplacer(",\n}", "}", "\n", "", " ", "").Replace(bzl.FormatString(value))
				}
			}
			if !maps.Equal(got, tc.want) {
				t.Errorf("rustc_env = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestGenerateIncludedFilesOfTheRootPackage(t *testing.T) {
	args := fixture.Args(t, "", map[string]string{
		"Cargo.toml":   "[package]\nname = \"demo\"\nedition = \"2024\"\n",
		"src/lib.rs":   "const A: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/texts/a.txt\"));\n",
		"tests/api.rs": "const A: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/tests/../texts/a.txt\"));\n#[test]\nfn t() {}\n",
		"texts/a.txt":  "",
	}, []string{"Cargo.toml"})
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(args))
	if len(l.errors) != 0 || len(result.Gen) != 2 {
		t.Fatalf("errors = %v and %d rules, want a library and a test", l.errors, len(result.Gen))
	}
	for _, r := range result.Gen {
		if got := r.AttrStrings("compile_data"); !slices.Equal(got, []string{"texts/a.txt"}) {
			t.Errorf("%s: compile_data = %v, want texts/a.txt", r.Name(), got)
		}
		wantDir := ""
		if r.Kind() == testKind {
			wantDir = "$${pwd}"
		}
		dir := ""
		if value, ok := rustcEnvValue(r, common.CargoManifestDirEnv).(*bzl.StringExpr); ok {
			dir = value.Value
		}
		if dir != wantDir {
			t.Errorf("%s: CARGO_MANIFEST_DIR = %q, want %q", r.Name(), dir, wantDir)
		}
	}
}

func TestGenerateRefusesUnequalComputedCompileData(t *testing.T) {
	const crate = "(\n    name = %q,\n    compile_data = select({\"//os:windows\": [%q]}),\n    crate_root = \"src/lib.rs\",\n)\n"
	args := fixture.Args(t, "pkg/demo", map[string]string{"pkg/demo/src/lib.rs": "#[cfg(test)]\nmod checks;\n", "pkg/demo/src/checks.rs": "#[test]\nfn t() {}\n"}, nil)
	file, err := rule.LoadData("BUILD.bazel", args.Rel, []byte("rust_library"+fmt.Sprintf(crate, "demo", "//x:new.txt")+"rust_test"+fmt.Sprintf(crate, "demo_test", "//x:old.txt")))
	if err != nil {
		t.Fatal(err)
	}
	args.File = file
	lang := NewLanguage()
	lang.GenerateRules(withSubdirs(args))
	fixture.WantRefusal(t, fixture.Refusal(t, lang), "make them equal")
}

func TestGenerateKeepsLibraryWithGeneratedSrcs(t *testing.T) {
	f := rule.EmptyFile("BUILD.bazel", "crates/demo")
	gen := rule.NewRule(libraryKind, "demo_tools")
	gen.SetAttr("srcs", []string{":demo_tools_gen"})
	gen.SetAttr("crate_root", ":demo_tools_gen")
	f.Rules = append(f.Rules, gen, rule.NewRule(libraryKind, "old"))
	root := t.TempDir()
	dir := filepath.Join(root, "crates", "demo")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	result := NewLanguage().GenerateRules(withSubdirs(language.GenerateArgs{
		Config: &config.Config{RepoRoot: root},
		Dir:    dir,
		Rel:    "crates/demo",
		File:   f,
	}))
	if len(result.Empty) != 1 || result.Empty[0].Name() != "old" {
		t.Fatalf("empty rules = %v, want only old", result.Empty)
	}
}

func TestGenerateKeepsCrateWrapperOfHandwrittenLibrary(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "tools/guard/guard.rs", "#[cfg(test)]\nmod tests {\n    #[test]\n    fn works() {}\n}\n")
	f := rule.EmptyFile("BUILD.bazel", "tools/guard")
	lib := rule.NewRule(libraryKind, "guard")
	lib.SetAttr("testonly", true)
	lib.SetAttr("srcs", []string{"guard.rs"})
	lib.SetAttr("crate_root", "guard.rs")
	unit := rule.NewRule(testKind, "guard_lib_test")
	unit.SetAttr("size", "small")
	unit.SetAttr("crate", ":guard")
	orphan := rule.NewRule(testKind, "orphan_test")
	orphan.SetAttr("crate", ":gone")
	f.Rules = append(f.Rules, lib, unit, orphan)
	result := NewLanguage().GenerateRules(withSubdirs(language.GenerateArgs{
		Config: &config.Config{RepoRoot: root},
		Dir:    filepath.Join(root, "tools", "guard"),
		Rel:    "tools/guard",
		File:   f,
	}))
	var empty []string
	for _, r := range result.Empty {
		empty = append(empty, r.Name())
	}
	if !slices.Equal(empty, []string{"orphan_test"}) {
		t.Errorf("empty rules = %v, want [orphan_test]", empty)
	}
}

func TestGenerateDeletesOnlyRulesItCouldHaveWritten(t *testing.T) {
	const manifest = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\nbuild = \"build.rs\"\n"
	const source = "pub fn f() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn works() {}\n}\n"
	library := map[string]string{"crates/demo/src/lib.rs": source}
	untested := map[string]string{"crates/demo/src/lib.rs": "pub fn f() {}\n"}
	integration := map[string]string{"crates/demo/src/lib.rs": "pub fn f() {}\n", "crates/demo/tests/it.rs": "#[test]\nfn works() {}\n"}
	binary := map[string]string{"crates/demo/src/main.rs": "fn main() {}\n"}
	script := map[string]string{
		"crates/demo/Cargo.toml": manifest,
		"crates/demo/build.rs":   "fn main() {}\n",
		"crates/demo/src/lib.rs": "pub fn f() {}\n",
	}
	const lib = `rust_library(name = "demo", srcs = ["src/lib.rs"], crate_name = "demo", crate_root = "src/lib.rs", crate_features = ["std"])
`
	const unit = `rust_test(name = "demo_test", crate = ":demo")
`
	const generatedScript = `rust_build_script(name = "demo_build_script", srcs = ["build.rs"], edition = "2021", pkg_name = "demo", use_cc_toolchain = 1, use_default_shell_env = 0, version = "0.1.0")
`
	for _, tc := range []struct {
		name    string
		files   map[string]string
		content string
		stale   []string
	}{
		{"unit test with features", library, lib + unit + `rust_test(name = "extra", crate = ":demo", crate_features = ["x"])`, nil},
		{"unit test with the features of its crate", library, lib + unit + `rust_test(name = "extra", crate = ":demo", crate_features = ["std"])`, nil},
		{"unit test with tags", library, lib + unit + `rust_test(name = "extra", crate = ":demo", tags = ["manual"])`, nil},
		{"unit test for a platform", library, lib + unit + `rust_test(name = "extra", crate = ":demo", target_compatible_with = ["@platforms//os:linux"])`, nil},
		{"copy of the unit test", library, lib + unit + `rust_test(name = "extra", crate = ":demo", deps = [])`, []string{"extra"}},
		{"unit test with its own deps", library, lib + unit + `rust_test(name = "extra", crate = ":demo", deps = ["//alloc"])`, nil},
		{"unit test with its own deps in a crate without tests", untested, lib + `rust_test(name = "extra", crate = ":demo", deps = ["//alloc"])`, nil},
		{"unit test with the deps of the generated one", library, lib + `rust_test(name = "demo_test", crate = ":demo", deps = ["//alloc"])
rust_test(name = "extra", crate = ":demo", deps = ["//alloc"])`, []string{"extra"}},
		{"unit test with its default crate name written out", library, lib + unit + `rust_test(name = "extra", crate = ":demo", crate_name = "extra")`, []string{"extra"}},
		{"unit test that keeps its default crate name", library, lib + unit + `rust_test(
    name = "extra",
    crate = ":demo",
    crate_name = "extra",  # keep
)`, nil},
		{"unit test with its own crate name", library, lib + unit + `rust_test(name = "extra", crate = ":demo", crate_name = "other")`, nil},
		{"generated unit test with deps in a crate without tests", untested, lib + `rust_test(name = "demo_test", crate = ":demo", deps = ["//alloc"])`, []string{"demo_test"}},
		{"separated unit test with deps in a crate without tests", untested, lib + `rust_test(name = "demo_unit_test", crate = ":demo", deps = ["//alloc"])`, []string{"demo_unit_test"}},
		{"two unit tests with other names", library, lib + `rust_test(name = "a", crate = ":demo")
rust_test(name = "b", crate = ":demo")`, nil},
		{"wrapping and self-contained unit tests with other names", library, lib + `rust_test(name = "a", crate = ":demo")
rust_test(name = "b", srcs = ["src/lib.rs"], crate_name = "demo", crate_root = "src/lib.rs")`, nil},
		{"two unit tests beside the generated one", library, lib + unit + `rust_test(name = "a", crate = ":demo")
rust_test(name = "b", crate = ":demo")`, []string{"a", "b"}},
		{"bare copy beside a changed self-contained unit test", library, lib + `rust_test(name = "demo_unit_test", srcs = ["src/lib.rs"], args = ["--nocapture"], crate_root = "src/lib.rs")
rust_test(name = "login_test", srcs = ["src/lib.rs"])`, []string{"login_test"}},
		{"two integration tests with other names", integration, lib + `rust_test(name = "a", srcs = ["tests/it.rs"], crate_root = "tests/it.rs")
rust_test(name = "b", srcs = ["tests/it.rs"], crate_root = "tests/it.rs")`, nil},
		{"two libraries with other names", untested, `rust_library(name = "a", srcs = ["src/lib.rs"], crate_root = "src/lib.rs")
rust_library(name = "b", srcs = ["src/lib.rs"], crate_root = "src/lib.rs")`, nil},
		{"unit test with its own visibility", library, lib + unit + `rust_test(name = "extra", crate = ":demo", visibility = ["//visibility:private"])`, nil},
		{"unit test with the default size written out", library, lib + unit + `rust_test(name = "extra", size = "small", crate = ":demo")`, []string{"extra"}},
		{"unit test that keeps the default size", library, lib + unit + `rust_test(
    name = "extra",
    size = "small",  # keep
    crate = ":demo",
)`, nil},
		{"unit test with its own size", library, lib + unit + `rust_test(name = "extra", size = "large", crate = ":demo")`, nil},
		{"unit test of a crate without tests", untested, lib + unit, []string{"demo_test"}},
		{"unit test with the default size of a crate without tests", untested, lib + `rust_test(name = "demo_test", size = "small", crate = ":demo")`, []string{"demo_test"}},
		{"self-contained unit test that copies its crate", untested, lib + `rust_test(name = "demo_test", srcs = ["src/lib.rs"], coverage_lib = ":demo", crate_features = ["std"], crate_name = "demo", crate_root = "src/lib.rs")`, []string{"demo_test"}},
		{"self-contained unit test with its own features", untested, lib + `rust_test(name = "extra", srcs = ["src/lib.rs"], crate_features = ["x"], crate_name = "demo", crate_root = "src/lib.rs")`, nil},
		{"library with features", untested, lib + `rust_library(name = "extra", srcs = ["src/lib.rs"], crate_features = ["x"], crate_root = "src/lib.rs")`, nil},
		{"unit test of a kept library", untested, lib + `rust_library(name = "extra", srcs = ["src/lib.rs"], crate_features = ["x"], crate_root = "src/lib.rs")
rust_test(name = "extra_test", crate = ":extra")`, nil},
		{"unit test of a deleted crate with the features of another crate", binary, `rust_library(name = "demo", srcs = ["src/lib.rs"], crate_root = "src/lib.rs")
rust_binary(name = "tool", srcs = ["src/main.rs"], crate_features = ["x"], crate_root = "src/main.rs")
rust_test(name = "demo_test", crate = ":demo", crate_features = ["x"])`, []string{"demo"}},
		{"copy of the library", untested, lib + `rust_library(name = "extra", srcs = ["src/lib.rs"], crate_root = "src/lib.rs", visibility = [
    "//visibility:public",
])`, []string{"extra"}},
		{"library with its own deps", untested, lib + `rust_library(name = "extra", srcs = ["src/lib.rs"], crate_root = "src/lib.rs", deps = ["//alloc"])`, nil},
		{"library with its own crate name", untested, lib + `rust_library(name = "extra", srcs = ["src/lib.rs"], crate_name = "other", crate_root = "src/lib.rs")`, nil},
		{"library for another edition", untested, lib + `rust_library(name = "extra", srcs = ["src/lib.rs"], crate_root = "src/lib.rs", edition = "2018")`, nil},
		{"library that lists its source as a label", untested, lib + `rust_library(name = "extra", srcs = [":src/lib.rs"])`, nil},
		{"library for a source outside the crate", map[string]string{"crates/demo/src/lib.rs": "pub fn f() {}\n", "crates/demo/src/other.rs": ""}, lib + `rust_library(name = "extra", srcs = [":src/other.rs"])`, nil},
		{"unit test that selects its crate", library, lib + unit + `rust_test(name = "extra", crate = select({"//conditions:default": ":demo"}))`, nil},
		{"binary with link flags", binary, `rust_binary(name = "demo", srcs = ["src/main.rs"], crate_root = "src/main.rs")
rust_binary(name = "extra", srcs = ["src/main.rs"], crate_root = "src/main.rs", linker_script = "link.ld")`, nil},
		{"copy of a binary in src/bin", map[string]string{"crates/demo/src/bin/tool.rs": "fn main() {}\n"}, `rust_binary(name = "tool", srcs = ["src/bin/tool.rs"], crate_root = "src/bin/tool.rs")
rust_binary(name = "extra", srcs = ["src/bin/tool.rs"], crate_root = "src/bin/tool.rs")`, []string{"extra"}},
		{"build script with features", script, lib + generatedScript + `rust_build_script(name = "extra", srcs = ["build.rs"], crate_features = ["x"], crate_root = "build.rs", pkg_name = "demo")`, nil},
		{"copy of the build script with its defaults written out", script, lib + generatedScript + `rust_build_script(name = "extra", srcs = ["build.rs"], crate_features = [], crate_name = "extra", crate_root = "build.rs", edition = "2021", emit_warnings = True, pkg_name = "demo", use_cc_toolchain = 1, use_default_shell_env = 0, version = "0.1.0")`, []string{"extra"}},
		{"copy of the build script", script, lib + generatedScript + strings.Replace(generatedScript, "demo_build_script", "extra", 1), []string{"extra"}},
		{"binary without its source", library, lib + unit + `rust_binary(name = "gone", srcs = ["src/gone.rs"], crate_root = "src/gone.rs", edition = "2018")
rust_test(name = "gone_test", crate = ":gone")`, []string{"gone", "gone_test"}},
		{"changed binary without its source", library, lib + unit + `rust_binary(name = "gone", srcs = ["src/gone.rs"], crate_root = "src/gone.rs", data = ["x.txt"], tags = ["manual"])
rust_test(name = "gone_test", crate = ":gone")`, nil},
		{"changed test of a binary without its source", library, lib + unit + `rust_binary(name = "gone", srcs = ["src/gone.rs"], crate_root = "src/gone.rs")
rust_test(name = "gone_test", crate = ":gone", tags = ["manual"])`, []string{"gone"}},
		{"binary under a comment without its source", library, lib + unit + `rust_binary(
    name = "gone",
    # ours
    srcs = ["src/gone.rs"],
    crate_root = "src/gone.rs",
)`, nil},
		{"binary without its crate root", library, lib + unit + `rust_binary(name = "gone", srcs = ["src/gone.rs", "src/lib.rs"], crate_root = "src/gone.rs")`, []string{"gone"}},
		{"binary of another module without its crate root", map[string]string{"crates/demo/src/lib.rs": source, "crates/demo/src/other.rs": ""}, lib + unit + `rust_binary(name = "gone", srcs = ["src/gone.rs", "src/other.rs"], crate_root = "src/gone.rs")`, []string{"gone"}},
		{"library of another module without its crate root", map[string]string{"crates/demo/src/lib.rs": source, "crates/demo/src/other.rs": ""}, lib + unit + `rust_library(name = "extra", srcs = ["src/gone.rs", "src/other.rs"], crate_root = "src/gone.rs")`, nil},
		{"library named by its crate name without its crate root", map[string]string{"crates/demo/src/lib.rs": source, "crates/demo/src/other.rs": ""}, lib + unit + `rust_library(name = "extra", srcs = ["src/gone.rs", "src/other.rs"], crate_name = "extra", crate_root = "src/gone.rs")`, []string{"extra"}},
		{"integration test without its crate root", map[string]string{"crates/demo/src/lib.rs": source, "crates/demo/src/other.rs": ""}, lib + unit + `rust_test(name = "gone_test", srcs = ["src/other.rs", "tests/gone.rs"], crate_root = "tests/gone.rs")`, []string{"gone_test"}},
		{"binary of a directory without its crate root", map[string]string{"crates/demo/src/lib.rs": source, "crates/demo/src/other.rs": ""}, lib + unit + `rust_binary(name = "gone", srcs = ["src/bin/gone/main.rs", "src/other.rs"])`, []string{"gone"}},
		{"library of the package without its crate root", map[string]string{"crates/demo/src/main.rs": "fn main() {}\n", "crates/demo/src/other.rs": ""}, `rust_library(name = "demo", srcs = ["src/lib.rs", "src/other.rs"])`, []string{"demo"}},
		{"library of a Cargo package without its crate root", map[string]string{"crates/demo/Cargo.toml": "[package]\nname = \"acme-demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n", "crates/demo/src/main.rs": "fn main() {}\n", "crates/demo/src/other.rs": ""}, `rust_library(name = "acme_demo", srcs = ["src/lib.rs", "src/other.rs"], edition = "2021")`, []string{"acme_demo"}},
		{"build script without its crate root", map[string]string{"crates/demo/src/lib.rs": source, "crates/demo/src/other.rs": ""}, lib + unit + `rust_build_script(name = "acme_build_script", srcs = ["build.rs", "src/other.rs"], crate_root = "build.rs", pkg_name = "acme")`, []string{"acme_build_script"}},
		{"changed binary without its crate root", library, lib + unit + `rust_binary(name = "gone", srcs = ["src/gone.rs", "src/lib.rs"], crate_root = "src/gone.rs", tags = ["manual"])`, nil},
		{"library of a source from a macro", library, lib + unit + `write_rust(name = "gen")
rust_library(name = "extra", srcs = ["gen.rs"], data = ["x.txt"])
rust_test(name = "extra_test", crate = ":extra")`, nil},
		{"plain library without its source beside a macro", library, lib + unit + `write_rust(name = "gen")
rust_library(name = "gone", srcs = ["gone.rs"], crate_root = "gone.rs")`, []string{"gone"}},
		{"unit test without its extra source", library, lib + unit + `rust_test(name = "extra", srcs = ["src/gone.rs"], crate = ":demo", tags = ["manual"])`, nil},
		{"unit test of a crate from a macro", library, lib + unit + `rust_test(name = "extra", crate = ":from_macro", crate_features = ["x"])`, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			f, err := rule.LoadData("BUILD.bazel", "crates/demo", []byte(tc.content))
			if err != nil {
				t.Fatal(err)
			}
			var stale []string
			for _, r := range generateExisting(t, tc.files, f.Rules).Empty {
				stale = append(stale, r.Name())
			}
			if !slices.Equal(stale, tc.stale) {
				t.Errorf("stale rules = %v, want %v", stale, tc.stale)
			}
		})
	}
}

func TestGenerateDropsDeletedSourcesOfKeptRules(t *testing.T) {
	files := map[string]string{
		"crates/demo/src/lib.rs":   "pub fn f() {}\n",
		"crates/demo/src/other.rs": "",
	}
	const lib = `rust_library(name = "demo", srcs = ["src/lib.rs"], crate_name = "demo", crate_root = "src/lib.rs")
`
	for _, tc := range []struct {
		name    string
		content string
		want    []string
	}{
		{"deleted module", `rust_test(name = "extra", srcs = ["src/lib.rs", "src/tests.rs"], tags = ["manual"])`, []string{"src/lib.rs"}},
		{"deleted module listed as a label", `rust_test(name = "extra", srcs = ["src/lib.rs", ":src/tests.rs"], tags = ["manual"])`, []string{"src/lib.rs", ":src/tests.rs"}},
		{"deleted module of a source outside the crate", `rust_library(name = "extra", srcs = ["src/other.rs", "src/tests.rs"], crate_root = "src/other.rs")`, []string{"src/other.rs"}},
		{"deleted extra source of a unit test", `rust_test(name = "extra", srcs = ["src/tests.rs"], crate = ":demo", tags = ["manual"])`, []string{}},
		{"deleted crate root", `rust_library(name = "extra", srcs = ["src/other.rs", "src/tests.rs"], crate_root = "src/tests.rs")`, []string{"src/other.rs", "src/tests.rs"}},
		{"kept entry", `rust_test(name = "extra", srcs = [
    "src/lib.rs",
    "src/tests.rs",  # keep
], tags = ["manual"])`, []string{"src/lib.rs", "src/tests.rs"}},
		{"source from another package", `rust_test(name = "extra", srcs = ["src/lib.rs", "//other:tests.rs"], tags = ["manual"])`, []string{"src/lib.rs", "//other:tests.rs"}},
		{"output of a rule", `genrule(name = "gen", outs = ["src/tests.rs"])
rust_test(name = "extra", srcs = ["src/lib.rs", "src/tests.rs"], tags = ["manual"])`, []string{"src/lib.rs", "src/tests.rs"}},
		{"possible output of a macro", `write_rust(name = "gen")
rust_test(name = "extra", srcs = ["src/lib.rs", "src/tests.rs"], tags = ["manual"])`, []string{"src/lib.rs", "src/tests.rs"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			f, err := rule.LoadData("BUILD.bazel", "crates/demo", []byte(lib+tc.content))
			if err != nil {
				t.Fatal(err)
			}
			if empty := generateExisting(t, files, f.Rules).Empty; len(empty) != 0 {
				t.Fatalf("%s(%s) is stale", empty[0].Kind(), empty[0].Name())
			}
			if got := f.Rules[len(f.Rules)-1].AttrStrings("srcs"); !slices.Equal(got, tc.want) {
				t.Errorf("srcs = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestGenerateAdoptsOneOfSeveralLibraries(t *testing.T) {
	files := map[string]string{
		"crates/demo/src/lib.rs": "pub fn f() {}\n#[test]\nfn works() {}\n",
	}
	const (
		first   = `rust_library(name = "first", srcs = ["src/lib.rs"], crate_features = ["x"], crate_root = "src/lib.rs")` + "\n"
		second  = `rust_library(name = "second", srcs = ["src/lib.rs"], crate_root = "src/lib.rs")` + "\n"
		named   = `rust_library(name = "demo", srcs = ["src/lib.rs"], crate_features = ["y"], crate_root = "src/lib.rs")` + "\n"
		refusal = "rust: crates/demo: demo_test: src/lib.rs is in rust_library targets first, second, and none is named demo; keep it in one, or give one that name"
	)
	for _, tc := range []struct{ name, content, lib, fail string }{
		{"the generated name wins", first + named, "demo", ""},
		{"the library that a test names", first + second + `rust_test(name = "check", crate = ":first")`, "first", ""},
		{"the other library that a test names", first + second + `rust_test(name = "check", crate = ":second")`, "second", ""},
		{"no conventional name", first + second, "", refusal},
		{"a unit test of a missing library", first + second + `rust_test(name = "demo_test", size = "small", crate = ":demo")`, "", refusal},
	} {
		t.Run(tc.name, func(t *testing.T) {
			f, err := rule.LoadData("BUILD.bazel", "crates/demo", []byte(tc.content))
			if err != nil {
				t.Fatal(err)
			}
			l, _, result := runExisting(t, files, f.Rules)
			if tc.fail != "" {
				if len(l.errors) != 1 || l.errors[0].Message != tc.fail || len(result.Gen) != 0 {
					t.Fatalf("errors = %v, generated %d rules, want %q", l.errors, len(result.Gen), tc.fail)
				}
				return
			}
			gen := conventional(result)
			if len(l.errors) != 0 || len(result.Empty) != 0 || len(gen) != 2 {
				t.Fatalf("generated %d rules, removed %d (errors %v), want a library and its unit test", len(gen), len(result.Empty), l.errors)
			}
			if got := gen[0].Name(); got != tc.lib {
				t.Errorf("library = %q, want %q", got, tc.lib)
			}
			if got := gen[1].AttrString("crate"); got != ":"+tc.lib {
				t.Errorf("unit test crate = %q, want %q", got, ":"+tc.lib)
			}
		})
	}
}

func TestDependentsOfSeveralLibrariesKeepTheListedOne(t *testing.T) {
	const libraries = `rust_library(name = "first", srcs = ["src/lib.rs"], crate_features = ["x"], crate_name = "demo")
rust_library(name = "second", srcs = ["src/lib.rs"], crate_name = "demo")
`
	for _, tc := range []struct{ name, build, want, fail string }{
		{"a listed library", `rust_binary(name = "tool", srcs = ["src/bin/tool.rs"], deps = [":first"])`, "first", ""},
		{"no listed library", "", "", "rust: crates/demo: tool: src/lib.rs is in rust_library targets first, second, and none is named demo; keep it in one, or give one that name"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			f, err := rule.LoadData("BUILD.bazel", "crates/demo", []byte(libraries+tc.build))
			if err != nil {
				t.Fatal(err)
			}
			l, _, result := runExisting(t, map[string]string{
				"crates/demo/Cargo.toml":      "[package]\nname = \"demo\"\nedition = \"2021\"\n",
				"crates/demo/src/lib.rs":      "pub fn f() {}\n",
				"crates/demo/src/bin/tool.rs": "fn main() { demo::f(); }\n",
			}, f.Rules)
			if tc.fail != "" {
				if len(l.errors) != 1 || l.errors[0].Message != tc.fail {
					t.Fatalf("errors = %v, want %q", l.errors, tc.fail)
				}
				return
			}
			got := ""
			for i, r := range result.Gen {
				if r.Name() == "tool" {
					got = common.MustAs[targetImports](result.Imports[i]).siblingLib
				}
			}
			if len(l.errors) != 0 || got != tc.want {
				t.Errorf("tool links %q (errors %v), want %q", got, l.errors, tc.want)
			}
		})
	}
}

func TestExistingDepsComeFromTheAdoptedRule(t *testing.T) {
	f, err := rule.LoadData("BUILD.bazel", "crates/demo", []byte(`rust_library(name = "extra", srcs = ["src/lib.rs"], crate_features = ["x"], deps = ["@crates//serde"])
rust_library(name = "demo", srcs = ["src/lib.rs"], deps = ["@crates//log"])`))
	if err != nil {
		t.Fatal(err)
	}
	r := rule.NewRule(libraryKind, "demo")
	r.SetAttr("crate_root", "src/lib.rs")
	args := language.GenerateArgs{Config: &config.Config{RepoRoot: t.TempDir()}, Rel: "crates/demo", File: f}
	if got := plainStrings(existingDeps(args, crateDefaults{edition: rulesDxEdition}, r)); !slices.Equal(got, []string{"@crates//log"}) {
		t.Errorf("deps = %q, want the deps of the rule with the same name", got)
	}
}

func TestGenerateAdoptsHandwrittenNames(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "crates/demo/src/main.rs", "#[test]\nfn works() {}\n")
	f := rule.EmptyFile("BUILD.bazel", "crates/demo")
	bin := rule.NewRule(binaryKind, "tool")
	bin.SetAttr("crate_root", "src/main.rs")
	unit := rule.NewRule(testKind, "tool_unit")
	unit.SetAttr("crate", ":tool")
	f.Rules = append(f.Rules, bin, unit)
	result := NewLanguage().GenerateRules(withSubdirs(language.GenerateArgs{
		Config: &config.Config{RepoRoot: root},
		Dir:    filepath.Join(root, "crates", "demo"),
		Rel:    "crates/demo",
		File:   f,
	}))
	if len(result.Gen) < 2 {
		t.Fatalf("generated %d rules, want at least 2", len(result.Gen))
	}
	if result.Gen[0].Kind() != binaryKind || result.Gen[0].Name() != "tool" {
		t.Errorf("binary = %s(%s), want rust_binary(tool)", result.Gen[0].Kind(), result.Gen[0].Name())
	}
	if result.Gen[1].Kind() != testKind || result.Gen[1].Name() != "tool_unit" || result.Gen[1].AttrString("crate") != ":tool" {
		t.Errorf("unit test = %s(%s) crate=%q, want rust_test(tool_unit) crate=:tool", result.Gen[1].Kind(), result.Gen[1].Name(), result.Gen[1].AttrString("crate"))
	}
	for _, empty := range result.Empty {
		if empty.Name() == "tool" || empty.Name() == "tool_unit" {
			t.Errorf("handwritten %s(%s) marked stale", empty.Kind(), empty.Name())
		}
	}
}

func TestEffectiveCrateRoot(t *testing.T) {
	newRule := func(kind, name string, attrs map[string]any) *rule.Rule {
		r := rule.NewRule(kind, name)
		for k, v := range attrs {
			r.SetAttr(k, v)
		}
		return r
	}
	noHarness := newRule(testKind, "t", map[string]any{"srcs": []string{"src/lib.rs", "src/main.rs"}})
	noHarness.SetAttr("use_libtest_harness", &bzl.Ident{Name: "False"})
	for _, tc := range []struct {
		name string
		r    *rule.Rule
		want string
	}{
		{"explicit", newRule(libraryKind, "a", map[string]any{"crate_root": "x.rs", "srcs": []string{"src/lib.rs"}}), "x.rs"},
		{"single src", newRule(libraryKind, "a", map[string]any{"srcs": []string{"src/other.rs"}}), "src/other.rs"},
		{"shortest lib.rs", newRule(libraryKind, "a", map[string]any{"srcs": []string{"src/a/lib.rs", "src/lib.rs", "src/run.rs"}}), "src/lib.rs"},
		{"binary main.rs", newRule(binaryKind, "a", map[string]any{"srcs": []string{"src/lib.rs", "src/main.rs"}}), "src/main.rs"},
		{"test lib.rs", newRule(testKind, "a", map[string]any{"srcs": []string{"src/lib.rs", "src/main.rs"}}), "src/lib.rs"},
		{"test without harness", noHarness, "src/main.rs"},
		{"rule name", newRule(libraryKind, "tool", map[string]any{"srcs": []string{"tool.rs", "util.rs"}}), "tool.rs"},
		{"crate name", newRule(libraryKind, "tool", map[string]any{"crate_name": "core", "srcs": []string{"core.rs", "util.rs"}}), "core.rs"},
		{"no root", newRule(libraryKind, "a", map[string]any{"srcs": []string{"x.rs", "y.rs"}}), ""},
		{"crate wrapper", newRule(testKind, "a", map[string]any{"crate": ":lib", "srcs": []string{"extra.rs"}}), ""},
		{"glob srcs", newRule(libraryKind, "a", map[string]any{"srcs": &bzl.CallExpr{X: &bzl.Ident{Name: "glob"}}}), ""},
	} {
		if got := effectiveCrateRoot(tc.r); got != tc.want {
			t.Errorf("%s: effectiveCrateRoot = %q, want %q", tc.name, got, tc.want)
		}
	}
}

func conventional(result language.GenerateResult) []*rule.Rule {
	var rules []*rule.Rule
	for i, r := range result.Gen {
		if _, adopted := result.Imports[i].(writtenImports); !adopted {
			rules = append(rules, r)
		}
	}
	return rules
}

func generateExisting(t *testing.T, files map[string]string, existing []*rule.Rule) language.GenerateResult {
	t.Helper()
	l, args, result := runExisting(t, files, existing)
	if len(l.errors) != 0 {
		t.Fatalf("errors = %v", l.errors)
	}
	fixture.CheckUnedited(t, l, args, result.Gen)
	return result
}

func runExisting(t *testing.T, files map[string]string, existing []*rule.Rule) (*rustLang, language.GenerateArgs, language.GenerateResult) {
	t.Helper()
	root := t.TempDir()
	var regular []string
	for _, name := range slices.Sorted(maps.Keys(files)) {
		fixture.Write(t, root, name, files[name])
		if rel, ok := strings.CutPrefix(name, "crates/demo/"); ok && !strings.Contains(rel, "/") {
			regular = append(regular, rel)
		}
	}
	var f *rule.File
	if existing != nil {
		f = rule.EmptyFile("BUILD.bazel", "crates/demo")
		for _, r := range existing {
			r.Insert(f)
		}
		f.Sync()
	}
	l := &rustLang{}
	args := withSubdirs(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "crates", "demo"),
		Rel:          "crates/demo",
		File:         f,
		RegularFiles: regular,
	})
	return l, args, l.GenerateRules(args)
}

func TestGenerateAdoptsRuleWithoutCrateRoot(t *testing.T) {
	lib := rule.NewRule(libraryKind, "dx_demo")
	lib.SetAttr("srcs", []string{"src/lib.rs", "src/run.rs", "src/run_tests.rs"})
	unit := rule.NewRule(testKind, "dx_demo_test")
	unit.SetAttr("crate", ":dx_demo")
	result := generateExisting(t, map[string]string{
		"crates/demo/src/lib.rs":       "mod run;\n#[cfg(test)]\nmod run_tests;\n",
		"crates/demo/src/run.rs":       "pub fn run() {}\n",
		"crates/demo/src/run_tests.rs": "#[test]\nfn works() {}\n",
	}, []*rule.Rule{lib, unit})
	if len(result.Gen) != 2 {
		t.Fatalf("generated %d rules, want 2", len(result.Gen))
	}
	gotLib, gotTest := result.Gen[0], result.Gen[1]
	if gotLib.Name() != "dx_demo" || gotLib.Attr("crate_name") != nil {
		t.Errorf("library = %s crate_name=%q, want dx_demo without crate_name", gotLib.Name(), gotLib.AttrString("crate_name"))
	}
	if gotTest.Name() != "dx_demo_test" || gotTest.AttrString("crate_name") != "dx_demo" || unitTestOf(gotTest) != "dx_demo" {
		t.Errorf("unit test = %s crate_name=%q of=%q, want dx_demo_test crate_name=dx_demo", gotTest.Name(), gotTest.AttrString("crate_name"), unitTestOf(gotTest))
	}
	for _, empty := range result.Empty {
		t.Errorf("%s(%s) marked stale", empty.Kind(), empty.Name())
	}
}

func TestGenerateKeepsExistingCrateName(t *testing.T) {
	binary := map[string]string{"crates/demo/src/main.rs": "fn main() {}\n"}
	library := map[string]string{"crates/demo/src/lib.rs": "pub fn f() {}\n"}
	for _, tc := range []struct {
		name      string
		files     map[string]string
		existing  func() []*rule.Rule
		wantName  string
		wantCrate string
	}{
		{"binary with crate_name", binary, func() []*rule.Rule {
			r := rule.NewRule(binaryKind, "dx_runtime")
			r.SetAttr("srcs", []string{"src/main.rs"})
			r.SetAttr("crate_name", "dx_runtime")
			return []*rule.Rule{r}
		}, "dx_runtime", "dx_runtime"},
		{"library without crate_name", library, func() []*rule.Rule {
			r := rule.NewRule(libraryKind, "dx_bench_report")
			r.SetAttr("srcs", []string{"src/lib.rs"})
			r.SetAttr("crate_root", "src/lib.rs")
			return []*rule.Rule{r}
		}, "dx_bench_report", ""},
		{"explicit crate_name", library, func() []*rule.Rule {
			r := rule.NewRule(libraryKind, "dx_sancov")
			r.SetAttr("srcs", []string{"src/lib.rs"})
			r.SetAttr("crate_name", "dx_sancov")
			r.SetAttr("crate_root", "src/lib.rs")
			return []*rule.Rule{r}
		}, "dx_sancov", "dx_sancov"},
		{"no BUILD file", library, func() []*rule.Rule { return nil }, "demo", ""},
		{"cargo package", map[string]string{
			"crates/demo/Cargo.toml": "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
			"crates/demo/src/lib.rs": "pub fn f() {}\n",
		}, func() []*rule.Rule {
			r := rule.NewRule(libraryKind, "dx_demo")
			r.SetAttr("srcs", []string{"src/lib.rs"})
			r.SetAttr("crate_root", "src/lib.rs")
			return []*rule.Rule{r}
		}, "dx_demo", "demo"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			result := generateExisting(t, tc.files, tc.existing())
			if len(result.Gen) == 0 {
				t.Fatal("generated no rules")
			}
			got := result.Gen[0]
			if got.Name() != tc.wantName || got.AttrString("crate_name") != tc.wantCrate {
				t.Errorf("rule = %s crate_name=%q, want %s crate_name=%q", got.Name(), got.AttrString("crate_name"), tc.wantName, tc.wantCrate)
			}
		})
	}
}

func TestGenerateWritesNoDefaults(t *testing.T) {
	const module = "pub fn f() {}\n"
	for _, tc := range []struct {
		name  string
		files map[string]string
		build string
		want  map[string]string
	}{
		{"one source", map[string]string{"src/lib.rs": module}, "", map[string]string{}},
		{"a library with modules", map[string]string{"src/lib.rs": "mod a;\n", "src/a.rs": module}, "", map[string]string{}},
		{"a module named lib.rs above the root", map[string]string{"src/lib.rs": "#[path = \"../lib.rs\"]\nmod a;\n", "lib.rs": module, "Cargo.toml": "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"}, "\n", map[string]string{"crate_root": "\"src/lib.rs\""}},
		{"a binary with modules", map[string]string{"src/main.rs": "mod a;\nfn main() {}\n", "src/a.rs": module}, "", map[string]string{"crate_root": "\"src/main.rs\""}},
		{"another crate name", map[string]string{"src/lib.rs": module}, `rust_library(name = "demo", srcs = ["src/lib.rs"], crate_name = "other")`, map[string]string{"crate_name": "\"other\""}},
		{"defaults written by hand", map[string]string{"src/lib.rs": module}, `rust_library(name = "demo", srcs = ["src/lib.rs"], crate_name = "demo", crate_root = "src/lib.rs")`, map[string]string{"crate_name": "\"demo\"", "crate_root": "\"src/lib.rs\""}},
		{"a source that someone kept", map[string]string{"src/lib.rs": module}, `rust_library(name = "demo", srcs = [
    "gen.rs",  # keep
])`, map[string]string{"crate_root": "\"src/lib.rs\""}},
		{"sources that differ by platform", map[string]string{"src/lib.rs": module}, `rust_library(name = "demo", srcs = ["src/lib.rs"] + select({"//os:x": ["x.rs"]}))`, map[string]string{"crate_root": "\"src/lib.rs\""}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := make(map[string]string, len(tc.files))
			for name, content := range tc.files {
				files["crates/demo/"+name] = content
			}
			var listed []string
			if tc.files["Cargo.toml"] != "" {
				listed = []string{"Cargo.toml"}
			}
			args := fixture.Args(t, "crates/demo", files, listed)
			if tc.build != "" {
				file, err := rule.LoadData("BUILD.bazel", args.Rel, []byte(tc.build))
				if err != nil {
					t.Fatal(err)
				}
				args.File = file
			}
			l := &rustLang{}
			args.Config.Exts = map[string]any{}
			l.Configure(args.Config, args.Rel, args.File)
			result := l.GenerateRules(withSubdirs(args))
			if len(l.errors) != 0 || len(result.Gen) == 0 {
				t.Fatalf("generated %d rules, errors %v", len(result.Gen), l.errors)
			}
			for _, attr := range []string{"crate_name", "crate_root"} {
				got := ""
				if value := result.Gen[0].Attr(attr); value != nil {
					got = bzl.FormatString(value)
				}
				if got != tc.want[attr] {
					t.Errorf("%s = %s, want %s", attr, got, tc.want[attr])
				}
			}
		})
	}
}

func TestDefaultsAreWhatTheRulesCompile(t *testing.T) {
	content, err := os.ReadFile("tests/built_crates.json")
	if err != nil {
		t.Fatal(err)
	}
	var crates []struct {
		Kind              string   `json:"kind"`
		Name              string   `json:"name"`
		CrateName         string   `json:"crate_name"`
		Srcs              []string `json:"srcs"`
		UseLibtestHarness *bool    `json:"use_libtest_harness"`
		BuiltName         string   `json:"built_name"`
		BuiltRoot         string   `json:"built_root"`
	}
	if err = json.Unmarshal(content, &crates); err != nil {
		t.Fatal(err)
	}
	kinds := []string{moduleSrcsKind}
	for _, crate := range crates {
		kinds = append(kinds, crate.Kind)
		r := rule.NewRule(crate.Kind, crate.Name)
		r.SetAttr("srcs", crate.Srcs)
		if crate.CrateName != "" {
			r.SetAttr("crate_name", crate.CrateName)
		}
		if crate.UseLibtestHarness != nil {
			r.SetAttr("use_libtest_harness", *crate.UseLibtestHarness)
		}
		if name, root := effectiveCrateName(r), effectiveCrateRoot(r); name != crate.BuiltName || root != crate.BuiltRoot {
			t.Errorf("%s(%s) = crate %s of %s, compiled as %s of %s", crate.Kind, crate.Name, name, root, crate.BuiltName, crate.BuiltRoot)
		}
	}
	for kind := range rustKinds {
		if !slices.Contains(kinds, kind) {
			t.Errorf("tests/BUILD.bazel builds no %s", kind)
		}
	}
}

func TestGenerateMigratesUnitTestShape(t *testing.T) {
	generate := func(t *testing.T, lib string, existing ...*rule.Rule) language.GenerateResult {
		t.Helper()
		root := t.TempDir()
		fixture.Write(t, root, "crates/demo/src/lib.rs", lib)
		fixture.Write(t, root, "crates/demo/src/tests.rs", "#[test]\nfn works() {}\n")
		f := rule.EmptyFile("BUILD.bazel", "crates/demo")
		f.Rules = append(f.Rules, existing...)
		l := &rustLang{}
		result := l.GenerateRules(withSubdirs(language.GenerateArgs{
			Config: &config.Config{RepoRoot: root},
			Dir:    filepath.Join(root, "crates", "demo"),
			Rel:    "crates/demo",
			File:   f,
		}))
		if len(l.errors) != 0 {
			t.Fatalf("errors = %v", l.errors)
		}
		return result
	}
	t.Run("crate wrapper to self-contained", func(t *testing.T) {
		lib := rule.NewRule(libraryKind, "demo_lib")
		lib.SetAttr("crate_root", "src/lib.rs")
		unit := rule.NewRule(testKind, "demo_unit")
		unit.SetAttr("crate", ":demo_lib")
		result := generate(t, "#[cfg(test)] mod tests;\n", lib, unit)
		if len(result.Gen) != 2 || result.Gen[0].Name() != "demo_lib" {
			t.Fatalf("generated = %+v", result.Gen)
		}
		test := result.Gen[1]
		if test.Name() != "demo_unit" || test.Attr("crate") != nil || effectiveCrateRoot(test) != "src/lib.rs" || unitTestOf(test) != "demo_lib" {
			t.Errorf("unit test = %s crate=%q root=%q of=%q, want demo_unit self-contained", test.Name(), test.AttrString("crate"), effectiveCrateRoot(test), unitTestOf(test))
		}
		if got := test.AttrString("coverage_lib"); got != ":demo_lib" {
			t.Errorf("coverage_lib = %q, want :demo_lib", got)
		}
		for _, empty := range result.Empty {
			t.Errorf("%s(%s) marked stale", empty.Kind(), empty.Name())
		}
	})
	t.Run("self-contained to crate wrapper", func(t *testing.T) {
		lib := rule.NewRule(libraryKind, "demo_lib")
		lib.SetAttr("crate_root", "src/lib.rs")
		lib.SetAttr("crate_name", "demo")
		unit := rule.NewRule(testKind, "demo_unit")
		unit.SetAttr("crate_root", "src/lib.rs")
		unit.SetAttr("crate_name", "demo")
		unit.SetAttr("srcs", []string{"src/lib.rs"})
		result := generate(t, "#[cfg(test)]\nmod tests {\n    #[test]\n    fn works() {}\n}\n", lib, unit)
		if len(result.Gen) != 2 {
			t.Fatalf("generated = %+v", result.Gen)
		}
		test := result.Gen[1]
		if test.Name() != "demo_unit" || test.AttrString("crate") != ":demo_lib" {
			t.Errorf("unit test = %s crate=%q, want demo_unit crate=:demo_lib", test.Name(), test.AttrString("crate"))
		}
		if test.Attr("coverage_lib") != nil {
			t.Errorf("crate= wrapper got coverage_lib %q", test.AttrString("coverage_lib"))
		}
		for _, empty := range result.Empty {
			t.Errorf("%s(%s) marked stale", empty.Kind(), empty.Name())
		}
	})
}

func TestSelfContainedUnitTestInheritsCrateAttrs(t *testing.T) {
	setup := func(features []string) (*rule.File, []*rule.Rule) {
		f := rule.EmptyFile("BUILD.bazel", "pkg")
		lib := rule.NewRule(libraryKind, "demo")
		lib.SetAttr("crate_features", []string{"std"})
		lib.SetAttr("rustc_env", map[string]string{"K": "v"})
		lib.SetAttr("deps", []string{"//hand:dep"})
		f.Rules = append(f.Rules, lib)
		if features != nil {
			old := rule.NewRule(testKind, "demo_test")
			old.SetAttr("crate_features", features)
			f.Rules = append(f.Rules, old)
		}
		gen := unitTestRule("demo_test", "demo", "demo", "pkg/src/lib.rs", map[string]*FileFacts{"pkg/src/lib.rs": {}}, "pkg", true)
		wrapper := unitTestRule("demo_test", "demo", "demo", "pkg/src/lib.rs", nil, "pkg", false)
		return f, []*rule.Rule{gen, wrapper}
	}
	f, gen := setup(nil)
	crates, err := inheritCrateAttrs(f, gen, nil)
	if err != nil {
		t.Fatal(err)
	}
	if crates[gen[0]] != f.Rules[0] || crates[gen[1]] != nil {
		t.Errorf("crates = %v, want the library for the self-contained test only", crates)
	}
	if got := strings.Join(gen[0].AttrStrings("crate_features"), ","); got != "std" || gen[0].Attr("rustc_env") == nil {
		t.Errorf("self-contained crate_features = %q rustc_env = %v, want copied from the crate", got, gen[0].Attr("rustc_env"))
	}
	if gen[1].Attr("crate_features") != nil {
		t.Errorf("crate= wrapper got crate_features copied")
	}
	f, gen = setup([]string{"std"})
	if _, inheritErr := inheritCrateAttrs(f, gen, nil); inheritErr != nil {
		t.Errorf("equal value rejected: %v", inheritErr)
	}
	f, gen = setup([]string{"alloc"})
	if _, inheritErr := inheritCrateAttrs(f, gen, nil); inheritErr == nil || !strings.Contains(inheritErr.Error(), "crate_features") {
		t.Errorf("mismatch error = %v, want a crate_features error", inheritErr)
	}
}

func TestGenerateCargoSplitsTestOnlyModules(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "MODULE.bazel", cratesModule)
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"app\"\nedition = \"2021\"\n[dependencies]\nlocal = { path = \"../local\" }\n[dev-dependencies]\ndevlocal = { path = \"../devlocal\" }\n")
	fixture.Write(t, root, "src/lib.rs", "use local::X;\n#[cfg(test)] mod tests;\n")
	fixture.Write(t, root, "src/tests.rs", "use devlocal::Y;\n#[test]\nfn t() {}\n")
	fixture.Write(t, root, "src/main.rs", "use app as _;\n#[cfg(test)] mod main_tests;\nfn main() {}\n")
	fixture.Write(t, root, "src/main_tests.rs", "#[test]\nfn t() {}\n")
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}})))
	if len(l.errors) != 0 {
		t.Fatalf("generation errors = %v", l.errors)
	}
	byName := make(map[string]int)
	for i, r := range result.Gen {
		byName[r.Kind()+":"+r.Name()] = i
	}
	lib, ok := byName[libraryKind+":app_lib"]
	if !ok {
		t.Fatalf("no library: %v", byName)
	}
	if got := strings.Join(result.Gen[lib].AttrStrings("srcs"), ","); got != "src/lib.rs" {
		t.Errorf("library srcs = %q, want src/lib.rs", got)
	}
	libTest := result.Gen[byName[testKind+":app_test"]]
	if libTest.Attr("crate") != nil || strings.Join(libTest.AttrStrings("srcs"), ",") != "src/lib.rs,src/tests.rs" ||
		libTest.AttrString("crate_name") != "app" || libTest.AttrString("edition") != "2021" {
		t.Errorf("library unit test = crate=%q srcs=%v name=%q edition=%q", libTest.AttrString("crate"), libTest.AttrStrings("srcs"), libTest.AttrString("crate_name"), libTest.AttrString("edition"))
	}
	if got := libTest.AttrString("coverage_lib"); got != ":app_lib" {
		t.Errorf("library unit test coverage_lib = %q, want :app_lib", got)
	}
	imports := common.MustAs[targetImports](result.Imports[byName[testKind+":app_test"]])
	if strings.Join(imports.production, ",") != "local" || strings.Join(imports.test, ",") != "devlocal" || strings.Join(imports.mirrorPaths, ",") != "devlocal,local" {
		t.Errorf("library unit test imports = %+v", imports)
	}
	var binName string
	for key, i := range byName {
		if strings.HasPrefix(key, binaryKind+":") {
			binName = result.Gen[i].Name()
		}
	}
	bin := result.Gen[byName[binaryKind+":"+binName]]
	if got := strings.Join(bin.AttrStrings("srcs"), ","); got != "src/main.rs" {
		t.Errorf("binary srcs = %q, want src/main.rs", got)
	}
	binTestIndex, ok := byName[testKind+":"+common.UnitTestName(common.BinaryName(binName))]
	if !ok {
		t.Fatalf("no binary unit test: %v", byName)
	}
	binTest := result.Gen[binTestIndex]
	if binTest.Attr("crate") != nil || strings.Join(binTest.AttrStrings("srcs"), ",") != "src/main.rs,src/main_tests.rs" {
		t.Errorf("binary unit test = crate=%q srcs=%v", binTest.AttrString("crate"), binTest.AttrStrings("srcs"))
	}
	if binTest.Attr("coverage_lib") != nil {
		t.Errorf("binary unit test coverage_lib = %q, want none", binTest.AttrString("coverage_lib"))
	}
	if got := common.MustAs[targetImports](result.Imports[binTestIndex]).siblingLib; got != "app_lib" {
		t.Errorf("binary unit test sibling = %q, want app_lib", got)
	}
}

func TestGenerateCargoProcMacroKeepsCrateWrapper(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"mac\"\n[lib]\nproc-macro = true\n")
	fixture.Write(t, root, "src/lib.rs", "#[cfg(test)] mod tests;\n")
	fixture.Write(t, root, "src/tests.rs", "#[test]\nfn t() {}\n")
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}})))
	if len(l.errors) != 0 {
		t.Fatalf("generation errors = %v", l.errors)
	}
	for _, r := range result.Gen {
		switch r.Kind() {
		case procMacroKind:
			if got := strings.Join(r.AttrStrings("srcs"), ","); got != "src/lib.rs,src/tests.rs" {
				t.Errorf("proc-macro srcs = %q, want test module kept", got)
			}
		case testKind:
			if r.AttrString("crate") != ":mac" || r.Attr("srcs") != nil {
				t.Errorf("proc-macro unit test crate=%q srcs=%v, want crate wrapper", r.AttrString("crate"), r.AttrStrings("srcs"))
			}
		}
	}
}

func TestImportsIndexesOnlyLibraries(t *testing.T) {
	lang := NewLanguage()
	lib := rule.NewRule(libraryKind, "demo")
	lib.SetAttr("crate_name", "cargo_name")
	imports := lang.Imports(&config.Config{}, lib, nil)
	if len(imports) != 1 || imports[0].Lang != languageName || imports[0].Imp != "cargo_name" {
		t.Errorf("imports = %+v", imports)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule(testKind, "demo_test"), nil); got != nil {
		t.Errorf("test imports = %+v, want nil", got)
	}
	unnamed := rule.NewRule(libraryKind, "fallback")
	if got := lang.Imports(&config.Config{}, unnamed, nil); len(got) != 1 || got[0].Imp != "fallback" {
		t.Errorf("fallback imports = %+v", got)
	}
}

func TestErrorsReportToSinkWithoutExiting(t *testing.T) {
	l := &rustLang{}
	l.Before(context.Background())
	l.fail(common.InPackage("x"), "second")
	l.fail(common.InPackage("x"), "first")
	l.AfterResolvingDeps(context.Background())
	if got := strings.Join(common.Messages(common.Errors.Take()), "\n"); got != "first\nsecond" {
		t.Errorf("errors were not deterministic: %q", got)
	}
}

func TestLifecycleWritesNoManifest(t *testing.T) {
	common.Errors.Reset()
	out := filepath.Join(t.TempDir(), "intended.json")
	t.Setenv(common.EnvIntendedManifest, out)
	t.Setenv(common.EnvGenerateMode, "default")
	l := &rustLang{}
	l.Before(context.Background())
	c := config.New()
	c.RepoRoot = t.TempDir()
	l.GenerateRules(withSubdirs(language.GenerateArgs{Config: c, Dir: c.RepoRoot, Rel: ""}))
	l.AfterResolvingDeps(context.Background())
	if _, err := os.Stat(out); !os.IsNotExist(err) {
		t.Fatalf("rust wrote the intended manifest (stat err = %v)", err)
	}
	if got := common.Errors.Take(); len(got) != 0 {
		t.Fatalf("unexpected errors: %v", got)
	}
}

func TestLanguageMetadata(t *testing.T) {
	l := &rustLang{}
	kinds := l.Kinds()
	for _, kind := range []string{libraryKind, binaryKind, testKind, procMacroKind, scriptKind} {
		if _, ok := kinds[kind]; !ok {
			t.Errorf("kind %s not registered", kind)
		}
	}
	directives := l.KnownDirectives()
	for _, directive := range []string{"dx_ignore_import", moduleSrcsDirective, cratesHubDirective} {
		if !slices.Contains(directives, directive) {
			t.Errorf("directive %s not known", directive)
		}
	}
	loads := l.ApparentLoads(func(name string) string {
		if name == "rules_dx" {
			return "renamed_dx"
		}
		return ""
	})
	if got := missingLoads(loads, map[string]string{
		binaryKind: "@renamed_dx//rust:defs.bzl",
		scriptKind: "@renamed_dx//rust:defs.bzl",
	}); len(got) != 0 {
		t.Errorf("apparent loads miss %v", got)
	}
	l.DoneGeneratingRules()
}

func missingLoads(loads []rule.LoadInfo, want map[string]string) []string {
	var missing []string
	for symbol, name := range want {
		found := false
		for _, load := range loads {
			for _, got := range load.Symbols {
				if got == symbol && load.Name == name {
					found = true
				}
			}
		}
		if !found {
			missing = append(missing, symbol+"@"+name)
		}
	}
	sort.Strings(missing)
	return missing
}

func TestConfigureDirectiveForms(t *testing.T) {
	l := &rustLang{}
	l.Before(context.Background())
	cfg := config.New()
	file, err := rule.LoadData("BUILD.bazel", "pkg", []byte("# gazelle:other ignored\n# gazelle:dx_ignore_import rust external\n# gazelle:dx_ignore_import python foreign\n"))
	if err != nil {
		t.Fatal(err)
	}
	l.Configure(cfg, "pkg", file)
	if len(l.ignores) != 1 || l.ignores[0].Value != "external" {
		t.Errorf("ignores = %+v", l.ignores)
	}
	l.ignores[0].MarkUsed("pkg")
	l.AfterResolvingDeps(context.Background())
	if common.MatchingIgnore(config.New(), languageName, "none") != nil || common.MatchingIgnore(cfg, languageName, "none") != nil {
		t.Error("nonmatching ignore found")
	}
}

func TestConfigureCratesHub(t *testing.T) {
	l := &rustLang{}
	l.Before(context.Background())
	cfg := config.New()
	l.Configure(cfg, "", nil)
	if got := cratesHub(cfg); got != "" {
		t.Errorf("default hub = %q, want none", got)
	}
	l.Configure(cfg, "tools", &rule.File{Directives: []rule.Directive{{Key: cratesHubDirective, Value: "dx_quality_crates"}}})
	l.Configure(cfg, "tools/sub", &rule.File{})
	if got := cratesHub(cfg); got != "dx_quality_crates" {
		t.Errorf("inherited hub = %q, want dx_quality_crates", got)
	}
	for _, bad := range []string{"", "@crates", "crates//x", "crates:x"} {
		l.Configure(cfg, "bad", &rule.File{Directives: []rule.Directive{{Key: cratesHubDirective, Value: bad}}})
		if got := cratesHub(cfg); got != "dx_quality_crates" {
			t.Errorf("hub after %q = %q, want the inherited one", bad, got)
		}
	}
	if len(l.errors) != 4 || !strings.Contains(l.errors[0].Message, "malformed # gazelle:dx_rust_crates_hub") {
		t.Errorf("errors = %+v", l.errors)
	}
	if cratesHub(nil) != "" || cratesHub(&config.Config{}) != "" {
		t.Error("hub without rust config")
	}
}

func TestGenerateCargoCratesHub(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"app\"\nedition = \"2024\"\n[dependencies]\nserde = \"1\"\n")
	fixture.Write(t, root, "src/main.rs", "use serde::Serialize;\nfn main() {}\n")
	generate := func(manifest string, file *rule.File) (*rustLang, language.GenerateResult) {
		if manifest != "" {
			fixture.Write(t, root, "Cargo.toml", manifest)
		}
		cfg := config.New()
		cfg.RepoRoot = root
		l := &rustLang{}
		l.Before(context.Background())
		l.Configure(cfg, "", &rule.File{Directives: []rule.Directive{{Key: cratesHubDirective, Value: "hub"}}})
		return l, l.GenerateRules(withSubdirs(language.GenerateArgs{Config: cfg, Dir: root, File: file, RegularFiles: []string{"Cargo.toml"}}))
	}
	symbols := func(f *rule.File) map[string]string {
		f.Sync()
		got := map[string]string{}
		for _, load := range f.Loads {
			got[load.Name()] = strings.Join(load.Symbols(), ",")
		}
		return got
	}

	file := rule.EmptyFile("BUILD.bazel", "")
	legacy := rule.NewLoad("@crates//:defs.bzl")
	legacy.Add("aliases")
	legacy.Insert(file, 0)
	unrelated := rule.NewLoad("@crates//:other.bzl")
	unrelated.Add("aliases")
	unrelated.Insert(file, 1)
	l, result := generate("", file)
	if len(l.errors) != 0 || len(result.Gen) == 0 {
		t.Fatalf("errors = %v, gen = %d", l.errors, len(result.Gen))
	}
	want := map[string]string{"@hub//app:data.bzl": "all_crate_deps", "@crates//:other.bzl": "aliases"}
	if got := symbols(file); !maps.Equal(got, want) {
		t.Errorf("loads = %v, want %v", got, want)
	}

	generate("[package]\nname = \"app\"\nedition = \"2024\"\n[dependencies]\nser = { package = \"serde\", version = \"1\" }\n", file)
	want["@hub//app:data.bzl"] = "aliases,all_crate_deps"
	if got := symbols(file); !maps.Equal(got, want) {
		t.Errorf("loads with a renamed dep = %v, want %v", got, want)
	}

	generate("[package]\nname = \"app\"\nedition = \"2024\"\n", file)
	delete(want, "@hub//app:data.bzl")
	if got := symbols(file); !maps.Equal(got, want) {
		t.Errorf("loads without deps = %v, want %v", got, want)
	}

	generate("[package]\nname = \"renamed-app\"\nedition = \"2024\"\n[dependencies]\nser = { package = \"serde\", version = \"1\" }\n", file)
	if got := symbols(file); got["@hub//renamed-app:data.bzl"] != "aliases,all_crate_deps" || len(got) != 2 {
		t.Errorf("renamed package loads = %v", got)
	}

	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"app\"\nedition = \"2024\"\n[dependencies]\nanyhow = \"1\"\nserde = \"1\"\n")
	fixture.Write(t, root, "Cargo.lock", "version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.0.0\"\ndependencies = [\"anyhow\", \"serde\"]\n")
	_, result = generate("", rule.EmptyFile("BUILD.bazel", ""))
	text := "load(\"@hub//app:data.bzl\", \"aliases\", \"all_crate_deps\")\n"
	for _, r := range result.Gen {
		text += fmt.Sprintf("%s(\n    name = %q,\n    aliases = {},  # keep\n    crate_root = %q,\n    deps = [\"@hub//serde\"],\n)\n", r.Kind(), r.Name(), effectiveCrateRoot(r))
	}
	kept, err := rule.LoadData("BUILD.bazel", "", []byte(text))
	if err != nil {
		t.Fatal(err)
	}
	generate("", kept)
	if got := symbols(kept); len(got) != 0 {
		t.Errorf("kept aliases and exact crates loads = %v, want none", got)
	}

	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"app\"\nedition = \"2024\"\n")
	_, result = generate("", rule.EmptyFile("BUILD.bazel", ""))
	text = "load(\"@hub//app:data.bzl\", \"aliases\")\n"
	for _, r := range result.Gen {
		text += fmt.Sprintf("%s(\n    name = %q,\n    aliases = aliases(),\n    crate_root = %q,\n)\n", r.Kind(), r.Name(), effectiveCrateRoot(r))
	}
	stale, err := rule.LoadData("BUILD.bazel", "", []byte(text))
	if err != nil {
		t.Fatal(err)
	}
	generate("", stale)
	for _, r := range stale.Rules {
		if r.Attr("aliases") != nil {
			t.Errorf("%s keeps a stale aliases call", r.Name())
		}
	}
	if got := symbols(stale); len(got) != 0 {
		t.Errorf("stale aliases loads = %v, want none", got)
	}

	l, result = generate("[package]\nname = \"app\"\nedition = \"2024\"\n[dependencies]\nser = { package = \"serde\", version = \"1\" }\n", nil)
	if len(l.errors) != 0 || len(result.Gen) == 0 {
		t.Fatalf("no BUILD file: gen = %d, errors = %v", len(result.Gen), l.errors)
	}
	created := rule.EmptyFile("BUILD.bazel", "")
	for _, r := range result.Gen {
		r.Insert(created)
		l.Imports(config.New(), r, created)
	}
	if got := symbols(created); !maps.Equal(got, map[string]string{"@hub//app:data.bzl": "aliases,all_crate_deps"}) {
		t.Errorf("loads of a new BUILD file = %v", got)
	}
}

func TestHubForPackage(t *testing.T) {
	const tags = `crate = use_extension("@rules_rs//rs:extensions.bzl", "crate")
crate.from_cargo(name = "a", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
crate.from_cargo(name = "b", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
crate.from_cargo(name = "c", cargo_lock = "//sub:Cargo.lock", cargo_toml = "//sub:Cargo.toml")
use_repo(crate, "a", "b", my_c = "c")
`
	const single = `crate = use_extension("@rules_rs//rs:extensions.bzl", "crate")
crate.from_cargo(name = "crates", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
use_repo(crate, "crates")
`
	const other = `cargo = use_extension("//:cargo.bzl", "cargo")
use_repo(cargo, "crates", "z")
`
	external := cargoManifest{normalDeps: map[string]cargoDependency{"serde": {label: "serde", external: true}}}
	loading := func(names ...string) *rule.File {
		file := rule.EmptyFile("BUILD.bazel", "")
		for _, name := range names {
			load := rule.NewLoad(name)
			load.Add("aliases")
			load.Insert(file, len(file.Loads))
		}
		return file
	}
	for name, c := range map[string]struct {
		module, rel, apparent, directive string
		workspace                        string
		manifest                         cargoManifest
		file                             *rule.File
		want                             string
		failure                          bool
	}{
		"default":                               {module: other, manifest: external, want: common.HubName("cargo")},
		"default that is not imported":          {manifest: external, failure: true},
		"default for path deps":                 {manifest: cargoManifest{normalDeps: map[string]cargoDependency{"lib": {depPath: "../lib"}}}, failure: true},
		"apparent name":                         {apparent: "renamed_crates", want: "renamed_crates"},
		"loaded without a tag":                  {module: other, manifest: external, file: loading("//:data.bzl", "@x//:data.bzl", "@y//pkg:other.bzl", "@z//pkg:data.bzl"), want: "z"},
		"loaded but not imported":               {manifest: external, file: loading("@z//pkg:data.bzl"), failure: true},
		"tag over a hub that is gone":           {module: tags, rel: "sub", file: loading("@z//pkg:data.bzl"), want: "my_c"},
		"tag over the hub of another workspace": {module: tags, rel: "sub", file: loading("@a//pkg:data.bzl"), want: "my_c"},
		"loaded hub over the tag":               {module: tags + other, rel: "sub", file: loading("@z//pkg:data.bzl"), want: "z"},
		"loaded hub of another workspace":       {module: tags, rel: "free", manifest: external, file: loading("@my_c//pkg:data.bzl"), failure: true},
		"two tags, one loaded":                  {module: tags, file: loading("@b//pkg:data.bzl"), want: "b"},
		"two tags and a directive":              {module: tags, directive: "a", want: "a"},
		"two tags without a decision":           {module: tags, file: loading("@z//pkg:data.bzl"), failure: true},
		"member of the workspace": {
			module: single, workspace: "[workspace]\nmembers = [\"sub/in\"]\nexclude = [\"sub\"]\n", rel: "sub/in", manifest: external, want: "crates",
		},
		"excluded package whose crates come from another workspace": {
			module: single, workspace: "[workspace]\nexclude = [\"sub\"]\n", rel: "sub", manifest: external, failure: true,
		},
		"excluded package with a hub in the file": {
			module: single + strings.Replace(other, `"crates", `, "", 1), workspace: "[workspace]\nexclude = [\"sub\"]\n", rel: "sub", manifest: external, file: loading("@z//pkg:data.bzl"), want: "z",
		},
	} {
		t.Run(name, func(t *testing.T) {
			cfg := config.New()
			cfg.RepoRoot = t.TempDir()
			fixture.Write(t, cfg.RepoRoot, "MODULE.bazel", c.module)
			if c.workspace != "" {
				fixture.Write(t, cfg.RepoRoot, "Cargo.toml", c.workspace)
			}
			cfg.ModuleToApparentName = func(string) string { return c.apparent }
			cfg.Exts[languageName] = &rustConfig{cratesHub: c.directive}
			l := &rustLang{}
			got := l.hubForPackage(cfg, c.file, c.rel, &c.manifest)
			if !c.failure && got.repo != c.want || (got.problem != nil) != c.failure {
				t.Errorf("hub = %q, problem %v; want %q, failure %t", got.repo, got.problem, c.want, c.failure)
			}
		})
	}
}

func TestGenerateCargoOmitsDefaultEdition(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"app\"\nedition = \"2024\"\n[[test]]\nname = \"it\"\npath = \"tests/it.rs\"\n")
	fixture.Write(t, root, "src/lib.rs", "pub fn f() {}\n")
	fixture.Write(t, root, "src/main.rs", "fn main() {}\n")
	fixture.Write(t, root, "tests/it.rs", "#[test] fn t() {}\n")
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          root,
		RegularFiles: []string{"Cargo.toml"},
	})))
	if len(l.errors) != 0 {
		t.Fatalf("errors = %v", l.errors)
	}
	kinds := map[string]bool{}
	for _, r := range result.Gen {
		kinds[r.Kind()] = true
		if r.Attr("edition") != nil {
			t.Errorf("%s %s has edition %q, want the macro default", r.Kind(), r.Name(), r.AttrString("edition"))
		}
	}
	for _, kind := range []string{libraryKind, binaryKind, testKind} {
		if !kinds[kind] {
			t.Errorf("no %s generated in %+v", kind, result.Gen)
		}
	}
}

func TestRulesDxEditionMatchesVersions(t *testing.T) {
	content, err := os.ReadFile("../../core/modules/versions.bzl")
	if err != nil {
		t.Fatal(err)
	}
	if want := "RUST_EDITION = \"" + rulesDxEdition + "\"\n"; !strings.Contains(string(content), want) {
		t.Errorf("core/modules/versions.bzl does not contain %q", want)
	}
}

func TestGenerateCargoAPIAndFailures(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "MODULE.bazel", cratesModule)
	fixture.Write(t, root, "crates/app/Cargo.toml", "[package]\nname = \"app\"\nedition = \"2021\"\n[dependencies]\nserde_json = \"1\"\n[dev-dependencies]\ntempfile = \"3\"\n[lib]\npath = \"src/lib.rs\"\n")
	fixture.Write(t, root, "crates/app/src/lib.rs", "use serde_json::Value;\n#[cfg(test)] use tempfile::tempdir;\n#[test]\nfn t() {}\n")
	l := &rustLang{}
	result := fixture.GenerateAndFinish(l, withSubdirs(withBuildFile(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "crates/app"),
		Rel:          "crates/app",
		RegularFiles: []string{"Cargo.toml"},
	})))
	if len(l.errors) != 0 || len(result.Gen) != 2 {
		t.Fatalf("cargo generation errors=%v result=%+v", l.errors, result)
	}
	if result.Gen[0].AttrString("edition") != "2021" || result.Gen[1].AttrString("crate") != ":app" {
		t.Errorf("cargo rules = %+v", result.Gen)
	}

	badRoot := t.TempDir()
	fixture.Write(t, badRoot, "Cargo.toml", "[package]\nname = \"bad\"\n[[test]]\nname = \"missing\"\npath = \"tests/missing.rs\"\n")
	bad := &rustLang{}
	bad.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: badRoot}, Dir: badRoot, RegularFiles: []string{"Cargo.toml"}}))
	if len(bad.errors) != 1 || !strings.Contains(bad.errors[0].Message, "does not exist") {
		t.Errorf("missing target errors = %v", bad.errors)
	}

	malformed := t.TempDir()
	fixture.Write(t, malformed, "Cargo.toml", "[package]\nname = nope\n")
	broken := &rustLang{}
	broken.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: malformed}, Dir: malformed, RegularFiles: []string{"Cargo.toml"}}))
	if len(broken.errors) != 1 || !strings.Contains(broken.errors[0].Message, "Cargo.toml:2:") {
		t.Errorf("manifest errors = %v", broken.errors)
	}

	missingManifest := &rustLang{}
	missingManifest.generateCargo(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "missing"), Rel: "missing"}, nil, nil)
	if len(missingManifest.errors) != 1 || !strings.Contains(missingManifest.errors[0].Message, "Cargo.toml") {
		t.Errorf("missing manifest errors = %v", missingManifest.errors)
	}

	missingRoot := t.TempDir()
	fixture.Write(t, missingRoot, "Cargo.toml", "[package]\nname = \"app\"\n[[test]]\nname = \"missing\"\npath = \"tests/missing.rs\"\n")
	missing := &rustLang{}
	missing.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: missingRoot}, Dir: missingRoot, RegularFiles: []string{"Cargo.toml"}}))
	if len(missing.errors) != 1 || !strings.Contains(missing.errors[0].Message, "does not exist") {
		t.Errorf("missing root errors = %v", missing.errors)
	}

	member := "[package]\nname = \"app\"\n[dependencies]\nserde.workspace = true\n"
	generateMember := func(l *rustLang, root, rel string) {
		l.generateCargo(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, rel), Rel: rel, RegularFiles: []string{"Cargo.toml"}}, nil, nil)
	}
	orphan := t.TempDir()
	fixture.Write(t, orphan, "crates/app/Cargo.toml", member)
	fixture.Write(t, orphan, "crates/Cargo.toml", "[package]\nname = \"crates\"\n")
	orphanLang := &rustLang{}
	generateMember(orphanLang, orphan, "crates/app")
	if len(orphanLang.errors) != 1 || orphanLang.errors[0].Message != `rust: crates/app/Cargo.toml: dependency "serde" sets workspace = true but no parent Cargo.toml declares [workspace]` {
		t.Errorf("orphan workspace dep errors = %v", orphanLang.errors)
	}

	noEntry := t.TempDir()
	fixture.Write(t, noEntry, "Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n")
	fixture.Write(t, noEntry, "crates/app/Cargo.toml", member)
	fixture.Write(t, noEntry, "crates/other/Cargo.toml", strings.Replace(member, "\"app\"", "\"other\"", 1))
	noEntryLang := &rustLang{}
	generateMember(noEntryLang, noEntry, "crates/app")
	generateMember(noEntryLang, noEntry, "crates/other")
	wantNoEntry := []string{
		`rust: crates/app/Cargo.toml: dependency "serde" sets workspace = true but Cargo.toml has no [workspace.dependencies] entry`,
		`rust: crates/other/Cargo.toml: dependency "serde" sets workspace = true but Cargo.toml has no [workspace.dependencies] entry`,
	}
	if strings.Join(common.Messages(noEntryLang.errors), "\n") != strings.Join(wantNoEntry, "\n") || len(noEntryLang.workspaceRoots) != 2 {
		t.Errorf("missing workspace entry errors = %v roots = %v", noEntryLang.errors, noEntryLang.workspaceRoots)
	}

	brokenParent := t.TempDir()
	fixture.Write(t, brokenParent, "Cargo.toml", "[workspace]\n[workspace.dependencies]\nserde = 1\n")
	fixture.Write(t, brokenParent, "app/Cargo.toml", member)
	brokenLang := &rustLang{}
	generateMember(brokenLang, brokenParent, "app")
	if len(brokenLang.errors) != 1 || !strings.Contains(brokenLang.errors[0].Message, "rust: Cargo.toml: workspace.dependencies.serde must be a version string or a table") {
		t.Errorf("broken parent errors = %v", brokenLang.errors)
	}

	selfRoot := t.TempDir()
	fixture.Write(t, selfRoot, "MODULE.bazel", cratesModule)
	fixture.Write(t, selfRoot, "Cargo.toml", "[workspace]\n[workspace.dependencies]\nserde = \"1\"\n[package]\nname = \"app\"\n[dependencies]\nserde.workspace = true\n")
	fixture.Write(t, selfRoot, "src/lib.rs", "use serde::Serialize;\n")
	selfLang := &rustLang{}
	selfResult := selfLang.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: &config.Config{RepoRoot: selfRoot}, Dir: selfRoot, RegularFiles: []string{"Cargo.toml", "src/lib.rs"}})))
	if len(selfLang.errors) != 0 || len(selfResult.Gen) == 0 {
		t.Fatalf("self root errors = %v result = %+v", selfLang.errors, selfResult)
	}
	if selfResult.Gen[0].Name() != "app" || len(selfResult.Imports) == 0 {
		t.Errorf("self root rules = %+v", selfResult.Gen)
	}

	override := t.TempDir()
	fixture.Write(t, override, "MODULE.bazel", cratesModule)
	fixture.Write(t, override, "Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n")
	fixture.Write(t, override, "other/Cargo.toml", "[workspace]\n[workspace.dependencies]\nserde = \"1\"\n[workspace.package]\nversion = \"0.5.0\"\nedition = \"2018\"\n")
	fixture.Write(t, override, "crates/app/Cargo.toml", "[package]\nname = \"app\"\nworkspace = \"../../other\"\nversion.workspace = true\nedition.workspace = true\n[dependencies]\nserde.workspace = true\n[lib]\npath = \"src/lib.rs\"\n")
	fixture.Write(t, override, "crates/app/src/lib.rs", "use serde::Serialize;\n")
	overrideLang := &rustLang{}
	overrideResult := overrideLang.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: &config.Config{RepoRoot: override}, Dir: filepath.Join(override, "crates/app"), Rel: "crates/app", RegularFiles: []string{"Cargo.toml"}})))
	if len(overrideLang.errors) != 0 || len(overrideResult.Gen) == 0 || overrideResult.Gen[0].AttrString("edition") != "2018" {
		t.Errorf("package.workspace override errors = %v rules = %+v", overrideLang.errors, overrideResult.Gen)
	}

	for _, tc := range []struct{ manifest, want string }{
		{"[package]\nname = \"app\"\nworkspace = \"..\"\n[dependencies]\nserde.workspace = true\n", `rust: crates/app/Cargo.toml: package.workspace points at crates/Cargo.toml which declares no [workspace]`},
		{"[package]\nname = \"app\"\nworkspace = \"../nowhere\"\nversion.workspace = true\n", `rust: crates/app/Cargo.toml: package.workspace points at crates/nowhere/Cargo.toml which declares no [workspace]`},
		{"[package]\nname = \"app\"\nworkspace = \"../../..\"\nedition.workspace = true\n", `rust: crates/app/Cargo.toml: package.workspace "../../.." leaves the repository`},
		{"[package]\nname = \"app\"\nworkspace = \"../broken\"\nedition.workspace = true\n", `rust: crates/broken/Cargo.toml:2: `},
		{"[package]\nname = \"app\"\nversion.workspace = true\n", `rust: crates/app/Cargo.toml: package.version sets workspace = true but no parent Cargo.toml declares [workspace]`},
		{"[package]\nname = \"app\"\nworkspace = \"../..\"\nedition.workspace = true\n", `rust: crates/app/Cargo.toml: package.edition sets workspace = true but Cargo.toml has no [workspace.package] edition`},
	} {
		repo := t.TempDir()
		fixture.Write(t, repo, "crates/Cargo.toml", "[package]\nname = \"crates\"\n")
		fixture.Write(t, repo, "crates/broken/Cargo.toml", "[workspace]\nnope\n")
		fixture.Write(t, repo, "crates/app/Cargo.toml", tc.manifest)
		if strings.Contains(tc.want, "[workspace.package]") {
			fixture.Write(t, repo, "Cargo.toml", "[workspace]\n")
		}
		failLang := &rustLang{}
		generateMember(failLang, repo, "crates/app")
		if len(failLang.errors) != 1 || (failLang.errors[0].Message != tc.want && !strings.HasSuffix(tc.want, ": ")) || !strings.HasPrefix(failLang.errors[0].Message, tc.want) {
			t.Errorf("package.workspace %q errors = %v, want %q", tc.manifest, failLang.errors, tc.want)
		}
	}
}

func TestGenerateCargoOwnershipAndImportFailures(t *testing.T) {
	cases := []struct {
		manifest string
		files    map[string]string
		want     string
	}{
		{
			manifest: "[package]\nname = \"app\"\n[lib]\npath = \"src/lib.rs\"\n[[bin]]\nname = \"tool\"\npath = \"src/lib.rs\"\n",
			files:    map[string]string{"src/lib.rs": ""},
			want:     "one source may have only one owner",
		},
		{
			manifest: "[package]\nname = \"app\"\n[dev-dependencies]\ndevonly = \"1\"\n[lib]\npath = \"src/lib.rs\"\n",
			files:    map[string]string{"src/lib.rs": "use devonly::Thing;\n"},
			want:     "unresolved production import",
		},
		{
			manifest: "[package]\nname = \"app\"\n[build-dependencies]\nbuildonly = \"1\"\n[lib]\npath = \"src/lib.rs\"\n",
			files:    map[string]string{"src/lib.rs": "#[cfg(test)] use buildonly::Thing;\n"},
			want:     "unresolved test import",
		},
		{
			manifest: "[package]\nname = \"app\"\n[lib]\npath = \"src/lib.rs\"\n",
			files:    map[string]string{"src/lib.rs": "mod missing;\n"},
			want:     "orphan module",
		},
		{
			manifest: "[package]\nname = \"app\"\n[lib]\nname = \"---\"\n",
			files:    map[string]string{"src/lib.rs": ""},
			want:     "empty target name",
		},
		{
			manifest: "[package]\nname = \"app\"\n[lib]\npath = \"src/lib.rs\"\n[[test]]\nname = \"other\"\npath = \"tests/other.rs\"\n",
			files: map[string]string{
				"src/lib.rs":     "#[path = \"../shared.rs\"] mod shared;\n",
				"tests/other.rs": "#[path = \"../shared.rs\"] mod shared;\n",
				"shared.rs":      "",
			},
			want: "owned by both",
		},
		{
			manifest: "[package]\nname = \"app\"\n[lib]\npath = \"src/lib.rs\"\n[[bin]]\nname = \"tool\"\npath = \"src/main.rs\"\n",
			files: map[string]string{
				"src/lib.rs":    "mod shared;\n",
				"src/main.rs":   "#[path = \"shared.rs\"] mod shared;\n",
				"src/shared.rs": "",
			},
			want: "owned by both",
		},
	}
	for _, tc := range cases {
		root := t.TempDir()
		fixture.Write(t, root, "MODULE.bazel", cratesModule)
		fixture.Write(t, root, "Cargo.toml", tc.manifest)
		for name, content := range tc.files {
			fixture.Write(t, root, name, content)
		}
		l := &rustLang{}
		l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}}))
		if len(l.errors) == 0 || !strings.Contains(strings.Join(common.Messages(l.errors), "\n"), tc.want) {
			t.Errorf("errors = %v, want %q", l.errors, tc.want)
		}
	}
}

func TestGenerateCargoSharedTestModules(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"app\"\n[[test]]\nname = \"a\"\npath = \"tests/a.rs\"\n[[test]]\nname = \"b\"\npath = \"tests/b.rs\"\n[[example]]\nname = \"demo\"\npath = \"examples/demo.rs\"\n")
	fixture.Write(t, root, "tests/a.rs", "mod common;\n#[test]\nfn t() {}\n")
	fixture.Write(t, root, "tests/b.rs", "mod common;\n#[test]\nfn t() {}\n")
	fixture.Write(t, root, "tests/common/mod.rs", "")
	fixture.Write(t, root, "examples/demo.rs", "#[path = \"../tests/common/mod.rs\"] mod common;\nfn main() {}\n")
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}})))
	if len(l.errors) != 0 {
		t.Fatalf("errors = %v", l.errors)
	}
	byName := make(map[string]*rule.Rule)
	for _, r := range result.Gen {
		byName[r.Name()] = r
	}
	for _, name := range []string{"a", "b", "demo_example"} {
		r, ok := byName[name]
		if !ok {
			t.Errorf("missing rule %s in %v", name, byName)
			continue
		}
		if !slices.Contains(r.AttrStrings("srcs"), "tests/common/mod.rs") {
			t.Errorf("%s srcs = %v, want tests/common/mod.rs", name, r.AttrStrings("srcs"))
		}
	}
}

func TestGenerateCargoCustomHarness(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"app\"\n[[test]]\nname = \"custom\"\npath = \"tests/custom.rs\"\nharness = false\n")
	fixture.Write(t, root, "tests/custom.rs", "fn main() {}\n")
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}})))
	if len(l.errors) != 0 || len(result.Gen) != 1 || result.Gen[0].Attr("use_libtest_harness") == nil {
		t.Errorf("custom harness generation errors=%v result=%+v", l.errors, result.Gen)
	}
}

func TestGenerateCargoLibBinTakeover(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"demo\"\n[lib]\nname = \"demo\"\npath = \"src/lib.rs\"\n[[bin]]\nname = \"demo\"\npath = \"src/main.rs\"\n")
	fixture.Write(t, root, "src/lib.rs", "#[test]\nfn probe() {}\n")
	fixture.Write(t, root, "src/main.rs", "use demo as _;\nfn main() {}\n#[test]\nfn bint() {}\n")
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}})))
	if len(l.errors) != 0 {
		t.Fatalf("generation errors = %v", l.errors)
	}
	var names []string
	for _, r := range result.Gen {
		names = append(names, r.Kind()+":"+r.Name())
	}
	want := []string{libraryKind + ":demo_lib", testKind + ":demo_test", binaryKind + ":demo", testKind + ":demo_bin_test"}
	if strings.Join(names, ",") != strings.Join(want, ",") {
		t.Fatalf("generated = %v, want %v", names, want)
	}
	if got := result.Gen[0].AttrString("crate_name"); got != "demo" {
		t.Errorf("lib crate_name = %q, want demo", got)
	}
	if got := result.Gen[1].AttrString("crate"); got != ":demo_lib" {
		t.Errorf("lib test crate = %q, want :demo_lib", got)
	}
	if got := result.Gen[3].AttrString("crate"); got != ":demo" {
		t.Errorf("bin test crate = %q, want :demo", got)
	}
	binImports, ok := result.Imports[2].(targetImports)
	if len(result.Imports) != 4 || !ok || binImports.siblingLib != "demo_lib" {
		t.Fatalf("bin imports = %+v, want sibling demo_lib", result.Imports)
	}
	bin := rule.NewRule(binaryKind, "demo")
	l.Resolve(fixture.ResolverConfig(t, nil), resolverIndex(l), nil, bin, binImports, label.New("", "pkg", "demo"))
	if got := strings.Join(bin.AttrStrings("deps"), ","); got != ":demo_lib" {
		t.Errorf("bin deps = %q, want :demo_lib", got)
	}
}

func TestGenerateCargoBinSkipsUnusedSiblingAndCrates(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "MODULE.bazel", cratesModule)
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"kit\"\n[lib]\nname = \"kit\"\npath = \"src/lib.rs\"\n[[bin]]\nname = \"probe\"\npath = \"probe.rs\"\n[dependencies]\nserde_json = \"1\"\n")
	fixture.Write(t, root, "src/lib.rs", "use serde_json as _;\n")
	fixture.Write(t, root, "probe.rs", "fn main() {}\n")
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}})))
	if len(l.errors) != 0 {
		t.Fatalf("generation errors = %v", l.errors)
	}
	for i, r := range result.Gen {
		if r.Name() != "probe" {
			continue
		}
		if got := exprString(r.Attr("deps")); got != "[]" {
			t.Errorf("probe deps = %s, want [] when it imports no crate", got)
		}
		if imports, ok := result.Imports[i].(targetImports); !ok || imports.siblingLib != "" {
			t.Errorf("probe imports = %+v, want no sibling library", result.Imports[i])
		}
		return
	}
	t.Fatalf("no probe binary: %+v", result.Gen)
}

func TestGenerateCargoTestLinksSiblingAndMirror(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "MODULE.bazel", cratesModule)
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"app\"\n[dependencies]\nlocal = { path = \"local\" }\n")
	fixture.Write(t, root, "local/Cargo.toml", "[package]\nname = \"local\"\n")
	fixture.Write(t, root, "src/lib.rs", "#[test]\nfn probe() {}\n")
	fixture.Write(t, root, "tests/smoke.rs", "use app as _;\n#[test]\nfn t() {}\n")
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}})))
	if len(l.errors) != 0 {
		t.Fatalf("generation errors = %v", l.errors)
	}
	var libName string
	for _, r := range result.Gen {
		if r.Kind() == libraryKind {
			libName = r.Name()
		}
	}
	if libName == "" {
		t.Fatalf("no library generated: %+v", result.Gen)
	}
	for i, r := range result.Gen {
		if r.Kind() != testKind {
			continue
		}
		imports, ok := result.Imports[i].(targetImports)
		if !ok {
			t.Fatalf("test imports = %T, want targetImports", result.Imports[i])
		}
		if r.AttrString("crate") != "" {
			if len(imports.mirrorPaths) != 0 || imports.siblingLib != "" {
				t.Errorf("wrapper imports = %+v, want no mirror or sibling", imports)
			}
			continue
		}
		if imports.siblingLib != libName {
			t.Errorf("integration sibling = %q, want %q", imports.siblingLib, libName)
		}
		if strings.Join(imports.mirrorPaths, ",") != "local" {
			t.Errorf("integration mirror = %q, want [local]", imports.mirrorPaths)
		}
	}
}

func TestLocalCargoImportsDevProductionAndMirror(t *testing.T) {
	manifest := &cargoManifest{
		packageName: "app",
		normalDeps: map[string]cargoDependency{
			"local": {depPath: "../local"},
			"ext":   {external: true, version: "1", depPath: "helper"},
		},
		devDeps: map[string]cargoDependency{
			"local_dev": {depPath: "../local-dev"},
		},
	}
	imports := targetImports{production: []string{"local_dev"}}
	withDev := localCargoImports(&config.Config{}, manifest, imports, true)
	if strings.Join(withDev.production, ",") != "local_dev" {
		t.Errorf("dev production = %+v, want [local_dev]", withDev.production)
	}
	if strings.Join(withDev.mirrorPaths, ",") != "local,local_dev" {
		t.Errorf("dev mirror = %q, want [local local_dev]", withDev.mirrorPaths)
	}
	withoutDev := localCargoImports(&config.Config{}, manifest, imports, false)
	if len(withoutDev.production) != 0 {
		t.Errorf("production local imports include dev: %+v", withoutDev.production)
	}
	if strings.Join(withoutDev.mirrorPaths, ",") != "local" {
		t.Errorf("production mirror = %q, want [local]", withoutDev.mirrorPaths)
	}
}

func TestAdoptedLibraryRenamesSiblingDep(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"demo\"\n[lib]\nname = \"demo\"\npath = \"src/lib.rs\"\n[[bin]]\nname = \"demo\"\npath = \"src/main.rs\"\n")
	fixture.Write(t, root, "src/lib.rs", "pub fn f() {}\n")
	fixture.Write(t, root, "src/main.rs", "use demo as _;\nfn main() {}\n")
	f := rule.EmptyFile("BUILD.bazel", "")
	hand := rule.NewRule(libraryKind, "handmade")
	hand.SetAttr("crate_root", "src/lib.rs")
	f.Rules = append(f.Rules, hand)
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}, File: f}))
	if len(l.errors) != 0 {
		t.Fatalf("generation errors = %v", l.errors)
	}
	if result.Gen[0].Name() != "handmade" {
		t.Fatalf("lib name = %q, want handmade", result.Gen[0].Name())
	}
	for i, r := range result.Gen {
		if r.Kind() != binaryKind {
			continue
		}
		imports, ok := result.Imports[i].(targetImports)
		if !ok || imports.siblingLib != "handmade" {
			t.Errorf("bin imports = %+v, want sibling handmade", result.Imports[i])
		}
	}
}

func TestCoverageLibFollowsAdoptedLibrary(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"demo\"\n")
	fixture.Write(t, root, "src/lib.rs", "#[cfg(test)] mod tests;\n")
	fixture.Write(t, root, "src/tests.rs", "#[test]\nfn t() {}\n")
	generate := func(kindMap map[string]config.MappedKind, existing ...*rule.Rule) *rule.Rule {
		f := rule.EmptyFile("BUILD.bazel", "")
		hand := rule.NewRule(libraryKind, "handmade")
		hand.SetAttr("crate_root", "src/lib.rs")
		f.Rules = append(f.Rules, hand)
		f.Rules = append(f.Rules, existing...)
		l := &rustLang{}
		result := l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root, KindMap: kindMap}, Dir: root, RegularFiles: []string{"Cargo.toml"}, File: f}))
		if len(l.errors) != 0 {
			t.Fatalf("generation errors = %v", l.errors)
		}
		for _, r := range result.Gen {
			if unitTestOf(r) == "handmade" {
				return r
			}
		}
		t.Fatalf("no unit test of handmade in %+v", result.Gen)
		return nil
	}
	unit := generate(nil)
	if got := unit.AttrString("coverage_lib"); got != ":handmade" {
		t.Errorf("coverage_lib = %q, want :handmade", got)
	}
	mapped := map[string]config.MappedKind{testKind: {FromKind: testKind, KindName: "my_rust_test", KindLoad: "//:defs.bzl"}}
	if got := generate(mapped).AttrString("coverage_lib"); got != ":handmade" {
		t.Errorf("map_kind'ed coverage_lib = %q, want :handmade", got)
	}
	for existing, want := range map[string]string{":custom": ":custom", "//:custom": "//:custom", "//other:gone": "//other:gone", ":gone": ":handmade", "//:gone": ":handmade"} {
		test := rule.NewRule("my_rust_test", unit.Name())
		test.SetAttr("coverage_lib", existing)
		if got := generate(mapped, rule.NewRule("alias", "custom"), test).AttrString("coverage_lib"); got != want {
			t.Errorf("map_kind'ed coverage_lib = %q for the existing %q, want %q", got, existing, want)
		}
	}
}

func TestAdoptedBuildScriptRenamesScriptDep(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"demo\"\nbuild = \"build.rs\"\n[lib]\nname = \"demo\"\npath = \"src/lib.rs\"\n")
	fixture.Write(t, root, "src/lib.rs", "pub fn f() {}\n")
	fixture.Write(t, root, "build.rs", "fn main() {}\n")
	f := rule.EmptyFile("BUILD.bazel", "")
	hand := rule.NewRule(scriptKind, "handmade_build")
	hand.SetAttr("crate_root", "build.rs")
	f.Rules = append(f.Rules, hand)
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}, File: f}))
	if len(l.errors) != 0 {
		t.Fatalf("generation errors = %v", l.errors)
	}
	found := false
	for i, r := range result.Gen {
		switch r.Kind() {
		case scriptKind:
			found = true
			if r.Name() != "handmade_build" {
				t.Errorf("script name = %q, want handmade_build", r.Name())
			}
		case libraryKind:
			imports, ok := result.Imports[i].(targetImports)
			if !ok || imports.scriptDep != "handmade_build" {
				t.Errorf("lib imports = %+v, want scriptDep handmade_build", result.Imports[i])
			}
		}
	}
	if !found {
		t.Fatal("no build script generated")
	}
}

func TestRustErrorPackages(t *testing.T) {
	common.Errors.Reset()
	t.Cleanup(common.Errors.Reset)
	l := &rustLang{}
	l.Configure(config.New(), "", &rule.File{Directives: []rule.Directive{{Key: cratesHubDirective, Value: "bad/hub"}}})
	l.Configure(config.New(), "a/b", &rule.File{Directives: []rule.Directive{{Key: moduleSrcsDirective, Value: "bogus!"}}})
	l.AfterResolvingDeps(context.Background())
	var got []common.PackageRef
	for _, e := range common.Errors.Take() {
		got = append(got, e.Package)
	}
	want := []common.PackageRef{common.InPackage(""), common.InPackage("a/b")}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("error packages = %+v, want %+v", got, want)
	}
}

func TestImportsForQualifiedPathRefs(t *testing.T) {
	tree := map[string]*FileFacts{
		"src/lib.rs": mustParse(t, "src/lib.rs", `
mod util;
use std::fs;
use serde;
pub fn f() -> u32 {
    fs::read("x");
    util::f();
    serde::g();
    Self::new();
    Vec::new();
    other_crate::g();
    u32::MAX
}
#[test]
fn t() { dx_testing::f(); other_crate::h(); }
`),
	}
	got := importsFor(tree)
	if strings.Join(got.pathRefs, ",") != "other_crate" {
		t.Errorf("pathRefs = %v, want [other_crate]", got.pathRefs)
	}
	if strings.Join(got.pathRefsTest, ",") != "dx_testing" {
		t.Errorf("pathRefsTest = %v, want [dx_testing]", got.pathRefsTest)
	}
	if strings.Join(got.production, ",") != "serde" {
		t.Errorf("production = %v, want [serde]", got.production)
	}
}

func withBuildFile(args language.GenerateArgs) language.GenerateArgs {
	args.File = rule.EmptyFile(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel)
	return args
}

func withSubdirs(args language.GenerateArgs) language.GenerateArgs {
	entries, err := os.ReadDir(args.Dir)
	if err != nil {
		return args
	}
	for _, entry := range entries {
		if entry.IsDir() {
			args.Subdirs = append(args.Subdirs, entry.Name())
		}
	}
	return args
}

func TestModuleSrcsStopsForABrokenWorkspaceManifest(t *testing.T) {
	const member = "tests/member"
	for _, tc := range []struct {
		name, manifest string
		setup          func(t *testing.T, manifest string)
		want           string
	}{
		{"broken", "[workspace\n", nil, "rust: Cargo.toml:1: "},
		{"unreadable", "", func(t *testing.T, manifest string) { fixture.ReplaceWithDirectory(t, manifest) }, "rust: Cargo.toml: "},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := fixture.Args(t, member, map[string]string{"Cargo.toml": tc.manifest, member + "/BUILD.bazel": ""}, []string{"BUILD.bazel"})
			if tc.setup != nil {
				tc.setup(t, filepath.Join(args.Config.RepoRoot, "Cargo.toml"))
			}
			args.File = rule.EmptyFile(filepath.Join(args.Dir, "BUILD.bazel"), member)
			args.Config.Exts = map[string]any{languageName: &rustConfig{moduleSrcs: true}}
			result, errs := (&rustLang{}).FinishPackage(args)
			if len(result.Gen) != 0 || len(errs) != 1 || !strings.HasPrefix(errs[0].Message, tc.want) {
				t.Errorf("generated %v with errors %v, want one error starting with %q", result.Gen, errs, tc.want)
			}
		})
	}
}

func TestWrittenLibraryWithoutAManifestKeepsItsKindAndNativeDeps(t *testing.T) {
	const native = `cc_library(name = "native", srcs = ["native.c"])
alias(name = "renamed", actual = ":native")
`
	files := map[string]string{
		"src/lib.rs": "unsafe extern \"C\" { fn add(); }\n#[test]\nfn works() {}\n",
		"native.c":   "",
	}
	for _, kind := range []string{"rust_static_library", "rust_shared_library", "rust_proc_macro", "rust_library"} {
		t.Run(kind, func(t *testing.T) {
			build := native + kind + `(name = "ffi", srcs = ["src/lib.rs"], deps = [":native", ":renamed"])` + "\n"
			want := map[string]string{"ffi": kind, "ffi.deps": `[":native",":renamed"]`, "demo": "", "demo_test": "rust_test"}
			fixture.Rerun(t, func() language.Language { return NewLanguage() }, build,
				fixture.Step{Write: files, Want: want},
				fixture.Step{Want: want},
			)
		})
	}
	for _, kind := range []string{"rust_static_library", "rust_shared_library", "rust_proc_macro"} {
		t.Run("a library beside a "+kind, func(t *testing.T) {
			build := kind + `(name = "ffi", srcs = ["src/lib.rs"])
rust_test(name = "ffi_test", crate = ":ffi")
rust_library(name = "lib", srcs = ["src/lib.rs"])
`
			want := map[string]string{"lib": "rust_library", "ffi": kind, "ffi_test": "rust_test", "demo": ""}
			fixture.Rerun(t, func() language.Language { return NewLanguage() }, build,
				fixture.Step{Write: map[string]string{"src/lib.rs": files["src/lib.rs"]}, Want: want},
				fixture.Step{Want: want},
				fixture.Step{Remove: []string{"src/lib.rs"}, Want: map[string]string{"lib": "", "ffi": ""}},
			)
		})
	}
}

func TestGenerateCopiesPackageVersionAndDescription(t *testing.T) {
	const source = "pub fn f() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn works() {}\n}\n"
	const workspace = "[workspace]\n[workspace.package]\nversion = \"2.0.0\"\ndescription = \"Shared\"\n"
	for _, tc := range []struct {
		name     string
		manifest string
		build    string
		version  string
		env      string
	}{
		{"new crate", "version = \"1.2.3\"\ndescription = \"A small tool\"\n", "", "1.2.3", `{"CARGO_PKG_DESCRIPTION": "A small tool"}`},
		{"changed manifest", "version = \"1.3.0\"\ndescription = \"A tool\"\n", `rust_library(name = "demo", srcs = ["src/lib.rs"], rustc_env = {"CARGO_PKG_DESCRIPTION": "A small tool", "MODE": "x"}, version = "1.2.3")`, "1.3.0", `{"CARGO_PKG_DESCRIPTION": "A tool", "MODE": "x"}`},
		{"inherited from the workspace", "version.workspace = true\ndescription.workspace = true\n", "", "2.0.0", `{"CARGO_PKG_DESCRIPTION": "Shared"}`},
		{"neither", "", "", "", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := fixture.Args(t, "crates/demo", map[string]string{
				"Cargo.toml":             workspace,
				"crates/demo/Cargo.toml": "[package]\nname = \"demo\"\nedition = \"2024\"\n" + tc.manifest,
				"crates/demo/src/lib.rs": source,
			}, []string{"Cargo.toml"})
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			l := &rustLang{}
			result := l.GenerateRules(withSubdirs(args))
			if len(l.errors) != 0 {
				t.Fatalf("errors = %v", l.errors)
			}
			merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, l.Kinds(), nil)
			file.Sync()
			if len(file.Rules) != 2 {
				t.Fatalf("got %d rules, want the library and its test", len(file.Rules))
			}
			for _, r := range file.Rules {
				env := ""
				if value := r.Attr("rustc_env"); value != nil {
					env = strings.Join(strings.Fields(strings.ReplaceAll(bzl.FormatString(value), ",\n}", "}")), " ")
					env = strings.ReplaceAll(env, "{ ", "{")
				}
				wantEnv := tc.env
				if r.Attr("crate") != nil {
					wantEnv = ""
				}
				if r.AttrString("version") != tc.version || env != wantEnv {
					t.Errorf("%s: version = %q and rustc_env = %q, want %q and %q", r.Name(), r.AttrString("version"), env, tc.version, wantEnv)
				}
			}
		})
	}
}

func TestGenerateTurnsOnFeaturesThatOtherMembersAskFor(t *testing.T) {
	const lib = "[package]\nname = \"demo\"\nedition = \"2024\"\n[features]\ndefault = []\nusb = []\nserial = [\"usb\"]\nlog = []\n"
	const app = "[package]\nname = \"app\"\nedition = \"2024\"\n"
	for _, tc := range []struct {
		name, root, app, want string
	}{
		{"nothing asks", "", app + "[dependencies]\ndemo = { path = \"../demo\" }\n", "default"},
		{"the dependency lists it", "", app + "[dependencies]\ndemo = { path = \"../demo\", features = [\"serial\"] }\n", "default serial usb"},
		{"a default feature forwards it", "", app + "[features]\ndefault = [\"usb\"]\nusb = [\"demo/usb\"]\n[dependencies]\ndemo = { path = \"../demo\" }\n", "default usb"},
		{"a feature that is off", "", app + "[features]\nusb = [\"demo/usb\"]\n[dependencies]\ndemo = { path = \"../demo\" }\n", "default"},
		{"an optional dependency that is off", "", app + "[dependencies]\ndemo = { path = \"../demo\", optional = true, features = [\"usb\"] }\n", "default"},
		{"the workspace and the member list them", "[workspace.dependencies]\ndemo = { path = \"crates/demo\", features = [\"log\"] }\n", app + "[dependencies]\ndemo = { workspace = true, features = [\"usb\"] }\n", "default log usb"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := fixture.Args(t, "crates/demo", map[string]string{
				"Cargo.toml":             "[workspace]\nmembers = [\"crates/*\"]\n" + tc.root,
				"crates/demo/Cargo.toml": lib,
				"crates/demo/src/lib.rs": "pub fn f() {}\n",
				"crates/app/Cargo.toml":  tc.app,
			}, []string{"Cargo.toml"})
			l := &rustLang{}
			result := l.GenerateRules(withSubdirs(args))
			if len(l.errors) != 0 || len(result.Gen) == 0 {
				t.Fatalf("errors = %v, rules = %d", l.errors, len(result.Gen))
			}
			if got := strings.Join(result.Gen[0].AttrStrings("crate_features"), " "); got != tc.want {
				t.Errorf("crate_features = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestGenerateGivesUnitTestsTheFeaturesOfADevDependencyOnItself(t *testing.T) {
	const manifest = "[package]\nname = \"demo\"\nedition = \"2024\"\n[features]\ndefault = []\nregex = [\"log\"]\nlog = []\n"
	for _, tc := range []struct {
		name, root, deps, library, variant, unitTest string
	}{
		{"by path", "", "demo = { path = \".\", features = [\"regex\"] }\n", "default", "default log regex", "default log regex"},
		{"in a workspace", "[workspace]\nmembers = [\"crates/*\"]\n", "demo = { path = \".\", features = [\"regex\"] }\n", "default", "default log regex", "default log regex"},
		{"another crate", "", "other = { version = \"1\", features = [\"regex\"] }\n", "default", "", "default"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{
				"crates/demo/Cargo.toml": manifest + "[dev-dependencies]\n" + tc.deps,
				"crates/demo/src/lib.rs": "pub fn f() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n",
			}
			if tc.root != "" {
				files["Cargo.toml"] = tc.root
			}
			l := &rustLang{}
			result := l.GenerateRules(withSubdirs(fixture.Args(t, "crates/demo", files, []string{"Cargo.toml"})))
			if len(l.errors) != 0 {
				t.Fatalf("errors = %v", l.errors)
			}
			got := map[string]string{}
			for _, r := range result.Gen {
				got[r.Name()] = strings.Join(r.AttrStrings("crate_features"), " ")
			}
			if got["demo"] != tc.library || got["demo_dev_features"] != tc.variant || got["demo_test"] != tc.unitTest {
				t.Errorf("crate_features = %q, want library %q, variant %q and test %q", got, tc.library, tc.variant, tc.unitTest)
			}
		})
	}
}

func TestGenerateAddsBuiltinCratesNamedOnlyByPath(t *testing.T) {
	const manifest = "[package]\nname = \"demo\"\nedition = \"2024\"\n"
	for name, tc := range map[string]struct {
		source string
		want   []string
	}{
		"path":         {source: "fn serve(_: tonic::Request<()>) {}\nfn main() { tokio::spawn(async {}); }\n", want: []string{"@rules_dx//rust:tokio", "@rules_dx//rust:tonic"}},
		"local module": {source: "mod tonic {\n    pub struct Request;\n}\nfn serve(_: tonic::Request) {}\nfn main() {}\n"},
	} {
		t.Run(name, func(t *testing.T) {
			l := &rustLang{}
			args := fixture.Args(t, "crates/demo", map[string]string{"crates/demo/Cargo.toml": manifest, "crates/demo/src/main.rs": tc.source}, nil)
			result := l.GenerateRules(withSubdirs(args))
			if len(result.Gen) != 1 || len(l.errors) != 0 {
				t.Fatalf("generated %d rules, errors %v", len(result.Gen), l.errors)
			}
			l.Resolve(args.Config, resolverIndex(l), nil, result.Gen[0], result.Imports[0], label.New("", "crates/demo", "demo"))
			if got := result.Gen[0].AttrStrings("deps"); !slices.Equal(got, tc.want) || len(l.errors) != 0 {
				t.Errorf("deps = %q, want %q (errors %v)", got, tc.want, l.errors)
			}
		})
	}
}

func TestCargoTargetInAFolderWithABuildFileIsNamed(t *testing.T) {
	const manifest = "[package]\nname = \"demo\"\nedition = \"2024\"\n"
	const declared = manifest + "[[bin]]\nname = \"app\"\npath = \"app/main.rs\"\n"
	const hidden = "demo/app/main.rs is in no target: it is the root of the Cargo target app, but demo/app has its own build file; move the file, move what needs that build file into a folder below demo/app, or write the target there by hand"
	for name, tc := range map[string]struct{ manifest, folder, root, build, outer, want string }{
		"not written": {manifest: declared, folder: "demo/app", root: "demo/app/main.rs", want: hidden},
		"written":     {manifest: declared, folder: "demo/app", root: "demo/app/main.rs", build: `rust_binary(name = "app", srcs = ["main.rs"])`},
		"written in an outer package": {
			manifest: manifest,
			folder:   "demo/tests",
			root:     "demo/tests/flat.rs",
			outer:    `rust_test(name = "flat", srcs = ["//demo/tests:flat.rs"])`,
		},
		"discovered integration test": {
			manifest: manifest,
			folder:   "demo/tests",
			root:     "demo/tests/it/main.rs",
			want:     "demo/tests/it/main.rs is in no target: it is the root of the Cargo target it, but demo/tests has its own build file; move the file, move what needs that build file into a folder below demo/tests, or write the target there by hand",
		},
	} {
		t.Run(name, func(t *testing.T) {
			args := withSubdirs(fixture.Args(t, "demo", map[string]string{
				"demo/Cargo.toml":          tc.manifest,
				"demo/src/lib.rs":          "",
				tc.root:                    "fn main() {}\n",
				tc.folder + "/BUILD.bazel": tc.build,
				"demo/BUILD.bazel":         tc.outer,
			}, []string{"Cargo.toml"}))
			args.Config.Exts = map[string]any{}
			common.CacheDirs(args.Config)
			common.MarkPackage(args.Config, tc.folder)
			common.TakeSkippedFiles()
			NewLanguage().GenerateRules(args)
			var notices []string
			for _, taken := range common.TakeSkippedFiles() {
				notices = append(notices, taken.Message)
			}
			if got := strings.Join(notices, "\n"); got != tc.want {
				t.Errorf("notices = %q, want %q", got, tc.want)
			}
		})
	}
}

func writtenTestData(dir string) string {
	return "glob(\n    [\"" + dir + "/**\"],\n    allow_empty = True,\n)"
}

func TestTestsTakeTheTestDataOfTheirPackage(t *testing.T) {
	const header = "rust_test(\n    name = \"load_test\",\n    srcs = [\"tests/load.rs\"],\n    crate_root = \"tests/load.rs\",\n"
	for _, tc := range []struct {
		name, file, data, want string
	}{
		{"a fixture folder", "tests/fixtures/a.json", "", writtenTestData("tests/fixtures")},
		{"a testdata folder", "testdata/deep/a.json", "", writtenTestData("testdata")},
		{"a folder with its own package", "tests/data/BUILD.bazel", "", ""},
		{"no test data", "notes/a.json", "", ""},
		{"a folder that is gone", "notes/a.json", `glob(["tests/data/**"])`, ""},
		{"a second folder", "testdata/a.json", `glob(["tests/data/**"])`, writtenTestData("testdata")},
		{"data written by hand", "tests/data/a.json", `["//other:file"]`, `["//other:file"]`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := fixture.Args(t, "pkg/demo", map[string]string{
				"pkg/demo/Cargo.toml":    "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
				"pkg/demo/src/lib.rs":    "",
				"pkg/demo/tests/load.rs": "#[test]\nfn loads() {}\n",
				"pkg/demo/" + tc.file:    "{}\n",
			}, []string{"Cargo.toml"})
			existing := ""
			if tc.data != "" {
				existing = header + "    data = " + tc.data + ",\n)\n"
			}
			file, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte(existing))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			l := &rustLang{}
			result := l.GenerateRules(withSubdirs(args))
			merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, l.Kinds(), nil)
			file.Sync()
			at := slices.IndexFunc(file.Rules, func(r *rule.Rule) bool { return r.Name() == "load_test" })
			if at < 0 {
				t.Fatalf("errors = %v, file:\n%s", l.errors, file.Format())
			}
			got := ""
			if data := file.Rules[at].Attr("data"); data != nil {
				got = bzl.FormatString(data)
			}
			if got != tc.want {
				t.Errorf("data = %s, want %s", got, tc.want)
			}
		})
	}
}
