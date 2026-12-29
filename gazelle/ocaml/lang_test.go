package ocaml

import (
	"context"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func repoConfig(root string) *config.Config {
	c := config.New()
	c.RepoRoot = root
	c.ValidBuildFileNames = config.DefaultValidBuildFileNames
	return c
}

func TestGenerateModules(t *testing.T) {
	lang := NewLanguage()
	res := fixture.GenerateAt(t, lang, "pkg", map[string]string{
		"pkg/a.ml": "let x = B.y\n", "pkg/a.mli": "val x : C.t\n", "pkg/b.ml": "let y = 1\n",
	}, []string{"b.ml", "a.ml", "a.mli", "orphan.mli", "notes.txt"})
	if len(res.Gen) != 2 {
		t.Fatalf("got %d rules, want 2", len(res.Gen))
	}
	a, b := res.Gen[0], res.Gen[1]
	if a.Name() != "a" || a.AttrString("src") != "a.ml" || a.AttrString("sig") != "a.mli" {
		t.Errorf("bad a rule: %v", a.Name())
	}
	if b.Name() != "b" || b.AttrString("sig") != "" {
		t.Errorf("bad b rule: %v", b.Name())
	}
	for i, want := range [][]string{{"B", "C"}, nil} {
		refs, _ := common.UnwrapRefImportSet(res.Imports[i])
		if got := common.RefRoots(refs); !slices.Equal(got, want) {
			t.Errorf("imports of %s = %q, want %q", res.Gen[i].Name(), got, want)
		}
	}
}

func TestNoSourcesNoRules(t *testing.T) {
	res := NewLanguage().GenerateRules(language.GenerateArgs{Config: repoConfig(t.TempDir()), Rel: "pkg", RegularFiles: []string{"x.txt"}})
	if len(res.Gen) != 0 {
		t.Fatalf("got %d rules", len(res.Gen))
	}
}

func TestGenerateSkipsPackageOwnedByAncestor(t *testing.T) {
	root := t.TempDir()
	build := `ocaml_module(name = "a", src = "pkg/a.ml")`
	if err := os.WriteFile(filepath.Join(root, "BUILD.bazel"), []byte(build), 0o644); err != nil {
		t.Fatal(err)
	}
	res := NewLanguage().GenerateRules(language.GenerateArgs{Config: repoConfig(root), Rel: "pkg", RegularFiles: []string{"a.ml"}})
	if len(res.Gen) != 0 {
		t.Fatalf("got %d rules, want none under an ancestor-owned package", len(res.Gen))
	}
	if got := common.TakeAncestorOwned(); len(got) != 1 || got[0].Package != "pkg" || got[0].Rule != "//:a" {
		t.Fatalf("notices = %v, want pkg owned by //:a", got)
	}
}

func ocamlFile(t *testing.T, build string) *rule.File {
	t.Helper()
	f, err := rule.LoadData("BUILD.bazel", "pkg", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	return f
}

func emptyNames(res language.GenerateResult) []string {
	var names []string
	for _, r := range res.Empty {
		names = append(names, r.Name())
	}
	return names
}

func TestGenerateSkipsSourcesClaimedByOtherKinds(t *testing.T) {
	file := ocamlFile(t, `load("@rules_dx//ocaml:defs.bzl", "ocaml_binary")

ocaml_binary(name = "fuzz_bin", main = "fuzz.ml")`)
	res := NewLanguage().GenerateRules(language.GenerateArgs{Config: repoConfig(t.TempDir()), Rel: "pkg", File: file, RegularFiles: []string{"fuzz.ml", "lib.ml"}})
	if len(res.Gen) != 1 || res.Gen[0].Name() != "lib" {
		t.Fatalf("gen = %v, want only lib", res.Gen)
	}
}

func TestGenerateKeepsModulesWithGeneratedSrc(t *testing.T) {
	file := ocamlFile(t, `genrule(name = "gen", outs = ["made.ml"])
ocaml_module(name = "made", src = "made.ml")
ocaml_module(name = "ext", src = "@dep//:ext.ml")
ocaml_module(name = "sub", src = "sub/x.ml")
ocaml_module(name = "gone", src = "gone.ml")`)
	res := NewLanguage().GenerateRules(language.GenerateArgs{Config: repoConfig(t.TempDir()), Rel: "pkg", File: file, RegularFiles: []string{"x.txt"}})
	if got := emptyNames(res); len(got) != 1 || got[0] != "gone" {
		t.Fatalf("stale = %v, want [gone]", got)
	}
}

func TestGenerateTests(t *testing.T) {
	for _, tc := range []struct {
		name, build string
		files       []string
		want        map[string]string
	}{
		{"new", ``, []string{"a_test.ml", "a_test.mli"}, map[string]string{"main": "a_test.ml", "sig": "a_test.mli", "size": ""}},
		{"default main", `ocaml_test(name = "a_test")`, []string{"a_test.ml"}, map[string]string{"main": "", "size": ""}},
		{"other test", `ocaml_test(name = "other", main = "a_test.ml")`, []string{"a_test.ml"}, nil},
		{"module", `ocaml_module(name = "helper", src = "a_test.ml")`, []string{"a_test.ml"}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			res := NewLanguage().GenerateRules(language.GenerateArgs{Config: repoConfig(t.TempDir()), Rel: "test", File: ocamlFile(t, tc.build), RegularFiles: tc.files})
			if len(res.Empty) != 0 {
				t.Errorf("stale = %v, want none", emptyNames(res))
			}
			if tc.want == nil {
				if len(res.Gen) != 0 {
					t.Fatalf("gen = %v, want none", res.Gen)
				}
				return
			}
			if len(res.Gen) != 1 || res.Gen[0].Kind() != TestKind || res.Gen[0].Name() != "a_test" {
				t.Fatalf("gen = %v, want the test a_test", res.Gen)
			}
			for attr, want := range tc.want {
				if got := res.Gen[0].AttrString(attr); got != want {
					t.Errorf("%s = %q, want %q", attr, got, want)
				}
			}
		})
	}
}

func TestExecutablesClaimTheirDefaultMain(t *testing.T) {
	file := ocamlFile(t, `ocaml_binary(name = "tool")`)
	res := NewLanguage().GenerateRules(language.GenerateArgs{Config: repoConfig(t.TempDir()), Rel: "pkg", File: file, RegularFiles: []string{"tool.ml"}})
	if len(res.Gen) != 0 {
		t.Fatalf("gen = %v, want no module for tool.ml", res.Gen)
	}
}

func TestMainFileIsAProgramUnlessAModule(t *testing.T) {
	for _, tc := range []struct {
		name, build string
		files       map[string]string
		want        string
	}{
		{"alone", ``, map[string]string{"other.ml": "let x = 1"}, BinaryKind},
		{"has an interface", ``, map[string]string{"main.mli": ""}, ModuleKind},
		{"imported by a module", ``, map[string]string{"other.ml": "let x = Main.run"}, ModuleKind},
		{"imported by an interface", ``, map[string]string{"other.mli": "val x : Main.t"}, ModuleKind},
		{"written as a module", `ocaml_module(name = "main", src = "main.ml")`, nil, ModuleKind},
	} {
		t.Run(tc.name, func(t *testing.T) {
			tree := map[string]string{"pkg/main.ml": "let () = ()"}
			files := []string{"main.ml"}
			for name, content := range tc.files {
				tree["pkg/"+name] = content
				files = append(files, name)
			}
			args := fixture.Args(t, "pkg", tree, files)
			args.File = ocamlFile(t, tc.build)
			for _, r := range NewLanguage().GenerateRules(args).Gen {
				if r.Name() == "main" {
					if r.Kind() != tc.want {
						t.Errorf("kind = %s, want %s", r.Kind(), tc.want)
					}
					return
				}
			}
			t.Error("no target for main.ml")
		})
	}
}

func TestDeletedDefaultMainIsStale(t *testing.T) {
	file := ocamlFile(t, `ocaml_test(name = "a_test")`)
	res := NewLanguage().GenerateRules(language.GenerateArgs{Config: repoConfig(t.TempDir()), Rel: "pkg", File: file, RegularFiles: []string{"x.txt"}})
	if got := emptyNames(res); len(got) != 1 || got[0] != "a_test" {
		t.Fatalf("stale = %v, want [a_test]", got)
	}
}

func TestUnreadableSourcesAreReported(t *testing.T) {
	for _, file := range []string{"a.ml", "a.mli"} {
		fixture.CheckReads(t, NewLanguage, "pkg/"+file, func(t *testing.T) language.GenerateArgs {
			return fixture.Args(t, "pkg", map[string]string{"pkg/a.ml": "", "pkg/a.mli": ""}, []string{"a.ml", "a.mli"})
		})
	}
}

func TestResolveDeps(t *testing.T) {
	const modules = `ocaml_module(name = "greet", src = "greet.ml")
`
	for _, tc := range []struct{ name, build, source, want string }{
		{"module", modules, "let x = Greet.y", `[":greet"]`},
		{"module_name", `ocaml_module(name = "impl", src = "greet.ml", module_name = "hello")
`, "let x = Hello.y", `[":impl"]`},
		{"signature", `ocaml_signature(name = "hello_sig", src = "hello.mli")
ocaml_module(name = "impl", src = "greet.ml", sig = ":hello_sig")
`, "let x = Hello.y", `[":impl"]`},
		{"named signature", `ocaml_signature(name = "hello_sig", src = "h.mli", module_name = "hello")
ocaml_module(name = "impl", src = "greet.ml", sig = ":hello_sig")
`, "let x = Hello.y", `[":impl"]`},
		{"sibling before the stdlib", `ocaml_module(name = "queue", src = "greet.ml")
`, "let x = Queue.y", `[":queue"]`},
		{"stdlib", modules, "let x = Queue.create Greet.y", `[":greet"]`},
		{"toolchain library", modules, "let x = Unix.time ()", `["@rules_dx//ocaml:unix"]`},
		{"compiler library", modules, "let x = Parse.y Location.none", `["@rules_dx//ocaml:compiler_libs"]`},
		{"own module named as in the compiler library", `ocaml_module(name = "parse", src = "greet.ml")
`, "let x = Parse.y", `[":parse"]`},
		{"compiler library name behind an open", modules, "open Greet\nlet x = Parse.y", `[":greet"]`},
		{"own toolchain name", `ocaml_module(name = "str", src = "greet.ml")
`, "let x = Str.y", `[":str"]`},
		{"directive", "# gazelle:resolve ocaml Greet @opam//greet\n" + modules, "let x = Greet.y", `["@opam//greet"]`},
		{"ignored", "# gazelle:dx_ignore_import ocaml Gone\n" + modules, "let x = Gone.y Greet.y", `[":greet"]`},
		{"behind an open", modules, "open Greet\nlet x = Unknown.y", `[":greet"]`},
		{"behind a written library", modules + `ocaml_library(name = "bundle", manifest = [":greet"])
ocaml_test(name = "a_test", main = "a_test.ml", deps = [":bundle"])
`, "let x = Greet.y", `[":bundle"]`},
		{"behind another library", modules + `ocaml_module(name = "other", src = "other.ml")
ocaml_library(name = "bundle", manifest = [":other"])
ocaml_test(name = "a_test", main = "a_test.ml", deps = [":bundle"])
`, "let x = Greet.y", `[":greet"]`},
		{"unused written dep", modules + `ocaml_test(name = "a_test", main = "a_test.ml", deps = ["//lib:unused"])
`, "let x = Greet.y", `[":greet"]`},
		{"written C dependencies", modules + `cc_library(name = "c")
cc_shared_library(name = "so")
cc_import(name = "prebuilt")
ocaml_test(name = "a_test", main = "a_test.ml", deps = [":c", ":prebuilt", ":so"])
`, "let x = Greet.y", `[":c", ":greet", ":prebuilt", ":so"]`},
		{"C dependency already in cc_deps", modules + `cc_library(name = "c")
ocaml_test(name = "a_test", main = "a_test.ml", cc_deps = [":c"], deps = [":c"])
`, "let x = Greet.y", `[":greet"]`},
		{"written dep for a module behind an open", modules + `ocaml_test(name = "a_test", main = "a_test.ml", deps = ["//lib:other"])
`, "open Greet\nlet x = Other.y", `[":greet", "//lib:other"]`},
		{"signature without a module", modules + `ocaml_signature(name = "types", src = "hello.mli")
`, "let x : Hello.t = Greet.y", `[":greet", ":types"]`},
		{"module beside its own signature target", modules + `ocaml_signature(name = "greet_sig", src = "greet.mli")
`, "let x = Greet.y", `[":greet"]`},
		{"behind an open target", modules + `ocaml_test(name = "a_test", main = "a_test.ml", open = [":prelude"], deps = ["//lib:other"])
`, "let x = Unknown.y Greet.y", `[":greet", "//lib:other"]`},
		{"behind an open option", modules + `ocaml_test(name = "a_test", main = "a_test.ml", opts = ["-w", "-a", "-open", "Greet"])
`, "let x = Unknown.y", `[":greet"]`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"greet.ml": "let y = 1\n", "hello.mli": "", "h.mli": "", "a_test.ml": tc.source + "\n"}
			fixture.CheckMergedDepsAt(t, NewLanguage, "test/app", files, tc.build, tc.want)
		})
	}
}

