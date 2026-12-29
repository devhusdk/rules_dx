package fortran

import (
	"maps"
	"path/filepath"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const (
	greetModule = "module greet\nend module greet\n"
	mainProgram = "program main\n  use greet\nend program main\n"
)

func TestNames(t *testing.T) {
	for name, want := range map[string]bool{"greet.f90": true, "greet.F08": true, "legacy.f": true, "old.for": true, "old.FPP": true, "greet.f90.bak": false, "greet.inc": false} {
		if got := isSupported(name); got != want {
			t.Errorf("isSupported(%q) = %v, want %v", name, got, want)
		}
	}
	for name, want := range map[string]bool{"greet_test.f90": true, "greet_test.F": true, "greet.f90": false, "greet_test.inc": false} {
		if got := IsTestSource(name); got != want {
			t.Errorf("IsTestSource(%q) = %v, want %v", name, got, want)
		}
	}
}

func TestGenerate(t *testing.T) {
	type files = map[string]string
	for _, tc := range []struct {
		name, build string
		steps       []fixture.Step
	}{
		{
			name: "a program leaves the library",
			steps: []fixture.Step{
				{Write: files{"greet.f90": greetModule, "main.f90": mainProgram}, Want: files{"demo": LibraryKind, "demo.srcs": `["greet.f90"]`, "main": BinaryKind, "main.srcs": `["main.f90"]`}},
				{Remove: []string{"main.f90"}, Want: files{"demo.srcs": `["greet.f90"]`, "main": ""}},
			},
		},
		{
			name: "a test program is a test",
			steps: []fixture.Step{
				{Write: files{"greet.f90": greetModule, "greet_test.f90": mainProgram}, Want: files{"demo.srcs": `["greet.f90"]`, "greet_test": TestKind, "greet_test.srcs": `["greet_test.f90"]`}},
			},
		},
		{
			name: "a module named like a test belongs to the library",
			steps: []fixture.Step{
				{Write: files{"greet_test.f90": greetModule}, Want: files{"demo.srcs": `["greet_test.f90"]`, "greet_test": ""}},
			},
		},
		{
			name: "included files are headers",
			steps: []fixture.Step{
				{
					Write: files{
						"greet.f90":  "module greet\ninclude 'body.f90'\ninclude 'mpif.h'\nend module greet\n",
						"body.f90":   "integer :: x\n",
						"main.f90":   "#include \"size.h\"\n" + mainProgram,
						"size.h":     "",
						"a_test.f90": "program t\ninclude 'size.h'\nend program t\n",
					},
					Want: files{"demo.srcs": `["greet.f90"]`, "demo.hdrs": `["body.f90"]`, "main.hdrs": `["size.h"]`, "a_test.hdrs": `["size.h"]`},
				},
				{Write: files{"greet.f90": greetModule}, Remove: []string{"body.f90"}, Want: files{"demo.srcs": `["greet.f90"]`, "demo.hdrs": ""}},
			},
		},
		{
			name:  "a written library keeps its sources",
			build: "fortran_library(\n    name = \"fortran\",\n    srcs = [\"greet.f90\"],\n    visibility = [\"//visibility:public\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"greet.f90": greetModule, "more.f90": "module more\nend module more\n"}, Want: files{"fortran.srcs": `["greet.f90"]`, "demo.srcs": `["more.f90"]`}},
			},
		},
	} {
		t.Run(tc.name, func(t *testing.T) { fixture.Rerun(t, NewLanguage, tc.build, tc.steps...) })
	}
}

func TestProgramsInATestDirectoryAreTests(t *testing.T) {
	sources := map[string]string{"check.f90": mainProgram, "test.f90": mainProgram, "greet.f90": greetModule}
	for rel, want := range map[string]map[string]string{
		"test":          {"check_test": TestKind, "check_test.srcs": `["check.f90"]`, "test_test": TestKind},
		"pkg/test/unit": {"check_test": TestKind, "test_test": TestKind},
		"pkg/contest":   {"check": BinaryKind, "test": BinaryKind},
	} {
		t.Run(rel, func(t *testing.T) {
			library, err := common.DirTargetName(rel)
			if err != nil {
				t.Fatal(err)
			}
			want[library+".srcs"] = `["greet.f90"]`
			fixture.RerunAt(t, NewLanguage, rel, "", fixture.Step{Write: sources, Want: want}, fixture.Step{Remove: []string{"check.f90"}, Want: map[string]string{"check": "", "check_test": "", library + ".srcs": want[library+".srcs"]}})
		})
	}
}

