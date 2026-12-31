package ocaml

import (
	"maps"
	"slices"
	"strings"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestDuneFileDecidesTheTargets(t *testing.T) {
	type targets = map[string]string
	const library = "(library (wrapped false))\n"
	twins := func(old, current string) string {
		return library + `(rule (target impl.ml) (deps impl.old.ml) (enabled_if ` + old + `) (action (copy %{deps} %{target})))
(rule (target impl.ml) (deps impl.new.ml) (enabled_if ` + current + `) (action (copy# %{deps} %{target})))`
	}
	plain := targets{"cart": "ocaml_module cart.ml", "main": "ocaml_binary main.ml", "cart_test": "ocaml_test cart_test.ml"}
	modules := targets{"cart": "ocaml_module cart.ml", "main": "ocaml_module main.ml", "cart_test": "ocaml_module cart_test.ml"}
	base := []string{"cart.ml", "main.ml", "cart_test.ml"}
	const check = "(executable (name cart))"
	test, binary := targets{"cart": "ocaml_test cart.ml"}, targets{"cart": "ocaml_binary cart.ml"}
	for _, tc := range []struct {
		name, dune string
		files      []string
		want       targets
	}{
		{"no stanza that builds modules", "(env (_ (flags -w)))", base, plain},
		{"OCaml syntax", "(* -*- tuareg -*- *)\nlet () = Jbuild_plugin.V1.send \"\"", base, plain},
		{"unreadable syntax", "(library (wrapped false)", base, plain},
		{"missing include", library + "(include gone.inc)", base, plain},
		{"library", library, base, modules},
		{"executable", "(executable (name cart)) ; the shop\n", base, targets{"cart": "ocaml_binary cart.ml", "main": "ocaml_module main.ml", "cart_test": "ocaml_module cart_test.ml"}},
		{"executables", "(executables (names cart main))", base, targets{"cart": "ocaml_binary cart.ml", "main": "ocaml_binary main.ml", "cart_test": "ocaml_module cart_test.ml"}},
		{"tests", "(tests (names Cart cart_test))", base, targets{"cart": "ocaml_test cart.ml", "main": "ocaml_module main.ml", "cart_test": "ocaml_test cart_test.ml"}},
		{"program that runtest runs", check + "(rule (alias runtest) (action (run ./cart.exe)))", []string{"cart.ml"}, test},
		{"runtest before the program", "(rule (alias runtest) (action (run ./cart.exe)))" + check, []string{"cart.ml"}, test},
		{"runtest with a named program", check + "(rule (alias runtest) (deps (:exe cart.exe)) (action (run %{exe} --color=always)))", []string{"cart.ml"}, test},
		{"runtest with its only dependency", check + "(rule (alias runtest) (deps cart.exe) (action (run %{deps})))", []string{"cart.ml"}, test},
		{"runtest with an inline program", check + "(rule (aliases slow runtest) (action (setenv LANG C (progn (echo go) (run %{exe:cart.exe})))))", []string{"cart.ml"}, test},
		{"runtest with bytecode", check + "(rule (alias runtest) (action (run %{dep:cart.bc})))", []string{"cart.ml"}, test},
		{"runtest in dune 1", check + "(alias (name runtest) (deps cart.exe) (action (run %{deps})))", []string{"cart.ml"}, test},
		{"runtest runs one of two programs", "(executables (names cart main))(rule (alias runtest) (action (run ./cart.exe)))", []string{"cart.ml", "main.ml"}, targets{"cart": "ocaml_test cart.ml", "main": "ocaml_binary main.ml"}},
		{"runtest runs an installed program", "(executables (names cart main) (public_names shop -))(rule (alias runtest) (action (progn (run ./cart.exe --version) (run ./main.exe))))", []string{"cart.ml", "main.ml"}, targets{"cart": "ocaml_binary cart.ml", "main": "ocaml_test main.ml"}},
		{"runtest compares the output", check + "(rule (alias runtest) (action (progn (with-stdout-to out (run ./cart.exe)) (diff want out))))", []string{"cart.ml"}, binary},
		{"runtest that is off", check + "(rule (alias runtest) (enabled_if false) (action (run ./cart.exe)))", []string{"cart.ml"}, binary},
		{"another alias", check + "(rule (alias bench) (action (run ./cart.exe)))", []string{"cart.ml"}, binary},
		{"runtest runs a program elsewhere", check + "(rule (alias runtest) (action (run ../bin/cart.exe)))", []string{"cart.ml"}, binary},
		{"runtest gives the program to a tool", check + "(rule (alias runtest) (deps cart.exe) (action (run bash check.sh ./cart.exe)))", []string{"cart.ml"}, binary},
		{"quoted name", `(test (name "cart"))`, []string{"cart.ml"}, targets{"cart": "ocaml_test cart.ml"}},
		{"chosen modules", "(library (wrapped false) (modules cart))", base, targets{"cart": "ocaml_module cart.ml"}},
		{"modules of two stanzas", "(library (wrapped false) (modules cart))(test (name cart_test) (modules cart_test))", base, targets{"cart": "ocaml_module cart.ml", "cart_test": "ocaml_test cart_test.ml"}},
		{"all modules but some", `(library (wrapped false) (modules :standard \ main cart_test))`, base, targets{"cart": "ocaml_module cart.ml"}},
		{"grouped modules", `(library (wrapped false) (modules (:standard \ (main cart_test))))`, base, targets{"cart": "ocaml_module cart.ml"}},
		{"no modules", "(library (wrapped false) (modules))", base, targets{}},
		{"computed modules", "(library (wrapped false) (modules (:include modules.sexp)))", base, modules},
		{"file that is no module", library, []string{"cart.cppo.ml", "cart.ml"}, targets{"cart": "ocaml_module cart.ml"}},
		{"program for an older compiler", "(executable (name main) (modules main) (enabled_if (< %{ocaml_version} 4.14)))" + "(library (wrapped false) (modules cart))", base, targets{"cart": "ocaml_module cart.ml"}},
		{"program for another profile", "(executable (name main) (modules main) (enabled_if (= %{profile} benchmark)))(library (wrapped false) (modules cart))", base, targets{"cart": "ocaml_module cart.ml"}},
		{"program for the default profile", "(executable (name cart) (enabled_if (= dev %{profile})))", []string{"cart.ml"}, binary},
		{"program for all profiles but one", "(executable (name cart) (enabled_if (<> %{profile} release)))", []string{"cart.ml"}, binary},
		{"program for all profiles but the default", "(executable (name cart) (enabled_if (not (= %{profile} dev))))", []string{"cart.ml"}, targets{}},
		{"program for a profile and a system", "(executable (name cart) (enabled_if (or (= %{profile} release) (= %{system} linux))))", []string{"cart.ml"}, binary},
		{"program for a profile from a variable", "(executable (name cart) (enabled_if (= %{profile} %{env:PROFILE=dev})))", []string{"cart.ml"}, binary},
		{"copy for the default profile", twins("(= %{profile} release)", "(<> %{profile} release)"), []string{"impl.new.ml", "impl.old.ml"}, targets{"impl": "ocaml_module impl.new.ml"}},
		{"program for one system", "(executable (name cart) (enabled_if (and (= %{os_type} Win32) (>= %{ocaml_version} 5.0.0))))", []string{"cart.ml"}, targets{"cart": "ocaml_binary cart.ml"}},
		{"copy for this compiler", twins("(< %{ocaml_version} 5.0.0)", "(not (< %{ocaml_version} 5.0.0))"), []string{"impl.new.ml", "impl.old.ml"}, targets{"impl": "ocaml_module impl.new.ml"}},
		{"copy that never happens", twins("(or false (= %{ocaml_version} 4.08.1))", "true"), []string{"impl.new.ml", "impl.old.ml"}, targets{"impl": "ocaml_module impl.new.ml"}},
		{"copies for two systems", twins("(= %{system} linux)", "(<> %{system} linux)"), []string{"impl.new.ml", "impl.old.ml"}, targets{}},
		{"copy of another module", library + "(rule (copy cart.ml basket.ml))", []string{"cart.ml"}, targets{"cart": "ocaml_module cart.ml", "basket": "ocaml_module cart.ml"}},
		{"copy with a named source", library + "(rule (targets basket.ml) (action (copy %{dep:cart.ml} %{targets})))", []string{"cart.ml"}, targets{"cart": "ocaml_module cart.ml", "basket": "ocaml_module cart.ml"}},
		{"copy over a file that is there", library + "(rule (copy cart.ml basket.ml))", []string{"basket.ml", "cart.ml"}, targets{"cart": "ocaml_module cart.ml", "basket": "ocaml_module basket.ml"}},
		{"copy from elsewhere", library + "(rule (copy ../cart.ml basket.ml))", []string{"main.ml"}, targets{"main": "ocaml_module main.ml"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			content := map[string]string{"test/dune": tc.dune}
			for _, file := range tc.files {
				content["test/"+file] = "let x = 1\n"
			}
			lang := NewLanguage()
			res := fixture.GenerateAt(t, lang, "test", content, append(slices.Clone(tc.files), "dune"))
			fixture.WantRefusals(t, lang, nil)
			got := make(targets)
			for _, r := range res.Gen {
				got[r.Name()] = r.Kind() + " " + r.AttrString(entryAttr(r))
			}
			if !maps.Equal(got, tc.want) {
				t.Errorf("targets = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestDuneIncludesAreRead(t *testing.T) {
	res := fixture.GenerateAt(t, NewLanguage(), "pkg", map[string]string{
		"pkg/dune": "(include gen/dune.inc)", "pkg/gen/dune.inc": "(include more.inc)", "pkg/gen/more.inc": "(test (name cart))", "pkg/cart.ml": "",
	}, []string{"dune", "cart.ml"})
	if len(res.Gen) != 1 || res.Gen[0].Kind() != TestKind {
		t.Errorf("rules = %v, want one %s", res.Gen, TestKind)
	}
}

func TestUnreadableDuneFilesAreReported(t *testing.T) {
	for _, file := range []string{"dune", "dune.inc"} {
		fixture.CheckReads(t, NewLanguage, "pkg/"+file, func(t *testing.T) language.GenerateArgs {
			return fixture.Args(t, "pkg", map[string]string{"pkg/dune": "(include dune.inc)", "pkg/dune.inc": "", "pkg/a.ml": ""}, []string{"a.ml", "dune", "dune.inc"})
		})
	}
}

func TestWrittenTargetsStayBesideADuneFile(t *testing.T) {
	const dune = `(executable (name shop) (modules shop))
(rule (target impl.ml) (action (copy impl.new.ml %{target})))
(library (name lib) (modules impl))`
	fixture.RerunAt(t, NewLanguage, "test/demo", `ocaml_module(name = "shop", src = "shop.ml")
ocaml_module(name = "tool", src = "tool.ml")
ocaml_test(name = "tool_test", main = "tool_test.ml")
ocaml_module(name = "impl", src = "impl.old.ml")
`,
		fixture.Step{
			Write: map[string]string{"dune": dune, "shop.ml": "", "tool.ml": "", "tool_test.ml": "", "impl.new.ml": "", "impl.old.ml": "", "other.ml": ""},
			Want: map[string]string{
				"shop": ModuleKind, "tool": ModuleKind, "tool_test": TestKind, "other": "",
				"impl": ModuleKind, "impl.src": `"impl.new.ml"`,
			},
		},
		fixture.Step{
			Write: map[string]string{"dune": dune},
			Want:  map[string]string{"impl.src": `"impl.new.ml"`, "shop": ModuleKind},
		},
	)
}

func TestAWrittenBinaryStaysWhenRuntestRunsIt(t *testing.T) {
	const dune = "(executables (names check other))(rule (alias runtest) (action (progn (run ./check.exe) (run ./other.exe))))"
	fixture.Rerun(t, NewLanguage, `ocaml_binary(name = "check", main = "check.ml")
ocaml_binary(name = "tool", main = "other.ml")
`, fixture.Step{
		Write: map[string]string{"dune": dune, "check.ml": "", "other.ml": ""},
		Want:  map[string]string{"check": BinaryKind, "tool": BinaryKind, "other": "", "check_test": ""},
	})
}

func TestARenamedCopyKeepsItsTarget(t *testing.T) {
	fixture.Rerun(t, NewLanguage, `ocaml_module(name = "chosen", src = "impl.new.ml", module_name = "impl")
`, fixture.Step{
		Write: map[string]string{"dune": "(library (name lib))(rule (copy impl.new.ml impl.ml))", "impl.new.ml": ""},
		Want:  map[string]string{"chosen": ModuleKind, "impl": ""},
	})
}

func TestDuneLibrariesKeepTheirModulesApart(t *testing.T) {
	type rules = map[string]string
	const wrapped = "(library (name shop))"
	apart := rules{"cart": "library=shop", "shop": "manifest=[:cart]"}
	plain := rules{"cart": ""}
	for _, tc := range []struct {
		name, dune string
		files      []string
		want       rules
	}{
		{"no main module", wrapped, []string{"cart.ml"}, apart},
		{"main module", wrapped, []string{"cart.ml", "shop.ml"}, rules{"cart": "library=shop", "shop": "library=shop"}},
		{"main module from a rule", wrapped + "(rule (with-stdout-to shop.ml (run gen)))", []string{"cart.ml"}, rules{"cart": "library=shop"}},
		{"main module from a grammar", wrapped, []string{"cart.ml", "shop.mly"}, rules{"cart": "library=shop"}},
		{"program named as the library", "(library (name shop) (modules cart))(executable (name shop) (modules shop))", []string{"cart.ml", "shop.ml"}, rules{"cart": "library=shop", "shop": "", "shop_ocaml": "manifest=[:cart]"}},
		{"only a public name", "(library (public_name shop))", []string{"cart.ml"}, apart},
		{"public name with dots", "(library (public_name shop.core))", []string{"cart.ml"}, plain},
		{"two libraries", "(library (name shop) (modules cart))(library (name store) (modules stock store))", []string{"cart.ml", "stock.ml", "store.ml"}, rules{"cart": "library=shop", "shop": "manifest=[:cart]", "stock": "library=store", "store": "library=store"}},
		{"plain modules", "(library (name shop) (wrapped false))", []string{"cart.ml"}, plain},
		{"plain and wrapped modules", `(library (name shop) (wrapped (transition "use Shop")))`, []string{"cart.ml"}, plain},
		{"modules of another library", "(library (name shop) (implements store))", []string{"cart.ml"}, plain},
		{"modules in subdirectories", "(include_subdirs unqualified)" + wrapped, []string{"cart.ml"}, plain},
		{"modules in one directory", "(include_subdirs no)" + wrapped, []string{"cart.ml"}, apart},
		{"computed modules", "(library (name shop) (modules (:include modules.sexp)))", []string{"cart.ml"}, plain},
		{"library without modules", "(library (name shop) (modules))", []string{"cart.ml"}, rules{}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			content := map[string]string{"pkg/dune": tc.dune}
			for _, file := range tc.files {
				content["pkg/"+file] = "let x = 1\n"
			}
			res := fixture.GenerateAt(t, NewLanguage(), "pkg", content, append(slices.Clone(tc.files), "dune"))
			got := make(rules)
			for _, r := range res.Gen {
				got[r.Name()] = ""
				if library := r.AttrString("library"); library != "" {
					got[r.Name()] = "library=" + library
				} else if manifest := r.AttrStrings("manifest"); manifest != nil {
					got[r.Name()] = "manifest=[" + strings.Join(manifest, ",") + "]"
				}
			}
			if !maps.Equal(got, tc.want) {
				t.Errorf("rules = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestLibrariesFollowTheDuneFile(t *testing.T) {
	fixture.Rerun(t, NewLanguage, `ocaml_module(name = "cart", src = "cart.ml", library = "old")
ocaml_library(name = "all", manifest = [":cart"], module_name = "shop")
ocaml_library(name = "group", manifest = [":cart"])
ocaml_library(name = "facade", manifest = ["//store:item"], module_name = "facade")
`,
		fixture.Step{
			Write: map[string]string{"dune": "(library (name shop))", "cart.ml": "", "stock.ml": ""},
			Want:  map[string]string{"cart.library": `"shop"`, "all.manifest": `[":cart",":stock"]`, "group.manifest": `[":cart"]`, "facade": libraryKind, "shop": ""},
		},
		fixture.Step{
			Write: map[string]string{"shop.ml": ""},
			Want:  map[string]string{"all": "", "shop": ModuleKind, "shop.library": `"shop"`, "group": libraryKind},
		},
		fixture.Step{
			Write:  map[string]string{"dune": "(library (name shop) (wrapped false))"},
			Remove: []string{"shop.ml"},
			Want:   map[string]string{"shop": "", "cart.library": "", "group": libraryKind, "facade": libraryKind},
		},
	)
}

func TestWrittenLibrariesStayWithoutADuneFile(t *testing.T) {
	fixture.Rerun(t, NewLanguage, `ocaml_module(name = "cart", src = "cart.ml", library = "shop")
ocaml_library(name = "shop", manifest = [":cart"], module_name = "shop")
`,
		fixture.Step{
			Write: map[string]string{"cart.ml": ""},
			Want:  map[string]string{"cart.library": `"shop"`, "shop": libraryKind},
		},
		fixture.Step{
			Remove: []string{"cart.ml"},
			Want:   map[string]string{"cart": "", "shop": ""},
		},
	)
}

func TestModulesThatOnlyADuneRuleWritesAreReported(t *testing.T) {
	const dune = `(library (name lib) (modules top table scan copied held))
(rule (targets table.ml held.ml) (deps gen/table.in) (action (run %{exe:gen.exe})))
(rule (copy top.ml copied.ml))
(rule (with-stdout-to other.ml (run %{exe:gen.exe})))`
	fixture.Rerun(t, NewLanguage, `ocaml_module(name = "held", src = ":written")
`,
		fixture.Step{
			Write:   map[string]string{"dune": dune, "top.ml": "", "scan.mll": ""},
			Want:    map[string]string{"top": ModuleKind, "table": ""},
			Skipped: []string{"pkg/demo/table.ml is written by a dune rule that dx does not translate; add a rule that writes it"},
		},
		fixture.Step{
			Write: map[string]string{"table.ml": ""},
			Want:  map[string]string{"table": ModuleKind},
		},
	)
}