func TestUnknownModuleIsReported(t *testing.T) {
	lang := common.MustAs[*ocamlLang](NewLanguage())
	cfg := fixture.ResolverConfig(t, nil)
	lang.Before(context.Background())
	lang.Configure(cfg, "app", nil)
	r := rule.NewRule(TestKind, "a_test")
	ix := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	ix.Finish()
	lang.Resolve(cfg, ix, nil, r, common.WrapRefImportSet(ParseImplementation([]byte("let x = Gone.y"), Prelude{})), label.New("", "app", "a_test"))
	fixture.WantRefusal(t, fixture.Refusal(t, lang), "Gone")
	if r.Attr("deps") != nil {
		t.Errorf("deps = %q, want none", r.AttrStrings("deps"))
	}
}

func TestSignatureTargetsAreNeverStale(t *testing.T) {
	file := ocamlFile(t, `ocaml_signature(name = "types", src = "types.mli")`)
	res := NewLanguage().GenerateRules(language.GenerateArgs{Config: repoConfig(t.TempDir()), Rel: "pkg", File: file, RegularFiles: []string{"types.mli"}})
	if got := emptyNames(res); len(got) != 0 {
		t.Fatalf("stale = %v, want none", got)
	}
}

func TestSignatureLabels(t *testing.T) {
	for _, tc := range []struct{ name, sig, want string }{
		{"signature target", ":a_sig", ":a_sig"},
		{"signature target elsewhere", "//lib:a_sig", "//lib:a_sig"},
		{"interface elsewhere", "//lib:a.mli", "//lib:a.mli"},
		{"deleted interface", "a.mli", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, NewLanguage, `ocaml_module(name = "a", src = "a.ml", sig = "`+tc.sig+`")`+"\n", fixture.Step{
				Write: map[string]string{"a.ml": "let x = 1\n"},
				Want:  map[string]string{"a": ModuleKind, "a.sig": strings.TrimSuffix(`"`+tc.want+`"`, `""`)},
			})
		})
	}
}

