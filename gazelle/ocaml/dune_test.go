package ocaml

import (
	"maps"
	"slices"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestDuneFileDecidesTheTargets(t *testing.T) {
	type targets = map[string]string
	const library = "(library (name shop))\n"
	twins := func(old, current string) string {
		return library + `(rule (target impl.ml) (deps impl.old.ml) (enabled_if ` + old + `) (action (copy %{deps} %{target})))
(rule (target impl.ml) (deps impl.new.ml) (enabled_if ` + current + `) (action (copy# %{deps} %{target})))`
	}
	plain := targets{"cart": "ocaml_module cart.ml", "main": "ocaml_binary main.ml", "cart_test": "ocaml_test cart_test.ml"}
	modules := targets{"cart": "ocaml_module cart.ml", "main": "ocaml_module main.ml", "cart_test": "ocaml_module cart_test.ml"}
	base := []string{"cart.ml", "main.ml", "cart_test.ml"}
	for _, tc := range []struct {
		name, dune string
		files      []string
		want       targets
	}{
		{"no stanza that builds modules", "(env (_ (flags -w)))", base, plain},
		{"OCaml syntax", "(* -*- tuareg -*- *)\nlet () = Jbuild_plugin.V1.send \"\"", base, plain},
		{"unreadable syntax", "(library (name shop)", base, plain},
		{"missing include", library + "(include gone.inc)", base, plain},
		{"library", library, base, modules},
		{"executable", "(executable (name cart)) ; the shop\n", base, targets{"cart": "ocaml_binary cart.ml", "main": "ocaml_module main.ml", "cart_test": "ocaml_module cart_test.ml"}},
		{"executables", "(executables (names cart main))", base, targets{"cart": "ocaml_binary cart.ml", "main": "ocaml_binary main.ml", "cart_test": "ocaml_module cart_test.ml"}},
		{"tests", "(tests (names Cart cart_test))", base, targets{"cart": "ocaml_test cart.ml", "main": "ocaml_module main.ml", "cart_test": "ocaml_test cart_test.ml"}},
		{"quoted name", `(test (name "cart"))`, []string{"cart.ml"}, targets{"cart": "ocaml_test cart.ml"}},
		{"chosen modules", "(library (name shop) (modules cart))", base, targets{"cart": "ocaml_module cart.ml"}},
		{"modules of two stanzas", "(library (name shop) (modules cart))(test (name cart_test) (modules cart_test))", base, targets{"cart": "ocaml_module cart.ml", "cart_test": "ocaml_test cart_test.ml"}},
		{"all modules but some", `(library (name shop) (modules :standard \ main cart_test))`, base, targets{"cart": "ocaml_module cart.ml"}},
		{"grouped modules", `(library (name shop) (modules (:standard \ (main cart_test))))`, base, targets{"cart": "ocaml_module cart.ml"}},
		{"no modules", "(library (name shop) (modules))", base, targets{}},
		{"computed modules", "(library (name shop) (modules (:include modules.sexp)))", base, modules},
		{"file that is no module", library, []string{"cart.cppo.ml", "cart.ml"}, targets{"cart": "ocaml_module cart.ml"}},
		{"program for an older compiler", "(executable (name main) (modules main) (enabled_if (< %{ocaml_version} 4.14)))" + "(library (name shop) (modules cart))", base, targets{"cart": "ocaml_module cart.ml"}},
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
			content := map[string]string{"pkg/dune": tc.dune}
			for _, file := range tc.files {
				content["pkg/"+file] = "let x = 1\n"
			}
			lang := NewLanguage()
			res := fixture.GenerateAt(t, lang, "pkg", content, append(slices.Clone(tc.files), "dune"))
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
	fixture.Rerun(t, NewLanguage, `ocaml_module(name = "shop", src = "shop.ml")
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

func TestARenamedCopyKeepsItsTarget(t *testing.T) {
	fixture.Rerun(t, NewLanguage, `ocaml_module(name = "chosen", src = "impl.new.ml", module_name = "impl")
`, fixture.Step{
		Write: map[string]string{"dune": "(library (name lib))(rule (copy impl.new.ml impl.ml))", "impl.new.ml": ""},
		Want:  map[string]string{"chosen": ModuleKind, "impl": ""},
	})
}