func TestAProgramInATestDirectoryIsNoTest(t *testing.T) {
	type files = map[string]string
	const manifest = "../../fpm.toml"
	listed := func(fields string) string { return "name = \"app\"\n\n[[executable]]\nname = \"convert\"\n" + fields }
	written := func(kind, name string) string {
		return kind + "(\n    name = \"" + name + "\",\n    srcs = [\"convert.f90\"],\n)\n"
	}
	sources := files{"convert.f90": mainProgram, "check.f90": mainProgram, "greet.f90": greetModule}
	with := func(more files) files {
		all := maps.Clone(sources)
		maps.Copy(all, more)
		return all
	}
	for name, tc := range map[string]struct {
		build string
		steps []fixture.Step
	}{
		"fpm.toml lists it": {"", []fixture.Step{
			{Write: with(files{manifest: listed("source-dir = \"./test/unit/\"\nmain = \"convert.f90\"\n")}), Want: files{"convert": BinaryKind, "convert.srcs": `["convert.f90"]`, "convert_test": "", "check_test": TestKind, "unit.srcs": `["greet.f90"]`}},
			{Remove: []string{"convert.f90"}, Want: files{"convert": "", "convert_test": "", "check_test": TestKind}},
		}},
		"fpm.toml lists the default file": {"", []fixture.Step{
			{Write: with(files{"main.f90": mainProgram, manifest: listed("source-dir = \"test/unit\"\n")}), Want: files{"main": BinaryKind, "main_test": "", "convert_test": TestKind}},
		}},
		"fpm.toml lists a file named like a test": {"", []fixture.Step{
			{Write: files{"load_test.f90": "program load\nend program load\n", manifest: listed("source-dir = \"test/unit\"\nmain = \"load_test.f90\"\n")}, Want: files{"load_test": BinaryKind}},
		}},
		"fpm.toml lists a file elsewhere": {"", []fixture.Step{
			{Write: with(files{manifest: listed("main = \"convert.f90\"\n")}), Want: files{"convert": "", "convert_test": TestKind}},
		}},
		"the nearest fpm.toml lists nothing": {"", []fixture.Step{
			{Write: with(files{"../fpm.toml": "name = \"inner\"\n", manifest: listed("source-dir = \"test/unit\"\nmain = \"convert.f90\"\n")}), Want: files{"convert": "", "convert_test": TestKind}},
		}},
		"a binary has it": {written(BinaryKind, "convert"), []fixture.Step{
			{Write: sources, Want: files{"convert": BinaryKind, "convert_test": "", "check_test": TestKind}},
			{Want: files{"convert": BinaryKind, "convert_test": ""}},
		}},
		"a binary with another name has it": {written(BinaryKind, "tool"), []fixture.Step{
			{Write: sources, Want: files{"tool": BinaryKind, "tool.srcs": `["convert.f90"]`, "convert": "", "convert_test": "", "unit.srcs": `["greet.f90"]`}},
		}},
		"a test has it": {written(TestKind, "convert_test"), []fixture.Step{
			{Write: with(files{manifest: listed("source-dir = \"test/unit\"\nmain = \"convert.f90\"\n")}), Want: files{"convert": "", "convert_test": TestKind}},
		}},
	} {
		t.Run(name, func(t *testing.T) { fixture.RerunAt(t, NewLanguage, "test/unit", tc.build, tc.steps...) })
	}
}