func TestGenerateNamesAroundOtherLanguages(t *testing.T) {
	for _, tc := range []struct {
		name, file, taken, build, target, module string
	}{
		{"free", "greet.ml", "other", ``, "greet", ""},
		{"module", "greet.ml", "greet", ``, "greet_ocaml", "greet"},
		{"module again", "greet.ml", "greet", `ocaml_module(name = "greet_ocaml", src = "greet.ml", module_name = "greet")`, "greet_ocaml", ""},
		{"module after the other target went", "greet.ml", "other", `ocaml_module(name = "greet_ocaml", src = "greet.ml", module_name = "greet")`, "greet_ocaml", ""},
		{"test", "greet_test.ml", "greet_test", ``, "greet_test_ocaml", ""},
		{"test again", "greet_test.ml", "greet_test", `ocaml_test(name = "greet_test_ocaml", main = "greet_test.ml")`, "greet_test_ocaml", ""},
		{"test after the other target went", "greet_test.ml", "other", `ocaml_test(name = "greet_test_ocaml", main = "greet_test.ml")`, "greet_test_ocaml", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			lang := NewLanguage()
			res := lang.GenerateRules(language.GenerateArgs{
				Config: repoConfig(t.TempDir()), Rel: "test", File: ocamlFile(t, tc.build), RegularFiles: []string{tc.file},
				OtherGen: []*rule.Rule{rule.NewRule("cc_library", tc.taken)},
			})
			fixture.WantRefusals(t, lang, nil)
			if len(res.Gen) != 1 || len(res.Empty) != 0 {
				t.Fatalf("gen = %v, stale = %v, want one rule and none stale", res.Gen, emptyNames(res))
			}
			if got := res.Gen[0]; got.Name() != tc.target || got.AttrString("module_name") != tc.module {
				t.Errorf("rule = %s with module_name %q, want %s with %q", got.Name(), got.AttrString("module_name"), tc.target, tc.module)
			}
		})
	}
}

