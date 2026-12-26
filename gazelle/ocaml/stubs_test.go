package ocaml

import (
	"slices"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestExternals(t *testing.T) {
	for _, tc := range []struct {
		name, source string
		want         []string
	}{
		{"one name", `external add : int -> int = "add"`, []string{"add"}},
		{"bytecode and native names", `external add : (int [@untagged]) -> int = "add_byte" "add" [@@noalloc]`, []string{"add_byte", "add"}},
		{"attribute", `external add : int -> int = "add" [@@deprecated "sub"]`, []string{"add"}},
		{"nested module", "module M = struct external add : int -> int = \"add\" end", []string{"add"}},
		{"comment", `(* external add : int -> int = "add" *)`, nil},
		{"other string", `let external_name = "add"`, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := Externals([]byte(tc.source + "\n")); !slices.Equal(got, tc.want) {
				t.Errorf("externals = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestCFunctions(t *testing.T) {
	for _, tc := range []struct {
		name, source string
		cxx          bool
		want         []string
	}{
		{"function", "int add(int n) { return n; }", false, []string{"add"}},
		{"pointer result", "char **add(int n) { return 0; }", false, []string{"add"}},
		{"runtime markers", "CAMLprim value add(value n) { CAMLparam1(n); CAMLreturn(n); }\nCAMLexport value sub(value n) { return n; }", false, []string{"add", "sub"}},
		{"declaration", "int add(int n);", false, nil},
		{"static", "static int add(int n) { return n; }", false, nil},
		{"call", "int add(int n) { return sub(n); }", false, []string{"add"}},
		{"comment and string", "/* int gone(void) { } */\nconst char *s = \"int gone(void) { }\";", false, nil},
		{"conditional", "#ifdef _WIN32\nint add(int n) { return n; }\n#else\nint add(int n) { return n; }\n#endif", false, []string{"add", "add"}},
		{"guarded linkage", "#ifdef __cplusplus\nextern \"C\" {\n#endif\nint add(int n) { return n; }\n#ifdef __cplusplus\n}\n#endif", false, []string{"add"}},
		{"C++ function", "int add(int n) { return n; }", true, nil},
		{"C linkage", "extern \"C\" int add(int n) { return n; }", true, []string{"add"}},
		{"C linkage block", "int gone(int n) { return n; }\nextern \"C\" {\nCAMLprim value add(value n) { return n; }\n}", true, []string{"add"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := CFunctions([]byte(tc.source+"\n"), tc.cxx); !slices.Equal(got, tc.want) {
				t.Errorf("functions = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestStubLibraries(t *testing.T) {
	const (
		external = "external add : int -> int = \"add\"\n"
		stub     = "int add(int n) { return n; }\n"
		module   = `ocaml_module(name = "a", src = "a.ml")` + "\n"
		library  = `cc_library(name = "stubs", srcs = ["add.c"])` + "\n"
	)
	linked := func(deps string) string { return `ocaml_module(name = "a", src = "a.ml", cc_deps = ` + deps + ")\n" }
	for _, tc := range []struct {
		name, build, source, want string
	}{
		{"new", library, external, `[":stubs"]`},
		{"existing module", library + module, external, `[":stubs"]`},
		{"written", library + linked(`["//pkg/demo:stubs"]`), external, `["//pkg/demo:stubs"]`},
		{"other entry", library + linked(`["//lib:other"]`), external, `[":stubs","//lib:other"]`},
		{"entry no external needs", library + linked(`["//lib:other"]`), "let x = 1\n", `["//lib:other"]`},
		{"select", library + linked(`select({"//conditions:default": ["//lib:other"]})`), external, `[":stubs"]+select({"//conditions:default":["//lib:other"]})`},
		{"no library", module, external, ""},
		{"library without the function", `cc_library(name = "stubs", srcs = ["other.c"])` + "\n", external, ""},
		{"two libraries", library + `cc_library(name = "more", srcs = ["add.c"])` + "\n", external, ""},
		{"no external", library, "let x = 1\n", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, NewLanguage, tc.build, fixture.Step{
				Write: map[string]string{"a.ml": tc.source, "add.c": stub, "other.c": "int other(void) { return 1; }\n"},
				Want:  map[string]string{"a": ModuleKind, "a.cc_deps": tc.want},
			})
		})
	}
}

func TestUnreadableStubsAreReported(t *testing.T) {
	fixture.CheckReads(t, NewLanguage, "pkg/add.c", func(t *testing.T) language.GenerateArgs {
		args := fixture.Args(t, "pkg", map[string]string{"pkg/a.ml": "external add : int -> int = \"add\"\n", "pkg/add.c": ""}, []string{"a.ml", "add.c"})
		args.File = ocamlFile(t, `cc_library(name = "stubs", srcs = ["add.c"])`)
		return args
	})
}

func TestDeletedStubLibraryIsDropped(t *testing.T) {
	for _, tc := range []struct{ name, deps, want string }{
		{"with another entry", `["//lib:other", ":stubs"]`, `["//lib:other"]`},
		{"only entry", `[":stubs"]`, ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := fixture.Args(t, "pkg", map[string]string{"pkg/a.ml": "let x = 1\n"}, []string{"a.ml"})
			args.OtherEmpty = []*rule.Rule{rule.NewRule("cc_library", "stubs")}
			merged := fixture.Merge(t, NewLanguage, args, `ocaml_module(name = "a", src = "a.ml", cc_deps = `+tc.deps+")\n")
			got := ""
			if expr := merged.Rules[0].Attr("cc_deps"); expr != nil {
				got = build.FormatString(expr)
			}
			if got != tc.want {
				t.Errorf("cc_deps = %s, want %s", got, tc.want)
			}
		})
	}
}

func TestTestonly(t *testing.T) {
	for _, tc := range []struct {
		name, rel, library string
		want               bool
	}{
		{"library", "pkg", `cc_library(name = "stubs", srcs = ["add.c"])`, false},
		{"testonly library", "pkg", `cc_library(name = "stubs", testonly = True, srcs = ["add.c"])`, true},
		{"fixture", "pkg/tests", ``, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := fixture.Args(t, tc.rel, map[string]string{
				tc.rel + "/a.ml":  "external add : int -> int = \"add\"\n",
				tc.rel + "/add.c": "int add(int n) { return n; }\n",
			}, []string{"a.ml", "add.c"})
			common.SetFixtureTestonly(args.Config, true)
			merged := fixture.Merge(t, NewLanguage, args, tc.library)
			module := common.ExistingRule(merged, ModuleKind, "a")
			if module == nil || module.AttrBool("testonly") != tc.want {
				t.Errorf("module = %v, want testonly = %t", module, tc.want)
			}
		})
	}
}