func TestABrokenManifestIsReported(t *testing.T) {
	for content, want := range map[string][]string{
		"name = \"app\"\n":           nil,
		"[[executable]\n":            {"cannot read the manifest: "},
		"[[executable]]\nmain = 1\n": {"cannot read the manifest: "},
	} {
		lang := NewLanguage()
		fixture.GenerateAndFinish(lang, fixture.Args(t, "test", map[string]string{"fpm.toml": content, "test/check.f90": mainProgram}, []string{"check.f90"}))
		fixture.WantRefusals(t, lang, want)
	}
	args := fixture.Args(t, "test", map[string]string{"fpm.toml/x": "", "test/check.f90": mainProgram}, []string{"check.f90"})
	lang := NewLanguage()
	fixture.GenerateAndFinish(lang, args)
	fixture.WantRefusals(t, lang, []string{"cannot read the manifest: "})
}

func TestAnIncludeBelowThePackageIsNoSource(t *testing.T) {
	args := fixture.Args(t, "pkg/demo", map[string]string{
		"pkg/demo/greet.f90":      "module greet\ninclude 'parts/body.f90'\nend module greet\n",
		"pkg/demo/parts/body.f90": "integer :: x\n",
	}, []string{"greet.f90", "parts/body.f90"})
	file, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte("fortran_library(\n    name = \"demo\",\n    srcs = [\"greet.f90\"],\n    # keep\n    hdrs = [\"parts/body.f90\"],\n)\n"))
	if err != nil {
		t.Fatal(err)
	}
	args.File = file
	result := NewLanguage().GenerateRules(args)
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != "greet.f90" {
		t.Errorf("srcs = %q, want greet.f90", got)
	}
}

func TestIncludedFilesAreRead(t *testing.T) {
	fixture.CheckReads(t, NewLanguage, "pkg/demo/body.inc", func(t *testing.T) language.GenerateArgs {
		return fixture.Args(t, "pkg/demo", map[string]string{"pkg/demo/greet.f90": "include 'body.inc'\n", "pkg/demo/body.inc": ""}, []string{"body.inc", "greet.f90"})
	})
}

func TestUnreadableSourcesAreReported(t *testing.T) {
	fixture.CheckUnreadableSource(t, NewLanguage, LibraryKind, "srcs", "greet.f90")
}

func TestLocalModules(t *testing.T) {
	sources := map[string]string{
		"one/a.f90":   "module Alpha\nend module Alpha\n",
		"two/b.f90":   "module beta\nend module beta\nmodule shared\nend module shared\n",
		"three/c.f90": "module shared\nend module shared\n",
		"four/d.f":    "C     module hidden\n      module legacy\n      end module\n",
	}
	for _, tc := range []struct{ name, module, directives, deps, problem string }{
		{"one provider", "alpha", "", "//one", ""},
		{"fixed form", "legacy", "", "//four", ""},
		{"two providers", "shared", "", "", "//three, //two"},
		{"two providers and a mapping", "shared", "# gazelle:resolve fortran shared //two\n", "//two", ""},
		{"a module in a comment", "hidden", "", "", common.ManifestName(ecosystem)},
		{"no provider", "gone", "", "", common.ManifestName(ecosystem)},
	} {
		t.Run(tc.name, func(t *testing.T) {
			common.Errors.Reset()
			lang := common.MustAs[*common.SingleLang](NewLanguage())
			r := fixture.ResolveImports(t, lang, LibraryKind, tc.directives, sources, tc.module)
			if got := strings.Join(r.AttrStrings("deps"), ","); got != tc.deps {
				t.Errorf("deps = %q, want %q", got, tc.deps)
			}
			lang.AfterResolvingDeps(t.Context())
			var want []string
			if tc.problem != "" {
				want = []string{tc.problem}
			}
			fixture.WantErrors(t, common.Messages(common.Errors.Take()), want...)
		})
	}
}

