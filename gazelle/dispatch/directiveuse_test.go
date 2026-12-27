package dispatch

import (
	"cmp"
	"context"
	"flag"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/bazel-gazelle/rule"
	"github.com/bazelbuild/bazel-gazelle/walk"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

type directiveRun struct {
	scope string
	dir   string
	langs []string
	lang  string
}

func (r directiveRun) generate(t *testing.T, root string) common.IntendedManifest {
	t.Helper()
	out := filepath.Join(t.TempDir(), "intended.json")
	t.Setenv(common.EnvIntendedManifest, out)
	t.Setenv(common.EnvGenerateMode, "default")
	t.Setenv(common.EnvGenerateScope, r.scope)
	stubExit(t)

	langs := []language.Language{composedByName()[cmp.Or(r.lang, "python")](), &dispatchLang{}}
	resolver := &resolve.Configurer{}
	cexts := []config.Configurer{&walk.Configurer{}, resolver}
	for _, lang := range langs {
		lifecycle(t, lang).Before(context.Background())
		cexts = append(cexts, lang)
	}
	cfg := freshConfig(root)
	flags := flag.NewFlagSet("gazelle", flag.ContinueOnError)
	for _, cext := range cexts {
		cext.RegisterFlags(flags, "update", cfg)
	}
	if err := flags.Parse(nil); err != nil {
		t.Fatal(err)
	}
	for _, cext := range cexts {
		if err := cext.CheckFlags(flags, cfg); err != nil {
			t.Fatal(err)
		}
	}
	cfg.Langs = r.langs
	cfg.ModuleToApparentName = func(string) string { return "" }

	type generated struct {
		config *config.Config
		file   *rule.File
		result language.GenerateResult
	}
	var packages []generated
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return langs[0] })
	err := walk.Walk2(cfg, cexts, []string{filepath.Join(root, r.dir)}, walk.VisitAllUpdateSubdirsMode, func(args walk.Walk2FuncArgs) walk.Walk2FuncResult {
		if !args.Update {
			return walk.Walk2FuncResult{}
		}
		generate := language.GenerateArgs{
			Config: args.Config, Dir: args.Dir, Rel: args.Rel, File: args.File,
			Subdirs: args.Subdirs, RegularFiles: args.RegularFiles, GenFiles: args.GenFiles,
		}
		rules := langs[0].GenerateRules(generate)
		generate.OtherGen, generate.OtherEmpty = rules.Gen, rules.Empty
		langs[1].GenerateRules(generate)
		file := args.File
		if file == nil {
			file = rule.EmptyFile(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel)
		}
		merger.MergeFile(file, rules.Empty, rules.Gen, merger.PreResolve, langs[0].Kinds(), nil)
		for _, r := range file.Rules {
			index.AddRule(args.Config, r, file)
		}
		packages = append(packages, generated{args.Config, file, rules})
		return walk.Walk2FuncResult{}
	})
	if err != nil {
		t.Fatal(err)
	}
	index.Finish()
	for _, pkg := range packages {
		for i, r := range pkg.result.Gen {
			langs[0].Resolve(pkg.config, index, nil, r, pkg.result.Imports[i], label.New("", pkg.file.Pkg, r.Name()))
		}
	}
	for _, lang := range langs {
		lifecycle(t, lang).AfterResolvingDeps(context.Background())
	}
	return readManifest(t, out)
}