func TestImportsResolveThroughTheLock(t *testing.T) {
	source := "let x = Astring.y Mirage_clock.y Parse.y (Queue.create ()) (Unix.time ())"
	for repo, apparentName := range fixture.RulesDxNames() {
		fixture.CheckLockedImports(t, NewLanguage(), fixture.LockedImports{
			ApparentName: apparentName,
			Kind:         ModuleKind,
			Lock:         common.LockName(ecosystem),
			Content: `{"ecosystem": "opam", "packages": [
				{"name": "astring", "provides": ["Astring"]},
				{"name": "mirage-clock", "provides": ["Mirage_clock"]},
				{"name": "parse", "provides": ["Parse"]},
				{"name": "queue", "provides": ["Queue"]}]}`,
			Imports: common.WrapRefImportSet(ParseImplementation([]byte(source), Prelude{})),
			Deps:    strings.ReplaceAll("@REPO//ocaml:unix,@opam//astring,@opam//mirage-clock,@opam//parse", "REPO", repo),
		})
	}
}

func TestAWrittenLockedDepProvidesAStdlibName(t *testing.T) {
	const build = `load("@rules_dx//ocaml:defs.bzl", "ocaml_test")

ocaml_test(
    name = "a_test",
    main = "check.ml",
%s)
`
	t.Setenv(common.EnvDropDeps, "1")
	for _, deps := range []string{"", "    deps = [\"@opam//queue\"],\n"} {
		content := fmt.Sprintf(build, deps)
		fixture.RerunAt(t, NewLanguage, "", content, fixture.Step{
			Write: map[string]string{
				"check.ml":                 "let x = Queue.create ()\n",
				common.LockName(ecosystem): `{"ecosystem": "opam", "packages": [{"name": "queue", "provides": ["Queue"]}]}`,
			},
			Resolved: content,
		})
	}
}

func TestAModuleNamedAroundAClashIsStaleOnceItsSourceIsGone(t *testing.T) {
	for name, c := range map[string]struct {
		build string
		want  []string
	}{
		"generated":         {`ocaml_module(name = "a_ocaml", src = "a.ml", module_name = "a")`, []string{"a_ocaml"}},
		"other module name": {`ocaml_module(name = "a_ocaml", src = "a.ml", module_name = "b")`, nil},
		"hand edited":       {`ocaml_module(name = "a_ocaml", src = "a.ml", module_name = "a", alwayslink = False)`, nil},
	} {
		t.Run(name, func(t *testing.T) {
			res := NewLanguage().GenerateRules(language.GenerateArgs{Config: repoConfig(t.TempDir()), Rel: "pkg", File: ocamlFile(t, c.build), RegularFiles: []string{"x.txt"}})
			if got := emptyNames(res); !slices.Equal(got, c.want) {
				t.Fatalf("stale = %v, want %v", got, c.want)
			}
		})
	}
}