func TestImportsInAConditionAreOptional(t *testing.T) {
	const guarded = "program main\n#ifdef USE_MPI\n  use mpi\n#endif\nend program main\n"
	const plain = "program main\n  use mpi\nend program main\n"
	const withDeps = "fortran_binary(\n    name = \"main\",\n    srcs = [\"main.f90\"],\n    deps = [\"@fpm//stdlib\"],\n)\n"
	const library = "fortran_library(\n    name = \"numerics\",\n    srcs = [\"mpi_code.f90\"],\n    deps = [\"//by_hand\"],\n)\n"
	const provider = "module mpi\nend module mpi\n"
	for _, tc := range []struct{ name, src, build, provider, deps, problem string }{
		{"guarded and unresolved", guarded, "", "", "", ""},
		{"guarded and resolved", guarded, "", provider, "//lib", ""},
		{"unguarded and unresolved", plain, "", "", "", `unresolved import "mpi"`},
		{"unguarded in a binary with deps", plain, withDeps, "", "", `unresolved import "mpi"`},
		{"unguarded after a condition", "#ifdef A\nuse other\n#endif\n" + plain, "", "", "", `unresolved import "mpi"`},
		{"guarded beside a written library that needs it", guarded, library, "", "", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			common.Errors.Reset()
			files := []string{"main.f90"}
			if tc.build == library {
				files = append(files, "mpi_code.f90")
			}
			args := fixture.Args(t, "pkg/demo", map[string]string{"pkg/demo/main.f90": tc.src, "pkg/demo/mpi_code.f90": "module mpi_code\n  use mpi\nend module mpi_code\n", "lib/mpi.f90": tc.provider}, files)
			args.File = fixture.DirectivesFile(t, tc.build)
			cfg := fixture.ResolverConfig(t, nil)
			cfg.RepoRoot = args.Config.RepoRoot
			args.Config = cfg
			lang := common.MustAs[*common.SingleLang](NewLanguage())
			lang.Before(t.Context())
			lang.Configure(cfg, "pkg/demo", args.File)
			result := lang.GenerateRules(args)
			if result.Gen[0].Name() != "main" {
				t.Fatalf("generated %s first, want main", result.Gen[0].Name())
			}
			if tc.build == library && len(fixture.Created(t, lang, args.File, result)) != 1 {
				t.Fatal("want only main beside the written library")
			}
			index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
			lib := rule.NewRule(LibraryKind, "lib")
			lib.SetAttr("srcs", []string{"mpi.f90"})
			index.AddRule(cfg, lib, rule.EmptyFile(filepath.Join(cfg.RepoRoot, "lib", "BUILD.bazel"), "lib"))
			index.Finish()
			main := rule.NewRule(BinaryKind, "main")
			lang.Resolve(cfg, index, nil, main, result.Imports[0], label.New("", "pkg/demo", "main"))
			if got := strings.Join(main.AttrStrings("deps"), ","); got != tc.deps {
				t.Errorf("deps = %q, want %q", got, tc.deps)
			}
			lang.AfterResolvingDeps(t.Context())
			var want []string
			if tc.problem != "" {
				want = []string{tc.problem}
			}
			fixture.WantErrors(t, common.Messages(common.Errors.Take()), want...)
		})
	}
}

func TestLockedModules(t *testing.T) {
	fixture.CheckLockedImports(t, NewLanguage(), fixture.LockedImports{
		Kind:    LibraryKind,
		Lock:    common.LockName(ecosystem),
		Content: `{"ecosystem": "fpm", "packages": [{"name": "stdlib", "provides": ["stdlib_kinds"]}, {"name": "test-drive", "provides": ["testdrive"]}]}`,
		Imports: common.WrapImportSet([]string{"stdlib_kinds", "testdrive"}),
		Deps:    "@fpm//stdlib,@fpm//test-drive",
	})
}

func TestGenerateRootPackage(t *testing.T) {
	fixture.CheckRootLibrary(t, NewLanguage(), LibraryKind, map[string]string{"greet.f90": greetModule}, "greet.f90")
}

func TestMergedDeps(t *testing.T) {
	files := map[string]string{"greet.f90": greetModule, "main.f90": mainProgram}
	fixture.CheckMergedDeps(t, NewLanguage, files, "", `[":app"]`)
	fixture.CheckMergedDeps(t, NewLanguage, files, "fortran_binary(\n    name = \"main\",\n    srcs = [\"main.f90\"],\n    deps = [\"//cc:by_hand\"],\n)\n", `["//cc:by_hand", ":app"]`)
}