func TestUnusedDirectivesAreNamed(t *testing.T) {
	const wholeRepo = `[{"element":"//...","dirs":[""],"recursive":true}]`
	type files = map[string]string
	type unused = common.UnusedDirective
	for _, tc := range []struct {
		name   string
		run    directiveRun
		files  files
		failed bool
		want   []unused
	}{
		{
			name: "a resolve line counts as used by the import it maps",
			files: files{
				"app/BUILD.bazel": "# gazelle:resolve python mapped //x:mapped\n\n# gazelle:resolve python gone //x:gone\n",
				"app/a.py":        "import mapped\n",
			},
			want: []unused{{Path: "app/BUILD.bazel", Line: 3, Directive: "# gazelle:resolve python gone //x:gone"}},
		},
		{
			name: "a subfolder uses an inherited line",
			files: files{
				"BUILD.bazel":     "# gazelle:resolve python mapped //x:mapped\n# gazelle:resolve python gone //x:gone\n",
				"app/sub/a.py":    "import mapped\n",
				"app/BUILD.bazel": "",
			},
			want: []unused{{Path: "BUILD.bazel", Line: 2, Directive: "# gazelle:resolve python gone //x:gone"}},
		},
		{
			name: "the nearest line and the last of two equal lines win",
			files: files{
				"BUILD.bazel":     "# gazelle:resolve python mapped //x:far\n",
				"app/BUILD.bazel": "# gazelle:resolve python mapped //x:first\n# gazelle:resolve python python mapped //x:last\n",
				"app/a.py":        "import mapped\n",
			},
			want: []unused{
				{Path: "BUILD.bazel", Line: 1, Directive: "# gazelle:resolve python mapped //x:far"},
				{Path: "app/BUILD.bazel", Line: 1, Directive: "# gazelle:resolve python mapped //x:first"},
			},
		},
		{
			name: "an exact line wins over a regexp and the last regexp wins",
			files: files{
				"BUILD.bazel":     "# gazelle:resolve python exact //x:exact\n",
				"app/BUILD.bazel": "# gazelle:resolve_regexp python ^exact$ //x:one\n# gazelle:resolve_regexp python ^map //x:two\n# gazelle:resolve_regexp python python ^mapped$ //x:three\n",
				"app/a.py":        "import exact\nimport mapped\n",
			},
			want: []unused{
				{Path: "app/BUILD.bazel", Line: 1, Directive: "# gazelle:resolve_regexp python ^exact$ //x:one"},
				{Path: "app/BUILD.bazel", Line: 2, Directive: "# gazelle:resolve_regexp python ^map //x:two"},
			},
		},
		{
			name: "a line affects the dx targets of its language in its package and below",
			files: files{
				"BUILD.bazel":       "# gazelle:resolve python gone //x:gone\n# gazelle:resolve go gone //x:gone\n",
				"app/BUILD.bazel":   "# gazelle:exclude gone\n\npython_library(\n    name = \"lib\",\n    srcs = [\"a.py\"],\n)\n",
				"app/a.py":          "",
				"other/BUILD.bazel": "# gazelle:resolve python gone //x:gone\n",
			},
			want: []unused{
				{Path: "BUILD.bazel", Line: 1, Directive: "# gazelle:resolve python gone //x:gone", AffectsTargets: true},
				{Path: "BUILD.bazel", Line: 2, Directive: "# gazelle:resolve go gone //x:gone"},
				{Path: "app/BUILD.bazel", Line: 1, Directive: "# gazelle:exclude gone", DependsOnPath: "app/gone"},
				{Path: "other/BUILD.bazel", Line: 1, Directive: "# gazelle:resolve python gone //x:gone"},
			},
		},
		{
			name: "a line does not affect the targets of another project's rules",
			files: files{
				"app/BUILD.bazel": "load(\"@rules_go//go:def.bzl\", \"go_library\")\n\n# gazelle:resolve go gone //x:gone\n\ngo_library(\n    name = \"lib\",\n    srcs = [\"a.go\"],\n    importpath = \"example.com/lib\",\n)\n",
			},
			want: []unused{{Path: "app/BUILD.bazel", Line: 3, Directive: "# gazelle:resolve go gone //x:gone"}},
		},
		{
			name: "lines of a language dx lacks are not judged",
			files: files{
				"BUILD.bazel": "# gazelle:resolve cobol gone //x:gone\n# gazelle:resolve_regexp cobol python gone //x:gone\n",
			},
			want: []unused{},
		},
		{
			name: "lines of the languages a run leaves out are not judged",
			run:  directiveRun{langs: []string{"dispatch", "go"}},
			files: files{
				"BUILD.bazel": "# gazelle:resolve python gone //x:gone\n# gazelle:resolve go gone //x:gone\n",
			},
			want: []unused{{Path: "BUILD.bazel", Line: 2, Directive: "# gazelle:resolve go gone //x:gone"}},
		},
		{
			name: "a literal exclude needs a file, a folder or a declared output",
			files: files{
				"BUILD.bazel": "# gazelle:exclude app/a.py\n# gazelle:exclude skipped\n# gazelle:exclude out.py\n# gazelle:exclude **/*_pb2.py\n# gazelle:exclude gone\n# gazelle:exclude *.{js,ts}\n# gazelle:exclude ../up\n\ngenrule(\n    name = \"gen\",\n    outs = [\"out.py\"],\n    cmd = \"\",\n)\n",
				"app/a.py":    "", "app/deep/b_pb2.py": "", "skipped/c.txt": "",
			},
			want: []unused{{Path: "BUILD.bazel", Line: 5, Directive: "# gazelle:exclude gone", DependsOnPath: "gone"}},
		},
		{
			name: "excludes under update_only are not judged",
			files: files{
				"BUILD.bazel": "# gazelle:generation_mode update_only\n# gazelle:exclude gone\n",
			},
			want: []unused{},
		},
		{
			name: "an ignored folder needs something to hide",
			files: files{
				"sources/BUILD.bazel": "# gazelle:ignore\n",
				"sources/a.py":        "",
				"below/BUILD.bazel":   "# gazelle:ignore\n",
				"below/sub/a.py":      "",
				"rules/BUILD.bazel":   "# gazelle:ignore\n\npython_library(name = \"rules\")\n",
				"outs/BUILD.bazel":    "# gazelle:ignore\n\ngenrule(\n    name = \"gen\",\n    outs = [\"out.py\"],\n)\n",
				"bzl/BUILD.bazel":     "# gazelle:ignore\n\nfilegroup(name = \"bzl\")\n",
				"bzl/defs.bzl":        "",
				"nested/BUILD.bazel":  "# gazelle:ignore\n", "nested/sub/BUILD.bazel": "", "nested/sub/a.py": "",
			},
			want: []unused{
				{Path: "bzl/BUILD.bazel", Line: 1, Directive: "# gazelle:ignore", DependsOnPath: "bzl"},
				{Path: "nested/BUILD.bazel", Line: 1, Directive: "# gazelle:ignore", DependsOnPath: "nested"},
			},
		},
		{
			name: "the Rust corpus reads what an ignore or a second exclude names",
			files: files{
				"BUILD.bazel":           "# gazelle:dx_rust_corpus true\n# gazelle:exclude */testdata\n# gazelle:exclude app/testdata\n# gazelle:exclude gone\n",
				"app/testdata/a.bzl":    "",
				"build/BUILD.bazel":     "# gazelle:ignore\n",
				"off/BUILD.bazel":       "# gazelle:dx_rust_corpus false\n# gazelle:exclude */data\n# gazelle:exclude sub/data\n",
				"off/sub/data/a.bzl":    "",
				"off/build/BUILD.bazel": "# gazelle:ignore\n",
			},
			want: []unused{
				{Path: "BUILD.bazel", Line: 4, Directive: "# gazelle:exclude gone", DependsOnPath: "gone"},
				{Path: "off/BUILD.bazel", Line: 3, Directive: "# gazelle:exclude sub/data", DependsOnPath: "off/sub/data"},
				{Path: "off/build/BUILD.bazel", Line: 1, Directive: "# gazelle:ignore", DependsOnPath: "off/build"},
			},
		},
		{
			name: "dx_module_srcs adds a rule that an ignore stops",
			files: files{
				"on/BUILD.bazel":  "# gazelle:dx_module_srcs true\n# gazelle:ignore\n",
				"off/BUILD.bazel": "# gazelle:dx_module_srcs false\n# gazelle:ignore\n",
			},
			want: []unused{{Path: "off/BUILD.bazel", Line: 2, Directive: "# gazelle:ignore", DependsOnPath: "off"}},
		},
		{
			name: "Go uses the line that maps an import path",
			run:  directiveRun{lang: "go"},
			files: files{
				"app/BUILD.bazel": "# gazelle:resolve go example.com/mapped //x:mapped\n# gazelle:resolve go example.com/gone //x:gone\n",
				"app/a.go":        "package app\n\nimport _ \"example.com/mapped\"\n",
				"go.mod":          "module example.com/repo\n",
			},
			want: []unused{{Path: "app/BUILD.bazel", Line: 2, Directive: "# gazelle:resolve go example.com/gone //x:gone"}},
		},
		{
			name: "Rust uses the lines for an import, a path, a pattern and a test",
			run:  directiveRun{lang: "rust"},
			files: files{
				"app/BUILD.bazel": "# gazelle:resolve rust imported //x:imported\n# gazelle:resolve rust by_path //x:by_path\n# gazelle:resolve_regexp rust ^match //x:matched\n# gazelle:resolve rust tested //x:tested\n# gazelle:resolve rust gone //x:gone\n# gazelle:resolve_regexp rust ^gone$ //x:gone\n",
				"app/src/lib.rs":  "use imported::A;\nuse matched::B;\npub fn f() { by_path::f(); }\n#[cfg(test)]\nmod tests {\n    use tested::C;\n    #[test]\n    fn t() {}\n}\n",
			},
			want: []unused{
				{Path: "app/BUILD.bazel", Line: 5, Directive: "# gazelle:resolve rust gone //x:gone"},
				{Path: "app/BUILD.bazel", Line: 6, Directive: "# gazelle:resolve_regexp rust ^gone$ //x:gone"},
			},
		},
		{
			name: "a Rust line for a crate that Cargo.toml provides or a module hides does nothing",
			run:  directiveRun{lang: "rust"},
			files: files{
				"Cargo.toml":      "[workspace]\nmembers = [\"app\"]\n",
				"Cargo.lock":      "version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\ndependencies = [\"serde\"]\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n",
				"MODULE.bazel":    "crate = use_extension(\"@rules_rust//crate_universe:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lockfile = \"//:Cargo.lock\", manifests = [\"//:Cargo.toml\"])\nuse_repo(crate, \"crates\")\n",
				"app/Cargo.toml":  "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\nserde = \"1\"\n",
				"app/BUILD.bazel": "# gazelle:resolve rust serde //x:serde\n# gazelle:resolve rust hidden //x:hidden\n# gazelle:resolve rust mapped //x:mapped\n",
				"app/src/lib.rs":  "mod inner { pub mod hidden { pub fn f() {} } }\nuse serde::A;\nuse mapped::B;\nuse inner::*;\npub fn f() { hidden::f(); serde::f(); }\n",
			},
			want: []unused{
				{Path: "app/BUILD.bazel", Line: 1, Directive: "# gazelle:resolve rust serde //x:serde"},
				{Path: "app/BUILD.bazel", Line: 2, Directive: "# gazelle:resolve rust hidden //x:hidden"},
			},
		},
		{
			name: "a Rust line counts as used when it gives a listed crate another name and a local crate wins",
			run:  directiveRun{lang: "rust"},
			files: files{
				"util/BUILD.bazel":  "",
				"util/src/lib.rs":   "",
				"local/BUILD.bazel": "# gazelle:resolve rust old @tools//util\n\nrust_library(\n    name = \"local\",\n    srcs = [\"src/lib.rs\"],\n    crate_root = \"src/lib.rs\",\n    deps = [\"//util\", \"@tools//util\"],\n)\n",
				"local/src/lib.rs":  "use util::f;\n",
				"regex/BUILD.bazel": "# gazelle:resolve_regexp rust ^old$ @tools//util\n\nrust_library(\n    name = \"regex\",\n    srcs = [\"src/lib.rs\"],\n    crate_root = \"src/lib.rs\",\n    deps = [\"//util\", \"@tools//util\"],\n)\n",
				"regex/src/lib.rs":  "use util::f;\n",
				"alone/BUILD.bazel": "# gazelle:resolve rust old @tools//other\n\nrust_library(\n    name = \"alone\",\n    srcs = [\"src/lib.rs\"],\n    crate_root = \"src/lib.rs\",\n    deps = [\"@tools//other\"],\n)\n",
				"alone/src/lib.rs":  "use other::f;\n",
			},
			want: []unused{{Path: "alone/BUILD.bazel", Line: 1, Directive: "# gazelle:resolve rust old @tools//other", AffectsTargets: true}},
		},
		{
			name: "Fortran uses the lines for a required and a guarded module",
			run:  directiveRun{lang: "fortran"},
			files: files{
				"app/BUILD.bazel": "# gazelle:resolve fortran mapped //x:mapped\n# gazelle:resolve fortran guarded //x:guarded\n# gazelle:resolve fortran gone //x:gone\n",
				"app/a.F90":       "module a\nuse mapped\n#ifdef HAVE_GUARDED\nuse guarded\n#endif\nend module a\n",
			},
			want: []unused{{Path: "app/BUILD.bazel", Line: 3, Directive: "# gazelle:resolve fortran gone //x:gone"}},
		},
		{
			name: "OCaml uses the line that maps a module",
			run:  directiveRun{lang: "ocaml"},
			files: files{
				"app/BUILD.bazel": "# gazelle:resolve ocaml Mapped //x:mapped\n# gazelle:resolve ocaml Gone //x:gone\n",
				"app/a.ml":        "let x = Mapped.y\n",
			},
			want: []unused{{Path: "app/BUILD.bazel", Line: 2, Directive: "# gazelle:resolve ocaml Gone //x:gone"}},
		},
		{
			name: "Ruby uses the line that names the gem running a spec",
			run:  directiveRun{lang: "ruby"},
			files: files{
				"app/BUILD.bazel": "# gazelle:resolve ruby rspec @gems\n# gazelle:resolve ruby gone @gems\n",
				"app/a_spec.rb":   "describe(\"a\") {}\n",
			},
			want: []unused{{Path: "app/BUILD.bazel", Line: 2, Directive: "# gazelle:resolve ruby gone @gems"}},
		},
		{
			name: "JavaScript uses the lines for a package, a local file and a paths alias",
			run:  directiveRun{lang: "javascript"},
			files: files{
				"app/BUILD.bazel":   "# gazelle:resolve javascript mapped //x:mapped\n# gazelle:resolve javascript app/near/index //x:near\n# gazelle:resolve javascript app/far/file //x:far\n# gazelle:resolve javascript gone //x:gone\n",
				"app/a.js":          "import \"mapped\";\nimport \"./near\";\nimport \"@far/file\";\n",
				"app/jsconfig.json": "{\"compilerOptions\": {\"paths\": {\"@far/*\": [\"./far/*\"]}}}\n",
			},
			want: []unused{{Path: "app/BUILD.bazel", Line: 4, Directive: "# gazelle:resolve javascript gone //x:gone"}},
		},
		{
			name: "an exclude of a source or test folder needs the folder",
			run:  directiveRun{lang: "php"},
			files: files{
				"BUILD.bazel": "# gazelle:exclude src\n# gazelle:exclude tests\n# gazelle:exclude test\n",
				"A.php":       "<?php\nclass A {}\n",
				"src/B.php":   "<?php\nclass B {}\n",
				"test":        "",
			},
			want: []unused{{Path: "BUILD.bazel", Line: 2, Directive: "# gazelle:exclude tests", DependsOnPath: "tests"}},
		},
		{
			name: "a line from a directive file has no line to name",
			files: files{
				"BUILD.bazel":       "# gazelle:directive_file shared.txt\n# gazelle:exclude gone\n",
				"shared.txt":        "# gazelle:exclude also_gone\n",
				"other/a.py":        "",
				"other/BUILD.bazel": "",
			},
			want: []unused{{Path: "BUILD.bazel", Line: 2, Directive: "# gazelle:exclude gone", DependsOnPath: "gone"}},
		},
		{
			name: "a partial run judges nothing",
			run:  directiveRun{scope: `[{"element":"//app/...","dirs":["app"],"recursive":true}]`, dir: "app"},
			files: files{
				"BUILD.bazel":     "# gazelle:exclude gone\n",
				"app/BUILD.bazel": "# gazelle:resolve python gone //x:gone\n",
			},
			want: []unused{},
		},
		{
			name: "the root package alone is a partial run",
			run:  directiveRun{scope: `[{"element":"//:all","dirs":[""],"recursive":false}]`},
			files: files{
				"BUILD.bazel": "# gazelle:exclude gone\n",
			},
			want: []unused{},
		},
		{
			name: "lines above a folder the scope leaves out are not judged",
			run:  directiveRun{scope: `[{"element":"//...","dirs":[""],"recursive":true,"excluded":["app/vendor"]}]`},
			files: files{
				"BUILD.bazel":       "# gazelle:exclude gone\n",
				"app/BUILD.bazel":   "# gazelle:exclude gone\n",
				"other/BUILD.bazel": "# gazelle:exclude gone\n",
			},
			want: []unused{{Path: "other/BUILD.bazel", Line: 1, Directive: "# gazelle:exclude gone", DependsOnPath: "other/gone"}},
		},
		{
			name: "a run with an error judges nothing",
			files: files{
				"app/BUILD.bazel": "# gazelle:resolve python gone //x:gone\n",
				"app/a.py":        "import missing\n",
			},
			failed: true,
			want:   []unused{},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if tc.run.scope == "" {
				tc.run.scope = wholeRepo
			}
			root := t.TempDir()
			fixture.WriteAll(t, root, tc.files)
			for _, count := range []string{"first", "second"} {
				manifest := tc.run.generate(t, root)
				if failed := manifest.Result == common.IntendedResultFailed; failed != tc.failed {
					t.Fatalf("%s run: result = %q, errors = %+v, want failed: %v", count, manifest.Result, manifest.Errors, tc.failed)
				}
				if !reflect.DeepEqual(manifest.UnusedDirectives, tc.want) {
					t.Errorf("%s run: unused = %+v, want %+v", count, manifest.UnusedDirectives, tc.want)
				}
			}
		})
	}
}
